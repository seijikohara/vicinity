//! The devices of the local network, combined from the answers of a scan.

use std::{
    collections::HashMap,
    fmt,
    net::{IpAddr, Ipv6Addr},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{
    MacAddress,
    classification::{Classification, DeviceKind, classify},
    protocol::{
        mdns::BonjourHost,
        netbios::NodeStatus,
        ssdp::UpnpDescription,
        ws_discovery::{DeviceDescription, DeviceType},
    },
    vendor::vendor,
};

/// An entry of the tables that translate IP addresses to hardware addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Neighbor {
    /// The IP address.
    pub address: IpAddr,
    /// The hardware address.
    pub mac: MacAddress,
}

/// Identifies a device across scans.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKey {
    /// The hardware address. A device with a private address can change it.
    Mac(MacAddress),
    /// The IP address of a device whose hardware address is unknown.
    Address(IpAddr),
}

impl fmt::Display for DeviceKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mac(mac) => mac.fmt(formatter),
            Self::Address(address) => address.fmt(formatter),
        }
    }
}

/// A service that a device announces through Bonjour.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Service {
    /// The kind, such as `_ipp._tcp`.
    pub kind: String,
    /// The name of the service.
    pub name: String,
    /// The port.
    pub port: Option<u16>,
}

impl Service {
    /// Returns what the service does, or its kind if the kind is unknown.
    pub fn label(&self) -> &str {
        match self.kind.as_str() {
            "_airplay._tcp" => "AirPlay",
            "_raop._tcp" => "AirPlay audio",
            "_companion-link._tcp" => "Apple device link",
            "_googlecast._tcp" => "Google Cast",
            "_hap._tcp" | "_hap._udp" => "HomeKit accessory",
            "_matter._tcp" => "Matter accessory",
            "_homekit._tcp" => "HomeKit hub",
            "_http._tcp" => "Website",
            "_https._tcp" => "Encrypted website",
            "_ipp._tcp" | "_ipps._tcp" | "_printer._tcp" | "_pdl-datastream._tcp" => "Printer",
            "_scanner._tcp" | "_uscan._tcp" | "_uscans._tcp" => "Scanner",
            "_smb._tcp" => "File sharing (SMB)",
            "_afpovertcp._tcp" => "File sharing (AFP)",
            "_nfs._tcp" => "File sharing (NFS)",
            "_adisk._tcp" => "Time Machine",
            "_ssh._tcp" => "SSH",
            "_sftp-ssh._tcp" => "File transfer (SFTP)",
            "_rfb._tcp" => "Screen sharing",
            "_rtsp._tcp" => "Video stream",
            "_sonos._tcp" => "Sonos",
            "_spotify-connect._tcp" => "Spotify Connect",
            "_workstation._tcp" => "Computer",
            _ => &self.kind,
        }
    }
}

/// A device of the local network.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// The hardware address.
    pub mac: Option<MacAddress>,
    /// The company that made the network interface. `None` for a private address.
    pub vendor: Option<String>,
    /// The IPv4 and IPv6 addresses in ascending order.
    pub addresses: Vec<IpAddr>,
    /// The best name that the device announces.
    pub name: Option<String>,
    /// The name in the network, without the domain.
    pub host_name: Option<String>,
    /// The manufacturer that the device announces.
    pub manufacturer: Option<String>,
    /// The model that the device announces.
    pub model: Option<String>,
    /// The services that the device announces.
    pub services: Vec<Service>,
    /// The kind of the UPnP device, such as `MediaRenderer`.
    pub upnp_kind: Option<String>,
    /// Whether the device answered as a Windows computer or a file server.
    pub has_netbios: bool,
    /// Whether the device answered through WS-Discovery.
    pub has_ws_discovery: bool,
    /// The known types that the device announces through WS-Discovery.
    pub ws_discovery_types: Vec<DeviceType>,
    /// The time until the latest answer.
    pub latency: Option<Duration>,
    /// Whether the device itself sent an answer or an announcement. The address
    /// tables and the name server can also contain a device that left.
    pub has_answered: bool,
    /// Whether the scan sent a request to an IPv6 address of the device. The range
    /// of a scan tells which IPv4 addresses the scan asked.
    pub is_asked_over_ipv6: bool,
    /// Whether the device is the router.
    pub is_router: bool,
    /// Whether the device is this Mac.
    pub is_this_mac: bool,
    /// The presumed kind and the reasons.
    pub classification: Classification,
}

impl Device {
    fn new(address: IpAddr) -> Self {
        Self {
            mac: None,
            vendor: None,
            addresses: vec![address],
            name: None,
            host_name: None,
            manufacturer: None,
            model: None,
            services: Vec::new(),
            upnp_kind: None,
            has_netbios: false,
            has_ws_discovery: false,
            ws_discovery_types: Vec::new(),
            latency: None,
            has_answered: false,
            is_asked_over_ipv6: false,
            is_router: false,
            is_this_mac: false,
            classification: Classification::default(),
        }
    }

    /// Returns the value that identifies the device in the next scan.
    pub fn key(&self) -> DeviceKey {
        // A device always has at least one address.
        self.mac
            .map_or_else(|| DeviceKey::Address(self.addresses[0]), DeviceKey::Mac)
    }

    /// Returns whether the device hides its real hardware address.
    pub fn has_private_mac(&self) -> bool {
        self.mac.is_some_and(MacAddress::is_private)
    }

    /// Returns the best name, or else the model, the vendor, or the address.
    pub fn label(&self) -> String {
        [&self.name, &self.host_name, &self.model]
            .into_iter()
            .flatten()
            .next()
            .cloned()
            .or_else(|| Some(format!("{} device", self.vendor.as_ref()?)))
            .unwrap_or_else(|| self.addresses[0].to_string())
    }

    /// Returns the presumed kind.
    pub fn kind(&self) -> DeviceKind {
        self.classification.kind
    }

    fn merge(&mut self, other: Self) {
        fn fill<T>(target: &mut Option<T>, source: Option<T>) {
            if target.is_none() {
                *target = source;
            }
        }
        for address in other.addresses {
            self.add_address(address);
        }
        fill(&mut self.name, other.name);
        fill(&mut self.host_name, other.host_name);
        fill(&mut self.manufacturer, other.manufacturer);
        fill(&mut self.model, other.model);
        fill(&mut self.upnp_kind, other.upnp_kind);
        fill(&mut self.latency, other.latency);
        self.add_services(&other.services);
        self.has_netbios |= other.has_netbios;
        self.has_ws_discovery |= other.has_ws_discovery;
        self.add_ws_discovery_types(&other.ws_discovery_types);
        self.has_answered |= other.has_answered;
        self.is_asked_over_ipv6 |= other.is_asked_over_ipv6;
        self.is_router |= other.is_router;
        self.is_this_mac |= other.is_this_mac;
    }

    fn add_address(&mut self, address: IpAddr) {
        if let Err(index) = self.addresses.binary_search(&address) {
            self.addresses.insert(index, address);
        }
    }

    fn add_services(&mut self, services: &[Service]) {
        for service in services {
            if !self.services.contains(service) {
                self.services.push(service.clone());
            }
        }
    }

    fn add_ws_discovery_types(&mut self, types: &[DeviceType]) {
        for kind in types {
            if let Err(index) = self.ws_discovery_types.binary_search(kind) {
                self.ws_discovery_types.insert(index, *kind);
            }
        }
    }
}

/// A fact about a device that a scan found.
#[derive(Clone, Debug, PartialEq)]
pub enum Observation {
    /// The address tables contain the device.
    Neighbor(Neighbor),
    /// The device answered an echo request.
    Echo {
        /// The address of the device.
        address: IpAddr,
        /// The time until the answer.
        latency: Duration,
    },
    /// The scan sent an echo request to the IPv6 address of the device.
    AskedOverIpv6(Ipv6Addr),
    /// The device announces itself through Bonjour.
    Bonjour(BonjourHost),
    /// The device describes itself through UPnP.
    Upnp {
        /// The address of the device.
        address: IpAddr,
        /// The description.
        description: UpnpDescription,
    },
    /// The device answered as a Windows computer or a file server.
    NetBios {
        /// The address of the device.
        address: IpAddr,
        /// The names.
        status: NodeStatus,
    },
    /// The device answered through WS-Discovery.
    WsDiscovery {
        /// The address of the device.
        address: IpAddr,
        /// The description. A device can announce only its types.
        description: DeviceDescription,
    },
    /// The name server of the local network knows a name for the address.
    ReverseName {
        /// The address of the device.
        address: IpAddr,
        /// The name.
        name: String,
    },
    /// The device is the router.
    Router(IpAddr),
    /// The address belongs to this Mac.
    ThisMac {
        /// The address of this Mac.
        address: IpAddr,
        /// The hardware address of this Mac.
        mac: Option<MacAddress>,
        /// The name of this Mac.
        name: Option<String>,
    },
}

/// Combines the facts about each device.
///
/// Two addresses belong to the same device if they have the same hardware
/// address, or if the device announces both addresses.
#[derive(Clone, Debug, Default)]
pub struct DeviceCollector {
    /// Merged devices leave an empty place, so the numbers of the others stay
    /// valid.
    devices: Vec<Option<Device>>,
    by_address: HashMap<IpAddr, usize>,
    by_mac: HashMap<MacAddress, usize>,
}

impl DeviceCollector {
    /// Adds a fact, and returns the device that it describes.
    ///
    /// Returns `None` if the fact describes no device, or if it changes nothing.
    pub fn observe(&mut self, observation: Observation) -> Option<&Device> {
        let count = self.by_address.len();
        let index = match &observation {
            Observation::Neighbor(neighbor) => {
                if !neighbor.mac.is_device() {
                    return None;
                }
                self.find(neighbor.address, Some(neighbor.mac))
            }
            Observation::ThisMac { address, mac, .. } => self.find(*address, *mac),
            Observation::Bonjour(host) => {
                let mut addresses = host.addresses.iter();
                let mut index = self.find(*addresses.next()?, None);
                for address in addresses {
                    let other = self.find(*address, None);
                    index = self.join(index, other);
                }
                index
            }
            Observation::Echo { address, .. }
            | Observation::Upnp { address, .. }
            | Observation::NetBios { address, .. }
            | Observation::WsDiscovery { address, .. }
            | Observation::ReverseName { address, .. }
            | Observation::Router(address) => self.find(*address, None),
            Observation::AskedOverIpv6(address) => self.find((*address).into(), None),
        };
        let device = self.devices[index].as_mut()?;
        let before = device.clone();
        apply(device, observation);
        device.vendor = device.mac.and_then(vendor).map(String::from);
        device.classification = classify(device);
        let is_new = self.by_address.len() > count;
        (is_new || *device != before).then_some(device)
    }

    /// Returns all devices. The router and this Mac come first, then the others
    /// in the order of their addresses.
    pub fn devices(&self) -> Vec<Device> {
        let mut devices: Vec<_> = self.devices.iter().flatten().cloned().collect();
        devices.sort_by_key(|device| (!device.is_router, !device.is_this_mac, device.addresses[0]));
        devices
    }

    /// Returns the position of the device with `address`. A new device gets a
    /// new position.
    fn find(&mut self, address: IpAddr, mac: Option<MacAddress>) -> usize {
        let index = *self.by_address.entry(address).or_insert_with(|| {
            self.devices.push(Some(Device::new(address)));
            self.devices.len() - 1
        });
        let Some(mac) = mac else {
            return index;
        };
        let known = self.devices[index].as_ref().and_then(|device| device.mac);
        if known.is_some_and(|known| known != mac) {
            // The address moved to another device.
            let owner = *self.by_mac.entry(mac).or_insert_with(|| {
                self.devices.push(Some(Device {
                    mac: Some(mac),
                    ..Device::new(address)
                }));
                self.devices.len() - 1
            });
            self.move_address(address, index, owner);
            return owner;
        }
        let owner = *self.by_mac.entry(mac).or_insert(index);
        let index = self.join(owner, index);
        if let Some(device) = &mut self.devices[index] {
            device.mac = Some(mac);
        }
        index
    }

    fn move_address(&mut self, address: IpAddr, from: usize, to: usize) {
        self.by_address.insert(address, to);
        if let Some(device) = &mut self.devices[to] {
            device.add_address(address);
        }
        if let Some(device) = &mut self.devices[from]
            && device.addresses.len() > 1
        {
            device.addresses.retain(|other| *other != address);
        }
    }

    /// Merges two devices, and returns the position of the result. Devices with
    /// different hardware addresses stay separate.
    fn join(&mut self, first: usize, second: usize) -> usize {
        if first == second {
            return first;
        }
        let mac = |index: usize| self.devices[index].as_ref().and_then(|device| device.mac);
        let (target, source) = match (mac(first), mac(second)) {
            (Some(_), Some(_)) => return first,
            (None, Some(_)) => (second, first),
            _ => (first, second),
        };
        if let Some(merged) = self.devices[source].take() {
            for address in &merged.addresses {
                self.by_address.insert(*address, target);
            }
            if let Some(device) = &mut self.devices[target] {
                device.merge(merged);
            }
        }
        target
    }
}

fn apply(device: &mut Device, observation: Observation) {
    device.has_answered |= match observation {
        Observation::Echo { .. }
        | Observation::Bonjour(_)
        | Observation::Upnp { .. }
        | Observation::NetBios { .. }
        | Observation::WsDiscovery { .. }
        | Observation::ThisMac { .. } => true,
        Observation::Neighbor(_)
        | Observation::AskedOverIpv6(_)
        | Observation::ReverseName { .. }
        | Observation::Router(_) => false,
    };
    match observation {
        Observation::Neighbor(_) => {}
        Observation::Echo { latency, .. } => device.latency = Some(latency),
        Observation::AskedOverIpv6(_) => device.is_asked_over_ipv6 = true,
        Observation::Bonjour(host) => {
            device.name = host.name.or_else(|| device.name.take());
            device.host_name = Some(host.host_name);
            device.model = host.model.or_else(|| device.model.take());
            device.manufacturer = host.manufacturer.or_else(|| device.manufacturer.take());
            device.add_services(&host.services);
        }
        Observation::Upnp { description, .. } => {
            device.name = device.name.take().or(description.name);
            device.model = device.model.take().or(description.model);
            device.manufacturer = device.manufacturer.take().or(description.manufacturer);
            device.upnp_kind = device.upnp_kind.take().or(description.kind);
        }
        Observation::NetBios { status, .. } => {
            device.has_netbios = true;
            device.host_name = device.host_name.take().or(Some(status.name));
        }
        Observation::WsDiscovery { description, .. } => {
            device.has_ws_discovery = true;
            device.add_ws_discovery_types(&description.types);
            let computer_name = description.computer_name;
            device.host_name = device.host_name.take().or(computer_name.clone());
            // The name server can know an automatic name instead of the name of
            // the computer, so the name for the user also has the value.
            let name = computer_name.or(description.name);
            device.name = device.name.take().or(name);
            device.model = device.model.take().or(description.model);
            device.manufacturer = device.manufacturer.take().or(description.manufacturer);
        }
        Observation::ReverseName { name, .. } => {
            let label = name.split('.').next().unwrap_or(&name).to_owned();
            device.host_name = device.host_name.take().or(Some(label));
        }
        Observation::Router(_) => device.is_router = true,
        Observation::ThisMac { name, .. } => {
            device.is_this_mac = true;
            device.name = name.or_else(|| device.name.take());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const MAC: MacAddress = MacAddress::new([0x00, 0x03, 0x93, 0, 0, 1]);
    const OTHER_MAC: MacAddress = MacAddress::new([0x00, 0x03, 0x93, 0, 0, 2]);

    fn address(last: u8) -> IpAddr {
        Ipv4Addr::new(192, 0, 2, last).into()
    }

    fn ipv6() -> IpAddr {
        "fe80::1".parse().unwrap()
    }

    fn neighbor(address: IpAddr, mac: MacAddress) -> Observation {
        Observation::Neighbor(Neighbor { address, mac })
    }

    fn collect(observations: impl IntoIterator<Item = Observation>) -> Vec<Device> {
        let mut collector = DeviceCollector::default();
        for observation in observations {
            collector.observe(observation);
        }
        collector.devices()
    }

    #[test]
    fn joins_addresses_with_the_same_hardware_address() {
        let devices = collect([
            Observation::Echo {
                address: address(9),
                latency: Duration::from_millis(3),
            },
            neighbor(ipv6(), MAC),
            neighbor(address(9), MAC),
        ]);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].addresses, [address(9), ipv6()]);
        assert_eq!(devices[0].vendor.as_deref(), Some("Apple"));
        assert_eq!(devices[0].latency, Some(Duration::from_millis(3)));
        assert_eq!(devices[0].key(), DeviceKey::Mac(MAC));
        assert_eq!(devices[0].label(), "Apple device");
    }

    #[test]
    fn joins_the_addresses_that_a_device_announces() {
        let devices = collect([
            neighbor(address(9), MAC),
            Observation::Echo {
                address: ipv6(),
                latency: Duration::from_millis(3),
            },
            Observation::Bonjour(BonjourHost {
                host_name: "studio".into(),
                name: Some("Studio".into()),
                addresses: vec![ipv6(), address(9)],
                ..BonjourHost::default()
            }),
        ]);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].addresses.len(), 2);
        assert_eq!(devices[0].mac, Some(MAC));
        assert_eq!(devices[0].label(), "Studio");
    }

    #[test]
    fn keeps_devices_with_different_hardware_addresses_apart() {
        let announcement = Observation::Bonjour(BonjourHost {
            host_name: "shared".into(),
            addresses: vec![address(8), address(9)],
            ..BonjourHost::default()
        });
        let devices = collect([
            neighbor(address(8), MAC),
            neighbor(address(9), OTHER_MAC),
            announcement,
        ]);
        assert_eq!(devices.len(), 2);
    }

    #[test]
    fn follows_an_address_that_moves_to_another_device() {
        let devices = collect([
            neighbor(address(8), MAC),
            neighbor(address(9), MAC),
            neighbor(address(9), OTHER_MAC),
            neighbor(address(7), OTHER_MAC),
        ]);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].addresses, [address(7), address(9)]);
        assert_eq!(devices[1].addresses, [address(8)]);
    }

    #[test]
    fn reports_only_changes() {
        let mut collector = DeviceCollector::default();
        assert!(collector.observe(neighbor(address(9), MAC)).is_some());
        assert!(collector.observe(neighbor(address(9), MAC)).is_none());
        let group = MacAddress::new([0xff; 6]);
        assert!(collector.observe(neighbor(address(255), group)).is_none());
        assert_eq!(collector.devices().len(), 1);
        let router = Observation::Router(address(9));
        assert!(collector.observe(router.clone()).unwrap().is_router);
        assert!(collector.observe(router).is_none());
    }

    #[test]
    fn prefers_the_name_that_the_user_gave() {
        let devices = collect([
            Observation::ReverseName {
                address: address(9),
                name: "dhcp-9.example.com".into(),
            },
            Observation::Upnp {
                address: address(9),
                description: UpnpDescription {
                    name: Some("Generic TV".into()),
                    ..UpnpDescription::default()
                },
            },
            Observation::Bonjour(BonjourHost {
                host_name: "tv".into(),
                name: Some("Living room".into()),
                addresses: vec![address(9)],
                ..BonjourHost::default()
            }),
        ]);
        assert_eq!(devices[0].name.as_deref(), Some("Living room"));
        assert_eq!(devices[0].host_name.as_deref(), Some("tv"));
    }

    #[test]
    fn combines_the_descriptions_of_ws_discovery() {
        let description = |description| Observation::WsDiscovery {
            address: address(9),
            description,
        };
        let types = |types: &[DeviceType]| {
            description(DeviceDescription {
                types: types.to_vec(),
                ..DeviceDescription::default()
            })
        };
        let printer = description(DeviceDescription {
            name: Some("EPSON ET-2850 Series".into()),
            manufacturer: Some("EPSON".into()),
            model: Some("ET-2850 Series".into()),
            ..DeviceDescription::default()
        });
        let devices = collect([
            types(&[DeviceType::Scanner]),
            types(&[DeviceType::Printer, DeviceType::Scanner]),
            printer,
        ]);
        assert_eq!(devices.len(), 1);
        assert!(devices[0].has_ws_discovery);
        assert_eq!(
            devices[0].ws_discovery_types,
            [DeviceType::Printer, DeviceType::Scanner]
        );
        assert_eq!(devices[0].name.as_deref(), Some("EPSON ET-2850 Series"));
        assert_eq!(devices[0].manufacturer.as_deref(), Some("EPSON"));
        assert_eq!(devices[0].model.as_deref(), Some("ET-2850 Series"));

        // The name server often knows only an automatic name.
        let computer = description(DeviceDescription {
            types: vec![DeviceType::Computer],
            computer_name: Some("STUDIO-PC".into()),
            ..DeviceDescription::default()
        });
        let devices = collect([
            Observation::ReverseName {
                address: address(9),
                name: "dhcp-9.example.com".into(),
            },
            computer.clone(),
        ]);
        assert_eq!(devices[0].label(), "STUDIO-PC");
        assert_eq!(devices[0].host_name.as_deref(), Some("dhcp-9"));
        let devices = collect([computer]);
        assert_eq!(devices[0].host_name.as_deref(), Some("STUDIO-PC"));
    }

    #[test]
    fn keeps_the_types_of_merged_devices() {
        let answer = |address, kind| Observation::WsDiscovery {
            address,
            description: DeviceDescription {
                types: vec![kind],
                ..DeviceDescription::default()
            },
        };
        let devices = collect([
            answer(address(9), DeviceType::Scanner),
            answer(ipv6(), DeviceType::Printer),
            neighbor(address(9), MAC),
            neighbor(ipv6(), MAC),
        ]);
        assert_eq!(devices.len(), 1);
        assert_eq!(
            devices[0].ws_discovery_types,
            [DeviceType::Printer, DeviceType::Scanner]
        );
    }

    #[test]
    fn distinguishes_answers_from_entries_of_a_table() {
        let has_answered = |observations: Vec<Observation>| collect(observations)[0].has_answered;
        let address = address(9);
        assert!(!has_answered(vec![
            neighbor(address, MAC),
            Observation::Router(address),
            Observation::ReverseName {
                address,
                name: "dhcp-9.example.com".into(),
            },
        ]));
        let answers = [
            Observation::Echo {
                address,
                latency: Duration::from_millis(3),
            },
            Observation::Bonjour(BonjourHost {
                addresses: vec![address],
                ..BonjourHost::default()
            }),
            Observation::Upnp {
                address,
                description: UpnpDescription::default(),
            },
            Observation::NetBios {
                address,
                status: NodeStatus {
                    name: "PC".into(),
                    group: None,
                    mac: None,
                    is_file_server: false,
                },
            },
            Observation::WsDiscovery {
                address,
                description: DeviceDescription::default(),
            },
            Observation::ThisMac {
                address,
                mac: None,
                name: None,
            },
        ];
        for answer in answers {
            assert!(
                has_answered(vec![neighbor(address, MAC), answer.clone()]),
                "{answer:?}"
            );
        }
        // An answer over IPv6 counts for the entire device.
        assert!(has_answered(vec![
            Observation::Echo {
                address: ipv6(),
                latency: Duration::from_millis(3),
            },
            neighbor(address, MAC),
            neighbor(ipv6(), MAC),
        ]));
    }

    #[test]
    fn puts_the_router_and_this_mac_first() {
        let devices = collect([
            neighbor(address(2), OTHER_MAC),
            Observation::ThisMac {
                address: address(30),
                mac: Some(MAC),
                name: Some("My Mac".into()),
            },
            Observation::Router(address(254)),
        ]);
        let order: Vec<_> = devices.iter().map(|device| device.addresses[0]).collect();
        assert_eq!(order, [address(254), address(30), address(2)]);
        assert!(devices[1].is_this_mac);
    }
}
