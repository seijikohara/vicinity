//! Finds the devices of the local network.
//!
//! A scan combines several methods, because no method finds all devices:
//!
//! - An echo request to each address. Even a device that ignores the request
//!   must tell its hardware address, so it appears in the address table.
//! - An echo request to all devices over IPv6. It also finds the devices without
//!   an IPv4 address.
//! - Bonjour and UPnP, which also return names, models, and services.
//! - WS-Discovery, which returns the names of Windows computers and the models of
//!   printers and scanners.
//! - NetBIOS and the name servers of the network, which return names.

mod ws_discovery;

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket};
use vicinity_core::{
    MacAddress,
    device::{Device, DeviceCollector, Neighbor, Observation},
    inventory::{Coverage, NetworkId},
    network::{Interface, LARGEST_SCAN, ScanRange},
    protocol::{
        dns::{self, Name, Question, RecordData, RecordKind},
        mdns::{self, ServiceBrowser},
        netbios,
        ssdp::{self, Location},
        ws_discovery as wsd,
    },
};

use crate::{
    Control, Error,
    configuration::computer_name,
    echo::EchoSocket,
    local_network::explain_send_error,
    lookup,
    neighbors::neighbors,
    socket::{datagram_socket, receive, socket_address},
    web,
};

/// The largest number of messages in a second. A higher number can overload the
/// access point.
const MESSAGES_PER_SECOND: u32 = 200;
/// The same number for networks with a weak access point.
const GENTLE_MESSAGES_PER_SECOND: u32 = 50;
/// The number of requests to an address without an answer.
const PASSES: usize = 2;
/// The IPv6 address of all devices in the local network. Routers do not forward
/// the messages.
const ALL_NODES: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
/// The time to wait for answers after the last request.
const ANSWER_TIME: Duration = Duration::from_secs(1);
/// The time for the questions and answers of Bonjour.
const BONJOUR_TIME: Duration = Duration::from_secs(5);
/// The time between two messages with questions for Bonjour.
const QUESTION_INTERVAL: Duration = Duration::from_millis(250);
/// The number of questions that fit into one message.
const QUESTIONS_PER_MESSAGE: usize = 10;
/// The largest number of Bonjour messages that wait for their turn. All devices
/// of a large network answer at the same time. More messages come only from a
/// faulty device, and the scan ignores them.
const MOST_WAITING_MESSAGES: usize = 1024;
/// The time to read the description of a UPnP device.
const DESCRIPTION_TIMEOUT: Duration = Duration::from_secs(2);
/// The number of descriptions to read at once.
const DESCRIPTIONS_AT_ONCE: usize = 8;
/// The largest number of descriptions to read. A faulty device can announce a
/// description for each of its ports.
const MOST_DESCRIPTIONS: usize = 256;
/// The largest number of name servers to ask. Each silent server extends a scan
/// by [`ANSWER_TIME`].
const MOST_NAME_SERVERS: usize = 3;
/// The shortest time between two reports of the progress.
const REPORT_INTERVAL: Duration = Duration::from_millis(250);
/// The shares of the entire progress after each step.
const SWEEP_SHARE: f32 = 0.7;
const NAMES_SHARE: f32 = 0.9;
/// The time in which a blocked thread notices the end of its work.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How fast a scan sends its messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScanPace {
    /// At most 200 messages in a second.
    #[default]
    Normal,
    /// At most 50 messages in a second.
    Gentle,
}

impl ScanPace {
    const fn messages_per_second(self) -> u32 {
        match self {
            Self::Normal => MESSAGES_PER_SECOND,
            Self::Gentle => GENTLE_MESSAGES_PER_SECOND,
        }
    }
}

/// The progress of a scan.
#[derive(Clone, Debug, PartialEq)]
pub struct ScanProgress {
    /// The finished share, from 0 to 1.
    pub fraction: f32,
    /// All devices so far, in the order of [`DeviceCollector::devices`].
    pub devices: Vec<Device>,
}

/// The result of a scan.
#[derive(Clone, Debug, PartialEq)]
pub struct ScanResult {
    /// Identifies the network for the inventory.
    pub network: NetworkId,
    /// The devices. The router and this Mac come first.
    pub devices: Vec<Device>,
    /// Whether a missing device is absent.
    pub coverage: Coverage,
}

/// Finds the devices in `range` at the normal pace.
///
/// The scan sends at most 200 messages in a second. It contacts only the devices
/// in `range`. It also sends the questions of Bonjour, UPnP, and WS-Discovery and an
/// echo request over IPv6 to all devices of the network. It also asks each device that
/// answers over IPv6, and each device without an IPv4 address in the address table. It
/// asks the name servers of the network for names. A scan of 254 addresses takes
/// about 7 seconds, and a scan of 1,022 addresses takes about 15 seconds.
///
/// A canceled scan returns the devices so far with [`Coverage::Canceled`].
///
/// # Errors
///
/// Returns an error if the interface has no IPv4 address, if the range is not
/// part of its network, or if macOS blocks the access to the local network.
pub fn scan(
    interface: &Interface,
    range: ScanRange,
    control: &Control,
    on_progress: impl FnMut(ScanProgress),
) -> Result<ScanResult, Error> {
    scan_at(ScanPace::Normal, interface, range, control, on_progress)
}

/// Works like [`scan`] at another pace. A gentle scan of 254 addresses takes
/// about 15 seconds.
///
/// # Errors
///
/// Returns the same errors as [`scan`].
pub fn scan_at(
    pace: ScanPace,
    interface: &Interface,
    range: ScanRange,
    control: &Control,
    on_progress: impl FnMut(ScanProgress),
) -> Result<ScanResult, Error> {
    Scan {
        interface,
        range,
        control,
        endpoints: Endpoints::default(),
        pacer: Pacer::new(pace.messages_per_second()),
    }
    .run(on_progress)
}

/// The destinations of the questions to all devices. Tests replace them with
/// servers on this Mac.
#[derive(Clone, Copy, Debug)]
struct Endpoints {
    bonjour: SocketAddr,
    upnp: SocketAddr,
    ws_discovery: SocketAddr,
    /// The scan adds the number of the interface.
    ws_discovery_ipv6: SocketAddr,
    netbios_port: u16,
    dns_port: u16,
    /// Whether to also read the announcements that devices send to all others.
    reads_announcements: bool,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            bonjour: mdns::GROUP,
            upnp: ssdp::GROUP,
            ws_discovery: SocketAddr::new(wsd::GROUP, wsd::PORT),
            ws_discovery_ipv6: SocketAddr::new(wsd::GROUP_IPV6, wsd::PORT),
            netbios_port: netbios::PORT,
            dns_port: lookup::PORT,
            reads_announcements: true,
        }
    }
}

/// Limits the number of messages in a second for all methods together.
#[derive(Debug)]
struct Pacer {
    interval: Duration,
    next: Mutex<Instant>,
}

impl Pacer {
    fn new(messages_per_second: u32) -> Self {
        Self {
            interval: Duration::from_secs(1) / messages_per_second,
            next: Mutex::new(Instant::now()),
        }
    }

    /// Waits until the caller can send one message.
    fn wait(&self) {
        let turn = {
            let mut next = lock(&self.next);
            let turn = (*next).max(Instant::now());
            *next = turn + self.interval;
            turn
        };
        thread::sleep(turn.saturating_duration_since(Instant::now()));
    }
}

/// A panic of another thread does not damage the simple values in this module.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Report {
    Found(Observation),
    Progress(f32),
}

type Reports = mpsc::Sender<Report>;

/// The addresses of the devices so far.
#[derive(Debug, Default)]
struct KnownAddresses {
    all: BTreeSet<IpAddr>,
    /// The addresses of the devices that answered. The address table of macOS
    /// also contains devices without an answer.
    answered: BTreeSet<IpAddr>,
}

impl KnownAddresses {
    fn add(&mut self, device: &Device) {
        self.all.extend(&device.addresses);
        if device.has_answered {
            self.answered.extend(&device.addresses);
        }
    }
}

/// Sends a report. The receiver lives until all threads end.
fn report(reports: &Reports, report: Report) {
    _ = reports.send(report);
}

struct Scan<'a> {
    interface: &'a Interface,
    range: ScanRange,
    control: &'a Control,
    endpoints: Endpoints,
    pacer: Pacer,
}

impl Scan<'_> {
    fn run(&self, mut on_progress: impl FnMut(ScanProgress)) -> Result<ScanResult, Error> {
        if self.interface.ipv4.is_empty() {
            return Err(Error::NotConnected(self.interface.display_name.clone()));
        }
        let ends = [self.range.first(), self.range.last()];
        if !ends
            .iter()
            .all(|end| self.interface.contains((*end).into()))
        {
            return Err(Error::NotLocal);
        }

        let mut collector = DeviceCollector::default();
        // The threads read which addresses belong to a device.
        let known = Mutex::new(KnownAddresses::default());
        let (sender, receiver) = mpsc::channel();
        let result = thread::scope(|scope| {
            let known = &known;
            let worker = scope.spawn(move || self.work(&sender, known));
            let mut fraction = 0.;
            let mut last_report = None;
            for message in receiver {
                // Many reports can wait, and the user asked for an end.
                if self.control.is_canceled() {
                    continue;
                }
                match message {
                    Report::Progress(progress) => fraction = progress,
                    Report::Found(observation) => {
                        let Some(observation) = self.keep_local(observation) else {
                            continue;
                        };
                        let Some(device) = collector.observe(observation) else {
                            continue;
                        };
                        lock(known).add(device);
                    }
                }
                if last_report.is_none_or(|last: Instant| last.elapsed() >= REPORT_INTERVAL) {
                    last_report = Some(Instant::now());
                    on_progress(ScanProgress {
                        fraction,
                        devices: collector.devices(),
                    });
                }
            }
            worker.join()
        });
        match result {
            Ok(result) => result?,
            Err(panic) => std::panic::resume_unwind(panic),
        }

        let devices = collector.devices();
        on_progress(ScanProgress {
            fraction: 1.,
            devices: devices.clone(),
        });
        let neighbors = neighbors(self.interface.index)?;
        let covers_network = self
            .interface
            .ipv4
            .iter()
            .any(|network| network.ranges().eq([self.range]));
        Ok(ScanResult {
            network: NetworkId::of(self.interface, &neighbors)
                .ok_or_else(|| Error::NotConnected(self.interface.display_name.clone()))?,
            devices,
            coverage: if self.control.is_canceled() {
                Coverage::Canceled
            } else if covers_network {
                Coverage::Complete(self.range)
            } else {
                Coverage::Part(self.range)
            },
        })
    }

    /// Removes addresses outside the local network. A device can announce the
    /// addresses of its virtual machines and of its VPN.
    fn keep_local(&self, observation: Observation) -> Option<Observation> {
        let is_local = |address: &IpAddr| self.interface.contains(*address);
        match observation {
            Observation::Bonjour(mut host) => {
                host.addresses.retain(is_local);
                (!host.addresses.is_empty()).then_some(Observation::Bonjour(host))
            }
            Observation::Neighbor(neighbor) => {
                is_local(&neighbor.address).then_some(Observation::Neighbor(neighbor))
            }
            observation => Some(observation),
        }
    }

    /// Runs all methods. The function ends after all threads.
    fn work(&self, reports: &Reports, known: &Mutex<KnownAddresses>) -> Result<(), Error> {
        self.report_this_mac(reports);
        self.report_neighbors(reports)?;
        thread::scope(|scope| {
            let bonjour = scope.spawn(|| self.ask_bonjour(reports));
            let upnp = scope.spawn(|| self.ask_upnp(reports));
            let ws_discovery =
                scope.spawn(|| self.ask_ws_discovery(reports, || neighbors(self.interface.index)));
            scope.spawn(|| self.ask_ipv6(reports));
            let echo = EchoSocket::open(self.range.first().into(), Some(self.interface.index))?;
            self.sweep(&echo, reports, known)?;
            self.report_neighbors(reports)?;
            report(reports, Report::Progress(SWEEP_SHARE));

            let mut addresses = addresses_to_name(&lock(known).all);
            addresses.retain(|address| !self.interface.is_own_address(*address));
            thread::scope(|scope| {
                scope.spawn(|| {
                    self.ask_name_servers(&addresses, reports, || neighbors(self.interface.index));
                });
                self.ask_netbios(&addresses, reports);
            });
            report(reports, Report::Progress(NAMES_SHARE));
            for method in [bonjour, upnp, ws_discovery] {
                match method.join() {
                    Ok(result) => result?,
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            self.report_neighbors(reports)
        })
    }

    fn report_this_mac(&self, reports: &Reports) {
        let name = computer_name();
        let ipv4 = self
            .interface
            .ipv4
            .iter()
            .map(|network| network.address.into());
        let ipv6 = self
            .interface
            .ipv6
            .iter()
            .map(|network| network.address.into());
        for address in ipv4.chain(ipv6) {
            let observation = Observation::ThisMac {
                address,
                mac: self.interface.mac,
                name: name.clone(),
            };
            report(reports, Report::Found(observation));
        }
        for router in [
            self.interface.router.map(IpAddr::from),
            self.interface.ipv6_router.map(IpAddr::from),
        ] {
            let router = router.map(Observation::Router).map(Report::Found);
            router
                .into_iter()
                .for_each(|router| report(reports, router));
        }
    }

    fn report_neighbors(&self, reports: &Reports) -> Result<(), Error> {
        for neighbor in neighbors(self.interface.index)? {
            report(reports, Report::Found(Observation::Neighbor(neighbor)));
        }
        Ok(())
    }

    /// Waits until the scan can send one message. Returns `false` if the user
    /// canceled the scan, also during the wait.
    fn may_send(&self) -> bool {
        self.pacer.wait();
        !self.control.is_canceled()
    }

    /// Returns whether answers can still arrive before `deadline`. The deadline
    /// exists after the last request.
    fn is_waiting(&self, deadline: &Mutex<Option<Instant>>) -> bool {
        !self.control.is_canceled()
            && lock(deadline).is_none_or(|deadline| Instant::now() < deadline)
    }

    /// Sends an echo request to each address in the range.
    fn sweep(
        &self,
        echo: &dyn Echo,
        reports: &Reports,
        known: &Mutex<KnownAddresses>,
    ) -> Result<(), Error> {
        let addresses: Vec<Ipv4Addr> = self
            .range
            .addresses()
            .filter(|address| !self.interface.is_own_address((*address).into()))
            .collect();
        let sent = Mutex::new(vec![None; addresses.len()]);
        let answered = Mutex::new(HashSet::new());
        let deadline = Mutex::new(None);
        thread::scope(|scope| {
            scope.spawn(|| {
                while self.is_waiting(&deadline) {
                    let Ok(answer) = echo.receive(Instant::now() + POLL_INTERVAL) else {
                        break;
                    };
                    let Some((source, sequence, at)) = answer else {
                        continue;
                    };
                    let index = usize::from(sequence);
                    // An answer from another address than the destination does not
                    // belong to the request.
                    if addresses.get(index).copied().map(IpAddr::from) != Some(source) {
                        continue;
                    }
                    lock(&answered).insert(index);
                    if let Some(start) = lock(&sent)[index] {
                        let latency = at.saturating_duration_since(start);
                        let address = source;
                        let echo = Observation::Echo { address, latency };
                        report(reports, Report::Found(echo));
                    }
                }
            });
            let result = self.send_requests(echo, &addresses, &sent, &answered, known, reports);
            *lock(&deadline) = Some(Instant::now() + ANSWER_TIME);
            result
        })
    }

    fn send_requests(
        &self,
        echo: &dyn Echo,
        addresses: &[Ipv4Addr],
        sent: &Mutex<Vec<Option<Instant>>>,
        answered: &Mutex<HashSet<usize>>,
        known: &Mutex<KnownAddresses>,
        reports: &Reports,
    ) -> Result<(), Error> {
        for pass in 0..PASSES {
            if pass > 0 {
                self.report_neighbors(reports)?;
            }
            for (index, address) in addresses.iter().enumerate() {
                // One lost request must not make a device look silent.
                let has_answered = pass > 0
                    && (lock(answered).contains(&index)
                        || lock(known).answered.contains(&IpAddr::from(*address)));
                let Some(sequence) = u16::try_from(index).ok().filter(|_| !has_answered) else {
                    continue;
                };
                if !self.may_send() {
                    return Ok(());
                }
                lock(sent)[index] = Some(Instant::now());
                if let Err(error) = echo.send((*address).into(), sequence)
                    && !is_usual_send_error(&error)
                {
                    return Err(error.into());
                }
                #[allow(clippy::cast_precision_loss)]
                let share =
                    (pass * addresses.len() + index) as f32 / (PASSES * addresses.len()) as f32;
                report(reports, Report::Progress(share * SWEEP_SHARE));
            }
        }
        Ok(())
    }

    /// Finds the devices that answer over IPv6. A network has too many IPv6
    /// addresses to ask each one, so the scan asks all devices at once. It then
    /// asks the known devices without an IPv4 address.
    ///
    /// The function reports only devices with a known hardware address. Without
    /// the hardware address, a known device could appear as a second device.
    fn ask_ipv6(&self, reports: &Reports) {
        if self.interface.ipv6.is_empty() {
            return;
        }
        let find = || {
            let echo = EchoSocket::open(ALL_NODES.into(), Some(self.interface.index))?;
            let answers = self.find_over_ipv6(&echo, || neighbors(self.interface.index))?;
            Ok::<_, io::Error>(ipv6_devices(&answers, &neighbors(self.interface.index)?))
        };
        match find() {
            Ok(devices) => devices
                .into_iter()
                .for_each(|device| report(reports, Report::Found(device))),
            // The network can block IPv6. The other methods still work.
            Err(error) => log::info!("the IPv6 devices are not available: {error}"),
        }
    }

    /// Asks all devices at once, and then each known device. `table` returns the
    /// address table of macOS.
    fn find_over_ipv6(
        &self,
        echo: &dyn Echo,
        table: impl Fn() -> io::Result<Vec<Neighbor>>,
    ) -> io::Result<Ipv6Answers> {
        // The position of a request is its number.
        let requests = Mutex::new(Vec::new());
        let answers = Mutex::new(BTreeMap::new());
        let deadline = Mutex::new(None);
        // Returns whether macOS sent the request.
        let ask = |destination: Ipv6Addr| {
            if !self.may_send() {
                return Ok(false);
            }
            let sequence = {
                let mut requests = lock(&requests);
                requests.push((destination, Instant::now()));
                // The limit for the answers also limits the requests.
                u16::try_from(requests.len() - 1).unwrap_or(u16::MAX)
            };
            match echo.send(destination.into(), sequence) {
                Ok(()) => Ok(true),
                Err(error) if is_usual_send_error(&error) => Ok(false),
                Err(error) => Err(error),
            }
        };
        let asked = thread::scope(|scope| {
            scope.spawn(|| {
                while self.is_waiting(&deadline) {
                    let Ok(answer) = echo.receive(Instant::now() + POLL_INTERVAL) else {
                        break;
                    };
                    let Some((IpAddr::V6(source), sequence, at)) = answer else {
                        continue;
                    };
                    let request = lock(&requests).get(usize::from(sequence)).copied();
                    if let Some((destination, start)) = request
                        && (destination == source || destination == ALL_NODES)
                        && self.interface.contains(source.into())
                        && !self.interface.is_own_address(source.into())
                    {
                        let mut answers = lock(&answers);
                        let is_known = answers.contains_key(&source);
                        // Messages to all devices wait at the access point, so
                        // the time of a direct answer is more exact.
                        let is_better = destination == source || !is_known;
                        if is_better && (is_known || answers.len() < LARGEST_SCAN as usize) {
                            answers.insert(source, at.saturating_duration_since(start));
                        }
                    }
                }
            });
            let result = (|| {
                for _ in 0..PASSES {
                    ask(ALL_NODES)?;
                    self.pause(ANSWER_TIME);
                }
                // macOS must find the hardware address before it sends a direct
                // request. The address table then contains the device.
                let sources: Vec<_> = lock(&answers).keys().copied().collect();
                for source in &sources {
                    ask(*source)?;
                }

                // Some devices ignore only the requests to all devices.
                let mut silent = self.ipv6_only_devices(&table()?);
                let has_answered = |address: &Ipv6Addr| lock(&answers).contains_key(address);
                silent.retain(|(address, _)| !has_answered(address));
                silent.truncate((LARGEST_SCAN as usize).saturating_sub(sources.len()));
                let mut asked = BTreeMap::new();
                for pass in 0..PASSES {
                    if pass > 0 && !silent.is_empty() {
                        self.pause(ANSWER_TIME);
                        silent.retain(|(address, _)| !has_answered(address));
                    }
                    for (address, mac) in &silent {
                        match ask(*address) {
                            Ok(true) => _ = asked.insert(*address, *mac),
                            Ok(false) => {}
                            // The answers of the other devices stay valid.
                            Err(error) => log::info!("a device is not available: {error}"),
                        }
                    }
                }
                Ok::<_, io::Error>(asked)
            })();
            *lock(&deadline) = Some(Instant::now() + ANSWER_TIME);
            result
        })?;
        Ok(Ipv6Answers {
            latencies: answers.into_inner().unwrap_or_else(PoisonError::into_inner),
            asked,
        })
    }

    /// Returns the IPv6 addresses of the devices in `table` without an IPv4
    /// address. The scan asks the other devices over IPv4.
    fn ipv6_only_devices(&self, table: &[Neighbor]) -> Vec<(Ipv6Addr, MacAddress)> {
        let devices = table.iter().filter(|neighbor| {
            neighbor.mac.is_device()
                && self.interface.contains(neighbor.address)
                && !self.interface.is_own_address(neighbor.address)
        });
        let have_ipv4: HashSet<_> = devices
            .clone()
            .filter(|neighbor| neighbor.address.is_ipv4())
            .map(|neighbor| neighbor.mac)
            .collect();
        devices
            .filter(|neighbor| !have_ipv4.contains(&neighbor.mac))
            .filter_map(|neighbor| match neighbor.address {
                IpAddr::V4(_) => None,
                IpAddr::V6(address) => Some((address, neighbor.mac)),
            })
            .collect()
    }

    /// Waits for `duration` or until the user cancels the scan.
    fn pause(&self, duration: Duration) {
        let end = Instant::now() + duration;
        while !self.control.is_canceled() && Instant::now() < end {
            thread::sleep(POLL_INTERVAL.min(end.saturating_duration_since(Instant::now())));
        }
    }

    /// Asks all devices for their Bonjour services.
    fn ask_bonjour(&self, reports: &Reports) -> Result<(), Error> {
        let target = self.endpoints.bonjour;
        let socket = self.group_socket(target)?;
        let announcements = self
            .endpoints
            .reads_announcements
            .then(|| self.announcement_socket(target))
            .transpose()?;
        let end = Instant::now() + BONJOUR_TIME;
        let (sender, messages) = mpsc::sync_channel(MOST_WAITING_MESSAGES);
        let browser = &mut ServiceBrowser::new();
        thread::scope(|scope| {
            for socket in [Some(&socket), announcements.as_ref()]
                .into_iter()
                .flatten()
            {
                let sender = sender.clone();
                scope.spawn(move || {
                    while Instant::now() < end && !self.control.is_canceled() {
                        let deadline = end.min(Instant::now() + POLL_INTERVAL);
                        match receive(socket, deadline) {
                            Ok(Some((source, message))) => {
                                if let Ok(message) = dns::parse(&message) {
                                    // A full queue refuses the message.
                                    _ = sender.try_send((source.ip(), message));
                                }
                            }
                            Ok(None) => {}
                            Err(error) => {
                                log::warn!("Bonjour answers are not readable: {error}");
                                return;
                            }
                        }
                    }
                });
            }
            drop(sender);

            // The first questions go out twice, because Wi-Fi loses messages to
            // all devices more often than others.
            let mut repeated = Vec::new();
            let mut reported = HashSet::new();
            let mut next_question = Instant::now();
            // The messages end shortly after the time for the answers.
            while !self.control.is_canceled() {
                if Instant::now() >= next_question {
                    let mut questions = browser.take_questions(QUESTIONS_PER_MESSAGE);
                    if questions.is_empty() {
                        questions = std::mem::take(&mut repeated);
                    } else if questions
                        .iter()
                        .all(|question| question.kind == RecordKind::Ptr)
                    {
                        repeated.extend(questions.iter().cloned());
                        repeated.truncate(QUESTIONS_PER_MESSAGE);
                    }
                    if !questions.is_empty() && self.may_send() {
                        socket
                            .send_to(&dns::multicast_query(&questions), &target.into())
                            .map_err(explain_send_error)?;
                    }
                    report_new_hosts(browser, &mut reported, reports);
                    // The comparison of many devices needs time, so the pause
                    // starts after the comparison.
                    next_question = Instant::now() + QUESTION_INTERVAL;
                }
                let timeout = next_question.saturating_duration_since(Instant::now());
                match messages.recv_timeout(timeout) {
                    Ok((source, message)) if self.interface.contains(source) => {
                        browser.receive(source, &message);
                    }
                    Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            report_new_hosts(browser, &mut reported, reports);
            Ok(())
        })
    }

    /// Opens a socket that sends to all devices of the interface in `group`.
    fn group_socket(&self, group: SocketAddr) -> io::Result<Socket> {
        let index = self.interface.index;
        let socket = datagram_socket(Domain::for_address(group), Protocol::UDP, Some(index))?;
        match (group.ip(), self.interface.ipv4.first()) {
            (IpAddr::V4(group), Some(network)) if group.is_multicast() => {
                socket.set_multicast_if_v4(&network.address)?;
            }
            (IpAddr::V6(group), _) if group.is_multicast() => {
                socket.set_multicast_if_v6(index)?;
            }
            _ => {}
        }
        Ok(socket)
    }

    /// Opens a socket that receives the messages to all Bonjour devices. macOS
    /// uses the same port, so the socket must share the port.
    fn announcement_socket(&self, group: SocketAddr) -> io::Result<Socket> {
        let socket = self.group_socket(group)?;
        socket.set_reuse_address(true)?;
        socket.set_reuse_port(true)?;
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, group.port())).into())?;
        if let (IpAddr::V4(group), Some(network)) = (group.ip(), self.interface.ipv4.first()) {
            socket.join_multicast_v4(&group, &network.address)?;
        }
        Ok(socket)
    }

    /// Asks all UPnP devices for the addresses of their descriptions, and reads
    /// the descriptions.
    fn ask_upnp(&self, reports: &Reports) -> Result<(), Error> {
        let target = self.endpoints.upnp;
        let socket = self.group_socket(target)?;
        let mut locations: BTreeMap<SocketAddr, Location> = BTreeMap::new();
        for _ in 0..PASSES {
            if !self.may_send() {
                return Ok(());
            }
            socket
                .send_to(&ssdp::search_request(), &target.into())
                .map_err(explain_send_error)?;
            let end = Instant::now() + Duration::from_secs(ssdp::ANSWER_SECONDS);
            while Instant::now() < end && !self.control.is_canceled() {
                let deadline = end.min(Instant::now() + POLL_INTERVAL);
                let Some((source, message)) = receive(&socket, deadline)? else {
                    continue;
                };
                // A device describes only itself. Another address could make this
                // Mac send requests to other servers.
                let location = ssdp::parse_answer(&message)
                    .and_then(|location| Location::parse(&location))
                    .filter(|location| location.server.ip() == source.ip())
                    .filter(|location| self.is_in_range(location.server.ip()));
                if let Some(location) = location
                    && locations.len() < MOST_DESCRIPTIONS
                {
                    locations.entry(location.server).or_insert(location);
                }
            }
        }
        let locations: Vec<_> = locations.into_values().collect();
        for group in locations.chunks(DESCRIPTIONS_AT_ONCE) {
            if self.control.is_canceled() {
                break;
            }
            thread::scope(|scope| {
                let threads: Vec<_> = group
                    .iter()
                    .map(|location| scope.spawn(|| self.read_description(location)))
                    .collect();
                // The first description of a device sets its name, so the reports
                // follow the ports and not the speed of the answers.
                for thread in threads {
                    match thread.join() {
                        Ok(Some(description)) => report(reports, Report::Found(description)),
                        Ok(None) => {}
                        Err(panic) => std::panic::resume_unwind(panic),
                    }
                }
            });
        }
        Ok(())
    }

    /// Returns whether the user chose to contact the device at `address`.
    fn is_in_range(&self, address: IpAddr) -> bool {
        matches!(address, IpAddr::V4(address) if self.range.contains(address))
    }

    fn read_description(&self, location: &Location) -> Option<Observation> {
        if !self.may_send() {
            return None;
        }
        let host = location.server.to_string();
        let page = web::fetch(
            location.server,
            Some(self.interface.index),
            &host,
            &location.path,
            DESCRIPTION_TIMEOUT,
        );
        let description =
            ssdp::parse_description(&String::from_utf8_lossy(&page.ok()?.body)).ok()?;
        Some(Observation::Upnp {
            address: location.server.ip(),
            description,
        })
    }

    /// Asks each device in the range for its Windows name.
    fn ask_netbios(&self, addresses: &[IpAddr], reports: &Reports) {
        let addresses: Vec<_> = addresses
            .iter()
            .filter(|address| self.is_in_range(**address))
            .collect();
        let port = self.endpoints.netbios_port;
        let result = self.ask_each(
            &addresses,
            |index, address| {
                let target = SocketAddr::new(**address, port);
                (netbios::node_status_request(index), target)
            },
            |_, source, message| {
                let status = netbios::parse_node_status(message).ok()?;
                let address = source.ip();
                Some(Observation::NetBios { address, status })
            },
            reports,
        );
        if let Err(error) = result {
            log::info!("the NetBIOS names are not available: {error}");
        }
    }

    /// Asks the name servers of the network for the names of the devices. Each
    /// server gets only the questions that the previous servers could not answer.
    /// `table` returns the address table of macOS.
    fn ask_name_servers(
        &self,
        addresses: &[IpAddr],
        reports: &Reports,
        table: impl Fn() -> io::Result<Vec<Neighbor>>,
    ) {
        let servers = self.interface.dns_servers.iter().copied();
        let servers = servers
            .filter(|server| self.interface.contains(*server) && lookup::is_local_server(*server));
        let table = table().unwrap_or_else(|error| {
            log::info!("the address table is not available: {error}");
            Vec::new()
        });
        let mut addresses = addresses.to_vec();
        // All servers together get at most one question for each address of the
        // largest scan.
        let mut questions = LARGEST_SCAN as usize;
        for server in name_servers_to_ask(servers, &table) {
            addresses.truncate(questions);
            if addresses.is_empty() || self.control.is_canceled() {
                break;
            }
            questions -= addresses.len();
            match self.ask_name_server(server, &addresses, reports) {
                Ok(named) => addresses.retain(|address| !named.contains(address)),
                Err(error) => log::info!("a name server is not available: {error}"),
            }
        }
    }

    /// Asks one name server, and returns the addresses with a name.
    fn ask_name_server(
        &self,
        server: IpAddr,
        addresses: &[IpAddr],
        reports: &Reports,
    ) -> io::Result<HashSet<IpAddr>> {
        let server = socket_address(server, self.endpoints.dns_port, self.interface.index);
        let named = Mutex::new(HashSet::new());
        self.ask_each(
            addresses,
            |index, address| {
                let question = Question {
                    name: Name::reverse(*address),
                    kind: RecordKind::Ptr,
                };
                (dns::query(index, &question), server)
            },
            |addresses, source, message| {
                let message = dns::parse(message).ok()?;
                let address = *addresses.get(usize::from(message.id))?;
                let expected = Name::reverse(address);
                let name = message
                    .records
                    .iter()
                    .filter(|record| source.ip() == server.ip() && record.name.matches(&expected))
                    .find_map(|record| match &record.data {
                        RecordData::Pointer(name) => Some(name.to_string()),
                        _ => None,
                    })?;
                lock(&named).insert(address);
                Some(Observation::ReverseName { address, name })
            },
            reports,
        )?;
        Ok(named.into_inner().unwrap_or_else(PoisonError::into_inner))
    }

    /// Sends a question for each address, and reads the answers. `question`
    /// receives the number of the question.
    fn ask_each<T>(
        &self,
        addresses: &[T],
        question: impl Fn(u16, &T) -> (Vec<u8>, SocketAddr),
        answer: impl Fn(&[T], SocketAddr, &[u8]) -> Option<Observation> + Sync,
        reports: &Reports,
    ) -> io::Result<()>
    where
        T: Sync,
    {
        let Some(first) = addresses.first() else {
            return Ok(());
        };
        let domain = Domain::for_address(question(0, first).1);
        let socket = datagram_socket(domain, Protocol::UDP, Some(self.interface.index))?;
        let deadline = Mutex::new(None);
        thread::scope(|scope| {
            scope.spawn(|| {
                while self.is_waiting(&deadline) {
                    match receive(&socket, Instant::now() + POLL_INTERVAL) {
                        Ok(Some((source, message))) => {
                            if let Some(observation) = answer(addresses, source, &message) {
                                report(reports, Report::Found(observation));
                            }
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            });
            for (index, address) in (0..=u16::MAX).zip(addresses) {
                let (message, target) = question(index, address);
                if !self.may_send() {
                    break;
                }
                // A device can leave during the scan, which causes an error.
                _ = socket.send_to(&message, &target.into());
            }
            *lock(&deadline) = Some(Instant::now() + ANSWER_TIME);
        });
        Ok(())
    }
}

/// Reports the devices that are new or different since the last report.
fn report_new_hosts(
    browser: &ServiceBrowser,
    reported: &mut HashSet<mdns::BonjourHost>,
    reports: &Reports,
) {
    let hosts = browser.hosts();
    for host in hosts.iter().filter(|host| !reported.contains(*host)) {
        report(reports, Report::Found(Observation::Bonjour(host.clone())));
    }
    *reported = hosts.into_iter().collect();
}

/// Returns the addresses whose names the scan looks up.
///
/// The IPv4 addresses come first. No name server knows the link-local addresses
/// of IPv6. A device can announce many invented addresses, so the number has a
/// limit.
fn addresses_to_name(known: &BTreeSet<IpAddr>) -> Vec<IpAddr> {
    let has_name = |address: &&IpAddr| match address {
        IpAddr::V4(_) => true,
        IpAddr::V6(address) => !address.is_unicast_link_local(),
    };
    // The set has the IPv4 addresses before the IPv6 addresses.
    let addresses = known.iter().filter(has_name).copied();
    addresses.take(LARGEST_SCAN as usize).collect()
}

/// Selects the name servers for the questions, in the order of `servers`. A
/// router often announces an IPv4 and an IPv6 address for the same name server,
/// so each device in `table` gets the questions only once.
fn name_servers_to_ask(servers: impl Iterator<Item = IpAddr>, table: &[Neighbor]) -> Vec<IpAddr> {
    let mut macs = HashSet::new();
    servers
        .filter(|server| {
            let entry = table.iter().find(|entry| entry.address == *server);
            entry.is_none_or(|entry| macs.insert(entry.mac))
        })
        .take(MOST_NAME_SERVERS)
        .collect()
}

/// The result of the requests over IPv6.
#[derive(Debug, Default)]
struct Ipv6Answers {
    /// The time until the answer of each address.
    latencies: BTreeMap<Ipv6Addr, Duration>,
    /// The devices of the address table that got a request of their own.
    asked: BTreeMap<Ipv6Addr, MacAddress>,
}

/// Combines the answers over IPv6 with the hardware addresses in `table`, and
/// skips the answers without a hardware address.
fn ipv6_devices(answers: &Ipv6Answers, table: &[Neighbor]) -> Vec<Observation> {
    let devices = table.iter().filter_map(|neighbor| {
        let IpAddr::V6(address) = neighbor.address else {
            return None;
        };
        let latency = *answers.latencies.get(&address)?;
        Some([
            Observation::Neighbor(*neighbor),
            Observation::Echo {
                address: neighbor.address,
                latency,
            },
        ])
    });
    // The entry of a device can disappear from the table after the request.
    let asked = answers.asked.iter().flat_map(|(address, mac)| {
        let (address, mac) = (*address, *mac);
        [
            Observation::Neighbor(Neighbor {
                address: address.into(),
                mac,
            }),
            Observation::AskedOverIpv6(address),
        ]
    });
    devices.flatten().chain(asked).collect()
}

/// Returns whether the error describes one device or a full queue. The scan
/// continues in this case.
fn is_usual_send_error(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EHOSTUNREACH | libc::EHOSTDOWN | libc::ENOBUFS)
    )
}

/// Sends echo requests to many addresses. Tests replace the network.
trait Echo: Sync {
    fn send(&self, address: IpAddr, sequence: u16) -> io::Result<()>;
    /// Returns the source, the number of the request, and the time.
    fn receive(&self, deadline: Instant) -> io::Result<Option<(IpAddr, u16, Instant)>>;
}

impl Echo for EchoSocket {
    fn send(&self, address: IpAddr, sequence: u16) -> io::Result<()> {
        Self::send(self, address, sequence, None)
    }

    fn receive(&self, deadline: Instant) -> io::Result<Option<(IpAddr, u16, Instant)>> {
        let answer = Self::receive(self, deadline)?.filter(|answer| answer.is_reply);
        Ok(answer.map(|answer| (answer.source, answer.sequence, answer.at)))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read as _, Write as _},
        net::{TcpListener, UdpSocket},
        sync::{
            Arc, Condvar,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use vicinity_core::network::Ipv4Network;

    use super::{ws_discovery::tests::probe_matches, *};
    use crate::testing::{ipv6_loopback, loopback};

    /// A network in which some addresses answer. No message leaves the test.
    struct FakeNetwork {
        /// The last parts of the addresses that answer, with the number of the
        /// request that they answer first.
        devices: Vec<(u8, usize)>,
        /// The addresses that answer a request to all devices over IPv6.
        ipv6_devices: Vec<Ipv6Addr>,
        /// The number of the direct request that an IPv6 address answers first.
        /// The other addresses answer the first request.
        late_ipv6_devices: BTreeMap<Ipv6Addr, usize>,
        /// macOS does not send requests to these addresses.
        unreachable: Vec<Ipv6Addr>,
        /// The address that answers the direct requests to all other devices.
        impostor: Option<Ipv6Addr>,
        requests: Mutex<Vec<(IpAddr, Instant)>>,
        answers: Mutex<Vec<(IpAddr, u16, Instant)>>,
        has_answer: Condvar,
        error: Option<i32>,
    }

    impl FakeNetwork {
        fn new(devices: &[(u8, usize)]) -> Self {
            Self {
                devices: devices.to_vec(),
                ipv6_devices: Vec::new(),
                late_ipv6_devices: BTreeMap::new(),
                unreachable: Vec::new(),
                impostor: None,
                requests: Mutex::default(),
                answers: Mutex::default(),
                has_answer: Condvar::new(),
                error: None,
            }
        }

        fn requests_to(&self, last: u8) -> usize {
            self.count_requests([192, 0, 2, last].into())
        }

        fn count_requests(&self, address: IpAddr) -> usize {
            let requests = lock(&self.requests);
            requests
                .iter()
                .filter(|(other, _)| *other == address)
                .count()
        }
    }

    impl Echo for FakeNetwork {
        fn send(&self, address: IpAddr, sequence: u16) -> io::Result<()> {
            lock(&self.requests).push((address, Instant::now()));
            let sources: Vec<IpAddr> = match address {
                IpAddr::V4(address) => {
                    let last = address.octets()[3];
                    let answers = self.devices.contains(&(last, self.requests_to(last)));
                    answers.then_some(address.into()).into_iter().collect()
                }
                IpAddr::V6(ALL_NODES) => {
                    self.ipv6_devices.iter().copied().map(IpAddr::V6).collect()
                }
                IpAddr::V6(target) if self.unreachable.contains(&target) => {
                    return Err(io::Error::from_raw_os_error(libc::EHOSTUNREACH));
                }
                IpAddr::V6(target) => {
                    let first = self.late_ipv6_devices.get(&target).copied().unwrap_or(1);
                    let source = self.impostor.map_or(address, IpAddr::V6);
                    let answers = self.count_requests(address) >= first;
                    answers.then_some(source).into_iter().collect()
                }
            };
            let answers = sources
                .into_iter()
                .map(|source| (source, sequence, Instant::now()));
            lock(&self.answers).extend(answers);
            self.has_answer.notify_all();
            self.error
                .map_or(Ok(()), |error| Err(io::Error::from_raw_os_error(error)))
        }

        fn receive(&self, deadline: Instant) -> io::Result<Option<(IpAddr, u16, Instant)>> {
            let timeout = deadline.saturating_duration_since(Instant::now());
            let (mut answers, _) = self
                .has_answer
                .wait_timeout_while(lock(&self.answers), timeout, |answers| answers.is_empty())
                .unwrap();
            Ok(answers.pop())
        }
    }

    fn documentation_interface() -> Interface {
        let network = Ipv4Network::new(Ipv4Addr::new(192, 0, 2, 5), 24).unwrap();
        Interface {
            // No interface has the number, so the address table is empty.
            index: u16::MAX.into(),
            ipv4: vec![network],
            ..loopback()
        }
    }

    fn sweep(network: &FakeNetwork, last: u8, control: &Control) -> Result<Vec<IpAddr>, Error> {
        sweep_with(network, last, control, KnownAddresses::default())
    }

    fn sweep_with(
        network: &FakeNetwork,
        last: u8,
        control: &Control,
        known: KnownAddresses,
    ) -> Result<Vec<IpAddr>, Error> {
        let interface = documentation_interface();
        let range = ScanRange::new(
            interface.ipv4[0],
            Ipv4Addr::new(192, 0, 2, 1),
            Ipv4Addr::new(192, 0, 2, last),
        )
        .unwrap();
        let scan = Scan {
            interface: &interface,
            range,
            control,
            endpoints: Endpoints::default(),
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let (sender, receiver) = mpsc::channel();
        scan.sweep(network, &sender, &Mutex::new(known))?;
        drop(sender);
        Ok(receiver
            .into_iter()
            .filter_map(|report| match report {
                Report::Found(Observation::Echo { address, .. }) => Some(address),
                _ => None,
            })
            .collect())
    }

    #[test]
    fn asks_each_address_and_repeats_only_silent_addresses() {
        // The device .3 answers the second request only.
        let network = FakeNetwork::new(&[(2, 1), (3, 2)]);
        let mut found = sweep(&network, 6, &Control::default()).unwrap();
        found.sort();
        assert_eq!(found, [[192, 0, 2, 2], [192, 0, 2, 3]].map(IpAddr::from));
        let counts: Vec<_> = (0..=8).map(|last| network.requests_to(last)).collect();
        // The address .5 belongs to this Mac.
        assert_eq!(counts, [0, 2, 1, 2, 2, 0, 2, 0, 0]);
    }

    #[test]
    fn repeats_the_request_for_a_device_that_only_the_address_table_contains() {
        let address = |last: u8| IpAddr::from([192, 0, 2, last]);
        let mut collector = DeviceCollector::default();
        for last in [1, 2, 3] {
            let mac = MacAddress::new([0x00, 0x03, 0x93, 0, 0, last]);
            let address = address(last);
            collector.observe(Observation::Neighbor(Neighbor { address, mac }));
        }
        // The device .2 answered with another method.
        collector.observe(Observation::NetBios {
            address: address(2),
            status: netbios::NodeStatus {
                name: "STUDIO".into(),
                group: None,
                mac: None,
                is_file_server: false,
            },
        });
        let mut known = KnownAddresses::default();
        collector
            .devices()
            .iter()
            .for_each(|device| known.add(device));

        // The first request to the device .1 is lost.
        let network = FakeNetwork::new(&[(1, 2)]);
        let found = sweep_with(&network, 4, &Control::default(), known).unwrap();
        assert_eq!(found, [address(1)]);
        let counts = [1, 2, 3, 4].map(|last| network.requests_to(last));
        assert_eq!(counts, [2, 1, 2, 2]);
    }

    #[test]
    fn a_gentle_scan_waits_longer() {
        let pacer = Pacer::new(ScanPace::Gentle.messages_per_second());
        let start = Instant::now();
        for _ in 0..4 {
            pacer.wait();
        }
        // The first message leaves at once.
        assert!(start.elapsed() >= Duration::from_millis(60));
    }

    #[test]
    fn limits_the_number_of_messages() {
        let network = FakeNetwork::new(&[]);
        sweep(&network, 60, &Control::default()).unwrap();
        let requests = lock(&network.requests);
        assert_eq!(requests.len(), 59 * PASSES);
        let start = requests[0].1;
        for (index, (_, time)) in (0..).zip(requests.iter()) {
            let earliest = Duration::from_secs(1) / MESSAGES_PER_SECOND * index;
            // The first message can leave a moment after its turn.
            let tolerance = Duration::from_millis(10);
            assert!(time.duration_since(start) + tolerance >= earliest);
        }
    }

    #[test]
    fn stops_after_a_cancellation() {
        let control = Control::default();
        control.cancel();
        let network = FakeNetwork::new(&[(1, 1)]);
        assert!(sweep(&network, 200, &control).unwrap().is_empty());
        assert!(lock(&network.requests).is_empty());
    }

    #[test]
    fn ends_with_an_error_if_the_network_is_down() {
        let mut network = FakeNetwork::new(&[]);
        network.error = Some(libc::ENETDOWN);
        let result = sweep(&network, 6, &Control::default());
        assert!(matches!(result, Err(Error::Io(_))));
        network.error = Some(libc::EHOSTDOWN);
        assert!(sweep(&network, 6, &Control::default()).is_ok());
    }

    fn find_over_ipv6(
        interface: &Interface,
        echo: &dyn Echo,
        control: &Control,
    ) -> io::Result<Vec<Ipv6Addr>> {
        let answers = find_with_table(interface, echo, control, &[])?;
        Ok(answers.latencies.into_keys().collect())
    }

    fn find_with_table(
        interface: &Interface,
        echo: &dyn Echo,
        control: &Control,
        table: &[Neighbor],
    ) -> io::Result<Ipv6Answers> {
        let scan = Scan {
            interface,
            range: interface.ipv4[0].default_range(),
            control,
            endpoints: Endpoints::default(),
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        scan.find_over_ipv6(echo, || Ok(table.to_vec()))
    }

    #[test]
    fn asks_each_device_that_answers_over_ipv6() {
        let address = |text: &str| text.parse::<Ipv6Addr>().unwrap();
        let mut network = FakeNetwork::new(&[]);
        // The first address belongs to this Mac, and the last one is outside the
        // local network.
        network.ipv6_devices = ["fe80::9", "fe80::1", "fe80::2", "2001:db8::1"]
            .map(address)
            .to_vec();
        let interface = ipv6_loopback("fe80::9");
        let found = find_over_ipv6(&interface, &network, &Control::default()).unwrap();
        assert_eq!(found, ["fe80::1", "fe80::2"].map(address));
        let requests: Vec<_> = lock(&network.requests)
            .iter()
            .map(|(address, _)| *address)
            .collect();
        let expected = ["ff02::1", "ff02::1", "fe80::1", "fe80::2"];
        assert_eq!(requests, expected.map(|text| IpAddr::V6(address(text))));
    }

    #[test]
    fn asks_the_devices_of_the_address_table_without_an_ipv4_address() {
        let ipv6 = |last: u16| Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, last);
        let mac = |last| MacAddress::new([0x00, 0x03, 0x93, 0, 0, last]);
        let neighbor = |address: IpAddr, last| Neighbor {
            address,
            mac: mac(last),
        };
        let outside: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let table = [
            neighbor(ipv6(1).into(), 1),
            neighbor(ipv6(2).into(), 2),
            neighbor(ipv6(3).into(), 3),
            neighbor(ipv6(4).into(), 4),
            // The scan asks the device over IPv4.
            neighbor(ipv6(5).into(), 5),
            neighbor([127, 0, 0, 5].into(), 5),
            // The address of this Mac, and an address outside the network.
            neighbor(ipv6(9).into(), 9),
            neighbor(outside.into(), 10),
        ];
        // No device answers the request to all devices.
        let mut network = FakeNetwork::new(&[]);
        network.late_ipv6_devices = BTreeMap::from([(ipv6(2), 2), (ipv6(3), usize::MAX)]);
        network.unreachable = vec![ipv6(4)];
        let interface = ipv6_loopback("fe80::9");
        let answers = find_with_table(&interface, &network, &Control::default(), &table).unwrap();
        let found: Vec<_> = answers.latencies.keys().copied().collect();
        assert_eq!(found, [ipv6(1), ipv6(2)]);
        let counts = [1, 2, 3, 4, 5, 9].map(|last| network.count_requests(ipv6(last).into()));
        assert_eq!(counts, [1, 2, 2, 2, 0, 0]);
        assert_eq!(network.count_requests(outside.into()), 0);

        // The entry of the silent device disappeared from the table.
        let mut collector = DeviceCollector::default();
        for observation in ipv6_devices(&answers, &table[..2]) {
            collector.observe(observation);
        }
        let devices = collector.devices();
        let states: Vec<_> = devices
            .iter()
            .map(|device| (device.mac, device.has_answered, device.is_asked_over_ipv6))
            .collect();
        // The scan did not ask the unreachable device.
        assert_eq!(
            states,
            [
                (Some(mac(1)), true, true),
                (Some(mac(2)), true, true),
                (Some(mac(3)), false, true),
            ]
        );
    }

    #[test]
    fn limits_the_requests_to_the_devices_of_the_address_table() {
        let first = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 1, 0).to_bits();
        let table: Vec<_> = (0..2 * u128::from(LARGEST_SCAN))
            .map(|index| Neighbor {
                address: Ipv6Addr::from_bits(first + index).into(),
                mac: MacAddress::new([0x00, 0x03, 0x93, 0, 0, 1]),
            })
            .collect();
        let network = FakeNetwork::new(&[]);
        let interface = ipv6_loopback("fe80::9");
        let answers = find_with_table(&interface, &network, &Control::default(), &table).unwrap();
        assert_eq!(answers.asked.len(), LARGEST_SCAN as usize);
        // The first requests go to all devices.
        let count = lock(&network.requests).len();
        assert_eq!(count, PASSES + LARGEST_SCAN as usize);
    }

    #[test]
    fn ignores_endless_answers_over_ipv6() {
        let mut network = FakeNetwork::new(&[]);
        let addresses = (1..=2 * LARGEST_SCAN).map(|last| 0xfe80_u128 << 112 | u128::from(last));
        network.ipv6_devices = addresses.map(Ipv6Addr::from_bits).collect();
        let interface = ipv6_loopback("fe80::ffff:9");
        let control = Control::default();
        let count = thread::scope(|scope| {
            let result = scope.spawn(|| find_over_ipv6(&interface, &network, &control));
            // The scan does not have to ask all invented devices.
            thread::sleep(ANSWER_TIME * 2);
            control.cancel();
            result.join().unwrap().unwrap().len()
        });
        assert_eq!(count, LARGEST_SCAN as usize);
    }

    #[test]
    fn asks_all_devices_of_the_loopback_interface_over_ipv6() {
        // The loopback interface always has the address fe80::1. This Mac has
        // another address here, so fe80::1 counts as another device.
        let interface = ipv6_loopback("fe80::9");
        let echo = EchoSocket::open(ALL_NODES.into(), Some(interface.index)).unwrap();
        let found = find_over_ipv6(&interface, &echo, &Control::default()).unwrap();
        // The settings of the firewall decide whether this Mac answers. The tests
        // of the socket check the answers with invented messages.
        let device: Ipv6Addr = "fe80::1".parse().unwrap();
        assert!(found.iter().all(|address| *address == device), "{found:?}");
    }

    #[test]
    fn refuses_the_answer_of_another_device_over_ipv6() {
        let address = |text: &str| text.parse::<Ipv6Addr>().unwrap();
        let (device, impostor) = (address("fe80::1"), address("fe80::66"));
        let mut network = FakeNetwork::new(&[]);
        network.impostor = Some(impostor);
        let table = [Neighbor {
            address: device.into(),
            mac: MacAddress::new([0x00, 0x03, 0x93, 0, 0, 1]),
        }];
        let interface = ipv6_loopback("fe80::9");
        let answers = find_with_table(&interface, &network, &Control::default(), &table).unwrap();
        // The device itself gave no answer, so the scan asked it again.
        assert_eq!(network.count_requests(device.into()), PASSES);
        assert_eq!(answers.latencies, BTreeMap::new());
    }

    #[test]
    fn a_canceled_scan_asks_nobody_over_ipv6() {
        let control = Control::default();
        control.cancel();
        let network = FakeNetwork::new(&[]);
        let start = Instant::now();
        let found = find_over_ipv6(&ipv6_loopback("fe80::9"), &network, &control);
        assert!(found.unwrap().is_empty());
        assert!(start.elapsed() < ANSWER_TIME);
        assert!(lock(&network.requests).is_empty());
    }

    #[test]
    fn joins_ipv6_addresses_by_the_hardware_address() {
        let mac = |last| MacAddress::new([0x00, 0x03, 0x93, 0, 0, last]);
        let ipv6 = |last: u16| Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, last);
        let ipv4 = IpAddr::from([192, 0, 2, 8]);
        let neighbor = |address, last| Neighbor {
            address,
            mac: mac(last),
        };
        let table = [
            neighbor(ipv4, 1),
            neighbor(ipv6(1).into(), 1),
            neighbor(ipv6(2).into(), 2),
            neighbor(ipv6(4).into(), 4),
        ];
        // The table does not contain the hardware address of the third device.
        let latencies = [1, 2, 3].map(|last| (ipv6(last), Duration::from_millis(last.into())));
        let answers = Ipv6Answers {
            latencies: latencies.into(),
            asked: BTreeMap::new(),
        };
        let mut collector = DeviceCollector::default();
        collector.observe(Observation::Neighbor(table[0]));
        for observation in ipv6_devices(&answers, &table) {
            collector.observe(observation);
        }
        let devices = collector.devices();
        let found: Vec<_> = devices
            .iter()
            .map(|device| (device.addresses.clone(), device.mac, device.latency))
            .collect();
        let time = |milliseconds| Some(Duration::from_millis(milliseconds));
        assert_eq!(
            found,
            [
                (vec![ipv4, ipv6(1).into()], Some(mac(1)), time(1)),
                (vec![ipv6(2).into()], Some(mac(2)), time(2)),
            ]
        );
    }

    /// Answers the questions of a scan on the loopback interface.
    struct FakeDevice {
        endpoints: Endpoints,
        dns_server: IpAddr,
    }

    fn serve(answer: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + 'static) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        thread::spawn(move || {
            let mut buffer = [0; 2048];
            while let Ok((length, client)) = socket.recv_from(&mut buffer) {
                if let Some(answer) = answer(&buffer[..length]) {
                    socket.send_to(&answer, client).unwrap();
                }
            }
        });
        address
    }

    fn encode_name(name: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for label in name.split('.') {
            bytes.push(u8::try_from(label.len()).unwrap());
            bytes.extend(label.bytes());
        }
        bytes.push(0);
        bytes
    }

    fn encode_record(name: &str, kind: RecordKind, data: &[u8]) -> Vec<u8> {
        let length = u16::try_from(data.len()).unwrap();
        [
            encode_name(name),
            (kind as u16).to_be_bytes().to_vec(),
            vec![0, 1, 0, 0, 0, 60],
            length.to_be_bytes().to_vec(),
            data.to_vec(),
        ]
        .concat()
    }

    fn encode_answer(id: [u8; 2], records: &[Vec<u8>]) -> Vec<u8> {
        let count = u8::try_from(records.len()).unwrap();
        let header = [id[0], id[1], 0x84, 0, 0, 0, 0, count, 0, 0, 0, 0];
        [header.to_vec(), records.concat()].concat()
    }

    fn contains(message: &[u8], text: &str) -> bool {
        message
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    }

    impl FakeDevice {
        fn start() -> Self {
            const INSTANCE: &str = "Office._scanner._tcp.local";
            let bonjour = serve(|question| {
                let records = if contains(question, "_services") {
                    let kind = encode_name("_scanner._tcp.local");
                    let all = "_services._dns-sd._udp.local";
                    vec![encode_record(all, RecordKind::Ptr, &kind)]
                } else if contains(question, "Office") {
                    let service = [vec![0, 0, 0, 0, 0, 80], encode_name("PRN1.local")].concat();
                    vec![encode_record(INSTANCE, RecordKind::Srv, &service)]
                } else if contains(question, "_scanner") {
                    let instance = encode_name(INSTANCE);
                    vec![encode_record(
                        "_scanner._tcp.local",
                        RecordKind::Ptr,
                        &instance,
                    )]
                } else {
                    return None;
                };
                Some(encode_answer([0, 0], &records))
            });

            let description = TcpListener::bind("127.0.0.1:0").unwrap();
            let location = description.local_addr().unwrap();
            thread::spawn(move || {
                for stream in description.incoming() {
                    let mut stream = stream.unwrap();
                    _ = stream.read(&mut [0; 1024]).unwrap();
                    let body = "<root><device><friendlyName>Scanner</friendlyName>\
                        <modelName>S-100</modelName></device></root>";
                    write!(stream, "HTTP/1.1 200 OK\r\n\r\n{body}").unwrap();
                }
            });
            let upnp = serve(move |request| {
                assert!(request.starts_with(b"M-SEARCH"));
                let answer =
                    format!("HTTP/1.1 200 OK\r\nLOCATION: http://{location}/d.xml\r\n\r\n");
                Some(answer.into_bytes())
            });

            let netbios = serve(|request| {
                let mut answer = request.to_vec();
                answer[2] = 0x84;
                answer.extend([0; 6]);
                answer.push(1);
                answer.extend(b"PRN1-WINDOWS   \0\x04\0");
                Some(answer)
            });
            let dns = serve(|question| {
                let name = encode_name("printer.example.com");
                let host = "9.0.0.127.in-addr.arpa";
                let record = encode_record(host, RecordKind::Ptr, &name);
                Some(encode_answer([question[0], question[1]], &[record]))
            });
            let ws_discovery = serve(|_| {
                let types = "wsdp:Device pub:Computer";
                Some(probe_matches(&[("urn:uuid:1", types, "")]))
            });
            Self {
                endpoints: Endpoints {
                    bonjour,
                    upnp,
                    ws_discovery,
                    ws_discovery_ipv6: ws_discovery,
                    netbios_port: netbios.port(),
                    dns_port: dns.port(),
                    reads_announcements: false,
                },
                dns_server: dns.ip(),
            }
        }
    }

    #[test]
    fn combines_the_answers_of_all_protocols() {
        let device = FakeDevice::start();
        // This Mac has another address, so 127.0.0.1 counts as another device.
        let mut interface = loopback();
        interface.ipv4[0].address = Ipv4Addr::new(127, 0, 0, 9);
        interface.dns_servers = vec![device.dns_server];
        let range = ScanRange::new(
            interface.ipv4[0],
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(127, 0, 0, 3),
        )
        .unwrap();
        let mut reports = Vec::new();
        let result = Scan {
            interface: &interface,
            range,
            control: &Control::default(),
            endpoints: device.endpoints,
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        }
        .run(|progress| reports.push(progress))
        .unwrap();

        let found = result
            .devices
            .iter()
            .find(|device| device.addresses.contains(&Ipv4Addr::LOCALHOST.into()))
            .unwrap();
        assert_eq!(found.name.as_deref(), Some("Scanner"));
        assert_eq!(found.model.as_deref(), Some("S-100"));
        assert_eq!(found.host_name.as_deref(), Some("PRN1"));
        assert_eq!(found.services.len(), 1);
        assert_eq!(found.services[0].port, Some(80));
        assert_eq!(found.ws_discovery_types, [wsd::DeviceType::Computer]);
        assert_eq!(result.coverage, Coverage::Part(range));
        assert!(
            reports
                .windows(2)
                .all(|pair| pair[0].fraction <= pair[1].fraction)
        );
        assert_eq!(reports.last().unwrap().devices, result.devices);
    }

    #[test]
    fn asks_known_devices_for_their_names() {
        let device = FakeDevice::start();
        let mut interface = loopback();
        interface.dns_servers = vec![device.dns_server];
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &Control::default(),
            endpoints: device.endpoints,
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let (sender, receiver) = mpsc::channel();
        scan.ask_netbios(&[Ipv4Addr::LOCALHOST.into()], &sender);
        let addresses = [Ipv4Addr::new(127, 0, 0, 9).into()];
        scan.ask_name_servers(&addresses, &sender, || Ok(Vec::new()));
        drop(sender);
        let names: Vec<_> = receiver
            .into_iter()
            .map(|report| match report {
                Report::Found(Observation::NetBios { status, .. }) => status.name,
                Report::Found(Observation::ReverseName { name, .. }) => name,
                _ => panic!("an unexpected report"),
            })
            .collect();
        assert_eq!(names, ["PRN1-WINDOWS", "printer.example.com"]);
    }

    /// The names that a name server knows, with the last part of the address.
    type Names = &'static [(u8, &'static str)];

    /// Starts one name server at `127.0.0.1` and one at `::1`. Both use the same
    /// port, as all name servers do. Returns the port, and counts the questions.
    fn start_name_servers(names: [Names; 2]) -> (u16, [Arc<AtomicUsize>; 2]) {
        let sockets = loop {
            let first = UdpSocket::bind("127.0.0.1:0").unwrap();
            let port = first.local_addr().unwrap().port();
            // Another program can use the port.
            if let Ok(second) = UdpSocket::bind(("::1", port)) {
                break [first, second];
            }
        };
        let port = sockets[0].local_addr().unwrap().port();
        let counts = [(); 2].map(|()| Arc::new(AtomicUsize::new(0)));
        for ((socket, names), count) in sockets.into_iter().zip(names).zip(&counts) {
            let count = Arc::clone(count);
            thread::spawn(move || {
                let mut buffer = [0; 2048];
                while let Ok((length, client)) = socket.recv_from(&mut buffer) {
                    count.fetch_add(1, Ordering::Relaxed);
                    let question = &buffer[..length];
                    let records: Vec<_> = names
                        .iter()
                        .map(|(last, name)| (format!("{last}.0.0.127.in-addr.arpa"), name))
                        .filter(|(host, _)| {
                            let host = encode_name(host);
                            question.windows(host.len()).any(|part| part == host)
                        })
                        .map(|(host, name)| {
                            encode_record(&host, RecordKind::Ptr, &encode_name(name))
                        })
                        .collect();
                    let answer = encode_answer([question[0], question[1]], &records);
                    socket.send_to(&answer, client).unwrap();
                }
            });
        }
        (port, counts)
    }

    /// Asks both name servers for the names of 127.0.0.7 to 127.0.0.9. Returns
    /// the names, and the number of questions to each server.
    fn ask_name_servers(names: [Names; 2], table: &[Neighbor]) -> (Vec<String>, [usize; 2]) {
        let addresses = [7, 8, 9].map(|last| Ipv4Addr::new(127, 0, 0, last).into());
        ask_name_servers_for(&addresses, names, table)
    }

    fn ask_name_servers_for(
        addresses: &[IpAddr],
        names: [Names; 2],
        table: &[Neighbor],
    ) -> (Vec<String>, [usize; 2]) {
        let (port, counts) = start_name_servers(names);
        let mut interface = ipv6_loopback("::9");
        interface.dns_servers = vec![
            // Nobody answers at the address of a public server.
            Ipv4Addr::new(192, 0, 2, 53).into(),
            Ipv4Addr::LOCALHOST.into(),
            Ipv6Addr::LOCALHOST.into(),
        ];
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &Control::default(),
            endpoints: Endpoints {
                dns_port: port,
                ..Endpoints::default()
            },
            pacer: Pacer::new(MESSAGES_PER_SECOND * 10),
        };
        let (sender, receiver) = mpsc::channel();
        scan.ask_name_servers(addresses, &sender, || Ok(table.to_vec()));
        drop(sender);
        let names = receiver.into_iter().map(|report| match report {
            Report::Found(Observation::ReverseName { address, name }) => {
                format!("{address} {name}")
            }
            _ => panic!("an unexpected report"),
        });
        let names = names.collect();
        (names, counts.map(|count| count.load(Ordering::Relaxed)))
    }

    #[test]
    fn asks_the_next_name_server_only_for_the_missing_names() {
        let own: Names = &[(9, "printer.example.com")];
        let router: Names = &[(8, "laptop.example.com"), (9, "dhcp-9.example.com")];
        let (names, questions) = ask_name_servers([own, router], &[]);
        assert_eq!(
            names,
            [
                "127.0.0.9 printer.example.com",
                "127.0.0.8 laptop.example.com"
            ]
        );
        assert_eq!(questions, [3, 2]);

        // A server that knows all names is enough.
        let all: Names = &[(7, "a.example"), (8, "b.example"), (9, "c.example")];
        let (names, questions) = ask_name_servers([all, router], &[]);
        assert_eq!(names.len(), 3);
        assert_eq!(questions, [3, 0]);
    }

    #[test]
    fn asks_a_name_server_with_two_addresses_once() {
        let neighbor = |address, last| Neighbor {
            address,
            mac: MacAddress::new([0x00, 0x03, 0x93, 0, 0, last]),
        };
        let table = |last| {
            [
                neighbor(Ipv4Addr::LOCALHOST.into(), 1),
                neighbor(Ipv6Addr::LOCALHOST.into(), last),
            ]
        };
        assert_eq!(ask_name_servers([&[], &[]], &table(1)).1, [3, 0]);
        assert_eq!(ask_name_servers([&[], &[]], &table(2)).1, [3, 3]);
    }

    #[test]
    fn limits_the_questions_to_all_name_servers_together() {
        let first = Ipv4Addr::new(127, 1, 0, 0).to_bits();
        let addresses: Vec<_> = (first..first + LARGEST_SCAN - 2)
            .map(|address| Ipv4Addr::from_bits(address).into())
            .collect();
        let (_, questions) = ask_name_servers_for(&addresses, [&[], &[]], &[]);
        assert_eq!(questions, [addresses.len(), 2]);
    }

    #[test]
    fn limits_the_number_of_name_servers() {
        let server = |last| IpAddr::from([127, 0, 0, last]);
        let servers: Vec<_> = (1..=9).map(server).collect();
        let selected = name_servers_to_ask(servers.iter().copied(), &[]);
        assert_eq!(selected, servers[..MOST_NAME_SERVERS]);
    }

    /// Sends endless answers with invented devices to the first client.
    fn flood(control: &Control) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        let control = control.clone();
        thread::spawn(move || {
            let (_, client) = socket.recv_from(&mut [0; 2048]).unwrap();
            for index in 0_usize.. {
                if control.is_canceled() {
                    break;
                }
                let host = encode_name(&format!("host{index}.local"));
                let service = [vec![0, 0, 0, 0, 0, 80], host.clone()].concat();
                let name = format!("Office{index}._http._tcp.local");
                let record = encode_record(&name, RecordKind::Srv, &service);
                // A full queue refuses the message.
                _ = socket.send_to(&encode_answer([0, 0], &[record]), client);
            }
        });
        address
    }

    #[test]
    fn a_flood_of_answers_does_not_extend_a_scan() {
        let interface = loopback();
        for cancels in [true, false] {
            let (control, end_of_flood) = (Control::default(), Control::default());
            let mut endpoints = FakeDevice::start().endpoints;
            endpoints.bonjour = flood(&end_of_flood);
            let scan = Scan {
                interface: &interface,
                range: interface.ipv4[0].default_range(),
                control: &control,
                endpoints,
                pacer: Pacer::new(MESSAGES_PER_SECOND),
            };
            let (sender, receiver) = mpsc::channel();
            let limit = thread::scope(|scope| {
                let start = Instant::now();
                let bonjour = scope.spawn(|| scan.ask_bonjour(&sender));
                let limit = if cancels {
                    thread::sleep(Duration::from_secs(1));
                    control.cancel();
                    start.elapsed()
                } else {
                    BONJOUR_TIME
                };
                bonjour.join().unwrap().unwrap();
                assert!(start.elapsed() < limit + Duration::from_secs(1));
                limit
            });
            assert!(limit <= BONJOUR_TIME);
            end_of_flood.cancel();
            drop(sender);
            assert!(receiver.into_iter().count() > 0);
        }
    }

    #[test]
    fn reports_the_upnp_descriptions_of_a_device_in_a_fixed_order() {
        // The device at the lower port needs more time for its answer.
        let mut servers = [(); 2].map(|()| TcpListener::bind("127.0.0.1:0").unwrap());
        servers.sort_by_key(|server| server.local_addr().unwrap());
        let locations = servers
            .each_ref()
            .map(|server| server.local_addr().unwrap());
        let answers = [("First", POLL_INTERVAL * 3), ("Second", Duration::ZERO)];
        for (server, (name, delay)) in servers.into_iter().zip(answers) {
            thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                _ = stream.read(&mut [0; 1024]).unwrap();
                thread::sleep(delay);
                let body =
                    format!("<root><device><friendlyName>{name}</friendlyName></device></root>");
                write!(stream, "HTTP/1.1 200 OK\r\n\r\n{body}").unwrap();
            });
        }
        let searches = AtomicUsize::new(0);
        let mut endpoints = FakeDevice::start().endpoints;
        endpoints.upnp = serve(move |_| {
            let location = locations[searches.fetch_add(1, Ordering::Relaxed) % 2];
            Some(format!("HTTP/1.1 200 OK\r\nLOCATION: http://{location}/\r\n\r\n").into_bytes())
        });
        let interface = loopback();
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &Control::default(),
            endpoints,
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let (sender, receiver) = mpsc::channel();
        scan.ask_upnp(&sender).unwrap();
        drop(sender);
        let names: Vec<_> = receiver
            .into_iter()
            .map(|report| match report {
                Report::Found(Observation::Upnp { description, .. }) => description.name.unwrap(),
                _ => panic!("an unexpected report"),
            })
            .collect();
        assert_eq!(names, ["First", "Second"]);
    }

    #[test]
    fn reads_a_description_only_through_the_interface_of_the_scan() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let location = format!("http://{}/", server.local_addr().unwrap());
        let location = Location::parse(&location).unwrap();
        thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                _ = stream.read(&mut [0; 1024]).unwrap();
                write!(stream, "HTTP/1.1 200 OK\r\n\r\n<root><device/></root>").unwrap();
            }
        });
        let read = |index| {
            let interface = Interface {
                index,
                ..loopback()
            };
            let scan = Scan {
                interface: &interface,
                range: interface.ipv4[0].default_range(),
                control: &Control::default(),
                endpoints: Endpoints::default(),
                pacer: Pacer::new(MESSAGES_PER_SECOND),
            };
            scan.read_description(&location).is_some()
        };
        assert!(read(loopback().index));
        // No interface has the number, so macOS sends nothing.
        assert!(!read(u32::MAX));
    }

    #[test]
    fn contacts_only_the_devices_in_the_range() {
        let device = FakeDevice::start();
        let interface = loopback();
        let network = interface.ipv4[0];
        let reports = |first: u8| {
            let range = ScanRange::new(
                network,
                Ipv4Addr::new(127, 0, 0, first),
                Ipv4Addr::new(127, 0, 0, 3),
            );
            let scan = Scan {
                interface: &interface,
                range: range.unwrap(),
                control: &Control::default(),
                endpoints: device.endpoints,
                pacer: Pacer::new(MESSAGES_PER_SECOND),
            };
            let (sender, receiver) = mpsc::channel();
            // The device .1 answers all questions.
            scan.ask_netbios(&[Ipv4Addr::LOCALHOST.into()], &sender);
            scan.ask_upnp(&sender).unwrap();
            scan.ask_ws_discovery(&sender, || Ok(Vec::new())).unwrap();
            drop(sender);
            receiver.into_iter().count()
        };
        assert_eq!(reports(1), 3);
        assert_eq!(reports(2), 0);
    }

    #[test]
    fn sends_nothing_after_a_cancellation() {
        let control = Control::default();
        let requests = Arc::new(AtomicUsize::new(0));
        let mut endpoints = FakeDevice::start().endpoints;
        endpoints.upnp = serve({
            let (control, requests) = (control.clone(), Arc::clone(&requests));
            move |_| {
                requests.fetch_add(1, Ordering::Relaxed);
                control.cancel();
                None
            }
        });
        let interface = loopback();
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &control,
            endpoints,
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let (sender, receiver) = mpsc::channel();
        scan.ask_upnp(&sender).unwrap();
        // The server counts the messages on another thread.
        thread::sleep(POLL_INTERVAL);
        assert_eq!(requests.load(Ordering::Relaxed), 1);

        let start = Instant::now();
        scan.ask_netbios(&[Ipv4Addr::LOCALHOST.into()], &sender);
        assert!(start.elapsed() < ANSWER_TIME);
        drop(sender);
        assert_eq!(receiver.into_iter().count(), 0);
    }

    #[test]
    fn limits_the_questions_for_names() {
        let link_local: Ipv6Addr = "fe80::1".parse().unwrap();
        let mut known: BTreeSet<IpAddr> = (0..2 * u128::from(LARGEST_SCAN))
            .map(|index| Ipv6Addr::from_bits(link_local.to_bits() + index).into())
            .collect();
        let global: IpAddr = "2001:db8::7".parse().unwrap();
        let device: IpAddr = [192, 0, 2, 7].into();
        known.extend([global, device]);
        assert_eq!(addresses_to_name(&known), [device, global]);

        let global: Ipv6Addr = "2001:db8::".parse().unwrap();
        known.extend(
            (0..2 * u128::from(LARGEST_SCAN))
                .map(|index| IpAddr::from(Ipv6Addr::from_bits(global.to_bits() + index))),
        );
        let addresses = addresses_to_name(&known);
        assert_eq!(addresses.len(), LARGEST_SCAN as usize);
        assert_eq!(addresses[0], device);
    }

    #[test]
    fn receives_the_messages_to_all_devices() {
        let interface = loopback();
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &Control::default(),
            endpoints: Endpoints::default(),
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        // macOS also uses the port of Bonjour, so the port must be shared.
        scan.announcement_socket(mdns::GROUP).unwrap();

        // The messages of the test use a free port on the loopback interface.
        let free = UdpSocket::bind("127.0.0.1:0").unwrap();
        let group = SocketAddr::new(mdns::GROUP.ip(), free.local_addr().unwrap().port());
        drop(free);
        let receiver = scan.announcement_socket(group).unwrap();
        let sender = scan.group_socket(group).unwrap();
        sender.send_to(b"hello", &group.into()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        let (_, message) = receive(&receiver, deadline).unwrap().unwrap();
        assert_eq!(message, b"hello");
    }

    #[test]
    fn refuses_ranges_outside_the_network() {
        let other = Ipv4Network::new(Ipv4Addr::new(192, 0, 2, 1), 24).unwrap();
        let result = scan(
            &loopback(),
            other.default_range(),
            &Control::default(),
            |_| panic!("the function must not send anything"),
        );
        assert!(matches!(result, Err(Error::NotLocal)));
        let mut interface = loopback();
        interface.ipv4.clear();
        let result = scan(
            &interface,
            other.default_range(),
            &Control::default(),
            |_| {},
        );
        assert!(matches!(result, Err(Error::NotConnected(_))));
    }

    #[test]
    fn ignores_addresses_outside_the_network() {
        let interface = documentation_interface();
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &Control::default(),
            endpoints: Endpoints::default(),
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let host = |addresses: &[[u8; 4]]| {
            Observation::Bonjour(mdns::BonjourHost {
                addresses: addresses.iter().copied().map(IpAddr::from).collect(),
                ..mdns::BonjourHost::default()
            })
        };
        assert_eq!(
            scan.keep_local(host(&[[192, 0, 2, 9], [172, 17, 0, 1]])),
            Some(host(&[[192, 0, 2, 9]]))
        );
        assert_eq!(scan.keep_local(host(&[[172, 17, 0, 1]])), None);
    }
}
