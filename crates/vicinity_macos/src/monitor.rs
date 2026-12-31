//! Measures the connection again and again, and diagnoses it.

use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use vicinity_core::{
    conflict::ConflictDetector,
    diagnosis::{
        Diagnosis, LocalNetworkAccess, Measurements, Portal, Signal, Stage, Target, VpnMeasurement,
        diagnose,
    },
    network::{InterfaceKind, NetworkConfiguration, Vpn},
    protocol::dns::{Name, Question, RecordKind},
    route::provider_hop,
    statistics::{Samples, Statistics},
    wifi::WifiConnection,
};

use crate::{
    Control, Error,
    collision::{Collision, CollisionWatcher},
    configuration::{ConfigurationWatcher, configuration},
    echo::{Measurement, Probe, measure},
    local_network,
    lookup::{self, measure_servers},
    neighbors::neighbors,
    socket::socket_address,
    web::check_portal,
    wifi::{self, WifiState},
};

/// The number of results to keep for each destination. They cover one minute, or
/// two minutes for a name server.
const WINDOW: usize = 60;
/// The number of radio signals whose median counts.
const SIGNAL_WINDOW: usize = 10;
/// The time between two rounds of measurements.
const INTERVAL: Duration = Duration::from_secs(1);
/// The time to wait for an answer. A later answer is useless for calls. The time
/// is shorter than the interval, so the rounds do not overlap.
const TIMEOUT: Duration = Duration::from_millis(900);
/// A name server can need more time, because it asks other servers.
const LOOKUP_TIMEOUT: Duration = Duration::from_millis(1900);
/// The number of rounds between two lookups at each name server.
const LOOKUP_ROUNDS: u64 = 2;
/// The number of rounds between two looks at the address table.
const NEIGHBOR_ROUNDS: u64 = 5;
/// The time between two requests for the page that detects a sign-in.
const PORTAL_INTERVAL: Duration = Duration::from_secs(30);
/// The same time while the Internet does not answer.
const PORTAL_INTERVAL_OFFLINE: Duration = Duration::from_secs(5);
const PORTAL_TIMEOUT: Duration = Duration::from_secs(4);
/// The time between two searches for the first device of the provider.
const ROUTE_INTERVAL: Duration = Duration::from_secs(300);
/// The same time if the search found no device.
const ROUTE_INTERVAL_UNKNOWN: Duration = Duration::from_secs(30);
/// The number of devices on the way to examine.
const ROUTE_HOPS: u8 = 6;
/// A longer time between two rounds means that this Mac was asleep.
const SLEEP_GAP: Duration = Duration::from_secs(10);
/// The name to look up. Each name server on the Internet knows the name.
const LOOKUP_NAME: &str = "apple.com";

/// The longest time that the kept results of a destination cover. The results of
/// the name servers cover more time than the others.
pub const LONGEST_WINDOW: Duration =
    Duration::from_secs(INTERVAL.as_secs() * LOOKUP_ROUNDS * WINDOW as u64);

/// What the monitor measures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorOptions {
    /// The servers on the Internet for IPv4. The first server also determines
    /// the way to the provider.
    pub ipv4_targets: Vec<Ipv4Addr>,
    /// The servers on the Internet for IPv6.
    pub ipv6_targets: Vec<Ipv6Addr>,
    /// Whether to request a page of Apple to detect a sign-in page.
    pub checks_portal: bool,
}

impl Default for MonitorOptions {
    /// Returns the public name servers of Cloudflare and Google, which answer
    /// echo requests in all regions.
    fn default() -> Self {
        Self {
            ipv4_targets: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
            ipv6_targets: vec![
                Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111),
                Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888),
            ],
            checks_portal: true,
        }
    }
}

/// The results for one destination, for a chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    /// The part of the connection that the destination belongs to.
    pub stage: Stage,
    /// The address of the destination.
    pub address: IpAddr,
    /// The results of the latest minutes.
    pub samples: Samples,
}

/// The state of the connection after a round of measurements.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// How this Mac is connected.
    pub configuration: NetworkConfiguration,
    /// The Wi-Fi connection. `None` for a cable.
    pub wifi: Option<WifiConnection>,
    /// The summary of the measurements.
    pub measurements: Measurements,
    /// The conclusions.
    pub diagnosis: Diagnosis,
    /// The results for each destination in the order of the stages.
    pub paths: Vec<Path>,
}

/// Measures the connection on other threads until it is dropped.
#[derive(Debug)]
pub struct Monitor {
    control: Control,
}

impl Monitor {
    /// Starts the measurements. The receiver gets a snapshot about every second.
    ///
    /// The monitor sends fewer than 15 small messages in a second. It starts from
    /// the beginning after a change of the network and after the sleep of this
    /// Mac.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not report changes of the network.
    pub fn start(options: MonitorOptions) -> Result<(Self, UnboundedReceiver<Snapshot>), Error> {
        let has_changed = Arc::new(AtomicBool::new(true));
        let watcher = ConfigurationWatcher::new({
            let has_changed = Arc::clone(&has_changed);
            move || has_changed.store(true, Ordering::Relaxed)
        })?;
        let (sender, receiver) = unbounded();
        let control = Control::default();
        thread::Builder::new().name("monitor".into()).spawn({
            let control = control.clone();
            move || {
                run(&options, &has_changed, &control, &sender);
                drop(watcher);
            }
        })?;
        Ok((Self { control }, receiver))
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

fn run(
    options: &MonitorOptions,
    has_changed: &AtomicBool,
    control: &Control,
    sender: &UnboundedSender<Snapshot>,
) {
    let mut collisions = CollisionWatcher::new()
        .inspect_err(|error| log::warn!("address conflicts are not visible: {error}"))
        .ok();
    let mut session: Option<Session> = None;
    let mut latest_round = continuous_time();
    while !control.is_canceled() && !sender.is_closed() {
        let start = Instant::now();
        let round = continuous_time();
        if was_asleep(latest_round, round) {
            session = None;
        }
        latest_round = round;
        if has_changed.swap(false, Ordering::Relaxed) || session.is_none() {
            match configuration() {
                Ok(configuration) => match &mut session {
                    Some(session) if session.configuration.is_same_network(&configuration) => {
                        session.configuration = configuration;
                    }
                    _ => session = Some(Session::new(configuration, options)),
                },
                Err(error) => log::warn!("the network configuration is not available: {error}"),
            }
        }
        if let Some(session) = &mut session {
            for collision in collisions.iter_mut().flat_map(CollisionWatcher::collisions) {
                let Collision { address, other } = collision;
                session.conflicts.report(address, other, start);
            }
            session.measure();
            // The receiver is gone only if the monitor ends.
            _ = sender.unbounded_send(session.snapshot());
        }
        thread::sleep(INTERVAL.saturating_sub(start.elapsed()));
    }
}

/// Returns whether this Mac was asleep between two rounds.
fn was_asleep(latest_round: Duration, round: Duration) -> bool {
    round.saturating_sub(latest_round) > SLEEP_GAP
}

/// Returns the time since an arbitrary moment. The time continues while this Mac
/// is asleep, but the time of [`Instant`] stops.
pub(crate) fn continuous_time() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is valid for the write. The function writes nothing else.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &raw mut time) };
    debug_assert_eq!(result, 0, "the clock always exists");
    // The parts are never negative.
    Duration::new(
        time.tv_sec.try_into().unwrap_or_default(),
        time.tv_nsec.try_into().unwrap_or_default(),
    )
}

/// The use of an echo request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Purpose {
    Router,
    Provider,
    Internet(IpAddr),
    /// The way to the Internet without the VPN.
    OutsideVpn,
}

/// The result of a measurement that needs more time than a round.
#[derive(Debug)]
enum SlowResult {
    Portal(PortalCheck),
    /// The number of the first hop that belongs to the provider, and its address.
    Provider(Option<(u8, IpAddr)>),
}

/// The result of a request for the page that detects a sign-in.
#[derive(Clone, Debug)]
struct PortalCheck {
    /// The time of the request.
    start: Instant,
    result: Portal,
}

/// The results for one destination.
#[derive(Clone, Debug)]
struct Track {
    samples: Samples,
    /// The time of the latest answer.
    latest_answer: Option<Instant>,
}

impl Track {
    fn new() -> Self {
        Self {
            samples: Samples::new(WINDOW),
            latest_answer: None,
        }
    }

    /// Adds the result of a request that ended at the time `now`.
    fn push(&mut self, result: Option<Duration>, now: Instant) {
        self.samples.push(result);
        if result.is_some() {
            self.latest_answer = Some(now);
        }
    }
}

/// The measurements since the latest change of the network.
#[derive(Debug)]
struct Session {
    configuration: NetworkConfiguration,
    options: MonitorOptions,
    round: u64,
    sequence: u16,
    paths: HashMap<Purpose, Track>,
    name_servers: Vec<(IpAddr, Track)>,
    provider: Option<(u8, IpAddr)>,
    portal: Option<PortalCheck>,
    /// Whether another thread still waits for the page. The next request starts
    /// later, so slow requests do not pile up or arrive in the wrong order.
    is_checking_portal: bool,
    access: LocalNetworkAccess,
    conflicts: ConflictDetector,
    is_router_in_table: bool,
    wifi: Option<WifiConnection>,
    signals: VecDeque<Signal>,
    next_portal_check: Option<Instant>,
    next_route_search: Option<Instant>,
    slow_results: (mpsc::Sender<SlowResult>, mpsc::Receiver<SlowResult>),
}

impl Session {
    fn new(configuration: NetworkConfiguration, options: &MonitorOptions) -> Self {
        let now = Instant::now();
        let name_servers = configuration
            .dns_servers
            .iter()
            .map(|server| (*server, Track::new()))
            .collect();
        Self {
            configuration,
            options: options.clone(),
            round: 0,
            sequence: 0,
            paths: HashMap::new(),
            name_servers,
            provider: None,
            portal: None,
            is_checking_portal: false,
            access: LocalNetworkAccess::default(),
            conflicts: ConflictDetector::default(),
            is_router_in_table: false,
            wifi: None,
            signals: VecDeque::new(),
            next_portal_check: options.checks_portal.then_some(now),
            next_route_search: Some(now),
            slow_results: mpsc::channel(),
        }
    }

    fn router(&self) -> Option<IpAddr> {
        self.configuration.local()?.router.map(IpAddr::from)
    }

    fn full_vpn(&self) -> Option<Vpn> {
        self.configuration
            .vpn()
            .filter(|vpn| vpn.carries_all_traffic)
    }

    /// Returns the echo requests of a round.
    fn probes(&self) -> Vec<(Purpose, Probe)> {
        let mut probes = Vec::new();
        let first_target = self.options.ipv4_targets.first().copied().map(IpAddr::from);
        if let Some(local) = self.configuration.local() {
            let direct = |address, hops| Probe {
                address,
                hops,
                interface: Some(local.index),
            };
            let router = local.router.map(IpAddr::from);
            probes.extend(router.map(|router| (Purpose::Router, direct(router, None))));
            if let Some(target) = first_target {
                // Many devices of providers ignore requests to themselves, but
                // they answer requests that end at them.
                let provider = self.provider.map(|(hops, _)| direct(target, Some(hops)));
                probes.extend(provider.map(|probe| (Purpose::Provider, probe)));
                let outside = self.full_vpn().map(|_| direct(target, None));
                probes.extend(outside.map(|probe| (Purpose::OutsideVpn, probe)));
            }
        }
        probes.extend(self.internet_targets().map(|address| {
            let probe = Probe {
                address,
                hops: None,
                interface: None,
            };
            (Purpose::Internet(address), probe)
        }));
        probes
    }

    fn internet_targets(&self) -> impl Iterator<Item = IpAddr> {
        let ipv4 = self.options.ipv4_targets.iter().copied().map(IpAddr::from);
        let ipv6 = self.options.ipv6_targets.iter().copied().map(IpAddr::from);
        let has_ipv6 = self.configuration.has_ipv6_route();
        ipv4.chain(ipv6.filter(move |_| has_ipv6))
    }

    /// Runs one round. The function returns after about a second at most.
    fn measure(&mut self) {
        self.start_slow_measurements();
        let probes = self.probes();
        let asks_servers = self.round.is_multiple_of(LOOKUP_ROUNDS);
        let index = self.configuration.local().map_or(0, |local| local.index);
        let servers: Vec<SocketAddr> = self
            .name_servers
            .iter()
            .filter(|_| asks_servers)
            .map(|(server, _)| socket_address(*server, lookup::PORT, index))
            .collect();
        let question = Question {
            name: Name::from_host(LOOKUP_NAME),
            kind: RecordKind::A,
        };
        let sequence = self.sequence;
        let requests: Vec<_> = probes.iter().map(|(_, probe)| *probe).collect();
        let (results, lookups) = thread::scope(|scope| {
            let lookups = scope.spawn(|| measure_servers(&servers, &question, LOOKUP_TIMEOUT));
            let results = measure(&requests, sequence, TIMEOUT);
            (results, lookups.join().unwrap_or_default())
        });
        // A round has fewer than 100 requests.
        #[allow(clippy::cast_possible_truncation)]
        let count = requests.len() as u16;
        self.sequence = self.sequence.wrapping_add(count);

        // An old table still contains a router that failed a moment ago. The
        // error of the request then looks like a missing permission.
        if self.round.is_multiple_of(NEIGHBOR_ROUNDS) || is_router_unreachable(&probes, &results) {
            self.read_neighbors();
        }
        let now = Instant::now();
        self.record(&probes, results, now);
        for ((_, track), result) in self.name_servers.iter_mut().zip(lookups) {
            track.push(result, now);
        }
        self.record_wifi(self.read_wifi());
        self.receive_slow_results();
        self.round += 1;
    }

    fn record(&mut self, probes: &[(Purpose, Probe)], results: Vec<Measurement>, now: Instant) {
        for ((purpose, _), result) in probes.iter().zip(results) {
            if *purpose == Purpose::Router {
                let access = local_network::access(
                    result.answer.is_some(),
                    result.error.as_ref(),
                    self.is_router_in_table,
                );
                // A lost request does not take back an access that an answer
                // proved. A missing access blocks each request, so a request
                // without this error proves that the access is not missing.
                if access != LocalNetworkAccess::Unknown
                    || self.access == LocalNetworkAccess::Denied
                {
                    self.access = access;
                }
            }
            self.paths
                .entry(*purpose)
                .or_insert_with(Track::new)
                .push(result.answer.map(|(_, time)| time), now);
        }
    }

    fn read_neighbors(&mut self) {
        let Some(local) = self.configuration.local() else {
            return;
        };
        match neighbors(local.index) {
            Ok(neighbors) => {
                let router = self.router();
                self.is_router_in_table = neighbors
                    .iter()
                    .any(|neighbor| Some(neighbor.address) == router);
                self.conflicts.observe(&neighbors, Instant::now());
            }
            Err(error) => log::warn!("the address table is not available: {error}"),
        }
    }

    fn read_wifi(&self) -> Option<WifiConnection> {
        let is_wifi = self
            .configuration
            .local()
            .is_some_and(|local| local.kind == InterfaceKind::WiFi);
        match is_wifi.then(wifi::state)? {
            WifiState::Connected(connection) => Some(connection),
            _ => None,
        }
    }

    fn record_wifi(&mut self, wifi: Option<WifiConnection>) {
        let access_point = |wifi: &Option<WifiConnection>| {
            let wifi = wifi.as_ref()?;
            let channel = wifi.channel.map(|channel| (channel.band, channel.number));
            Some((wifi.bssid, channel))
        };
        // The signals of another access point do not belong to the median.
        if access_point(&wifi) != access_point(&self.wifi) {
            self.signals.clear();
            self.conflicts.forget_owners();
        }
        if let Some(wifi) = &wifi {
            if self.signals.len() == SIGNAL_WINDOW {
                self.signals.pop_front();
            }
            self.signals.push_back(Signal {
                rssi: wifi.rssi,
                noise: wifi.noise,
                rate: wifi.rate,
            });
        }
        self.wifi = wifi;
    }

    /// Starts the measurements that need several seconds on other threads.
    fn start_slow_measurements(&mut self) {
        let now = Instant::now();
        let Some(local) = self.configuration.local() else {
            return;
        };
        if self.is_portal_check_due(now) {
            self.next_portal_check = Some(now + PORTAL_INTERVAL);
            self.is_checking_portal = true;
            let sender = self.slow_results.0.clone();
            thread::spawn(move || {
                let result = check_portal(PORTAL_TIMEOUT);
                // The session can end before the measurement.
                _ = sender.send(SlowResult::Portal(PortalCheck { start: now, result }));
            });
        }
        if let Some(target) = self.options.ipv4_targets.first().copied()
            && self.next_route_search.is_some_and(|next| now >= next)
        {
            self.next_route_search = Some(now + ROUTE_INTERVAL);
            let sender = self.slow_results.0.clone();
            let (interface, router) = (local.index, self.router());
            thread::spawn(move || {
                let provider = find_provider(target.into(), interface, router);
                _ = sender.send(SlowResult::Provider(provider));
            });
        }
    }

    fn is_portal_check_due(&self, now: Instant) -> bool {
        !self.is_checking_portal && self.next_portal_check.is_some_and(|next| now >= next)
    }

    fn receive_slow_results(&mut self) {
        while let Ok(result) = self.slow_results.1.try_recv() {
            match result {
                SlowResult::Portal(check) => {
                    self.is_checking_portal = false;
                    self.portal = Some(check);
                }
                SlowResult::Provider(None) => {
                    // The device can be silent for a moment, so an earlier result
                    // stays valid.
                    let next = Instant::now() + ROUTE_INTERVAL_UNKNOWN;
                    self.next_route_search = Some(next);
                }
                SlowResult::Provider(provider) => {
                    if self.provider != provider {
                        self.provider = provider;
                        self.paths.remove(&Purpose::Provider);
                    }
                }
            }
        }
        let is_offline = self.options.ipv4_targets.iter().all(|target| {
            self.statistics(Purpose::Internet((*target).into()))
                .is_some_and(|statistics| statistics.is_down())
        });
        if is_offline || matches!(self.portal(), Portal::Captive { .. }) {
            // The page tells whether a network blocks only the echo requests, so
            // the result must be recent.
            let next = Instant::now() + PORTAL_INTERVAL_OFFLINE;
            self.next_portal_check = self.next_portal_check.map(|check| check.min(next));
        }
    }

    fn statistics(&self, purpose: Purpose) -> Option<Statistics> {
        let track = self.paths.get(&purpose)?;
        Some(track.samples.statistics())
    }

    /// Returns the result of the latest request for the page that detects a
    /// sign-in.
    ///
    /// A page that arrived before an outage does not prove that the Internet is
    /// reachable during the outage.
    fn portal(&self) -> Portal {
        let Some(check) = &self.portal else {
            return Portal::Unknown;
        };
        let is_old = self
            .outage_start()
            .is_some_and(|outage| check.start <= outage);
        if check.result == Portal::Open && is_old {
            Portal::Unknown
        } else {
            check.result.clone()
        }
    }

    /// Returns the time of the latest answer from a server that does not answer
    /// any more.
    fn outage_start(&self) -> Option<Instant> {
        let internet = self
            .internet_targets()
            .filter_map(|target| self.paths.get(&Purpose::Internet(target)));
        let name_servers = self.name_servers.iter().map(|(_, track)| track);
        internet
            .chain(name_servers)
            .filter(|track| track.samples.statistics().is_down())
            .filter_map(|track| track.latest_answer)
            .max()
    }

    fn measurements(&self) -> Measurements {
        let local = self.configuration.local();
        let is_local = |address| local.is_some_and(|interface| interface.contains(address));
        let target = |address: IpAddr| Target {
            address,
            is_local: is_local(address),
            statistics: self
                .statistics(Purpose::Internet(address))
                .unwrap_or_default(),
        };
        let (internet, internet_ipv6) = self
            .internet_targets()
            .map(target)
            .partition(|target| target.address.is_ipv4());
        Measurements {
            is_connected: local.is_some(),
            signal: Signal::median(self.signals.iter().copied().collect::<Vec<_>>().as_slice()),
            local_network: self.access,
            router: self
                .router()
                .map(|_| self.statistics(Purpose::Router).unwrap_or_default()),
            name_servers: self
                .name_servers
                .iter()
                .map(|(address, track)| Target {
                    address: *address,
                    is_local: is_local(*address),
                    statistics: track.samples.statistics(),
                })
                .collect(),
            provider: self.statistics(Purpose::Provider),
            internet,
            internet_ipv6,
            portal: self.portal(),
            vpn: self.configuration.vpn().map(|vpn| VpnMeasurement {
                vpn,
                outside: self.statistics(Purpose::OutsideVpn),
            }),
            conflicts: self.conflicts.conflicts(self.router(), Instant::now()),
        }
    }

    fn snapshot(&self) -> Snapshot {
        let measurements = self.measurements();
        let path = |stage, address: Option<IpAddr>, purpose| {
            Some(Path {
                stage,
                address: address?,
                samples: self.paths.get(&purpose)?.samples.clone(),
            })
        };
        let router = path(Stage::Router, self.router(), Purpose::Router);
        let name_servers = self.name_servers.iter().map(|(address, track)| Path {
            stage: Stage::NameResolution,
            address: *address,
            samples: track.samples.clone(),
        });
        let provider = self.provider.map(|(_, address)| address);
        let provider = path(Stage::Provider, provider, Purpose::Provider);
        let internet = self
            .internet_targets()
            .filter_map(|target| path(Stage::Internet, Some(target), Purpose::Internet(target)));
        Snapshot {
            configuration: self.configuration.clone(),
            wifi: self.wifi.clone(),
            diagnosis: diagnose(&measurements),
            measurements,
            paths: router
                .into_iter()
                .chain(name_servers)
                .chain(provider)
                .chain(internet)
                .collect(),
        }
    }
}

/// Returns whether macOS sent no request to the router.
fn is_router_unreachable(probes: &[(Purpose, Probe)], results: &[Measurement]) -> bool {
    let mut results = probes.iter().zip(results);
    results.any(|((purpose, _), result)| {
        *purpose == Purpose::Router && result.error.as_ref().is_some_and(local_network::is_blocked)
    })
}

/// Finds the first device of the provider on the way to `target`.
fn find_provider(target: IpAddr, interface: u32, router: Option<IpAddr>) -> Option<(u8, IpAddr)> {
    let probes: Vec<_> = (1..=ROUTE_HOPS)
        .map(|hops| Probe {
            address: target,
            hops: Some(hops),
            interface: Some(interface),
        })
        .collect();
    let hops: Vec<_> = measure(&probes, 0, LOOKUP_TIMEOUT)
        .into_iter()
        .map(|result| result.answer.map(|(source, _)| source))
        .map(|source| source.filter(|source| *source != target))
        .collect();
    let number = provider_hop(&hops, router)?;
    Some((number, hops[usize::from(number) - 1]?))
}

#[cfg(test)]
mod tests {
    use std::io;

    use vicinity_core::{
        MacAddress,
        channel::{Band, Channel, ChannelWidth},
        device::Neighbor,
        diagnosis::Cause,
        network::{Interface, Ipv4Network, Ipv6Network},
        wifi::Security,
    };

    use super::*;
    use crate::testing::loopback;

    const ROUTER: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);
    const WIFI_INDEX: u32 = 7;

    fn configuration(has_ipv6: bool, vpn: Option<bool>) -> NetworkConfiguration {
        let ipv6 = Ipv6Network::new("2001:db8::1".parse().unwrap(), 64).unwrap();
        let local = Interface {
            name: "en0".into(),
            index: WIFI_INDEX,
            // A cable, so the test does not read the Wi-Fi state of this Mac.
            kind: InterfaceKind::Ethernet,
            ipv4: vec![Ipv4Network::new(Ipv4Addr::new(192, 0, 2, 7), 24).unwrap()],
            ipv6: has_ipv6.then_some(ipv6).into_iter().collect(),
            router: Some(ROUTER),
            ..loopback()
        };
        let tunnel = Interface {
            name: "utun4".into(),
            kind: InterfaceKind::Vpn,
            ..loopback()
        };
        NetworkConfiguration {
            default_interface: Some(if vpn == Some(true) { "utun4" } else { "en0" }.into()),
            interfaces: match vpn {
                Some(_) => vec![local, tunnel],
                None => vec![local],
            },
            dns_servers: vec![ROUTER.into()],
        }
    }

    fn session(has_ipv6: bool, vpn: Option<bool>) -> Session {
        Session::new(configuration(has_ipv6, vpn), &MonitorOptions::default())
    }

    fn answer(milliseconds: u64) -> Measurement {
        Measurement {
            answer: Some((ROUTER.into(), Duration::from_millis(milliseconds))),
            error: None,
        }
    }

    fn silence(error: Option<i32>) -> Measurement {
        Measurement {
            answer: None,
            error: error.map(io::Error::from_raw_os_error),
        }
    }

    /// Records rounds in which `result` decides the result of each request.
    fn record(session: &mut Session, rounds: usize, result: impl Fn(Purpose) -> Measurement) {
        for _ in 0..rounds {
            let probes = session.probes();
            let results = probes.iter().map(|(purpose, _)| result(*purpose)).collect();
            let now = Instant::now();
            session.record(&probes, results, now);
            for (_, track) in &mut session.name_servers {
                track.push(Some(Duration::from_millis(9)), now);
            }
        }
    }

    fn causes(session: &Session) -> Vec<Cause> {
        let findings = session.snapshot().diagnosis.findings;
        findings.iter().map(|finding| finding.cause).collect()
    }

    #[test]
    fn asks_only_what_the_network_offers() {
        let purposes = |session: &Session| {
            let probes = session.probes();
            probes
                .into_iter()
                .map(|(purpose, probe)| (purpose, probe.interface))
                .collect::<Vec<_>>()
        };
        let session_ipv4 = session(false, None);
        let internet = |last| Purpose::Internet(IpAddr::from([last; 4]));
        assert_eq!(
            purposes(&session_ipv4),
            [
                (Purpose::Router, Some(WIFI_INDEX)),
                (internet(1), None),
                (internet(8), None)
            ]
        );
        assert_eq!(purposes(&session(true, None)).len(), 5);
        // The VPN does not carry IPv6, and the local interface shows the way
        // without the VPN.
        let session_vpn = session(true, Some(true));
        let purposes = purposes(&session_vpn);
        assert_eq!(purposes.len(), 4);
        assert_eq!(purposes[1], (Purpose::OutsideVpn, Some(WIFI_INDEX)));
        assert_eq!(session(true, Some(false)).probes().len(), 5);
    }

    #[test]
    fn measures_the_provider_with_a_limited_number_of_hops() {
        let mut session = session(false, None);
        let provider: IpAddr = [203, 0, 113, 1].into();
        let sender = session.slow_results.0.clone();
        sender
            .send(SlowResult::Provider(Some((2, provider))))
            .unwrap();
        session.receive_slow_results();
        let probes = session.probes();
        let (_, probe) = probes
            .iter()
            .find(|(purpose, _)| *purpose == Purpose::Provider)
            .unwrap();
        assert_eq!(probe.hops, Some(2));
        record(&mut session, 1, |_| answer(5));
        let snapshot = session.snapshot();
        let path = snapshot
            .paths
            .iter()
            .find(|path| path.stage == Stage::Provider)
            .unwrap();
        assert_eq!(path.address, provider);
        // A later search without a result does not remove the provider.
        sender.send(SlowResult::Provider(None)).unwrap();
        session.receive_slow_results();
        assert_eq!(session.provider, Some((2, provider)));
    }

    #[test]
    fn diagnoses_the_recorded_results() {
        let mut session = session(false, None);
        record(&mut session, 20, |_| answer(5));
        assert_eq!(causes(&session), []);
        assert_eq!(session.access, LocalNetworkAccess::Allowed);
        record(&mut session, 3, |purpose| match purpose {
            Purpose::Router => answer(5),
            _ => silence(None),
        });
        assert_eq!(causes(&session), [Cause::ProviderOutage]);
        record(&mut session, 1, |_| answer(5));
        assert!(!causes(&session).contains(&Cause::ProviderOutage));
    }

    #[test]
    fn a_page_from_before_an_outage_does_not_hide_the_outage() {
        let mut session = session(false, None);
        let sender = session.slow_results.0.clone();
        let receive = |session: &mut Session, result| {
            let start = Instant::now();
            let check = PortalCheck { start, result };
            sender.send(SlowResult::Portal(check)).unwrap();
            session.receive_slow_results();
        };
        receive(&mut session, Portal::Open);
        record(&mut session, 20, |_| answer(5));
        record(&mut session, 3, |purpose| match purpose {
            Purpose::Router => answer(5),
            _ => silence(None),
        });
        for (_, track) in &mut session.name_servers {
            for _ in 0..3 {
                track.push(None, Instant::now());
            }
        }
        assert_eq!(causes(&session), [Cause::ProviderOutage]);

        // The network blocks the measurements, but a new page arrives.
        receive(&mut session, Portal::Open);
        assert_eq!(causes(&session)[0], Cause::NameServersDown);
        receive(&mut session, Portal::Unreachable);
        assert_eq!(causes(&session), [Cause::ProviderOutage]);
    }

    #[test]
    fn waits_for_a_page_before_the_next_request() {
        let mut session = session(false, None);
        let now = Instant::now();
        assert!(session.is_portal_check_due(now));
        // The search for a name can need more time than the interval.
        session.is_checking_portal = true;
        let later = now + PORTAL_INTERVAL;
        assert!(!session.is_portal_check_due(later));
        let check = PortalCheck {
            start: now,
            result: Portal::Unreachable,
        };
        let sender = session.slow_results.0.clone();
        sender.send(SlowResult::Portal(check)).unwrap();
        session.receive_slow_results();
        assert!(session.is_portal_check_due(later));
    }

    #[test]
    fn notices_the_sleep_of_this_mac() {
        let round = continuous_time();
        assert!(round > Duration::ZERO);
        assert!(!was_asleep(round, round + INTERVAL * 2));
        assert!(was_asleep(round, round + SLEEP_GAP + INTERVAL));
        assert!(continuous_time() >= round);
    }

    fn wifi(channel: u8, rssi: i32) -> WifiConnection {
        WifiConnection {
            ssid: None,
            bssid: None,
            channel: Some(Channel::new(Band::Ghz5, channel, ChannelWidth::Mhz80)),
            standard: None,
            security: Security::Wpa3,
            rssi,
            noise: None,
            rate: None,
        }
    }

    #[test]
    fn a_repeater_is_not_a_conflict() {
        // The repeater answers for the router with its own hardware address.
        let table = |last| {
            [Neighbor {
                address: ROUTER.into(),
                mac: MacAddress::new([2, 0, 0, 0, 0, last]),
            }]
        };
        let mut session = session(false, None);
        record(&mut session, 5, |_| answer(5));
        for (channel, owner) in [(36, 1), (100, 2), (36, 1)] {
            // The rounds read the table before the state of the radio.
            session.conflicts.observe(&table(owner), Instant::now());
            session.record_wifi(Some(wifi(channel, -50)));
            session.conflicts.observe(&table(owner), Instant::now());
        }
        assert_eq!(causes(&session), []);
        for owner in [2, 1] {
            session.conflicts.observe(&table(owner), Instant::now());
        }
        assert_eq!(causes(&session), [Cause::AddressConflict]);
    }

    #[test]
    fn starts_again_with_the_signals_of_another_access_point() {
        let connection = |channel, rssi| Some(wifi(channel, rssi));
        let mut session = session(false, None);
        let rssi = |session: &Session| session.measurements().signal.map(|signal| signal.rssi);
        for _ in 0..SIGNAL_WINDOW * 2 {
            session.record_wifi(connection(36, -80));
        }
        session.record_wifi(connection(36, -50));
        assert_eq!(rssi(&session), Some(-80));
        assert_eq!(session.signals.len(), SIGNAL_WINDOW);
        session.record_wifi(connection(100, -50));
        assert_eq!(rssi(&session), Some(-50));
        session.record_wifi(None);
        assert_eq!(rssi(&session), None);
    }

    #[test]
    fn notices_a_missing_permission() {
        let blocked = |purpose| match purpose {
            Purpose::Router => silence(Some(libc::EHOSTUNREACH)),
            _ => answer(5),
        };
        let mut session = session(false, None);
        record(&mut session, 5, blocked);
        assert_eq!(causes(&session), []);
        // The router is on, so only the permission explains the error.
        session.is_router_in_table = true;
        record(&mut session, 5, blocked);
        assert_eq!(causes(&session), [Cause::LocalNetworkDenied]);
        record(&mut session, 1, |_| answer(5));
        assert_eq!(session.access, LocalNetworkAccess::Allowed);
    }

    #[test]
    fn a_router_that_stops_is_not_a_missing_permission() {
        let blocked = || silence(Some(libc::EHOSTUNREACH));
        let mut session = session(false, None);
        let probes = session.probes();
        // The monitor reads the table again before it trusts this error.
        let results = |router| vec![router, silence(None), silence(None)];
        assert!(is_router_unreachable(&probes, &results(blocked())));
        assert!(!is_router_unreachable(&probes, &results(silence(None))));
        assert!(!is_router_unreachable(&probes, &results(answer(5))));

        for (is_in_table, error) in [(true, None), (false, Some(libc::EHOSTUNREACH))] {
            session.is_router_in_table = true;
            record(&mut session, 1, |_| blocked());
            assert_eq!(session.access, LocalNetworkAccess::Denied);
            session.is_router_in_table = is_in_table;
            record(&mut session, 1, |_| silence(error));
            assert_eq!(session.access, LocalNetworkAccess::Unknown);
        }
    }

    #[test]
    fn compares_the_way_outside_the_vpn() {
        let mut session = session(false, Some(true));
        record(&mut session, 20, |purpose| match purpose {
            Purpose::Internet(_) => answer(190),
            _ => answer(9),
        });
        assert_eq!(causes(&session), [Cause::VpnSlow]);
    }

    #[test]
    fn checks_the_sign_in_page_more_often_without_the_internet() {
        let mut session = session(false, None);
        let distant = Instant::now() + PORTAL_INTERVAL;
        session.next_portal_check = Some(distant);
        session.receive_slow_results();
        assert_eq!(session.next_portal_check, Some(distant));
        record(&mut session, 3, |_| silence(None));
        session.receive_slow_results();
        assert!(session.next_portal_check.unwrap() < distant);
        // The option turns off the check completely.
        session.next_portal_check = None;
        session.receive_slow_results();
        assert_eq!(session.next_portal_check, None);
    }

    #[test]
    fn reports_a_computer_without_a_network() {
        let session = Session::new(NetworkConfiguration::default(), &MonitorOptions::default());
        assert_eq!(causes(&session), [Cause::NotConnected]);
    }
}
