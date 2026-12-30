//! Finds the part of the connection that causes a problem.
//!
//! [`diagnose`] walks from this Mac to the Internet. A problem close to this Mac
//! also disturbs everything behind it, so a finding blames the first part that
//! explains the symptoms.

use std::{cmp::Ordering, net::IpAddr, time::Duration};

use crate::{
    conflict::{AddressConflict, Victim},
    network::{Vpn, is_internet_address},
    statistics::Statistics,
};

/// The number of requests before a share of losses has a meaning.
const ENOUGH_SAMPLES: usize = 10;
/// The share of lost requests that disturbs calls and games.
const NOTICEABLE_LOSS: f64 = 0.03;
/// The share of lost requests that disturbs everything.
const SEVERE_LOSS: f64 = 0.15;
/// The signal, in dBm, below which video and calls become unreliable.
const WEAK_SIGNAL: i32 = -70;
/// The signal, in dBm, below which the connection breaks at times.
const VERY_WEAK_SIGNAL: i32 = -80;
/// The distance between signal and noise, in dB, that a fast connection needs.
const NOISY_DISTANCE: i32 = 15;
/// The transmit rate, in Mbit/s, that shows a disturbed connection.
const SLOW_RATE: f64 = 24.;
/// The time that a router in the same building should not exceed.
const SLOW_ROUTER: Duration = Duration::from_millis(60);
/// The time of a name lookup that makes each page feel slow.
const SLOW_LOOKUP: Duration = Duration::from_millis(150);
/// The time to the Internet that disturbs calls and games.
const SLOW_INTERNET: Duration = Duration::from_millis(200);
/// The change between two answers that disturbs calls and games.
const HIGH_JITTER: Duration = Duration::from_millis(50);
/// The additional time through a VPN that a user notices.
const SLOW_VPN: Duration = Duration::from_millis(80);

/// A part of the connection, in the order from this Mac to the Internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// The radio signal between this Mac and the access point.
    Signal,
    /// The device that provides the Wi-Fi network or the cable.
    AccessPoint,
    /// The device that connects the local network to the provider.
    Router,
    /// The servers that translate names to addresses.
    NameResolution,
    /// The first device of the Internet provider.
    Provider,
    /// Well-known servers on the Internet.
    Internet,
}

impl Stage {
    /// All parts in the order from this Mac to the Internet.
    pub const ALL: [Self; 6] = [
        Self::Signal,
        Self::AccessPoint,
        Self::Router,
        Self::NameResolution,
        Self::Provider,
        Self::Internet,
    ];

    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Signal => "Signal",
            Self::AccessPoint => "Access point",
            Self::Router => "Router",
            Self::NameResolution => "Name lookup",
            Self::Provider => "Provider",
            Self::Internet => "Internet",
        }
    }
}

/// How well a part of the connection works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Health {
    /// The part does not exist, for example the signal of a cable.
    NotApplicable,
    /// There is no measurement, or the part does not answer measurements.
    Unknown,
    /// The part works.
    Good,
    /// The part works, but the user can notice a problem.
    Impaired,
    /// The part does not work.
    Failed,
}

/// How much a finding affects the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// A fact that the user should know. Nothing is wrong.
    Notice,
    /// The connection works, but not well.
    Warning,
    /// The connection does not work.
    Problem,
}

/// The cause that a finding describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    /// This Mac has no network.
    NotConnected,
    /// macOS does not let the app reach the local network.
    LocalNetworkDenied,
    /// The network waits for the user to sign in.
    CaptivePortal,
    /// The signal of the access point is weak.
    WeakSignal,
    /// Other radio sources disturb the signal.
    NoisySignal,
    /// The access point sends slowly in spite of a good signal.
    SlowAccessPoint,
    /// The router does not answer.
    RouterUnreachable,
    /// The connection to the router loses data.
    RouterLoss,
    /// The router answers slowly.
    SlowRouter,
    /// No name server answers, but the Internet works.
    NameServersDown,
    /// Some name servers do not answer.
    SomeNameServersDown,
    /// The name servers answer slowly.
    SlowNameServers,
    /// The connection ends at the provider.
    ProviderOutage,
    /// The connection to the provider loses data.
    ProviderLoss,
    /// The connection ends behind the provider.
    InternetOutage,
    /// The Internet loses data behind the provider.
    InternetLoss,
    /// The Internet answers slowly or irregularly.
    SlowInternet,
    /// Only IPv6 does not work.
    Ipv6Broken,
    /// The VPN interrupts the connection.
    VpnOutage,
    /// The VPN makes the connection slower or less reliable.
    VpnSlow,
    /// The traffic passes through a VPN.
    VpnActive,
    /// Two devices use the same address.
    AddressConflict,
}

/// A number that supports a finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// What the number describes, such as `Signal`.
    pub label: String,
    /// The number with its unit, such as `-78 dBm`.
    pub value: String,
}

/// A conclusion from the measurements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The cause. Each cause occurs at most once in a diagnosis, except for
    /// conflicts of different addresses.
    pub cause: Cause,
    /// The part of the connection to repair.
    pub stage: Stage,
    /// The effect on the user.
    pub severity: Severity,
    /// The conclusion in a few words.
    pub title: String,
    /// What happens, for a reader who does not know networks.
    pub explanation: String,
    /// The numbers behind the conclusion.
    pub evidence: Vec<Evidence>,
    /// What the user can do. The first step is the most promising.
    pub remedies: Vec<String>,
}

/// The state of one part of the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageReport {
    /// The part.
    pub stage: Stage,
    /// How well the part works.
    pub health: Health,
    /// The most important number, such as `4 ms`.
    pub summary: String,
}

/// The state of the entire connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnosis {
    /// The state in one sentence.
    pub headline: String,
    /// All parts in the order from this Mac to the Internet.
    pub stages: Vec<StageReport>,
    /// The conclusions. The most severe is the first.
    pub findings: Vec<Finding>,
}

/// The state of the radio connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signal {
    /// The received signal strength in dBm.
    pub rssi: i32,
    /// The noise in dBm.
    pub noise: Option<i32>,
    /// The transmit rate in Mbit/s.
    pub rate: Option<f64>,
}

impl Signal {
    /// Returns the median of each value, or `None` without signals.
    ///
    /// A single value changes from second to second, and the rate drops while
    /// this Mac sends nothing. The median keeps the diagnosis steady.
    pub fn median(signals: &[Self]) -> Option<Self> {
        fn middle<T>(mut values: Vec<T>, compare: impl FnMut(&T, &T) -> Ordering) -> Option<T> {
            values.sort_by(compare);
            let index = values.len() / 2;
            values.into_iter().nth(index)
        }
        let noise = signals.iter().filter_map(|signal| signal.noise).collect();
        let rates = signals.iter().filter_map(|signal| signal.rate).collect();
        Some(Self {
            rssi: middle(signals.iter().map(|signal| signal.rssi).collect(), i32::cmp)?,
            noise: middle(noise, i32::cmp),
            rate: middle(rates, f64::total_cmp),
        })
    }
}

/// The requests to one server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The address of the server.
    pub address: IpAddr,
    /// Whether the server is in the local network. macOS blocks the requests to
    /// such a server without the permission for the local network.
    pub is_local: bool,
    /// The results.
    pub statistics: Statistics,
}

/// What a request for a known web page returned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Portal {
    /// There is no result yet.
    #[default]
    Unknown,
    /// The page arrived without a change.
    Open,
    /// The network returned another page, usually to ask for a sign-in.
    Captive {
        /// The address of the sign-in page.
        page: Option<String>,
    },
    /// The page did not arrive.
    Unreachable,
}

/// The requests that a VPN affects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnMeasurement {
    /// The VPN.
    pub vpn: Vpn,
    /// The requests to the Internet that avoid the tunnel.
    pub outside: Option<Statistics>,
}

/// Whether macOS lets the app reach the devices of the local network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocalNetworkAccess {
    /// macOS has no function that returns the permission, and the measurements
    /// do not show it yet.
    #[default]
    Unknown,
    /// Local devices answer.
    Allowed,
    /// macOS blocks the requests.
    Denied,
}

impl LocalNetworkAccess {
    /// Returns what the user needs to know, for the pages that need the
    /// permission.
    pub const fn explanation(self) -> Option<&'static str> {
        match self {
            Self::Unknown | Self::Allowed => None,
            Self::Denied => Some(
                "macOS does not let Vicinity reach the devices on your network. \
                 Turn on Vicinity in System Settings > Privacy & Security > Local Network.",
            ),
        }
    }
}

/// Everything that [`diagnose`] needs to know.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measurements {
    /// Whether an interface has an address.
    pub is_connected: bool,
    /// The radio connection. `None` for a cable.
    pub signal: Option<Signal>,
    /// Whether macOS lets the app reach the router.
    pub local_network: LocalNetworkAccess,
    /// The requests to the router. `None` without a router.
    pub router: Option<Statistics>,
    /// The lookups at each name server.
    pub name_servers: Vec<Target>,
    /// The requests to the first device of the provider. `None` if the device
    /// is unknown.
    pub provider: Option<Statistics>,
    /// The requests to well-known servers over IPv4.
    pub internet: Vec<Target>,
    /// The requests to well-known servers over IPv6. Empty if this Mac has no
    /// IPv6 address for the Internet.
    pub internet_ipv6: Vec<Target>,
    /// The result of the request for a known web page.
    pub portal: Portal,
    /// The active VPN.
    pub vpn: Option<VpnMeasurement>,
    /// The addresses that several devices use.
    pub conflicts: Vec<AddressConflict>,
}

impl Measurements {
    /// Returns the requests that represent a part of the connection. If a part
    /// has several servers, the result belongs to the server that answers best.
    ///
    /// Returns `None` for the radio parts and for a part without requests.
    pub fn statistics(&self, stage: Stage) -> Option<&Statistics> {
        match stage {
            Stage::Signal | Stage::AccessPoint => None,
            Stage::Router => self.router.as_ref(),
            Stage::NameResolution => best(&self.name_servers),
            Stage::Provider => self.provider.as_ref(),
            Stage::Internet => best(&self.internet),
        }
    }
}

/// Whether the texts of a diagnosis contain addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Addresses {
    Shown,
    Hidden,
}

/// Draws conclusions from the measurements.
pub fn diagnose(measurements: &Measurements) -> Diagnosis {
    conclude(measurements, Addresses::Shown)
}

/// Draws the same conclusions as [`diagnose`] for a text that the user sends to
/// others. The texts name no address of a server, a device, or a sign-in page.
pub fn diagnose_without_addresses(measurements: &Measurements) -> Diagnosis {
    conclude(measurements, Addresses::Hidden)
}

fn conclude(measurements: &Measurements, addresses: Addresses) -> Diagnosis {
    let mut findings = find_causes(measurements, addresses);
    // The sort is stable, so equal findings keep the order of the path.
    findings.sort_by_key(|finding| (std::cmp::Reverse(finding.severity), finding.stage));
    let stages = Stage::ALL
        .into_iter()
        .map(|stage| report(stage, measurements, &findings))
        .collect::<Vec<_>>();
    Diagnosis {
        headline: headline(measurements, &findings, &stages),
        stages,
        findings,
    }
}

fn headline(measurements: &Measurements, findings: &[Finding], stages: &[StageReport]) -> String {
    if let Some(finding) = findings
        .iter()
        .find(|finding| finding.severity > Severity::Notice)
    {
        return finding.title.clone();
    }
    let internet = stages.iter().find(|stage| stage.stage == Stage::Internet);
    let is_measured = measurements
        .internet
        .iter()
        .any(|target| target.statistics.sent >= Statistics::OUTAGE);
    match internet {
        Some(internet) if internet.health == Health::Good && is_measured => {
            "Your connection works well".into()
        }
        _ => "Vicinity measures your connection".into(),
    }
}

fn find_causes(measurements: &Measurements, addresses: Addresses) -> Vec<Finding> {
    if !measurements.is_connected {
        return vec![not_connected()];
    }
    let conflicts = measurements.conflicts.iter();
    let mut findings: Vec<Finding> = conflicts.map(|other| conflict(other, addresses)).collect();
    if measurements.local_network == LocalNetworkAccess::Denied {
        findings.push(local_network_denied());
    }
    if let Portal::Captive { page } = &measurements.portal {
        let page = page.as_deref().filter(|_| addresses == Addresses::Shown);
        findings.push(captive_portal(page));
        return findings;
    }

    let local = find_local_cause(measurements);
    let local_is_down = is_router_down(measurements);
    findings.extend(local);
    if local_is_down {
        return findings;
    }
    findings.extend(find_internet_cause(measurements));
    if is_internet_reachable(measurements) {
        findings.extend(find_name_server_cause(measurements, addresses));
        findings.extend(find_ipv6_cause(measurements, addresses));
    }
    findings
}

/// Returns the requests to the Internet server that answers best. One server
/// can have a problem that does not affect the user.
fn best(targets: &[Target]) -> Option<&Statistics> {
    targets
        .iter()
        .map(|target| &target.statistics)
        .filter(|statistics| statistics.sent > 0)
        .min_by(|a, b| {
            (a.is_down().cmp(&b.is_down()))
                .then(a.loss().total_cmp(&b.loss()))
                .then(a.median.cmp(&b.median))
        })
}

fn is_down(statistics: Option<&Statistics>) -> bool {
    statistics.is_some_and(Statistics::is_down)
}

/// Returns whether data arrives from the Internet. Some networks block the
/// requests that measure times, so a web page or an answer of a name server also
/// proves the connection.
fn is_internet_reachable(measurements: &Measurements) -> bool {
    measurements.portal == Portal::Open
        || best(&measurements.internet).is_some_and(Statistics::is_up)
        // The name server can belong to the provider. If the provider answers the
        // measurements, the silence behind the provider is an outage.
        || (is_public_name_server_up(measurements) && !is_provider_up(measurements))
}

/// Returns whether a name server outside all private networks answers.
fn is_public_name_server_up(measurements: &Measurements) -> bool {
    measurements.name_servers.iter().any(|server| {
        !server.is_local && is_internet_address(server.address) && server.statistics.is_up()
    })
}

/// Returns whether only the missing permission can explain the silence of a
/// server.
fn is_blocked(measurements: &Measurements, server: &Target) -> bool {
    measurements.local_network == LocalNetworkAccess::Denied
        && server.is_local
        && !server.statistics.is_up()
}

fn is_internet_down(measurements: &Measurements) -> bool {
    is_down(best(&measurements.internet)) && !is_internet_reachable(measurements)
}

/// Returns whether nothing behind this Mac answers. Some routers never answer,
/// so a silent router alone proves nothing.
fn is_router_down(measurements: &Measurements) -> bool {
    measurements.local_network != LocalNetworkAccess::Denied
        && is_down(measurements.router.as_ref())
        && is_internet_down(measurements)
        && !is_provider_up(measurements)
}

fn is_provider_up(measurements: &Measurements) -> bool {
    measurements
        .provider
        .as_ref()
        .is_some_and(Statistics::is_up)
}

/// Returns the share of lost requests if there are enough requests. An outage
/// at the end of the series counts as an outage and not as a loss.
fn loss(statistics: &Statistics) -> f64 {
    if statistics.sent < ENOUGH_SAMPLES || statistics.lost < 2 || !statistics.has_answered() {
        0.
    } else {
        statistics.loss()
    }
}

fn severity_of(loss: f64) -> Severity {
    if loss >= SEVERE_LOSS {
        Severity::Problem
    } else {
        Severity::Warning
    }
}

/// Finds the cause between this Mac and the router.
fn find_local_cause(measurements: &Measurements) -> Option<Finding> {
    let router = measurements
        .router
        .as_ref()
        .filter(|_| measurements.local_network != LocalNetworkAccess::Denied);
    let router_loss = router.map_or(0., loss);
    let is_router_down = is_router_down(measurements);
    let is_lossy = router_loss >= NOTICEABLE_LOSS;

    if let Some(signal) = measurements.signal {
        if signal.rssi <= WEAK_SIGNAL {
            let is_severe =
                signal.rssi <= VERY_WEAK_SIGNAL || is_router_down || router_loss >= SEVERE_LOSS;
            let excuses_provider = is_lossy && !is_internet_down(measurements);
            return Some(weak_signal(signal, router, is_severe, excuses_provider));
        }
        let distance = signal.noise.map(|noise| signal.rssi - noise);
        if distance.is_some_and(|distance| distance < NOISY_DISTANCE) {
            return Some(noisy_signal(signal, router, is_router_down));
        }
    }
    let router = router?;
    if is_router_down {
        return Some(router_unreachable(router, measurements.signal.is_some()));
    }
    // A router that drops only the requests to itself does not disturb the user.
    let internet_loss = best(&measurements.internet).map_or(router_loss, loss);
    if is_lossy && internet_loss >= NOTICEABLE_LOSS {
        return Some(router_loss_finding(
            router,
            measurements.signal.is_some(),
            !is_internet_down(measurements),
        ));
    }
    if let Some(signal) = measurements.signal
        && signal
            .rate
            .is_some_and(|rate| rate > 0. && rate < SLOW_RATE)
    {
        return Some(slow_access_point(signal));
    }
    let median = router
        .median
        .filter(|_| router.sent >= ENOUGH_SAMPLES && router.is_up());
    (median? > SLOW_ROUTER).then(|| slow_router(router, measurements.signal.is_some()))
}

/// Finds the cause between the router and the Internet.
fn find_internet_cause(measurements: &Measurements) -> Vec<Finding> {
    let mut findings = Vec::new();
    let Some(internet) = best(&measurements.internet) else {
        return findings;
    };
    let vpn = measurements
        .vpn
        .as_ref()
        .filter(|measurement| measurement.vpn.carries_all_traffic);
    let outside = vpn.and_then(|measurement| measurement.outside.as_ref());

    if is_internet_down(measurements) {
        findings.push(if outside.is_some_and(Statistics::is_up) {
            vpn_outage(internet)
        } else if is_provider_up(measurements) {
            internet_outage(internet, measurements.provider.as_ref())
        } else {
            provider_outage(internet, measurements.router.as_ref())
        });
        return findings;
    }

    let internet_loss = loss(internet);
    let router_loss = measurements.router.as_ref().map_or(0., loss);
    let exceeds = |loss: f64, reference: f64| loss - reference >= NOTICEABLE_LOSS;
    if let Some(outside) = outside.filter(|outside| outside.sent >= ENOUGH_SAMPLES)
        && internet.sent >= ENOUGH_SAMPLES
    {
        let is_slower = internet
            .median
            .zip(outside.median)
            .is_some_and(|(inside, outside)| inside > outside + SLOW_VPN);
        if is_slower || exceeds(internet_loss, loss(outside)) {
            findings.push(vpn_slow(internet, outside));
            return findings;
        }
    }
    if vpn.is_some() {
        findings.push(vpn_active());
    }

    if exceeds(internet_loss, router_loss) {
        let provider = measurements.provider.as_ref();
        let provider_loss = provider.map_or(0., loss);
        findings.push(match provider {
            Some(provider) if exceeds(provider_loss, router_loss) => {
                provider_loss_finding(internet, provider)
            }
            _ => internet_loss_finding(internet),
        });
    } else if internet.sent >= ENOUGH_SAMPLES
        && internet.is_up()
        && !is_disturbed_locally(measurements)
        && (internet.median > Some(SLOW_INTERNET) || internet.jitter > Some(HIGH_JITTER))
    {
        findings.push(slow_internet(internet));
    }
    findings
}

/// Returns whether the times already suffer before the router.
fn is_disturbed_locally(measurements: &Measurements) -> bool {
    measurements.router.as_ref().is_some_and(|router| {
        router.median > Some(SLOW_ROUTER) || router.jitter > Some(HIGH_JITTER)
    })
}

fn find_name_server_cause(measurements: &Measurements, addresses: Addresses) -> Option<Finding> {
    let servers = &measurements.name_servers;
    let measured = || servers.iter().filter(|server| server.statistics.sent > 0);
    // macOS itself still reaches a server that only the permission blocks.
    let down: Vec<_> = measured()
        .filter(|server| server.statistics.is_down() && !is_blocked(measurements, server))
        .collect();
    if servers.is_empty() || (!down.is_empty() && down.len() == measured().count()) {
        return Some(name_servers_down(&down, addresses));
    }
    if !down.is_empty() {
        return Some(some_name_servers_down(&down, servers.len(), addresses));
    }
    let fastest = measured()
        .filter(|server| server.statistics.sent >= ENOUGH_SAMPLES)
        .filter_map(|server| server.statistics.median)
        .min()?;
    (fastest > SLOW_LOOKUP).then(|| slow_name_servers(servers, addresses))
}

fn find_ipv6_cause(measurements: &Measurements, addresses: Addresses) -> Option<Finding> {
    let targets = &measurements.internet_ipv6;
    // The comparison needs a working IPv4 measurement. A network that blocks
    // the measurements for IPv4 also blocks the measurements for IPv6.
    let has_ipv4 = best(&measurements.internet).is_some_and(Statistics::is_up);
    (has_ipv4 && is_down(best(targets))).then(|| ipv6_broken(targets, addresses))
}

fn report(stage: Stage, measurements: &Measurements, findings: &[Finding]) -> StageReport {
    let (measured, summary) = match stage {
        _ if !measurements.is_connected => (Health::Unknown, String::new()),
        Stage::Signal => match measurements.signal {
            Some(signal) => (Health::Good, format!("{} dBm", signal.rssi)),
            None => (Health::NotApplicable, "Cable".into()),
        },
        Stage::AccessPoint => match measurements.signal {
            Some(signal) => {
                let rate = signal.rate.map(|rate| format!("{rate:.0} Mbit/s"));
                (Health::Good, rate.unwrap_or_default())
            }
            None => (Health::NotApplicable, "Cable".into()),
        },
        Stage::Router => match &measurements.router {
            None => (Health::NotApplicable, "No router".into()),
            Some(_) if measurements.local_network == LocalNetworkAccess::Denied => {
                (Health::Unknown, "No permission".into())
            }
            Some(router) => measured_health(router),
        },
        Stage::NameResolution => {
            let servers = &measurements.name_servers;
            match best(servers) {
                Some(_)
                    if servers
                        .iter()
                        .all(|server| is_blocked(measurements, server)) =>
                {
                    (Health::Unknown, "No permission".into())
                }
                Some(server) => measured_health(server),
                None => (Health::Unknown, String::new()),
            }
        }
        Stage::Provider => measurements
            .provider
            .as_ref()
            .map_or((Health::Unknown, String::new()), measured_health),
        Stage::Internet => match best(&measurements.internet) {
            Some(internet) if internet.is_up() => measured_health(internet),
            _ if is_internet_reachable(measurements) => (Health::Good, "Reachable".into()),
            Some(internet) => measured_health(internet),
            None => (Health::Unknown, String::new()),
        },
    };
    let found = findings
        .iter()
        .filter(|finding| finding.stage == stage)
        .map(|finding| match finding.severity {
            Severity::Notice => Health::NotApplicable,
            Severity::Warning => Health::Impaired,
            Severity::Problem => Health::Failed,
        })
        .max();
    StageReport {
        stage,
        health: measured.max(found.unwrap_or(measured)),
        summary,
    }
}

fn measured_health(statistics: &Statistics) -> (Health, String) {
    if statistics.is_up() {
        (
            Health::Good,
            statistics.median.map(milliseconds).unwrap_or_default(),
        )
    } else if statistics.is_down() {
        // A part that never answers can still work. A finding tells otherwise.
        (Health::Unknown, "No answer".into())
    } else {
        (Health::Unknown, String::new())
    }
}

/// Writes a time in the way of the summaries, such as `4.2 ms` or `31 ms`.
pub fn milliseconds(duration: Duration) -> String {
    let milliseconds = duration.as_secs_f64() * 1000.;
    if milliseconds < 10. {
        format!("{milliseconds:.1} ms")
    } else {
        format!("{milliseconds:.0} ms")
    }
}

/// Writes a share between 0 and 1 in the way of the evidence, such as `12 %`.
pub fn percent(share: f64) -> String {
    format!("{:.0} %", share * 100.)
}

fn evidence(label: impl Into<String>, value: impl Into<String>) -> Evidence {
    Evidence {
        label: label.into(),
        value: value.into(),
    }
}

/// Describes the losses and the time of a destination.
fn path_evidence(name: &str, statistics: &Statistics) -> Vec<Evidence> {
    let mut list = vec![evidence(
        format!("{name}: lost"),
        format!(
            "{} of {} ({})",
            statistics.lost,
            statistics.sent,
            percent(statistics.loss())
        ),
    )];
    if let Some(median) = statistics.median {
        list.push(evidence(format!("{name}: time"), milliseconds(median)));
    }
    list
}

fn signal_evidence(signal: Signal) -> Vec<Evidence> {
    let mut list = vec![evidence("Signal", format!("{} dBm", signal.rssi))];
    if let Some(noise) = signal.noise {
        list.push(evidence("Noise", format!("{noise} dBm")));
    }
    if let Some(rate) = signal.rate {
        list.push(evidence("Transmit rate", format!("{rate:.0} Mbit/s")));
    }
    list
}

fn remedies<const N: usize>(steps: [&str; N]) -> Vec<String> {
    steps.map(String::from).to_vec()
}

fn not_connected() -> Finding {
    Finding {
        cause: Cause::NotConnected,
        stage: Stage::AccessPoint,
        severity: Severity::Problem,
        title: "This Mac is not connected to a network".into(),
        explanation: "No Wi-Fi network and no cable gives this Mac an address. \
                      Nothing on the network is reachable."
            .into(),
        evidence: Vec::new(),
        remedies: remedies([
            "Turn on Wi-Fi in the menu bar, and choose your network.",
            "If you use a cable, make sure that both ends are connected.",
            "If the network is in the list but does not connect, restart the router.",
        ]),
    }
}

fn local_network_denied() -> Finding {
    Finding {
        cause: Cause::LocalNetworkDenied,
        stage: Stage::Router,
        severity: Severity::Warning,
        title: "Vicinity has no permission to reach your network".into(),
        explanation: "macOS blocks the requests of Vicinity to the router and to the other \
                      devices. Your connection can work, but Vicinity cannot measure this part."
            .into(),
        evidence: Vec::new(),
        remedies: remedies([
            "Open System Settings > Privacy & Security > Local Network, and turn on Vicinity.",
            "If Vicinity is already on, turn it off and on again.",
        ]),
    }
}

fn captive_portal(page: Option<&str>) -> Finding {
    Finding {
        cause: Cause::CaptivePortal,
        stage: Stage::Internet,
        severity: Severity::Problem,
        title: "This network waits for you to sign in".into(),
        explanation: "The network answers with its own page instead of the page that Vicinity \
                      requested. Hotels, cafés, and airports do so until you accept their terms."
            .into(),
        evidence: page
            .map(|page| evidence("Sign-in page", page))
            .into_iter()
            .collect(),
        remedies: remedies([
            "Open a web browser and sign in on the page that appears.",
            "If no page appears, open http://captive.apple.com in the browser.",
            "Turn off your VPN until you are signed in.",
        ]),
    }
}

/// `excuses_provider` tells whether the losses start before the router and explain
/// all symptoms.
fn weak_signal(
    signal: Signal,
    router: Option<&Statistics>,
    is_severe: bool,
    excuses_provider: bool,
) -> Finding {
    let mut evidence = signal_evidence(signal);
    evidence.extend(
        router
            .iter()
            .flat_map(|router| path_evidence("Router", router)),
    );
    Finding {
        cause: Cause::WeakSignal,
        stage: Stage::Signal,
        severity: if is_severe {
            Severity::Problem
        } else {
            Severity::Warning
        },
        title: "The Wi-Fi signal is weak".into(),
        explanation: format!(
            "This Mac receives the access point at {} dBm. A reliable connection needs about \
             -65 dBm or more. With a weak signal, data gets lost and everything becomes slow.{}",
            signal.rssi,
            if excuses_provider {
                " Your Internet provider is not the cause."
            } else {
                ""
            }
        ),
        evidence,
        remedies: remedies([
            "Move closer to the access point, or remove large objects between them.",
            "Place the access point in the open, away from metal and walls.",
            "For a distant room, add another access point or use a cable.",
        ]),
    }
}

fn noisy_signal(signal: Signal, router: Option<&Statistics>, is_router_down: bool) -> Finding {
    let mut evidence = signal_evidence(signal);
    evidence.extend(
        router
            .iter()
            .flat_map(|router| path_evidence("Router", router)),
    );
    Finding {
        cause: Cause::NoisySignal,
        stage: Stage::Signal,
        severity: if is_router_down {
            Severity::Problem
        } else {
            Severity::Warning
        },
        title: "Other radio sources disturb your Wi-Fi".into(),
        explanation: "The signal is strong enough, but the noise around it is almost as strong. \
                      Microwave ovens, Bluetooth devices, and USB 3 devices cause such noise."
            .into(),
        evidence,
        remedies: remedies([
            "Choose the 5 GHz or 6 GHz band if your access point offers it.",
            "Choose another channel. The Wi-Fi page of Vicinity suggests one.",
            "Move other radio devices and USB 3 devices away from this Mac.",
        ]),
    }
}

fn slow_access_point(signal: Signal) -> Finding {
    Finding {
        cause: Cause::SlowAccessPoint,
        stage: Stage::AccessPoint,
        severity: Severity::Warning,
        title: "The access point sends slowly in spite of a good signal".into(),
        explanation: "This Mac receives the access point well, but both agreed on a very low \
                      speed. The channel is often too busy, or the access point is overloaded."
            .into(),
        evidence: signal_evidence(signal),
        remedies: remedies([
            "Turn Wi-Fi off and on again to negotiate the speed again.",
            "Choose a channel with fewer networks. The Wi-Fi page of Vicinity suggests one.",
            "Restart the access point.",
        ]),
    }
}

fn router_unreachable(router: &Statistics, is_wifi: bool) -> Finding {
    Finding {
        cause: Cause::RouterUnreachable,
        stage: Stage::Router,
        severity: Severity::Problem,
        title: "Your router does not answer".into(),
        explanation: if is_wifi {
            "This Mac receives the Wi-Fi network well, but the router behind it is silent. \
             The router is probably busy, frozen, or disconnected from the access point."
        } else {
            "This Mac has a cable connection, but the router is silent. \
             The router is probably frozen, or a cable or switch on the way is defective."
        }
        .into(),
        evidence: path_evidence("Router", router),
        remedies: remedies([
            "Restart the router. Disconnect its power for 10 seconds.",
            "Make sure that all cables of the router are connected.",
            "Check whether other devices have the same problem. If not, reconnect this Mac.",
        ]),
    }
}

/// `excuses_provider` tells whether the losses explain all symptoms.
fn router_loss_finding(router: &Statistics, is_wifi: bool, excuses_provider: bool) -> Finding {
    Finding {
        cause: Cause::RouterLoss,
        stage: Stage::Router,
        severity: severity_of(loss(router)),
        title: "Data gets lost on the way to your router".into(),
        explanation: format!(
            "The router does not answer {} of the requests. The loss happens inside your own \
             network{}.",
            percent(router.loss()),
            if excuses_provider {
                ", so your Internet provider is not the cause"
            } else {
                ""
            }
        ),
        evidence: path_evidence("Router", router),
        remedies: if is_wifi {
            remedies([
                "Choose a channel with fewer networks. The Wi-Fi page of Vicinity suggests one.",
                "Connect this Mac with a cable to find out whether Wi-Fi is the cause.",
                "Restart the router.",
            ])
        } else {
            remedies([
                "Replace the cable between this Mac and the router.",
                "Use another port of the router or of the switch.",
                "Restart the router.",
            ])
        },
    }
}

fn slow_router(router: &Statistics, is_wifi: bool) -> Finding {
    Finding {
        cause: Cause::SlowRouter,
        stage: Stage::Router,
        severity: Severity::Warning,
        title: "Your router answers slowly".into(),
        explanation: format!(
            "The router needs {} for an answer. A few milliseconds are usual. The router or the \
             connection to it is overloaded, for example by a large upload.",
            router.median.map(milliseconds).unwrap_or_default()
        ),
        evidence: path_evidence("Router", router),
        remedies: if is_wifi {
            remedies([
                "Pause large uploads, downloads, and backups on all devices.",
                "Choose a channel with fewer networks. The Wi-Fi page of Vicinity suggests one.",
                "Restart the router.",
            ])
        } else {
            remedies([
                "Pause large uploads, downloads, and backups on all devices.",
                "Restart the router.",
            ])
        },
    }
}

fn name_servers_down(servers: &[&Target], addresses: Addresses) -> Finding {
    Finding {
        cause: Cause::NameServersDown,
        stage: Stage::NameResolution,
        severity: Severity::Problem,
        title: "Names of websites are not found".into(),
        explanation: if servers.is_empty() {
            "The Internet is reachable, but this Mac has no name server (DNS). \
             A name server translates a name such as apple.com to an address."
        } else {
            "The Internet is reachable, but no name server (DNS) answers. \
             A name server translates a name such as apple.com to an address. \
             Without it, websites and apps seem to be offline."
        }
        .into(),
        evidence: server_evidence(servers, addresses),
        remedies: remedies([
            "Restart the router, because most routers are also the name server.",
            "Open System Settings > Network > Details > DNS, and add another server, \
             for example 1.1.1.1 or 8.8.8.8.",
            "If you use a VPN or a filter for advertisements, turn it off and try again.",
        ]),
    }
}

fn some_name_servers_down(down: &[&Target], count: usize, addresses: Addresses) -> Finding {
    Finding {
        cause: Cause::SomeNameServersDown,
        stage: Stage::NameResolution,
        severity: Severity::Warning,
        title: "A name server does not answer".into(),
        explanation: format!(
            "{} of your {count} name servers (DNS) {} not answer. This Mac waits for an answer \
             before it asks the next server, so pages open with a delay.",
            down.len(),
            if down.len() == 1 { "does" } else { "do" },
        ),
        evidence: server_evidence(down, addresses),
        remedies: remedies([
            "Open System Settings > Network > Details > DNS, and remove the silent server.",
            "If the list is gray, the router sets the servers. Change them in the router.",
        ]),
    }
}

fn slow_name_servers(servers: &[Target], addresses: Addresses) -> Finding {
    Finding {
        cause: Cause::SlowNameServers,
        stage: Stage::NameResolution,
        severity: Severity::Warning,
        title: "Your name servers answer slowly".into(),
        explanation: "Before a page opens, this Mac asks a name server (DNS) for the address. \
                      The answers are slow, so the first load of each website is slow."
            .into(),
        evidence: servers
            .iter()
            .enumerate()
            .filter_map(|(index, server)| {
                let median = server.statistics.median?;
                let name = server_name(index, server, addresses);
                Some(evidence(name, milliseconds(median)))
            })
            .collect(),
        remedies: remedies([
            "Open System Settings > Network > Details > DNS, and add a faster server, \
             for example 1.1.1.1 or 8.8.8.8.",
            "Restart the router.",
        ]),
    }
}

/// Returns the address of a server, or its position in the list of the finding.
fn server_name(index: usize, server: &Target, addresses: Addresses) -> String {
    match addresses {
        Addresses::Shown => server.address.to_string(),
        Addresses::Hidden => format!("Server {}", index + 1),
    }
}

fn server_evidence(servers: &[&Target], addresses: Addresses) -> Vec<Evidence> {
    servers
        .iter()
        .enumerate()
        .map(|(index, server)| {
            let Statistics { lost, sent, .. } = server.statistics;
            evidence(
                server_name(index, server, addresses),
                format!("{lost} of {sent} requests without an answer"),
            )
        })
        .collect()
}

fn provider_outage(internet: &Statistics, router: Option<&Statistics>) -> Finding {
    let router = router.filter(|router| router.is_up());
    let mut evidence = path_evidence("Internet", internet);
    evidence.extend(
        router
            .iter()
            .flat_map(|router| path_evidence("Router", router)),
    );
    Finding {
        cause: Cause::ProviderOutage,
        stage: Stage::Provider,
        severity: Severity::Problem,
        title: "Your Internet provider is not reachable".into(),
        explanation: if router.is_some() {
            "Your own network works, because the router answers. Behind the router, nothing \
             answers. The provider has an outage, or the modem lost its connection."
        } else {
            "This Mac is connected to the network, but nothing behind it answers. \
             The provider has an outage, or the modem or router lost its connection."
        }
        .into(),
        evidence,
        remedies: remedies([
            "Look at the lights of the modem. A red or blinking light shows a lost connection.",
            "Restart the modem, wait for two minutes, and then restart the router.",
            "Use your phone without Wi-Fi to look for an outage on the website of the provider.",
        ]),
    }
}

fn provider_loss_finding(internet: &Statistics, provider: &Statistics) -> Finding {
    let mut evidence = path_evidence("Provider", provider);
    evidence.extend(path_evidence("Internet", internet));
    Finding {
        cause: Cause::ProviderLoss,
        stage: Stage::Provider,
        severity: severity_of(loss(internet)),
        title: "Data gets lost between your router and the provider".into(),
        explanation: "Your own network works well. The loss starts at the first device of your \
                      Internet provider. The line, the modem, or the provider is the cause."
            .into(),
        evidence,
        remedies: remedies([
            "Restart the modem, and make sure that its cables are connected.",
            "Pause large uploads and downloads, and look whether the loss disappears.",
            "Contact your provider if the loss continues, and send the numbers on this page.",
        ]),
    }
}

fn internet_outage(internet: &Statistics, provider: Option<&Statistics>) -> Finding {
    let mut evidence = path_evidence("Internet", internet);
    evidence.extend(
        provider
            .iter()
            .flat_map(|provider| path_evidence("Provider", provider)),
    );
    Finding {
        cause: Cause::InternetOutage,
        stage: Stage::Internet,
        severity: Severity::Problem,
        title: "The Internet is not reachable behind your provider".into(),
        explanation: "Your network and the first device of your provider answer, but the \
                      Internet behind them does not. Your equipment is not the cause."
            .into(),
        evidence,
        remedies: remedies([
            "Wait for a few minutes, because providers usually repair such an outage quickly.",
            "Use your phone without Wi-Fi to look for an outage on the website of the provider.",
        ]),
    }
}

fn internet_loss_finding(internet: &Statistics) -> Finding {
    Finding {
        cause: Cause::InternetLoss,
        stage: Stage::Internet,
        severity: severity_of(loss(internet)),
        title: "Data gets lost on the Internet".into(),
        explanation: "Your own network works well, but some data gets lost behind your router. \
                      Calls can break up, and pages can load with delays."
            .into(),
        evidence: path_evidence("Internet", internet),
        remedies: remedies([
            "Pause large uploads and downloads, and look whether the loss disappears.",
            "Restart the modem.",
            "Contact your provider if the loss continues, and send the numbers on this page.",
        ]),
    }
}

fn slow_internet(internet: &Statistics) -> Finding {
    let mut evidence = path_evidence("Internet", internet);
    evidence.extend(
        internet
            .jitter
            .map(|jitter| self::evidence("Change between answers", milliseconds(jitter))),
    );
    Finding {
        cause: Cause::SlowInternet,
        stage: Stage::Internet,
        severity: Severity::Warning,
        title: "The Internet answers slowly".into(),
        explanation: "Your own network is fast, but the answers from the Internet are late or \
                      irregular. Calls and games suffer from it. A busy line is the usual cause."
            .into(),
        evidence,
        remedies: remedies([
            "Pause large uploads, downloads, and backups on all devices.",
            "Compare the numbers at another time of the day. The provider can be overloaded.",
        ]),
    }
}

fn ipv6_broken(targets: &[Target], addresses: Addresses) -> Finding {
    Finding {
        cause: Cause::Ipv6Broken,
        stage: Stage::Internet,
        severity: Severity::Warning,
        title: "IPv6 does not work".into(),
        explanation: "Your network gives this Mac addresses of the old kind (IPv4) and of the \
                      new kind (IPv6). Only IPv4 reaches the Internet. Apps try IPv6 first, so \
                      some websites open with a delay."
            .into(),
        evidence: server_evidence(&targets.iter().collect::<Vec<_>>(), addresses),
        remedies: remedies([
            "Restart the router.",
            "Look for the IPv6 setting of the router, and compare it with the instructions of \
             your provider.",
            "Until it is repaired, open System Settings > Network > Details > TCP/IP, and set \
             Configure IPv6 to Link-Local Only.",
        ]),
    }
}

fn vpn_outage(internet: &Statistics) -> Finding {
    Finding {
        cause: Cause::VpnOutage,
        stage: Stage::Internet,
        severity: Severity::Problem,
        title: "Your VPN interrupts the connection".into(),
        explanation: "All traffic passes through your VPN, and nothing answers through it. \
                      Without the VPN, the Internet answers. Your provider is not the cause."
            .into(),
        evidence: path_evidence("Through the VPN", internet),
        remedies: remedies([
            "Disconnect the VPN, and connect it again.",
            "Choose another location of the VPN.",
            "If it is the VPN of your company, tell your IT department.",
        ]),
    }
}

fn vpn_slow(inside: &Statistics, outside: &Statistics) -> Finding {
    let mut evidence = path_evidence("Through the VPN", inside);
    evidence.extend(path_evidence("Without the VPN", outside));
    Finding {
        cause: Cause::VpnSlow,
        stage: Stage::Internet,
        severity: Severity::Warning,
        title: "Your VPN slows down the connection".into(),
        explanation: "All traffic takes a detour through your VPN. The Internet answers faster \
                      or more reliably without the VPN. Your provider is not the cause."
            .into(),
        evidence,
        remedies: remedies([
            "Choose a location of the VPN that is closer to you.",
            "Disconnect the VPN while you do not need it.",
        ]),
    }
}

fn vpn_active() -> Finding {
    Finding {
        cause: Cause::VpnActive,
        stage: Stage::Internet,
        severity: Severity::Notice,
        title: "A VPN carries your traffic".into(),
        explanation: "All traffic passes through your VPN. The numbers for the Internet include \
                      this detour."
            .into(),
        evidence: Vec::new(),
        remedies: Vec::new(),
    }
}

fn conflict(conflict: &AddressConflict, addresses: Addresses) -> Finding {
    let shows_addresses = addresses == Addresses::Shown;
    let address_of = |owner: &str| {
        if shows_addresses {
            format!("{}, the address of {owner}", conflict.address)
        } else {
            format!("the address of {owner}")
        }
    };
    let (severity, stage, explanation) = match conflict.victim {
        Victim::ThisMac => (
            Severity::Problem,
            Stage::AccessPoint,
            format!(
                "Another device uses {}. Answers go to the wrong device, so connections break \
                 again and again.",
                address_of("this Mac")
            ),
        ),
        Victim::Router => (
            Severity::Problem,
            Stage::Router,
            format!(
                "Another device uses {}. The Internet fails for all devices that find the wrong \
                 device.",
                address_of("your router")
            ),
        ),
        Victim::Other => (
            Severity::Notice,
            Stage::Router,
            format!(
                "Two devices use {}. These devices lose their connection again and again. This \
                 Mac is not affected.",
                if shows_addresses {
                    format!("the address {}", conflict.address)
                } else {
                    "the same address".into()
                }
            ),
        ),
    };
    Finding {
        cause: Cause::AddressConflict,
        stage,
        severity,
        title: "Two devices use the same address".into(),
        explanation,
        evidence: conflict
            .owners
            .iter()
            .filter(|_| shows_addresses)
            .map(|owner| evidence("Device", owner.to_string()))
            .collect(),
        remedies: if conflict.victim == Victim::ThisMac {
            remedies([
                "Turn Wi-Fi off and on again, or reconnect the cable, to get a new address.",
                "If you entered the address yourself, choose Using DHCP in System Settings > \
                 Network > Details > TCP/IP.",
            ])
        } else {
            remedies([
                "Find the device with the hardware address above on the Devices page.",
                "Set this device to get its address automatically (DHCP), and restart it.",
            ])
        },
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;
    use crate::{MacAddress, statistics::Samples};

    /// Creates the results of one minute. The losses are evenly distributed, and
    /// the latest request has an answer.
    fn path(milliseconds: u64, lost: usize) -> Statistics {
        let mut samples = Samples::new(60);
        for index in 0..60 {
            let is_lost = lost > 0 && index % (60 / lost) == 0 && index / (60 / lost) < lost;
            samples.push((!is_lost).then_some(Duration::from_millis(milliseconds)));
        }
        samples.statistics()
    }

    fn silent() -> Statistics {
        path(1, 60)
    }

    /// Creates the results of a minute whose last three requests are lost.
    fn interrupted() -> Statistics {
        let mut samples = Samples::new(60);
        for index in 0..60 {
            samples.push((index < 57).then_some(Duration::from_millis(15)));
        }
        samples.statistics()
    }

    fn target(statistics: Statistics) -> Target {
        Target {
            address: Ipv4Addr::new(192, 0, 2, 53).into(),
            is_local: false,
            statistics,
        }
    }

    /// A name server on the router, as in most homes.
    fn router_server(statistics: Statistics) -> Target {
        Target {
            address: Ipv4Addr::new(192, 168, 4, 1).into(),
            is_local: true,
            statistics,
        }
    }

    fn public_server(statistics: Statistics) -> Target {
        Target {
            address: Ipv4Addr::new(8, 8, 8, 8).into(),
            is_local: false,
            statistics,
        }
    }

    fn healthy() -> Measurements {
        Measurements {
            is_connected: true,
            signal: Some(Signal {
                rssi: -52,
                noise: Some(-92),
                rate: Some(866.),
            }),
            local_network: LocalNetworkAccess::Allowed,
            router: Some(path(3, 0)),
            name_servers: vec![target(path(12, 0))],
            provider: Some(path(8, 0)),
            internet: vec![target(path(14, 0)), target(path(15, 0))],
            internet_ipv6: vec![target(path(14, 0))],
            portal: Portal::Open,
            vpn: None,
            conflicts: Vec::new(),
        }
    }

    /// A network behind the router that answers nothing.
    fn offline() -> Measurements {
        Measurements {
            name_servers: vec![target(silent())],
            provider: Some(silent()),
            internet: vec![target(silent()), target(silent())],
            internet_ipv6: vec![target(silent())],
            portal: Portal::Unreachable,
            ..healthy()
        }
    }

    fn causes(measurements: &Measurements) -> Vec<(Cause, Severity)> {
        diagnose(measurements)
            .findings
            .iter()
            .map(|finding| (finding.cause, finding.severity))
            .collect()
    }

    fn health(measurements: &Measurements, stage: Stage) -> Health {
        diagnose(measurements)
            .stages
            .iter()
            .find(|report| report.stage == stage)
            .unwrap()
            .health
    }

    #[test]
    fn finds_nothing_on_a_good_connection() {
        let diagnosis = diagnose(&healthy());
        assert_eq!(diagnosis.findings, []);
        assert_eq!(diagnosis.headline, "Your connection works well");
        assert_eq!(diagnosis.stages.len(), Stage::ALL.len());
        assert!(
            diagnosis
                .stages
                .iter()
                .all(|report| report.health == Health::Good)
        );
        assert_eq!(diagnosis.stages[2].summary, "3.0 ms");
    }

    #[test]
    fn the_best_server_represents_a_part() {
        let mut measurements = healthy();
        measurements.internet = vec![target(silent()), target(path(20, 6)), target(path(30, 0))];
        assert_eq!(measurements.statistics(Stage::Internet), Some(&path(30, 0)));
        assert_eq!(measurements.statistics(Stage::Router), Some(&path(3, 0)));
        assert_eq!(measurements.statistics(Stage::Signal), None);
        measurements.name_servers.clear();
        assert_eq!(measurements.statistics(Stage::NameResolution), None);
    }

    #[test]
    fn waits_for_the_first_measurements() {
        let diagnosis = diagnose(&Measurements {
            is_connected: true,
            router: Some(Statistics::default()),
            name_servers: vec![target(Statistics::default())],
            internet: vec![target(Statistics::default())],
            ..Measurements::default()
        });
        assert_eq!(diagnosis.findings, []);
        assert_eq!(diagnosis.headline, "Vicinity measures your connection");
    }

    #[test]
    fn reports_a_missing_network_only() {
        let measurements = Measurements {
            is_connected: false,
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::NotConnected, Severity::Problem)]
        );
    }

    #[test]
    fn blames_a_weak_signal_for_the_losses_behind_it() {
        let mut measurements = healthy();
        measurements.signal = Some(Signal {
            rssi: -76,
            noise: Some(-95),
            rate: Some(20.),
        });
        assert_eq!(
            causes(&measurements),
            [(Cause::WeakSignal, Severity::Warning)]
        );

        measurements.router = Some(path(40, 12));
        measurements.internet = vec![target(path(60, 12))];
        measurements.provider = Some(path(60, 12));
        assert_eq!(
            causes(&measurements),
            [(Cause::WeakSignal, Severity::Problem)]
        );
        assert_eq!(health(&measurements, Stage::Signal), Health::Failed);
        assert_eq!(health(&measurements, Stage::Provider), Health::Good);
    }

    #[test]
    fn blames_a_weak_signal_if_nothing_answers() {
        let mut measurements = offline();
        measurements.router = Some(silent());
        measurements.signal = Some(Signal {
            rssi: -79,
            noise: None,
            rate: None,
        });
        assert_eq!(
            causes(&measurements),
            [(Cause::WeakSignal, Severity::Problem)]
        );
    }

    #[test]
    fn ignores_short_changes_of_the_signal() {
        let signal = |rssi, rate| Signal {
            rssi,
            noise: None,
            rate,
        };
        let signals = [
            signal(-50, Some(866.)),
            signal(-90, Some(6.)),
            signal(-52, None),
            signal(-51, Some(720.)),
            signal(-20, Some(6.)),
        ];
        assert_eq!(Signal::median(&signals), Some(signal(-51, Some(720.))));
        assert_eq!(Signal::median(&[]), None);
    }

    #[test]
    fn respects_the_limit_of_a_weak_signal() {
        let mut measurements = healthy();
        for (rssi, is_weak) in [(-69, false), (-70, true)] {
            measurements.signal = Some(Signal {
                rssi,
                noise: Some(-95),
                rate: Some(300.),
            });
            assert_eq!(!causes(&measurements).is_empty(), is_weak, "{rssi}");
        }
    }

    #[test]
    fn distinguishes_noise_and_a_slow_access_point_from_a_weak_signal() {
        let mut measurements = healthy();
        measurements.signal = Some(Signal {
            rssi: -62,
            noise: Some(-72),
            rate: Some(12.),
        });
        assert_eq!(
            causes(&measurements),
            [(Cause::NoisySignal, Severity::Warning)]
        );
        measurements.signal = Some(Signal {
            rssi: -50,
            noise: Some(-92),
            rate: Some(12.),
        });
        assert_eq!(
            causes(&measurements),
            [(Cause::SlowAccessPoint, Severity::Warning)]
        );
    }

    #[test]
    fn finds_losses_before_the_router() {
        let mut measurements = healthy();
        measurements.router = Some(path(5, 6));
        measurements.provider = Some(path(12, 6));
        measurements.internet = vec![target(path(20, 6)), target(path(20, 7))];
        let diagnosis = diagnose(&measurements);
        assert_eq!(diagnosis.findings.len(), 1);
        let finding = &diagnosis.findings[0];
        assert_eq!(finding.cause, Cause::RouterLoss);
        assert_eq!(finding.severity, Severity::Warning);
        assert_eq!(finding.evidence[0].value, "6 of 60 (10 %)");
        assert_eq!(health(&measurements, Stage::Router), Health::Impaired);

        // The advice for a cable does not mention channels.
        measurements.signal = None;
        let finding = &diagnose(&measurements).findings[0];
        assert!(finding.remedies[0].contains("cable"));
        assert_eq!(health(&measurements, Stage::Signal), Health::NotApplicable);
    }

    #[test]
    fn ignores_a_router_that_does_not_answer_measurements() {
        for router in [silent(), path(3, 20)] {
            let measurements = Measurements {
                router: Some(router),
                ..healthy()
            };
            assert_eq!(causes(&measurements), []);
        }
    }

    #[test]
    fn finds_a_router_that_is_down_or_slow() {
        let measurements = Measurements {
            router: Some(silent()),
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::RouterUnreachable, Severity::Problem)]
        );

        let measurements = Measurements {
            router: Some(path(90, 0)),
            internet: vec![target(path(250, 0))],
            ..healthy()
        };
        // The Internet is slow because the router is slow.
        assert_eq!(
            causes(&measurements),
            [(Cause::SlowRouter, Severity::Warning)]
        );
    }

    #[test]
    fn finds_a_failure_of_the_name_servers_only() {
        let mut measurements = healthy();
        measurements.name_servers = vec![target(silent()), target(silent())];
        assert_eq!(
            causes(&measurements),
            [(Cause::NameServersDown, Severity::Problem)]
        );
        assert_eq!(health(&measurements, Stage::NameResolution), Health::Failed);
        assert_eq!(health(&measurements, Stage::Internet), Health::Good);

        measurements.name_servers = Vec::new();
        assert_eq!(
            causes(&measurements),
            [(Cause::NameServersDown, Severity::Problem)]
        );
    }

    #[test]
    fn finds_name_servers_that_are_silent_or_slow() {
        let mut measurements = healthy();
        measurements.name_servers = vec![target(silent()), target(path(12, 0))];
        assert_eq!(
            causes(&measurements),
            [(Cause::SomeNameServersDown, Severity::Warning)]
        );
        measurements.name_servers = vec![target(path(400, 0)), target(path(300, 0))];
        assert_eq!(
            causes(&measurements),
            [(Cause::SlowNameServers, Severity::Warning)]
        );
        // One fast server is enough.
        measurements.name_servers = vec![target(path(400, 0)), target(path(12, 0))];
        assert_eq!(causes(&measurements), []);
    }

    #[test]
    fn finds_an_outage_of_the_provider() {
        let measurements = offline();
        let diagnosis = diagnose(&measurements);
        // The name servers and IPv6 fail for the same reason.
        assert_eq!(
            causes(&measurements),
            [(Cause::ProviderOutage, Severity::Problem)]
        );
        assert!(diagnosis.findings[0].explanation.contains("router answers"));
        assert_eq!(health(&measurements, Stage::Router), Health::Good);
        assert_eq!(health(&measurements, Stage::Provider), Health::Failed);

        // The first device of the provider is unknown.
        let measurements = Measurements {
            provider: None,
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::ProviderOutage, Severity::Problem)]
        );
    }

    #[test]
    fn finds_an_outage_behind_the_provider() {
        let measurements = Measurements {
            provider: Some(path(8, 0)),
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::InternetOutage, Severity::Problem)]
        );
    }

    #[test]
    fn locates_losses_behind_the_router() {
        let mut measurements = healthy();
        measurements.internet = vec![target(path(20, 12)), target(path(20, 12))];
        assert_eq!(
            causes(&measurements),
            [(Cause::InternetLoss, Severity::Problem)]
        );
        measurements.provider = Some(path(10, 12));
        assert_eq!(
            causes(&measurements),
            [(Cause::ProviderLoss, Severity::Problem)]
        );
        // Devices of a provider often drop requests to themselves.
        measurements.internet = healthy().internet;
        assert_eq!(causes(&measurements), []);
    }

    #[test]
    fn ignores_the_problem_of_one_server() {
        let mut measurements = healthy();
        measurements.internet = vec![target(silent()), target(path(15, 0))];
        assert_eq!(causes(&measurements), []);
    }

    #[test]
    fn trusts_a_web_page_if_the_network_blocks_measurements() {
        let measurements = Measurements {
            portal: Portal::Open,
            name_servers: healthy().name_servers,
            ..offline()
        };
        assert_eq!(causes(&measurements), []);
        assert_eq!(health(&measurements, Stage::Internet), Health::Good);
    }

    #[test]
    fn finds_a_slow_or_irregular_internet() {
        let mut measurements = healthy();
        measurements.internet = vec![target(path(280, 0))];
        assert_eq!(
            causes(&measurements),
            [(Cause::SlowInternet, Severity::Warning)]
        );
        let mut samples = Samples::new(60);
        for index in 0..60 {
            samples.push(Some(Duration::from_millis(20 + index % 2 * 120)));
        }
        measurements.internet = vec![target(samples.statistics())];
        assert_eq!(
            causes(&measurements),
            [(Cause::SlowInternet, Severity::Warning)]
        );
    }

    #[test]
    fn finds_a_failure_of_ipv6_only() {
        let mut measurements = healthy();
        measurements.internet_ipv6 = vec![Target {
            address: Ipv6Addr::LOCALHOST.into(),
            is_local: false,
            statistics: silent(),
        }];
        assert_eq!(
            causes(&measurements),
            [(Cause::Ipv6Broken, Severity::Warning)]
        );
        // A network without IPv6 is not broken.
        measurements.internet_ipv6 = Vec::new();
        assert_eq!(causes(&measurements), []);
    }

    #[test]
    fn asks_for_the_sign_in_before_anything_else() {
        let measurements = Measurements {
            portal: Portal::Captive {
                page: Some("http://192.0.2.1/login".into()),
            },
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::CaptivePortal, Severity::Problem)]
        );
        let finding = &diagnose(&measurements).findings[0];
        assert_eq!(finding.evidence[0].value, "http://192.0.2.1/login");
    }

    #[test]
    fn compares_the_connection_with_and_without_a_vpn() {
        let with_vpn = |carries_all_traffic, outside| {
            Some(VpnMeasurement {
                vpn: Vpn {
                    interface: "utun4".into(),
                    carries_all_traffic,
                },
                outside: Some(outside),
            })
        };
        let mut measurements = healthy();
        measurements.vpn = with_vpn(true, path(12, 0));
        assert_eq!(
            causes(&measurements),
            [(Cause::VpnActive, Severity::Notice)]
        );
        assert_eq!(
            diagnose(&measurements).headline,
            "Your connection works well"
        );
        assert_eq!(health(&measurements, Stage::Internet), Health::Good);

        measurements.internet = vec![target(path(180, 0))];
        assert_eq!(causes(&measurements), [(Cause::VpnSlow, Severity::Warning)]);
        measurements.internet = vec![target(path(20, 6))];
        assert_eq!(causes(&measurements), [(Cause::VpnSlow, Severity::Warning)]);

        let mut measurements = offline();
        measurements.vpn = with_vpn(true, path(12, 0));
        assert_eq!(
            causes(&measurements),
            [(Cause::VpnOutage, Severity::Problem)]
        );
        // The VPN is innocent if nothing answers without it.
        measurements.vpn = with_vpn(true, silent());
        assert_eq!(
            causes(&measurements),
            [(Cause::ProviderOutage, Severity::Problem)]
        );

        // A VPN for some addresses does not affect the Internet.
        let mut measurements = healthy();
        measurements.vpn = with_vpn(false, path(12, 0));
        assert_eq!(causes(&measurements), []);
    }

    #[test]
    fn does_not_blame_the_router_without_permission() {
        let measurements = Measurements {
            local_network: LocalNetworkAccess::Denied,
            router: Some(silent()),
            ..healthy()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::LocalNetworkDenied, Severity::Warning)]
        );
        assert!(LocalNetworkAccess::Denied.explanation().is_some());

        let measurements = Measurements {
            local_network: LocalNetworkAccess::Denied,
            router: Some(silent()),
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [
                (Cause::ProviderOutage, Severity::Problem),
                (Cause::LocalNetworkDenied, Severity::Warning)
            ]
        );
    }

    #[test]
    fn a_missing_permission_does_not_accuse_a_local_name_server() {
        let denied = |name_servers| Measurements {
            local_network: LocalNetworkAccess::Denied,
            router: Some(silent()),
            name_servers,
            ..healthy()
        };
        let measurements = denied(vec![router_server(silent())]);
        assert_eq!(
            causes(&measurements),
            [(Cause::LocalNetworkDenied, Severity::Warning)]
        );
        let stage = &diagnose(&measurements).stages[3];
        assert_eq!(stage.stage, Stage::NameResolution);
        assert_eq!(stage.health, Health::Unknown);
        assert_eq!(stage.summary, "No permission");

        // macOS does not block a server on the Internet, so its silence counts.
        // The other server can work, so the names are not lost.
        let measurements = denied(vec![router_server(silent()), public_server(silent())]);
        assert_eq!(
            causes(&measurements),
            [
                (Cause::LocalNetworkDenied, Severity::Warning),
                (Cause::SomeNameServersDown, Severity::Warning),
            ]
        );
        let measurements = denied(vec![public_server(silent())]);
        assert_eq!(
            causes(&measurements)[0],
            (Cause::NameServersDown, Severity::Problem)
        );
        // An answer counts in any case.
        let measurements = denied(vec![router_server(path(9, 0))]);
        assert_eq!(health(&measurements, Stage::NameResolution), Health::Good);
    }

    #[test]
    fn trusts_a_public_name_server_if_the_network_blocks_measurements() {
        for portal in [Portal::Unknown, Portal::Unreachable] {
            let blocked = Measurements {
                router: Some(silent()),
                provider: None,
                portal,
                name_servers: vec![public_server(path(12, 0))],
                ..offline()
            };
            assert_eq!(causes(&blocked), []);
            assert_eq!(health(&blocked, Stage::Internet), Health::Good);

            // The router itself and a server behind a VPN can answer without the
            // Internet.
            let mut private = public_server(path(12, 0));
            private.address = Ipv4Addr::new(10, 8, 0, 1).into();
            for server in [router_server(path(9, 0)), private] {
                let measurements = Measurements {
                    name_servers: vec![server],
                    ..blocked.clone()
                };
                assert_eq!(
                    causes(&measurements),
                    [(Cause::RouterUnreachable, Severity::Problem)]
                );
            }
        }
        // The name server can belong to the provider, whose own devices work.
        let measurements = Measurements {
            provider: Some(path(8, 0)),
            name_servers: vec![public_server(path(12, 0))],
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::InternetOutage, Severity::Problem)]
        );
    }

    #[test]
    fn a_weak_signal_excuses_the_provider_only_with_losses_before_the_router() {
        const EXCUSE: &str = "provider is not the cause";
        let weak = Measurements {
            signal: Some(Signal {
                rssi: -72,
                noise: Some(-95),
                rate: Some(200.),
            }),
            ..healthy()
        };
        let explanations = |measurements: &Measurements| {
            let findings = diagnose(measurements).findings.into_iter();
            findings
                .map(|finding| (finding.cause, finding.explanation.contains(EXCUSE)))
                .collect::<Vec<_>>()
        };
        assert_eq!(explanations(&weak), [(Cause::WeakSignal, false)]);
        let lossy = Measurements {
            router: Some(path(9, 9)),
            internet: vec![target(path(20, 9))],
            ..weak.clone()
        };
        assert_eq!(explanations(&lossy), [(Cause::WeakSignal, true)]);

        // The loss before the router does not explain an outage behind it.
        for router in [path(3, 0), path(9, 9)] {
            let outage = Measurements {
                signal: weak.signal,
                router: Some(router),
                ..offline()
            };
            let mut explanations = explanations(&outage);
            explanations.sort_by_key(|(cause, _)| *cause == Cause::WeakSignal);
            assert_eq!(
                explanations,
                [(Cause::ProviderOutage, false), (Cause::WeakSignal, false)]
            );
        }
        let cable = Measurements {
            signal: None,
            router: Some(path(9, 9)),
            internet: vec![target(interrupted())],
            ..offline()
        };
        assert_eq!(
            explanations(&cable),
            [(Cause::RouterLoss, false), (Cause::ProviderOutage, false)]
        );
    }

    #[test]
    fn hides_all_addresses_on_request() {
        const MAC: MacAddress = MacAddress::new([0x3C, 0x22, 0xFB, 1, 2, 3]);
        let conflict = |victim| Measurements {
            conflicts: vec![AddressConflict {
                address: Ipv4Addr::new(192, 0, 2, 7).into(),
                owners: vec![MAC],
                victim,
            }],
            ..healthy()
        };
        let router = Target {
            address: "2001:db8:4::1".parse().unwrap(),
            is_local: true,
            statistics: silent(),
        };
        let mut slow = router.clone();
        slow.statistics = path(400, 0);
        let servers = |name_servers| Measurements {
            name_servers,
            ..healthy()
        };
        let secrets = ["192.0.2.7", "2001:db8:4::1", "192.0.2.53", "portal.example"];
        for measurements in [
            conflict(Victim::ThisMac),
            conflict(Victim::Router),
            conflict(Victim::Other),
            servers(vec![router.clone()]),
            servers(vec![router.clone(), target(path(12, 0))]),
            servers(vec![slow]),
            Measurements {
                internet_ipv6: vec![router],
                ..healthy()
            },
            Measurements {
                portal: Portal::Captive {
                    page: Some(format!("http://portal.example/?mac={MAC}&ip=192.0.2.7")),
                },
                ..offline()
            },
        ] {
            let full = diagnose(&measurements);
            let hidden = diagnose_without_addresses(&measurements);
            let text = format!("{full:?}");
            assert!(secrets.iter().any(|secret| text.contains(secret)));
            let text = format!("{hidden:?}");
            for secret in secrets.iter().copied().chain([MAC.to_string().as_str()]) {
                assert!(!text.contains(secret), "{text}");
            }
            // Only the addresses are different.
            assert_eq!(hidden.headline, full.headline);
            assert_eq!(hidden.stages, full.stages);
            assert_eq!(hidden.findings.len(), full.findings.len());
        }
        let hidden = diagnose_without_addresses(&servers(vec![target(silent())]));
        let evidence = &hidden.findings[0].evidence[0];
        assert_eq!(evidence.label, "Server 1");
        assert_eq!(evidence.value, "60 of 60 requests without an answer");
    }

    #[test]
    fn explains_conflicts_of_addresses() {
        let conflict = |victim| AddressConflict {
            address: Ipv4Addr::new(192, 0, 2, 1).into(),
            owners: vec![MacAddress::new([0, 0, 0, 0, 0, 1])],
            victim,
        };
        for (victim, severity) in [
            (Victim::ThisMac, Severity::Problem),
            (Victim::Router, Severity::Problem),
            (Victim::Other, Severity::Notice),
        ] {
            let measurements = Measurements {
                conflicts: vec![conflict(victim)],
                ..healthy()
            };
            assert_eq!(causes(&measurements), [(Cause::AddressConflict, severity)]);
        }
    }

    #[test]
    fn needs_enough_samples_to_report_losses() {
        let mut samples = Samples::new(60);
        for result in [None, Some(5), Some(5), None, Some(5)] {
            samples.push(result.map(Duration::from_millis));
        }
        let measurements = Measurements {
            router: Some(samples.statistics()),
            internet: vec![target(samples.statistics())],
            ..healthy()
        };
        assert_eq!(causes(&measurements), []);
    }

    #[test]
    fn reports_an_outage_after_three_lost_requests() {
        let measurements = Measurements {
            provider: None,
            internet: vec![target(interrupted())],
            ..offline()
        };
        assert_eq!(
            causes(&measurements),
            [(Cause::ProviderOutage, Severity::Problem)]
        );
    }
}
