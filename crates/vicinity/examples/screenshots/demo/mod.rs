//! An invented network for the pictures and the tests.
//!
//! Nothing in this module reads this Mac or sends data to a network.
#![allow(
    dead_code,
    unused_imports,
    reason = "the tests and the pictures need different parts"
)]

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use futures_channel::{mpsc, oneshot};
use jiff::{SignedDuration, Timestamp, ToSpan as _};
use vicinity::engine::{Engine, Location, Measuring, Radio, ScanRequest, SpeedTesting};
use vicinity_core::{
    MacAddress,
    channel::{Band, Channel, ChannelWidth},
    device::Device,
    diagnosis::{LocalNetworkAccess, Measurements, Portal, Signal, Stage, Target, diagnose},
    identification::{Certificate, Identification, Note, WebPage},
    interfaces::InterfaceReading,
    inventory::{Coverage, NetworkId},
    network::{Interface, InterfaceKind, Ipv4Network, Ipv6Network, NetworkConfiguration},
    port_pace::SILENT_PORTS,
    ports::Port,
    speed::Speed,
    statistics::Samples,
    wifi::{Security, Standard, WifiConnection, WifiNetwork},
};
use vicinity_macos::{
    Control, Error, PortEvent, ScanProgress, ScanResult, SelectedDevice,
    location::LocationAccess,
    monitor::{MonitorOptions, Path, Snapshot},
    wifi::WifiState,
};

mod crowd;
mod devices;
mod interfaces;

pub use crowd::{crowd_of_devices, crowd_of_networks};
pub use devices::{devices, file_server, inventory, new_devices, present_devices};
pub use interfaces::{interface_configuration, interface_reading, problem_reading};

/// The time that the monitor covers with one result in each second.
const WINDOW: usize = 60;
/// The number of rounds before the picture, which are 12 minutes.
const ROUNDS: usize = 720;

pub const ROUTER: MacAddress = MacAddress::new([0x24, 0x5A, 0x4C, 0x10, 0x20, 0x30]);

/// Returns the time of the pictures. Relative times such as "3 h ago" need the
/// current time.
pub fn now() -> Timestamp {
    Timestamp::now()
}

pub fn network_id() -> NetworkId {
    NetworkId::Router(ROUTER)
}

pub fn interface() -> Interface {
    Interface {
        name: "en0".into(),
        display_name: "Wi-Fi".into(),
        index: 9,
        kind: InterfaceKind::WiFi,
        mac: Some(MacAddress::new([0x3C, 0x22, 0xFB, 0x01, 0x02, 0x03])),
        ipv4: vec![Ipv4Network {
            address: Ipv4Addr::new(192, 168, 4, 23),
            prefix: 24,
        }],
        ipv6: vec![Ipv6Network {
            address: Ipv6Addr::new(0x2001, 0xdb8, 4, 0, 0, 0, 0, 0x23),
            prefix: 64,
        }],
        router: Some(Ipv4Addr::new(192, 168, 4, 1)),
        ipv6_router: None,
        dns_servers: vec![[192, 168, 4, 1].into()],
    }
}

/// Returns an interface with a cable in a large network.
pub fn office_interface() -> Interface {
    Interface {
        name: "en7".into(),
        display_name: "USB 10/100/1000 LAN".into(),
        index: 14,
        kind: InterfaceKind::Ethernet,
        ipv4: vec![Ipv4Network {
            address: Ipv4Addr::new(10, 20, 9, 40),
            prefix: 20,
        }],
        ipv6: Vec::new(),
        router: Some(Ipv4Addr::new(10, 20, 0, 1)),
        ..interface()
    }
}

pub fn configuration_of(interface: Interface) -> NetworkConfiguration {
    NetworkConfiguration {
        default_interface: Some(interface.name.clone()),
        interfaces: vec![interface],
        dns_servers: vec![[192, 168, 4, 1].into(), [1, 1, 1, 1].into()],
    }
}

pub fn wifi() -> WifiConnection {
    WifiConnection {
        ssid: Some("Hinoki".into()),
        bssid: Some(MacAddress::new([0x24, 0x5A, 0x4C, 0x10, 0x20, 0x31])),
        channel: Some(Channel::new(Band::Ghz5, 36, ChannelWidth::Mhz80)),
        standard: Some(Standard::Ax),
        security: Security::Wpa2Wpa3,
        rssi: -54,
        noise: Some(-93),
        rate: Some(864.),
    }
}

/// What the invented connection suffers from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Story {
    Good,
    /// The provider loses data since four minutes.
    ProviderLoss,
    /// A weak signal disturbs everything behind it.
    WeakSignal,
    /// The router does not answer any more.
    RouterDown,
    /// macOS does not let the app reach the router.
    Denied,
    /// A cable and a VPN.
    Office,
    /// Nothing is connected.
    Offline,
    /// Several interfaces have a connection.
    Interfaces,
}

/// A destination of the measurements.
struct Destination {
    stage: Stage,
    address: IpAddr,
    /// The usual time in milliseconds.
    time: f64,
    samples: Samples,
}

/// Creates the same numbers in each run.
struct Numbers(u64);

impl Numbers {
    /// Returns a number from 0 to 1.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 10_000) as f64 / 10_000.
    }
}

/// Returns the snapshots of the latest minutes. The last one is the newest.
pub fn snapshots(story: Story) -> Vec<(Timestamp, Snapshot)> {
    let mut numbers = Numbers(0x5669_6369_6E69_7479);
    let destination = |stage, address: [u8; 4], time| Destination {
        stage,
        address: address.into(),
        time,
        samples: Samples::new(WINDOW),
    };
    let mut destinations = vec![
        destination(Stage::Router, [192, 168, 4, 1], 3.1),
        destination(Stage::NameResolution, [192, 168, 4, 1], 9.),
        destination(Stage::NameResolution, [1, 1, 1, 1], 14.),
        destination(Stage::Provider, [100, 64, 0, 1], 8.2),
        destination(Stage::Internet, [1, 1, 1, 1], 12.4),
        destination(Stage::Internet, [8, 8, 8, 8], 15.8),
    ];
    if story == Story::Offline {
        destinations.clear();
    }
    let start = now() - SignedDuration::from_secs(ROUNDS as i64 - 1);
    (0..ROUNDS)
        .map(|round| {
            let minutes_left = (ROUNDS - round) as f64 / 60.;
            for destination in &mut destinations {
                let is_name_server = destination.stage == Stage::NameResolution;
                if is_name_server && !round.is_multiple_of(2) {
                    continue;
                }
                let loss = loss(story, destination.stage, minutes_left);
                let extra = numbers.next().powi(6) * destination.time * 2.5;
                let slowness = if loss > 0.05 { 2.4 } else { 1. };
                let time = destination.time * (0.85 + 0.3 * numbers.next()) * slowness + extra;
                let is_lost = numbers.next() < loss;
                let time = Duration::from_secs_f64(time / 1_000.);
                destination.samples.push((!is_lost).then_some(time));
            }
            let rssi = match story {
                Story::WeakSignal => -79 + (numbers.next() * 5.) as i32,
                _ => -56 + (numbers.next() * 4.) as i32,
            };
            let at = start + (round as i64).seconds();
            (at, create_snapshot(story, rssi, &destinations))
        })
        .collect()
}

/// Returns the share of lost requests at a time before the picture.
fn loss(story: Story, stage: Stage, minutes_left: f64) -> f64 {
    match story {
        Story::ProviderLoss if stage >= Stage::Provider && minutes_left < 4. => 0.24,
        Story::ProviderLoss if stage == Stage::NameResolution && minutes_left < 4. => 0.02,
        Story::WeakSignal => 0.18,
        Story::RouterDown if minutes_left < 2. => 1.,
        Story::Denied if stage == Stage::Router => 1.,
        _ => 0.,
    }
}

fn create_snapshot(story: Story, rssi: i32, destinations: &[Destination]) -> Snapshot {
    let (interface, has_wifi) = match story {
        Story::Office => (Some(office_interface()), false),
        Story::Offline => (None, false),
        _ => (Some(interface()), true),
    };
    let mut configuration = interface.map(configuration_of).unwrap_or_default();
    if story == Story::Interfaces {
        configuration = interface_configuration();
    }
    if story == Story::Office {
        configuration.interfaces.push(Interface {
            name: "utun4".into(),
            display_name: "VPN".into(),
            index: 20,
            kind: InterfaceKind::Vpn,
            ..office_interface()
        });
    }
    let wifi = has_wifi.then(|| WifiConnection {
        rssi,
        rate: Some(if story == Story::WeakSignal {
            58.
        } else {
            864.
        }),
        ..wifi()
    });
    let local = configuration.local().cloned();
    let targets = |stage| -> Vec<Target> {
        let of_stage = destinations.iter().filter(|other| other.stage == stage);
        of_stage
            .map(|destination| Target {
                address: destination.address,
                is_local: local
                    .as_ref()
                    .is_some_and(|interface| interface.contains(destination.address)),
                statistics: destination.samples.statistics(),
            })
            .collect()
    };
    let first = |stage| {
        targets(stage)
            .into_iter()
            .next()
            .map(|target| target.statistics)
    };
    let measurements = Measurements {
        is_connected: story != Story::Offline,
        signal: wifi.as_ref().map(|wifi| Signal {
            rssi: wifi.rssi,
            noise: wifi.noise,
            rate: wifi.rate,
        }),
        local_network: if story == Story::Denied {
            LocalNetworkAccess::Denied
        } else {
            LocalNetworkAccess::Allowed
        },
        router: first(Stage::Router),
        name_servers: targets(Stage::NameResolution),
        provider: first(Stage::Provider),
        internet: targets(Stage::Internet),
        internet_ipv6: Vec::new(),
        portal: match story {
            Story::RouterDown | Story::Offline => Portal::Unreachable,
            _ => Portal::Open,
        },
        vpn: None,
        conflicts: Vec::new(),
    };
    Snapshot {
        configuration,
        wifi,
        diagnosis: diagnose(&measurements),
        measurements,
        paths: destinations
            .iter()
            .map(|destination| Path {
                stage: destination.stage,
                address: destination.address,
                samples: destination.samples.clone(),
            })
            .collect(),
    }
}

fn latest(story: Story) -> Snapshot {
    let (_, snapshot) = snapshots(story).pop().expect("a story has snapshots");
    snapshot
}

pub fn snapshot() -> Snapshot {
    latest(Story::Good)
}

pub fn problem_snapshot() -> Snapshot {
    latest(Story::ProviderLoss)
}

/// Returns the Wi-Fi networks nearby. `has_names` is `false` without the
/// permission to use the location.
pub fn networks(has_names: bool) -> Vec<WifiNetwork> {
    use Band::{Ghz2, Ghz5, Ghz6};
    use ChannelWidth::{Mhz20, Mhz40, Mhz80, Mhz160};
    use Security::{Enterprise, Open, Unknown, Wpa, Wpa2, Wpa2Wpa3, Wpa3};
    use Standard::{Ac, Ax, Be, G, N};
    let rows = [
        ("Hinoki", Ghz5, 36, Mhz80, -54, Ax, Wpa2Wpa3),
        ("Hinoki", Ghz2, 6, Mhz20, -47, Ax, Wpa2Wpa3),
        ("Hinoki", Ghz6, 37, Mhz160, -61, Ax, Wpa3),
        ("Maple Court 3F", Ghz5, 36, Mhz80, -58, Ax, Wpa2),
        ("tanuki-net", Ghz5, 44, Mhz40, -66, Ac, Wpa2),
        ("Maple Court 3F", Ghz2, 1, Mhz20, -60, N, Wpa2),
        ("Cafe Sora Guest", Ghz2, 1, Mhz20, -71, N, Open),
        ("tanuki-net", Ghz2, 4, Mhz40, -68, N, Wpa2),
        ("Studio Kumo", Ghz2, 11, Mhz20, -74, Ax, Wpa3),
        ("printer-setup", Ghz2, 11, Mhz20, -82, G, Wpa),
        ("Studio Kumo", Ghz5, 100, Mhz80, -76, Ax, Wpa3),
        ("Aozora Office", Ghz5, 116, Mhz40, -83, Ac, Enterprise),
        ("Yuzu", Ghz5, 52, Mhz80, -70, Be, Wpa3),
        ("Yuzu", Ghz6, 5, Mhz160, -78, Be, Wpa3),
        ("", Ghz5, 132, Mhz20, -86, Ac, Unknown),
    ];
    rows.into_iter()
        .zip(0x31..)
        .map(
            |((name, band, number, width, rssi, standard, security), last)| WifiNetwork {
                ssid: (has_names && !name.is_empty()).then(|| name.into()),
                bssid: has_names.then(|| MacAddress::new([0x24, 0x5A, 0x4C, 0x10, 0x20, last])),
                channel: Channel::new(band, number, width),
                standard: Some(standard),
                security,
                rssi,
                noise: Some(-93),
                is_current: last == 0x31,
            },
        )
        .collect()
}

pub fn radio() -> Radio {
    Radio {
        state: WifiState::Connected(wifi()),
        country: Some("JP".into()),
        channels: Vec::new(),
    }
}

/// An access to the invented network. Each call leaves a note.
pub struct DemoEngine {
    /// A test can move this Mac to another network.
    pub configuration: Arc<Mutex<NetworkConfiguration>>,
    pub access: LocationAccess,
    pub radio: Radio,
    /// Whether the functions fail.
    pub fails: bool,
    /// Whether the devices answer no port at first.
    pub is_silent: bool,
    /// Whether the devices leave the network during a check.
    pub leaves: bool,
    pub calls: Arc<Mutex<Vec<String>>>,
    /// The result of the speed test. `None` keeps the test running.
    pub speed: Option<Speed>,
    /// More devices that a scan finds.
    pub visitors: Vec<Device>,
    /// More networks that a scan of the Wi-Fi finds.
    pub neighbors: Vec<WifiNetwork>,
    /// Creates the interfaces from the start and the number of the reading.
    pub interfaces: fn(Instant, u32) -> InterfaceReading,
    /// The time of the first reading of the interfaces.
    pub start: Instant,
    /// The number of the next reading of the interfaces.
    pub round: AtomicU32,
}

/// Returns what the invented file server tells about a port.
fn service(port: u16) -> Identification {
    let web = |title: Option<&str>| WebPage {
        status: 200,
        title: title.map(str::to_owned),
    };
    match port {
        22 => Identification {
            product: Some("OpenSSH 9.7".into()),
            ..Identification::default()
        },
        80 => Identification {
            product: Some("nginx 1.27".into()),
            web: Some(web(Some("Archive"))),
            ..Identification::default()
        },
        5000 => Identification {
            product: Some("nginx 1.27".into()),
            web: Some(web(Some("Archive, DiskStation"))),
            certificate: Some(Certificate {
                name: "archive.example".into(),
                issuer: "archive.example".into(),
                valid_until: Some(now() + SignedDuration::from_hours(24 * 300)),
                is_self_signed: true,
            }),
            ..Identification::default()
        },
        _ => Note::NoAnswer.into(),
    }
}

/// Leaves a note when a speed test ends.
struct EndOfTest {
    calls: Arc<Mutex<Vec<String>>>,
    /// The test runs as long as the sender exists.
    _sender: Option<oneshot::Sender<Result<Speed, Error>>>,
}

impl Drop for EndOfTest {
    fn drop(&mut self) {
        let mut calls = self.calls.lock().expect("no test panics here");
        calls.push("end of the speed test".into());
    }
}

/// Returns the speed of the invented connection.
pub fn speed() -> Speed {
    Speed {
        download: Some(287_000_000.),
        upload: Some(94_000_000.),
        responsiveness: Some(740.),
        idle_latency: Some(Duration::from_millis(14)),
    }
}

impl Default for DemoEngine {
    fn default() -> Self {
        Self {
            configuration: Arc::new(Mutex::new(configuration_of(interface()))),
            access: LocationAccess::Allowed,
            radio: radio(),
            fails: false,
            is_silent: false,
            leaves: false,
            calls: Arc::default(),
            speed: Some(speed()),
            visitors: Vec::new(),
            neighbors: Vec::new(),
            interfaces: interface_reading,
            start: Instant::now(),
            round: AtomicU32::new(0),
        }
    }
}

impl DemoEngine {
    fn note(&self, call: String) {
        self.calls.lock().expect("no test panics here").push(call);
    }
}

impl Engine for DemoEngine {
    fn measure(&self, options: MonitorOptions) -> Result<Measuring, Error> {
        self.note(format!("measure {}", options.ipv4_targets[0]));
        if self.fails {
            return Err(Error::Io(std::io::Error::other("no store")));
        }
        // The sender keeps the series open. The scene adds the snapshots.
        let (sender, snapshots) = mpsc::unbounded();
        Ok(Measuring {
            snapshots,
            monitor: Box::new(sender),
        })
    }

    fn test_speed(&self) -> Result<SpeedTesting, Error> {
        self.note("test the speed".into());
        let (sender, result) = oneshot::channel();
        let mut sender = Some(sender);
        let answer = if self.fails {
            Some(Err(Error::SpeedTest("the test returned no speed".into())))
        } else {
            self.speed.map(Ok)
        };
        if let Some(answer) = answer
            && let Some(sender) = sender.take()
        {
            // The receiver exists until the end of the function.
            _ = sender.send(answer);
        }
        Ok(SpeedTesting {
            result,
            test: Box::new(EndOfTest {
                calls: Arc::clone(&self.calls),
                _sender: sender,
            }),
        })
    }

    fn configuration(&self) -> Result<NetworkConfiguration, Error> {
        let configuration = self.configuration.lock();
        Ok(configuration.expect("no test panics here").clone())
    }

    fn interfaces(&self) -> Result<InterfaceReading, Error> {
        self.note("read the interfaces".into());
        if self.fails {
            return Err(Error::Io(std::io::Error::other("no list")));
        }
        let round = self.round.fetch_add(1, Ordering::Relaxed);
        Ok((self.interfaces)(self.start, round))
    }

    fn network(&self, _: &Interface) -> Option<NetworkId> {
        Some(network_id())
    }

    fn scan(
        &self,
        request: &ScanRequest,
        control: &Control,
        on_progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanResult, Error> {
        self.note(format!("scan {} {:?}", request.range, request.pace));
        if self.fails {
            return Err(Error::LocalNetworkDenied);
        }
        let mut devices = present_devices();
        devices.extend(new_devices());
        devices.extend(self.visitors.iter().cloned());
        on_progress(ScanProgress {
            fraction: 0.42,
            devices: devices[..8].to_vec(),
        });
        if control.is_canceled() {
            self.note("stop".into());
        }
        Ok(ScanResult {
            network: network_id(),
            devices,
            coverage: Coverage::Complete(request.range),
        })
    }

    fn check_ports(
        &self,
        device: &SelectedDevice,
        ports: &[u16],
        skipped: usize,
        _: &Control,
        on_event: &mut dyn FnMut(PortEvent),
    ) -> Result<Vec<Port>, Error> {
        let mac = device
            .mac
            .map_or("without a MAC address".into(), |mac| mac.to_string());
        self.note(format!(
            "check {} {mac} from {skipped} to {}",
            device.address,
            ports.len()
        ));
        if self.fails {
            return Err(Error::Unreachable);
        }
        if self.is_silent && skipped == 0 {
            return Err(Error::NoAnswer(SILENT_PORTS));
        }
        if self.leaves {
            on_event(PortEvent::Open(Port::of(22)));
            on_event(PortEvent::Checked {
                done: 40,
                total: ports.len(),
                time_left: None,
            });
            return Err(Error::StoppedAnswering);
        }
        // The last port has no usual purpose.
        let open: Vec<Port> = [22, 80, 445, 5000, 8099]
            .into_iter()
            .filter(|port| ports.contains(port))
            .map(Port::of)
            .collect();
        for port in &open {
            on_event(PortEvent::Open(*port));
        }
        on_event(PortEvent::Checked {
            done: ports.len(),
            total: ports.len(),
            time_left: None,
        });
        Ok(open)
    }

    fn identify_services(
        &self,
        device: &SelectedDevice,
        ports: &[u16],
        _: &Control,
        on_result: &mut dyn FnMut(u16, Identification),
    ) -> Result<(), Error> {
        self.note(format!("identify {} {ports:?}", device.address));
        if self.fails {
            return Err(Error::AddressReused);
        }
        for port in ports {
            on_result(*port, service(*port));
        }
        Ok(())
    }

    fn wake(&self, _: &Interface, device: MacAddress) -> Result<(), Error> {
        self.note(format!("wake {device}"));
        if self.fails {
            return Err(Error::LocalNetworkDenied);
        }
        Ok(())
    }

    fn radio(&self) -> Radio {
        self.radio.clone()
    }

    fn scan_wifi(&self) -> Result<Vec<WifiNetwork>, Error> {
        self.note("scan Wi-Fi".into());
        match self.radio.state {
            WifiState::Missing => Err(Error::NoWifi),
            WifiState::Off => Err(Error::WifiOff),
            _ if self.fails => Err(Error::WifiScan("busy".into())),
            _ => {
                let mut networks = networks(self.access == LocationAccess::Allowed);
                networks.extend(self.neighbors.iter().cloned());
                Ok(networks)
            }
        }
    }

    fn location(&self, _: Box<dyn Fn(LocationAccess)>) -> Location {
        let calls = Arc::clone(&self.calls);
        Location {
            access: self.access,
            request: Box::new(move || {
                calls
                    .lock()
                    .expect("no test panics here")
                    .push("location".into());
            }),
        }
    }
}
