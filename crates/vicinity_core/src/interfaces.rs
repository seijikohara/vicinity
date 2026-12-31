//! The state, the speed, and the problems of all network interfaces of this Mac.

use std::{
    collections::{HashMap, VecDeque},
    mem,
    net::{IpAddr, Ipv6Addr},
    time::{Duration, Instant, SystemTime},
};

use crate::{
    network::{Interface, InterfaceKind, Ipv4Network, Ipv6Network, is_internet_address},
    speed::{MEGABIT, bit_rate},
};

const KILOBIT: f64 = 1_000.;
const BITS_PER_BYTE: f64 = 8.;
/// The user can read the counters at any time. A shorter interval would turn a
/// few packets into a high speed.
const SHORTEST_INTERVAL: Duration = Duration::from_secs(1);
/// The time in which repeated errors belong to one problem.
const ERROR_MEMORY: Duration = Duration::from_mins(1);
/// The number of readings with new errors that proves a lasting problem. A
/// single event, such as an unplugged cable, adds errors only once or twice.
const REPEATED_ERRORS: usize = 3;
/// The longest IPv4 prefix of a range with several devices. A tunnel often has
/// a /31 or /32 network, which contains only its own ends.
const LONGEST_IPV4_RANGE: u8 = 30;
/// The longest IPv6 prefix of a range with several devices.
const LONGEST_IPV6_RANGE: u8 = 126;

/// Whether an interface can carry data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InterfaceState {
    /// The interface has a link and an address.
    Connected,
    /// The interface has a link, but no address, or only addresses that this Mac
    /// invented.
    NoAddress,
    /// The interface is on, but has no link, such as a cable.
    NotConnected,
    /// The interface is off.
    Off,
}

impl InterfaceState {
    /// Returns the state of `interface`. `is_on` and `has_link` come from macOS.
    pub fn of(interface: &Interface, is_on: bool, has_link: bool) -> Self {
        if !is_on {
            Self::Off
        } else if !has_link {
            Self::NotConnected
        } else if has_assigned_address(interface) {
            Self::Connected
        } else {
            Self::NoAddress
        }
    }

    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Connected => "Connected",
            Self::NoAddress => "No address",
            Self::NotConnected => "Not connected",
            Self::Off => "Off",
        }
    }
}

/// Returns whether a user or a network chose an address of the interface. This Mac
/// invents a link-local address if no DHCP server answers, so the address does not
/// prove a working connection.
///
/// A scan has another condition, [`Interface::has_network_address`], because two
/// devices with invented IPv4 addresses reach each other.
fn has_assigned_address(interface: &Interface) -> bool {
    let mut ipv4 = interface.ipv4.iter();
    let mut ipv6 = interface.ipv6.iter();
    ipv4.any(|network| !network.address.is_link_local())
        || ipv6.any(|network| !network.address.is_unicast_link_local())
}

/// The time for which a router lent an IPv4 address with DHCP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lease {
    /// The address is valid until the time, unless macOS renews the lease.
    Until(SystemTime),
    /// The address has no end.
    Unlimited,
}

/// The counters of an interface since its start. All values have 64 bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// The received bytes.
    pub received: u64,
    /// The sent bytes.
    pub sent: u64,
    /// The errors while receiving.
    pub receive_errors: u64,
    /// The errors while sending.
    pub send_errors: u64,
}

impl Traffic {
    /// Returns the difference to an earlier value, or `None` if a counter
    /// started again.
    fn since(self, earlier: Self) -> Option<Self> {
        Some(Self {
            received: self.received.checked_sub(earlier.received)?,
            sent: self.sent.checked_sub(earlier.sent)?,
            receive_errors: self.receive_errors.checked_sub(earlier.receive_errors)?,
            send_errors: self.send_errors.checked_sub(earlier.send_errors)?,
        })
    }

    const fn has_errors(self) -> bool {
        self.receive_errors > 0 || self.send_errors > 0
    }
}

/// The current speed of an interface in bits per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrafficRate {
    /// The speed of the received data.
    pub received: f64,
    /// The speed of the sent data.
    pub sent: f64,
}

/// Everything that macOS knows about an interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceDetails {
    /// The names, the addresses, the routers, and the name servers.
    pub interface: Interface,
    /// Whether the interface can carry data.
    pub state: InterfaceState,
    /// The IPv6 addresses that macOS replaces regularly to prevent tracking.
    pub temporary: Vec<Ipv6Addr>,
    /// The domains that macOS adds to an incomplete host name.
    pub search_domains: Vec<String>,
    /// The end of the IPv4 address, if DHCP assigned the address.
    pub lease: Option<Lease>,
    /// The largest packet in bytes.
    pub mtu: Option<u32>,
    /// The speed of the link in bits per second.
    pub link_speed: Option<u64>,
    /// The counters.
    pub traffic: Option<Traffic>,
}

impl InterfaceDetails {
    /// Returns the name with the name of the system, such as `Wi-Fi (en0)`.
    pub fn title(&self) -> String {
        let Interface {
            name, display_name, ..
        } = &self.interface;
        // macOS adds the name of the system to some names itself.
        if name == display_name || display_name.ends_with(&format!("({name})")) {
            display_name.clone()
        } else {
            format!("{display_name} ({name})")
        }
    }

    /// Returns whether the interface can carry data.
    pub fn is_in_use(&self) -> bool {
        self.state == InterfaceState::Connected
    }

    /// Describes who can reach an address of the interface.
    pub fn address_kind(&self, address: IpAddr) -> &'static str {
        let (is_link_local, is_temporary) = match address {
            IpAddr::V4(address) => (address.is_link_local(), false),
            IpAddr::V6(address) => (
                address.is_unicast_link_local(),
                self.temporary.contains(&address),
            ),
        };
        if address.is_loopback() {
            "Loopback"
        } else if is_link_local {
            "Link-local"
        } else if is_temporary {
            "Temporary"
        } else if is_internet_address(address) {
            "Public"
        } else {
            "Private"
        }
    }
}

/// All interfaces of this Mac at one time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceReading {
    /// The time of the counters.
    pub at: Instant,
    /// The interfaces, in the order in which macOS uses them.
    pub interfaces: Vec<InterfaceDetails>,
    /// The name of the interface that carries the traffic to the Internet.
    pub default_interface: Option<String>,
}

impl InterfaceReading {
    /// Moves the interfaces in use to the start, and the default interface to
    /// the first place. The loopback interface follows the others in use. The
    /// order of the interfaces stays the same in all other cases.
    pub fn sort(&mut self) {
        let default = self.default_interface.as_deref();
        self.interfaces.sort_by_key(|details| {
            (
                !details.is_in_use(),
                details.interface.kind == InterfaceKind::Loopback,
                default != Some(&details.interface.name),
            )
        });
    }

    /// Returns whether the interface carries the traffic to the Internet.
    pub fn is_default(&self, details: &InterfaceDetails) -> bool {
        self.default_interface.as_ref() == Some(&details.interface.name)
    }
}

/// Calculates the speed of each interface from two readings.
#[derive(Clone, Debug, Default)]
pub struct TrafficMeter {
    /// The latest counters. A number or a name alone does not identify an
    /// interface, because macOS gives both to another interface after a removal.
    observations: HashMap<(u32, String), Observation>,
}

#[derive(Clone, Debug)]
struct Observation {
    at: Instant,
    traffic: Traffic,
    rate: Option<TrafficRate>,
    /// The times of the readings with new errors.
    errors: VecDeque<Instant>,
}

impl TrafficMeter {
    /// Adds a reading. The meter forgets each interface that is not part of the
    /// reading.
    pub fn observe(&mut self, reading: &InterfaceReading) {
        let mut earlier = mem::take(&mut self.observations);
        let observations = reading.interfaces.iter().filter_map(|details| {
            let traffic = details.traffic?;
            let key = key(&details.interface);
            let observation = match earlier.remove(&key) {
                Some(observation) => observation.next(traffic, reading.at),
                None => Observation::new(traffic, reading.at),
            };
            Some((key, observation))
        });
        self.observations = observations.collect();
    }

    /// Returns the speed since the previous reading. A new interface has no
    /// speed until the second reading.
    pub fn rate(&self, interface: &Interface) -> Option<TrafficRate> {
        self.observations.get(&key(interface))?.rate
    }

    /// Explains the problems of an interface, one sentence for each.
    pub fn problems(&self, details: &InterfaceDetails, reading: &InterfaceReading) -> Vec<String> {
        let interface = &details.interface;
        let observation = self.observations.get(&key(interface));
        let has_errors = observation.is_some_and(|other| other.errors.len() >= REPEATED_ERRORS);
        let advice = match interface.kind {
            InterfaceKind::WiFi => "so move this Mac closer to the access point",
            InterfaceKind::Ethernet => "so check the cable and the adapter",
            _ => "so the interface loses data",
        };
        let errors = has_errors.then(|| format!("The number of errors keeps rising, {advice}."));
        let others = reading.interfaces.iter().filter(|other| {
            other.interface.name != interface.name && other.is_in_use() && details.is_in_use()
        });
        let ranges = others.filter_map(|other| {
            let range = shared_range(interface, &other.interface)?;
            Some(format!(
                "{} has the same range {range}, so macOS uses only one of the two interfaces to \
                 reach the devices in the range.",
                other.title()
            ))
        });
        errors.into_iter().chain(ranges).collect()
    }
}

fn key(interface: &Interface) -> (u32, String) {
    (interface.index, interface.name.clone())
}

impl Observation {
    const fn new(traffic: Traffic, at: Instant) -> Self {
        Self {
            at,
            traffic,
            rate: None,
            errors: VecDeque::new(),
        }
    }

    /// Continues with newer counters.
    ///
    /// macOS can remove an interface and create another one with the same number
    /// and name between two readings. The counters then started at zero in the
    /// interval, so their difference never exceeds the data of the interval.
    fn next(mut self, traffic: Traffic, at: Instant) -> Self {
        let interval = at.saturating_duration_since(self.at);
        if interval < SHORTEST_INTERVAL {
            return self;
        }
        let Some(change) = traffic.since(self.traffic) else {
            return Self::new(traffic, at);
        };
        let rate = |bytes: u64| bytes as f64 * BITS_PER_BYTE / interval.as_secs_f64();
        if change.has_errors() {
            self.errors.push_back(at);
        }
        self.errors
            .retain(|time| at.saturating_duration_since(*time) <= ERROR_MEMORY);
        Self {
            at,
            traffic,
            rate: Some(TrafficRate {
                received: rate(change.received),
                sent: rate(change.sent),
            }),
            errors: self.errors,
        }
    }
}

/// Returns the range that both interfaces reach directly.
fn shared_range(first: &Interface, second: &Interface) -> Option<String> {
    let ipv4 = |interface: &Interface| -> Vec<Ipv4Network> {
        let networks = interface.ipv4.iter().copied();
        networks
            .filter(|network| {
                network.prefix <= LONGEST_IPV4_RANGE && !network.address.is_link_local()
            })
            .collect()
    };
    let ipv6 = |interface: &Interface| -> Vec<Ipv6Network> {
        let networks = interface.ipv6.iter().copied();
        networks
            .filter(|network| {
                network.prefix <= LONGEST_IPV6_RANGE && !network.address.is_unicast_link_local()
            })
            .collect()
    };
    overlap(
        &ipv4(first),
        &ipv4(second),
        |network| network.prefix,
        |wide, narrow| wide.contains(narrow.address),
    )
    .or_else(|| {
        overlap(
            &ipv6(first),
            &ipv6(second),
            |network| network.prefix,
            |wide, narrow| wide.contains(narrow.address),
        )
    })
}

/// Returns the common part of the first two networks that overlap. The part is
/// always the smaller network.
fn overlap<N: Copy + ToString>(
    first: &[N],
    second: &[N],
    prefix: fn(N) -> u8,
    contains: fn(N, N) -> bool,
) -> Option<String> {
    let pairs = first
        .iter()
        .flat_map(|one| second.iter().map(move |other| (*one, *other)));
    pairs
        .map(|(one, other)| {
            if prefix(one) <= prefix(other) {
                (one, other)
            } else {
                (other, one)
            }
        })
        .find(|(wide, narrow)| contains(*wide, *narrow))
        .map(|(_, narrow)| narrow.to_string())
}

/// Writes the speed of a link or of a transfer, such as `12 kbit/s`.
pub fn rate_text(bits_per_second: f64) -> String {
    /// One decimal place shows each larger speed as `1.0 Mbit/s`.
    const ALMOST_MEGABIT: f64 = 0.9995 * MEGABIT;
    let kilobits = bits_per_second / KILOBIT;
    if bits_per_second >= ALMOST_MEGABIT {
        bit_rate(bits_per_second)
    } else if bits_per_second > 0. && kilobits < 1. {
        format!("{kilobits:.1} kbit/s")
    } else {
        format!("{kilobits:.0} kbit/s")
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn details(name: &str, index: u32, address: [u8; 4], prefix: u8) -> InterfaceDetails {
        InterfaceDetails {
            interface: Interface {
                name: name.into(),
                display_name: "Ethernet".into(),
                index,
                kind: InterfaceKind::Ethernet,
                mac: None,
                ipv4: vec![Ipv4Network::new(address.into(), prefix).unwrap()],
                ipv6: Vec::new(),
                router: None,
                ipv6_router: None,
                dns_servers: Vec::new(),
            },
            state: InterfaceState::Connected,
            temporary: Vec::new(),
            search_domains: Vec::new(),
            lease: None,
            mtu: None,
            link_speed: None,
            traffic: Some(Traffic::default()),
        }
    }

    fn reading(at: Instant, interfaces: Vec<InterfaceDetails>) -> InterfaceReading {
        InterfaceReading {
            at,
            interfaces,
            default_interface: None,
        }
    }

    /// Creates a reading of one interface with the received bytes.
    fn received(at: Instant, name: &str, index: u32, received: u64) -> InterfaceReading {
        let mut details = details(name, index, [192, 0, 2, 7], 24);
        details.traffic = Some(Traffic {
            received,
            ..Traffic::default()
        });
        reading(at, vec![details])
    }

    /// Returns the speed after the last reading. The readings have a distance of
    /// two seconds.
    fn rate_after(readings: &[(&str, u32, u64)]) -> Option<f64> {
        let start = Instant::now();
        let mut meter = TrafficMeter::default();
        let mut last = None;
        for (number, (name, index, bytes)) in (0..).zip(readings) {
            let reading = received(start + 2 * SECOND * number, name, *index, *bytes);
            meter.observe(&reading);
            last = meter.rate(&reading.interfaces[0].interface);
        }
        last.map(|rate| rate.received)
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn the_speed_is_the_change_in_the_interval() {
        assert_eq!(rate_after(&[("en0", 9, 1_000)]), None);
        assert_eq!(
            rate_after(&[("en0", 9, 1_000), ("en0", 9, 3_000)]),
            Some(8_000.)
        );
        // A 32-bit counter would start again at 4 GiB.
        let limit = u64::from(u32::MAX);
        let speed = rate_after(&[("en0", 9, limit - 500), ("en0", 9, limit + 500)]);
        assert_eq!(speed, Some(4_000.));
    }

    #[test]
    fn another_interface_does_not_continue_the_counters() {
        // A counter started again.
        assert_eq!(rate_after(&[("utun4", 20, 9_000), ("utun4", 20, 10)]), None);
        // Another interface got the number or the name.
        let large = 1 << 40;
        assert_eq!(rate_after(&[("utun4", 20, 10), ("en7", 20, large)]), None);
        assert_eq!(rate_after(&[("en7", 20, 10), ("en7", 21, large)]), None);
        // The next readings have a speed again.
        assert_eq!(
            rate_after(&[("utun4", 20, 10), ("en7", 20, large), ("en7", 20, large)]),
            Some(0.)
        );
    }

    #[test]
    fn an_absent_interface_starts_from_the_beginning() {
        let start = Instant::now();
        let mut meter = TrafficMeter::default();
        meter.observe(&received(start, "en7", 14, 10));
        meter.observe(&reading(start + 2 * SECOND, Vec::new()));
        let back = received(start + 4 * SECOND, "en7", 14, 1 << 40);
        meter.observe(&back);
        assert_eq!(meter.rate(&back.interfaces[0].interface), None);
    }

    #[test]
    fn a_short_interval_keeps_the_previous_speed() {
        let start = Instant::now();
        let mut meter = TrafficMeter::default();
        meter.observe(&received(start, "en0", 9, 0));
        meter.observe(&received(start + 2 * SECOND, "en0", 9, 2_000));
        let early = received(start + 2 * SECOND + SECOND / 100, "en0", 9, 4_000);
        meter.observe(&early);
        let interface = &early.interfaces[0].interface;
        assert_eq!(meter.rate(interface).unwrap().received, 8_000.);
        // The next interval contains the data of the short one.
        meter.observe(&received(start + 4 * SECOND, "en0", 9, 6_000));
        assert_eq!(meter.rate(interface).unwrap().received, 16_000.);
    }

    /// Returns the problems after readings with the given number of errors.
    fn problems_after(errors: &[u64], kind: InterfaceKind, distance: Duration) -> Vec<String> {
        let start = Instant::now();
        let mut meter = TrafficMeter::default();
        let mut problems = Vec::new();
        for (number, receive_errors) in (0..).zip(errors) {
            let mut details = details("en7", 14, [192, 0, 2, 7], 24);
            details.interface.kind = kind;
            details.traffic = Some(Traffic {
                receive_errors: *receive_errors,
                ..Traffic::default()
            });
            let reading = reading(start + distance * number, vec![details]);
            meter.observe(&reading);
            problems = meter.problems(&reading.interfaces[0], &reading);
        }
        problems
    }

    #[test]
    fn repeated_errors_have_an_explanation() {
        let cable = InterfaceKind::Ethernet;
        let problems = problems_after(&[5, 6, 8, 8, 9], cable, 2 * SECOND);
        assert_eq!(
            problems,
            ["The number of errors keeps rising, so check the cable and the adapter."]
        );
        let problems = problems_after(&[0, 1, 2, 3], InterfaceKind::WiFi, 2 * SECOND);
        assert!(problems[0].contains("access point"), "{problems:?}");
        // Old errors and single events are no problem.
        assert!(problems_after(&[900, 900, 900, 900], cable, 2 * SECOND).is_empty());
        assert!(problems_after(&[0, 50, 60, 60], cable, 2 * SECOND).is_empty());
        assert!(problems_after(&[0, 1, 2, 3], cable, 40 * SECOND).is_empty());
    }

    fn shared(first: InterfaceDetails, second: InterfaceDetails) -> Vec<String> {
        let reading = reading(Instant::now(), vec![first, second]);
        let meter = TrafficMeter::default();
        let problems = |index: usize| meter.problems(&reading.interfaces[index], &reading);
        assert_eq!(problems(0).len(), problems(1).len());
        problems(0)
    }

    #[test]
    fn two_interfaces_with_one_range_have_an_explanation() {
        let wide = || details("en0", 9, [198, 51, 100, 7], 22);
        let narrow = || details("en7", 14, [198, 51, 101, 9], 24);
        assert_eq!(
            shared(wide(), narrow()),
            [
                "Ethernet (en7) has the same range 198.51.101.0/24, so macOS uses only one of the \
                 two interfaces to reach the devices in the range."
            ]
        );
        assert!(shared(wide(), details("en7", 14, [192, 0, 2, 9], 24)).is_empty());
        // The end of a tunnel is not a range.
        assert!(shared(wide(), details("utun4", 20, [198, 51, 101, 9], 32)).is_empty());
        // Each interface without a DHCP server invents an address in 169.254.0.0/16.
        let invented = |name| details(name, 9, [169, 254, 7, 7], 16);
        assert!(shared(invented("en0"), invented("en7")).is_empty());
        let mut unplugged = narrow();
        unplugged.state = InterfaceState::NotConnected;
        assert!(shared(wide(), unplugged).is_empty());
    }

    #[test]
    fn an_ipv6_range_counts_without_an_ipv4_range() {
        let ipv6 = |name: &str, address: &str| {
            let mut details = details(name, 9, [192, 0, 2, 1], 24);
            details.interface.ipv4.clear();
            details.interface.ipv6 = ["fe80::1", address]
                .map(|address| Ipv6Network::new(address.parse().unwrap(), 64).unwrap())
                .to_vec();
            details
        };
        let problems = shared(ipv6("en0", "2001:db8::1"), ipv6("en7", "2001:db8::2"));
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains(" 2001:db8::/64,"), "{problems:?}");
        assert!(shared(ipv6("en0", "2001:db8::1"), ipv6("en7", "2001:db8:1::1")).is_empty());
    }

    #[test]
    fn the_state_needs_a_link_and_an_address() {
        let mut interface = details("en0", 9, [192, 0, 2, 7], 24).interface;
        let of = InterfaceState::of;
        assert_eq!(of(&interface, true, true), InterfaceState::Connected);
        assert_eq!(of(&interface, true, false), InterfaceState::NotConnected);
        assert_eq!(of(&interface, false, true), InterfaceState::Off);
        interface.ipv4.clear();
        let link_local = Ipv6Network::new("fe80::1".parse().unwrap(), 64).unwrap();
        interface.ipv6 = vec![link_local];
        assert_eq!(of(&interface, true, true), InterfaceState::NoAddress);

        // macOS invents an address if no DHCP server answers.
        let invented = Ipv4Network::new([169, 254, 7, 7].into(), 16).unwrap();
        interface.ipv4 = vec![invented];
        assert_eq!(of(&interface, true, true), InterfaceState::NoAddress);
        // A scan can still use the address.
        assert!(interface.has_network_address());
        let global = Ipv6Network::new("2001:db8::7".parse().unwrap(), 64).unwrap();
        interface.ipv6.push(global);
        assert_eq!(of(&interface, true, true), InterfaceState::Connected);
        interface.ipv6.pop();
        let own = Ipv4Network::new([192, 0, 2, 7].into(), 24).unwrap();
        interface.ipv4.push(own);
        assert_eq!(of(&interface, true, true), InterfaceState::Connected);
    }

    #[test]
    fn the_interfaces_in_use_come_first() {
        let mut loopback = details("lo0", 1, [127, 0, 0, 1], 8);
        loopback.interface.kind = InterfaceKind::Loopback;
        let mut unplugged = details("en7", 14, [192, 0, 2, 7], 24);
        unplugged.state = InterfaceState::NotConnected;
        let wifi = details("en0", 9, [198, 51, 100, 7], 24);
        let vpn = details("utun4", 20, [198, 51, 100, 9], 32);
        let mut reading = reading(Instant::now(), vec![loopback, unplugged, wifi, vpn]);
        reading.default_interface = Some("utun4".into());
        reading.sort();
        let names: Vec<_> = reading
            .interfaces
            .iter()
            .map(|details| details.interface.name.as_str())
            .collect();
        assert_eq!(names, ["utun4", "en0", "lo0", "en7"]);
        assert!(reading.is_default(&reading.interfaces[0]));
    }

    #[test]
    fn an_address_has_a_kind() {
        let mut details = details("en0", 9, [192, 0, 2, 7], 24);
        let temporary = "2001:db8::7".parse().unwrap();
        details.temporary = vec![temporary];
        let kind = |address: &str| details.address_kind(address.parse().unwrap());
        assert_eq!(kind("10.0.0.7"), "Private");
        assert_eq!(kind("fd00::7"), "Private");
        assert_eq!(kind("169.254.0.7"), "Link-local");
        assert_eq!(kind("fe80::7"), "Link-local");
        assert_eq!(kind("2001:db8::7"), "Temporary");
        assert_eq!(kind("2001:db8::8"), "Public");
        assert_eq!(kind("127.0.0.1"), "Loopback");
        assert_eq!(kind("::1"), "Loopback");
        assert_eq!(
            details.address_kind(Ipv4Addr::new(192, 0, 2, 7).into()),
            "Public"
        );
    }

    #[test]
    fn a_speed_has_a_suitable_unit() {
        for (speed, text) in [
            (0., "0 kbit/s"),
            (300., "0.3 kbit/s"),
            (12_400., "12 kbit/s"),
            (999_900., "1.0 Mbit/s"),
            (3_140_000., "3.1 Mbit/s"),
            (2_500_000_000., "2.5 Gbit/s"),
        ] {
            assert_eq!(rate_text(speed), text);
        }
    }

    #[test]
    fn a_title_names_the_interface_once() {
        let mut details = details("en7", 14, [192, 0, 2, 7], 24);
        assert_eq!(details.title(), "Ethernet (en7)");
        details.interface.display_name = "en7".into();
        assert_eq!(details.title(), "en7");
        details.interface.display_name = "Ethernet Adapter (en7)".into();
        assert_eq!(details.title(), "Ethernet Adapter (en7)");
    }
}
