//! The configuration of the network, and the addresses that a scan can reach.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

use serde::{Deserialize, Serialize};

use crate::{Error, MacAddress};

const IPV4_BITS: u8 = 32;
const IPV6_BITS: u8 = 128;
/// The shortest prefix that a scan covers at once. A /22 network has 1,022
/// devices, which a scan reaches in a few seconds.
const WIDEST_SCAN_PREFIX: u8 = 22;
/// The largest number of addresses in one scan.
pub const LARGEST_SCAN: u32 = 1 << (IPV4_BITS - WIDEST_SCAN_PREFIX);

/// An IPv4 address of this Mac, and the network that it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ipv4Network {
    /// The address of this Mac.
    pub address: Ipv4Addr,
    /// The number of bits that all addresses of the network share.
    pub prefix: u8,
}

impl Ipv4Network {
    /// Creates a network.
    ///
    /// # Errors
    ///
    /// Returns an error if `prefix` is larger than 32.
    pub const fn new(address: Ipv4Addr, prefix: u8) -> Result<Self, Error> {
        if prefix > IPV4_BITS {
            return Err(Error::InvalidPrefix(prefix));
        }
        Ok(Self { address, prefix })
    }

    fn mask(self) -> u32 {
        u32::MAX
            .checked_shl(u32::from(IPV4_BITS.saturating_sub(self.prefix)))
            .unwrap_or(0)
    }

    /// Returns the first address, which names the network.
    pub fn first(self) -> Ipv4Addr {
        (self.address.to_bits() & self.mask()).into()
    }

    /// Returns the last address, which reaches all devices of the network.
    pub fn broadcast(self) -> Ipv4Addr {
        (self.address.to_bits() | !self.mask()).into()
    }

    /// Returns whether `address` belongs to the network.
    pub fn contains(self, address: Ipv4Addr) -> bool {
        address.to_bits() & self.mask() == self.address.to_bits() & self.mask()
    }

    /// Returns whether a device can have `address`.
    fn is_host(self, address: Ipv4Addr) -> bool {
        // A network with one or two addresses has no reserved addresses.
        let has_reserved = self.prefix < IPV4_BITS - 1;
        self.contains(address)
            && !(has_reserved && (address == self.first() || address == self.broadcast()))
    }

    /// Returns the range to scan if the user chooses none.
    ///
    /// The range is the entire network up to a /22 network. For a wider network,
    /// the range is the /22 part that contains this Mac.
    pub fn default_range(self) -> ScanRange {
        let part = Self {
            address: self.address,
            prefix: self.prefix.max(WIDEST_SCAN_PREFIX),
        };
        self.range_of(part)
    }

    /// Returns all parts of the network that one scan can cover. The network
    /// has more than one part if it is wider than a /22 network.
    pub fn ranges(self) -> impl Iterator<Item = ScanRange> {
        let prefix = self.prefix.max(WIDEST_SCAN_PREFIX);
        let first = self.first().to_bits();
        (0..1u32 << (prefix - self.prefix)).map(move |part| {
            self.range_of(Self {
                address: (first + (part << (IPV4_BITS - prefix))).into(),
                prefix,
            })
        })
    }

    fn range_of(self, part: Self) -> ScanRange {
        let is_host = |address: &Ipv4Addr| self.is_host(*address);
        let (first, last) = (part.first(), part.broadcast());
        ScanRange {
            first: Some(first)
                .filter(is_host)
                .unwrap_or_else(|| (first.to_bits() + 1).into()),
            last: Some(last)
                .filter(is_host)
                .unwrap_or_else(|| (last.to_bits() - 1).into()),
        }
    }
}

impl fmt::Display for Ipv4Network {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.first(), self.prefix)
    }
}

/// The addresses that a scan asks. A range is always part of one network, and
/// contains at most [`LARGEST_SCAN`] addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanRange {
    first: Ipv4Addr,
    last: Ipv4Addr,
}

impl ScanRange {
    /// Creates the range that the user entered.
    ///
    /// # Errors
    ///
    /// Returns an error if the range is empty, too large, or not part of
    /// `network`.
    pub fn new(network: Ipv4Network, first: Ipv4Addr, last: Ipv4Addr) -> Result<Self, Error> {
        if last < first {
            return Err(Error::EmptyRange);
        }
        if !network.is_host(first) || !network.is_host(last) {
            return Err(Error::OutsideNetwork(network.to_string()));
        }
        let range = Self { first, last };
        // The difference is smaller than the number of addresses, so the entire
        // IPv4 range does not overflow.
        if last.to_bits() - first.to_bits() >= LARGEST_SCAN {
            return Err(Error::RangeTooLarge {
                count: (last.to_bits() - first.to_bits()).saturating_add(1),
                limit: LARGEST_SCAN,
            });
        }
        Ok(range)
    }

    /// Returns the first address.
    pub fn first(self) -> Ipv4Addr {
        self.first
    }

    /// Returns the last address.
    pub fn last(self) -> Ipv4Addr {
        self.last
    }

    /// Returns the number of addresses.
    pub fn count(self) -> u32 {
        self.last.to_bits() - self.first.to_bits() + 1
    }

    /// Returns whether the range contains `address`.
    pub fn contains(self, address: Ipv4Addr) -> bool {
        (self.first..=self.last).contains(&address)
    }

    /// Returns whether the range contains all addresses of `other`.
    pub fn includes(self, other: Self) -> bool {
        self.contains(other.first) && self.contains(other.last)
    }

    /// Returns all addresses in ascending order.
    pub fn addresses(self) -> impl Iterator<Item = Ipv4Addr> {
        (self.first.to_bits()..=self.last.to_bits()).map(Ipv4Addr::from)
    }
}

impl fmt::Display for ScanRange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} – {}", self.first, self.last)
    }
}

/// An IPv6 address of this Mac, and the network that it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ipv6Network {
    /// The address of this Mac.
    pub address: Ipv6Addr,
    /// The number of bits that all addresses of the network share.
    pub prefix: u8,
}

impl Ipv6Network {
    /// Creates a network.
    ///
    /// # Errors
    ///
    /// Returns an error if `prefix` is larger than 128.
    pub const fn new(address: Ipv6Addr, prefix: u8) -> Result<Self, Error> {
        if prefix > IPV6_BITS {
            return Err(Error::InvalidPrefix(prefix));
        }
        Ok(Self { address, prefix })
    }

    fn mask(self) -> u128 {
        u128::MAX
            .checked_shl(u32::from(IPV6_BITS.saturating_sub(self.prefix)))
            .unwrap_or(0)
    }

    /// Returns the first address, which names the network.
    pub fn first(self) -> Ipv6Addr {
        (self.address.to_bits() & self.mask()).into()
    }

    /// Returns whether `address` belongs to the network.
    pub fn contains(self, address: Ipv6Addr) -> bool {
        address.to_bits() & self.mask() == self.address.to_bits() & self.mask()
    }

    /// Returns whether the address works on the Internet.
    pub fn is_global(self) -> bool {
        is_internet_address(self.address.into())
    }
}

impl fmt::Display for Ipv6Network {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.first(), self.prefix)
    }
}

/// Returns whether a server on the Internet can have `address`. Each private
/// network can use the other addresses.
pub fn is_internet_address(address: IpAddr) -> bool {
    /// The Internet uses only the addresses in 2000::/3.
    const GLOBAL_PREFIX: u16 = 0b001;
    /// Providers use 100.64.0.0/10 between their devices and their customers.
    const PROVIDER_NETWORK: Ipv4Network = Ipv4Network {
        address: Ipv4Addr::new(100, 64, 0, 0),
        prefix: 10,
    };
    match address {
        IpAddr::V4(address) => {
            !(address.is_private()
                || address.is_loopback()
                || address.is_link_local()
                || address.is_unspecified()
                || PROVIDER_NETWORK.contains(address))
        }
        IpAddr::V6(address) => address.segments()[0] >> 13 == GLOBAL_PREFIX,
    }
}

/// The kind of a network interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InterfaceKind {
    /// A Wi-Fi interface.
    WiFi,
    /// A cable, or an adapter that behaves like a cable.
    Ethernet,
    /// The tunnel of a virtual private network.
    Vpn,
    /// The connection of this Mac to itself.
    Loopback,
    /// Another interface, such as the bridge of a virtual machine.
    Other,
}

/// A network interface that is in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    /// The name of the system, such as `en0`.
    pub name: String,
    /// The name for the user, such as `Wi-Fi`.
    pub display_name: String,
    /// The number of the interface.
    pub index: u32,
    /// The kind of the interface.
    pub kind: InterfaceKind,
    /// The hardware address of this Mac on the interface.
    pub mac: Option<MacAddress>,
    /// The IPv4 addresses of this Mac.
    pub ipv4: Vec<Ipv4Network>,
    /// The IPv6 addresses of this Mac.
    pub ipv6: Vec<Ipv6Network>,
    /// The router for IPv4.
    pub router: Option<Ipv4Addr>,
    /// The router for IPv6.
    pub ipv6_router: Option<Ipv6Addr>,
    /// The DNS servers of the interface. A [`NetworkConfiguration`] lists the
    /// servers that the user entered, and then the servers that the network
    /// announced. An [`InterfaceReading`](crate::interfaces::InterfaceReading)
    /// lists only the servers that macOS uses.
    pub dns_servers: Vec<IpAddr>,
}

impl Interface {
    /// Returns whether `address` belongs to the local network of the interface.
    pub fn contains(&self, address: IpAddr) -> bool {
        match address {
            IpAddr::V4(address) => self.ipv4.iter().any(|network| network.contains(address)),
            IpAddr::V6(address) => {
                address.is_unicast_link_local()
                    || self.ipv6.iter().any(|network| network.contains(address))
            }
        }
    }

    /// Returns whether `address` is an address of this Mac.
    pub fn is_own_address(&self, address: IpAddr) -> bool {
        match address {
            IpAddr::V4(address) => self.ipv4.iter().any(|network| network.address == address),
            IpAddr::V6(address) => self.ipv6.iter().any(|network| network.address == address),
        }
    }

    /// Returns whether the interface has an address that reaches other devices.
    /// macOS creates many tunnels for its own services, which have only a
    /// link-local IPv6 address.
    pub fn has_network_address(&self) -> bool {
        let is_link_local = |network: &Ipv6Network| network.address.is_unicast_link_local();
        !self.ipv4.is_empty() || !self.ipv6.iter().all(is_link_local)
    }

    /// Returns whether the interface is still in the network of `other`.
    /// Temporary IPv6 addresses change every day and do not matter.
    pub fn is_same_network(&self, other: &Self) -> bool {
        (&self.name, &self.ipv4, self.router) == (&other.name, &other.ipv4, other.router)
    }

    /// Returns whether the interface has an address that works on the IPv6
    /// Internet.
    pub fn has_global_ipv6(&self) -> bool {
        self.ipv6.iter().any(|network| network.is_global())
    }
}

/// The virtual private network that is active.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vpn {
    /// The name of the interface, such as `utun4`.
    pub interface: String,
    /// Whether the traffic to the Internet passes through the tunnel.
    pub carries_all_traffic: bool,
}

/// How this Mac is connected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkConfiguration {
    /// The interfaces with an address, in the order that macOS prefers.
    pub interfaces: Vec<Interface>,
    /// The name of the interface that carries the traffic to the Internet.
    pub default_interface: Option<String>,
    /// The DNS servers that apps use.
    pub dns_servers: Vec<IpAddr>,
}

impl NetworkConfiguration {
    /// Returns the interface with the given name.
    pub fn interface(&self, name: &str) -> Option<&Interface> {
        self.interfaces
            .iter()
            .find(|interface| interface.name == name)
    }

    /// Returns the Wi-Fi or Ethernet interface that connects this Mac to its
    /// router. A VPN uses the same interface.
    pub fn local(&self) -> Option<&Interface> {
        let is_local = |interface: &&Interface| {
            matches!(
                interface.kind,
                InterfaceKind::WiFi | InterfaceKind::Ethernet
            )
        };
        let default = self.default_interface.as_deref();
        default
            .and_then(|name| self.interface(name))
            .filter(is_local)
            .or_else(|| {
                let has_router = |interface: &&Interface| interface.router.is_some();
                let mut candidates = self.interfaces.iter().filter(is_local);
                candidates.clone().find(has_router).or(candidates.next())
            })
    }

    /// Returns whether earlier measurements stay valid with the configuration
    /// `other`.
    pub fn is_same_network(&self, other: &Self) -> bool {
        let is_same_interface = match (self.local(), other.local()) {
            (Some(local), Some(other)) => local.is_same_network(other),
            (None, None) => true,
            _ => false,
        };
        is_same_interface
            && self.default_interface == other.default_interface
            && self.dns_servers == other.dns_servers
            && self.vpn() == other.vpn()
            && self.has_ipv6_route() == other.has_ipv6_route()
    }

    /// Returns whether the traffic to the Internet can use IPv6. Many VPNs carry
    /// only IPv4 and block IPv6 on purpose.
    pub fn has_ipv6_route(&self) -> bool {
        self.default_interface
            .as_deref()
            .and_then(|name| self.interface(name))
            .is_some_and(Interface::has_global_ipv6)
    }

    /// Returns the active VPN.
    pub fn vpn(&self) -> Option<Vpn> {
        let is_default =
            |interface: &Interface| self.default_interface.as_ref() == Some(&interface.name);
        self.interfaces
            .iter()
            .filter(|interface| interface.kind == InterfaceKind::Vpn)
            .max_by_key(|interface| is_default(interface))
            .map(|interface| Vpn {
                interface: interface.name.clone(),
                carries_all_traffic: is_default(interface),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(address: [u8; 4], prefix: u8) -> Ipv4Network {
        Ipv4Network::new(address.into(), prefix).unwrap()
    }

    fn interface(name: &str, kind: InterfaceKind, router: Option<Ipv4Addr>) -> Interface {
        Interface {
            name: name.into(),
            display_name: name.into(),
            index: 1,
            kind,
            mac: None,
            ipv4: Vec::new(),
            ipv6: Vec::new(),
            router,
            ipv6_router: None,
            dns_servers: Vec::new(),
        }
    }

    #[test]
    fn scans_a_home_network_without_its_reserved_addresses() {
        let range = network([192, 0, 2, 17], 24).default_range();
        assert_eq!(range.to_string(), "192.0.2.1 – 192.0.2.254");
        assert_eq!(range.count(), 254);
        assert_eq!(range.addresses().count(), 254);
        assert_eq!(network([192, 0, 2, 17], 24).ranges().count(), 1);
    }

    #[test]
    fn scans_only_a_part_of_a_wide_network() {
        let network = network([10, 1, 6, 7], 16);
        let range = network.default_range();
        // The ends of the part are usual addresses inside the wide network.
        assert_eq!(range.to_string(), "10.1.4.0 – 10.1.7.255");
        assert_eq!(range.count(), LARGEST_SCAN);

        let ranges: Vec<_> = network.ranges().collect();
        assert_eq!(ranges.len(), 64);
        assert_eq!(ranges[0].first(), Ipv4Addr::new(10, 1, 0, 1));
        assert_eq!(ranges[63].last(), Ipv4Addr::new(10, 1, 255, 254));
        assert!(ranges.contains(&range));
    }

    #[test]
    fn scans_networks_with_one_or_two_addresses() {
        assert_eq!(network([192, 0, 2, 4], 31).default_range().count(), 2);
        assert_eq!(network([192, 0, 2, 4], 32).default_range().count(), 1);
        assert_eq!(network([192, 0, 2, 5], 30).default_range().count(), 2);
    }

    #[test]
    fn accepts_only_ranges_inside_the_network() {
        let network = network([10, 1, 6, 7], 16);
        let range = |first: [u8; 4], last: [u8; 4]| {
            ScanRange::new(network, first.into(), last.into()).map(ScanRange::count)
        };
        assert_eq!(range([10, 1, 0, 1], [10, 1, 0, 1]), Ok(1));
        assert_eq!(range([10, 1, 0, 1], [10, 1, 4, 0]), Ok(1024));
        assert_eq!(
            range([10, 1, 0, 1], [10, 1, 4, 1]),
            Err(Error::RangeTooLarge {
                count: 1025,
                limit: 1024
            })
        );
        assert_eq!(range([10, 1, 0, 9], [10, 1, 0, 1]), Err(Error::EmptyRange));
        for (first, last) in [
            ([10, 0, 255, 254], [10, 1, 0, 1]),
            ([10, 1, 255, 1], [10, 1, 255, 255]),
            ([10, 1, 0, 0], [10, 1, 0, 1]),
        ] {
            assert!(matches!(range(first, last), Err(Error::OutsideNetwork(_))));
        }
    }

    #[test]
    fn handles_the_shortest_and_longest_prefixes() {
        assert!(network([1, 1, 1, 1], 0).contains(Ipv4Addr::new(200, 1, 1, 1)));
        assert!(!network([1, 1, 1, 1], 32).contains(Ipv4Addr::new(1, 1, 1, 2)));
        assert!(Ipv4Network::new(Ipv4Addr::LOCALHOST, 33).is_err());
        let ipv6 = Ipv6Network::new("2001:db8::1".parse().unwrap(), 64).unwrap();
        assert!(ipv6.contains("2001:db8::ffff".parse().unwrap()));
        assert!(!ipv6.contains("2001:db8:0:1::1".parse().unwrap()));
        assert!(ipv6.is_global());
        let private = Ipv6Network::new("fd00::1".parse().unwrap(), 0).unwrap();
        assert!(!private.is_global());
        assert!(private.contains("::1".parse().unwrap()));
    }

    #[test]
    fn distinguishes_the_internet_from_private_networks() {
        for (address, is_public) in [
            ("8.8.8.8", true),
            ("100.63.255.255", true),
            ("100.64.0.1", false),
            ("100.127.255.254", false),
            ("10.8.0.1", false),
            ("192.168.4.1", false),
            ("169.254.0.1", false),
            ("127.0.0.1", false),
            ("2001:4860:4860::8888", true),
            ("fd00::1", false),
            ("fe80::1", false),
        ] {
            let address = address.parse().unwrap();
            assert_eq!(is_internet_address(address), is_public, "{address}");
        }
    }

    #[test]
    fn a_temporary_address_does_not_change_the_network() {
        let router = Ipv4Addr::new(192, 0, 2, 1);
        let ipv6 = |address: &str| Ipv6Network::new(address.parse().unwrap(), 64).unwrap();
        let mut local = interface("en0", InterfaceKind::WiFi, Some(router));
        local.ipv4 = vec![network([192, 0, 2, 7], 24)];
        local.ipv6 = vec![ipv6("2001:db8::1")];
        let configuration = NetworkConfiguration {
            interfaces: vec![local],
            default_interface: Some("en0".into()),
            dns_servers: vec![router.into()],
        };
        let is_same = |change: &dyn Fn(&mut NetworkConfiguration)| {
            let mut other = configuration.clone();
            change(&mut other);
            configuration.is_same_network(&other)
        };
        assert!(is_same(&|_| {}));
        assert!(is_same(&|other| {
            other.interfaces[0].ipv6.push(ipv6("2001:db8::2"));
        }));
        assert!(!is_same(&|other| other.interfaces[0].ipv6.clear()));
        assert!(!is_same(&|other| other.interfaces[0].router = None));
        assert!(!is_same(&|other| {
            other.interfaces[0].ipv4 = vec![network([192, 0, 2, 8], 24)];
        }));
        assert!(!is_same(&|other| other.interfaces.clear()));
        assert!(!is_same(&|other| other.dns_servers.clear()));
        assert!(!is_same(&|other| {
            let vpn = interface("utun4", InterfaceKind::Vpn, None);
            other.interfaces.push(vpn);
        }));
    }

    #[test]
    fn finds_the_local_interface_below_a_vpn() {
        let router = Some(Ipv4Addr::new(192, 0, 2, 1));
        let mut configuration = NetworkConfiguration {
            interfaces: vec![
                interface("en7", InterfaceKind::Ethernet, None),
                interface("en0", InterfaceKind::WiFi, router),
                interface("utun4", InterfaceKind::Vpn, None),
            ],
            default_interface: Some("utun4".into()),
            dns_servers: Vec::new(),
        };
        assert_eq!(configuration.local().unwrap().name, "en0");
        assert!(configuration.vpn().unwrap().carries_all_traffic);

        configuration.default_interface = Some("en0".into());
        assert_eq!(configuration.local().unwrap().name, "en0");
        assert!(!configuration.vpn().unwrap().carries_all_traffic);
    }
}
