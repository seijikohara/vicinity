//! The devices of the invented network.

use std::{net::IpAddr, time::Duration};

use jiff::{SignedDuration, Timestamp};
use vicinity_core::{
    MacAddress,
    classification::DeviceKind,
    device::{Device, DeviceCollector, DeviceKey, Neighbor, Observation, Service},
    inventory::{Coverage, Inventory},
    protocol::{
        mdns::BonjourHost,
        netbios::NodeStatus,
        ssdp::UpnpDescription,
        ws_discovery::{DeviceDescription, DeviceType},
    },
};

use super::{ROUTER, interface, network_id, now};

/// The end of the address of the file server.
const FILE_SERVER: u8 = 40;

/// A device that announces itself through Bonjour.
struct Host {
    last: u8,
    mac: [u8; 6],
    name: Option<&'static str>,
    host_name: &'static str,
    model: Option<&'static str>,
    manufacturer: Option<&'static str>,
    services: &'static [(&'static str, u16)],
}

const HOSTS: [Host; 11] = [
    Host {
        last: 31,
        mac: [0x5C, 0xAA, 0xFD, 0x31, 0x00, 0x01],
        name: Some("Living room"),
        host_name: "Sonos-5CAAFD310001",
        model: Some("Sonos Era 100"),
        manufacturer: Some("Sonos"),
        services: &[("_sonos._tcp", 1443), ("_spotify-connect._tcp", 1400)],
    },
    Host {
        last: 32,
        mac: [0x5C, 0xAA, 0xFD, 0x32, 0x00, 0x02],
        name: Some("Kitchen"),
        host_name: "Sonos-5CAAFD320002",
        model: Some("Sonos One"),
        manufacturer: Some("Sonos"),
        services: &[("_sonos._tcp", 1443)],
    },
    Host {
        last: FILE_SERVER,
        mac: [0x00, 0x11, 0x32, 0x40, 0x00, 0x03],
        name: Some("Archive"),
        host_name: "archive",
        model: Some("DiskStation DS923+"),
        manufacturer: Some("Synology"),
        services: &[
            ("_smb._tcp", 445),
            ("_adisk._tcp", 9),
            ("_http._tcp", 5000),
            ("_ssh._tcp", 22),
        ],
    },
    Host {
        last: 45,
        mac: [0x00, 0x80, 0x77, 0x45, 0x00, 0x04],
        name: Some("Brother HL-L2375DW"),
        host_name: "BRW008077450004",
        model: Some("HL-L2375DW series"),
        manufacturer: Some("Brother"),
        services: &[("_ipp._tcp", 631), ("_http._tcp", 80)],
    },
    Host {
        last: 51,
        mac: [0xF0, 0x18, 0x98, 0x51, 0x00, 0x05],
        name: Some("Leo’s MacBook Air"),
        host_name: "Leos-MacBook-Air",
        model: Some("MacBookAir10,1"),
        manufacturer: None,
        services: &[("_companion-link._tcp", 49_160)],
    },
    Host {
        last: 52,
        mac: [0xAE, 0x41, 0x07, 0x52, 0x00, 0x06],
        name: Some("Mina’s iPhone"),
        host_name: "Minas-iPhone",
        model: Some("iPhone16,1"),
        manufacturer: None,
        services: &[("_companion-link._tcp", 49_152)],
    },
    Host {
        last: 53,
        mac: [0xD2, 0x7B, 0x61, 0x53, 0x00, 0x07],
        name: Some("Ana’s iPad"),
        host_name: "Anas-iPad",
        model: Some("iPad14,3"),
        manufacturer: None,
        services: &[("_companion-link._tcp", 49_153)],
    },
    Host {
        last: 60,
        mac: [0x90, 0xDD, 0x5D, 0x60, 0x00, 0x08],
        name: Some("Apple TV"),
        host_name: "Apple-TV",
        model: Some("AppleTV14,1"),
        manufacturer: None,
        services: &[("_airplay._tcp", 7000), ("_raop._tcp", 7000)],
    },
    Host {
        last: 71,
        mac: [0x00, 0x17, 0x88, 0x71, 0x00, 0x09],
        name: Some("Hue Bridge"),
        host_name: "001788710009",
        model: Some("BSB002"),
        manufacturer: Some("Signify"),
        services: &[("_hap._tcp", 8080), ("_matter._tcp", 5540)],
    },
    Host {
        last: 72,
        mac: [0xB8, 0x27, 0xEB, 0x72, 0x00, 0x0A],
        name: None,
        host_name: "raspberrypi",
        model: None,
        manufacturer: None,
        services: &[("_ssh._tcp", 22), ("_workstation._tcp", 9)],
    },
    Host {
        last: 80,
        mac: [0x98, 0xB6, 0xE9, 0x80, 0x00, 0x0B],
        name: None,
        host_name: "nintendo-switch",
        model: None,
        manufacturer: None,
        services: &[],
    },
];

fn address(last: u8) -> IpAddr {
    [192, 168, 4, last].into()
}

fn observe_host(collector: &mut DeviceCollector, host: &Host) {
    collector.observe(Observation::Neighbor(Neighbor {
        address: address(host.last),
        mac: MacAddress::new(host.mac),
    }));
    let services = host.services.iter().map(|(kind, port)| Service {
        kind: (*kind).into(),
        name: host.name.unwrap_or(host.host_name).into(),
        port: Some(*port),
    });
    let mut addresses = vec![address(host.last)];
    if !host.services.is_empty() {
        let link_local = [0xfe80, 0, 0, 0, 0x1c, 0x2dff, 0xfe00, host.last.into()];
        addresses.push(IpAddr::from(link_local));
    }
    collector.observe(Observation::Bonjour(BonjourHost {
        host_name: host.host_name.into(),
        name: host.name.map(Into::into),
        model: host.model.map(Into::into),
        manufacturer: host.manufacturer.map(Into::into),
        addresses,
        services: services.collect(),
    }));
}

/// Returns the devices that the user knows.
pub fn devices() -> Vec<Device> {
    let mut collector = DeviceCollector::default();
    let router = address(1);
    collector.observe(Observation::Neighbor(Neighbor {
        address: router,
        mac: ROUTER,
    }));
    collector.observe(Observation::Router(router));
    collector.observe(Observation::Upnp {
        address: router,
        description: UpnpDescription {
            name: Some("Dream Router".into()),
            manufacturer: Some("Ubiquiti".into()),
            model: Some("UDR".into()),
            kind: Some("InternetGatewayDevice".into()),
        },
    });
    let interface = interface();
    collector.observe(Observation::ThisMac {
        address: interface.ipv4[0].address.into(),
        mac: interface.mac,
        name: Some("Mina’s MacBook Pro".into()),
    });
    for host in &HOSTS {
        observe_host(&mut collector, host);
    }
    for (last, kind) in [
        (FILE_SERVER, DeviceType::Computer),
        (45, DeviceType::Printer),
    ] {
        collector.observe(Observation::WsDiscovery {
            address: address(last),
            description: DeviceDescription {
                types: vec![kind],
                ..DeviceDescription::default()
            },
        });
    }
    collector.observe(Observation::Neighbor(Neighbor {
        address: address(90),
        mac: MacAddress::new([0x00, 0x14, 0x22, 0x90, 0x00, 0x0C]),
    }));
    collector.observe(Observation::NetBios {
        address: address(90),
        status: NodeStatus {
            name: "STUDIO-PC".into(),
            group: Some("WORKGROUP".into()),
            mac: None,
            is_file_server: true,
        },
    });
    collector.devices()
}

/// Returns the device with the most open ports.
pub fn file_server() -> DeviceKey {
    let devices = devices();
    let mut devices = devices.iter();
    let device = devices.find(|device| device.addresses.contains(&address(FILE_SERVER)));
    device.expect("the network has a file server").key()
}

/// Returns the devices that the user knows and that are in the network. The game
/// console and the old computer left the network.
pub fn present_devices() -> Vec<Device> {
    let mut devices = devices();
    devices.retain(|device| {
        let is_away = |last| device.addresses.contains(&address(last));
        !is_away(80) && !is_away(90)
    });
    devices
}

/// Returns the devices that appeared today. The second device sleeps, so it does
/// not answer.
pub fn new_devices() -> Vec<Device> {
    let mut collector = DeviceCollector::default();
    for (last, mac) in [
        (114, [0x24, 0x0A, 0xC4, 0x14, 0x00, 0x0D]),
        (121, [0x6E, 0x19, 0xF3, 0x21, 0x00, 0x0E]),
    ] {
        collector.observe(Observation::Neighbor(Neighbor {
            address: address(last),
            mac: MacAddress::new(mac),
        }));
    }
    collector.observe(Observation::Echo {
        address: address(114),
        latency: Duration::from_millis(11),
    });
    collector.devices()
}

/// Returns the remembered devices after several scans.
pub fn inventory() -> Inventory {
    let mut inventory = Inventory::default();
    let hours = |hours| now() - SignedDuration::from_hours(hours);
    let range = interface().ipv4[0].default_range();
    let mut scan = |devices: &[Device], at: Timestamp| {
        inventory.update(
            &network_id(),
            Some("Hinoki"),
            devices,
            Coverage::Complete(range),
            at,
        );
    };
    let all = devices();
    scan(&all, hours(19 * 24));
    let mut present = present_devices();
    for age in [70, 50, 27] {
        scan(&present, hours(age));
    }
    present.extend(new_devices());
    scan(&present, now() - SignedDuration::from_mins(3));

    let record = inventory.network_mut(&network_id());
    let device = |last: u8| {
        let device = all
            .iter()
            .find(|device| device.addresses.contains(&address(last)));
        device.map_or(DeviceKey::Address(address(last)), Device::key)
    };
    if let Some(raspberry) = record.and_then(|record| record.device_mut(&device(72))) {
        raspberry.custom_name = Some("Weather station".into());
        raspberry.custom_kind = Some(DeviceKind::Iot);
        raspberry.notes = Some("On the balcony, behind the plants".into());
    }
    inventory
}
