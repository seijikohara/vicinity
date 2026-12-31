//! The invented interfaces of this Mac. The connected interfaces have the
//! addresses of the other pictures.

use std::{
    net::{Ipv4Addr, Ipv6Addr},
    time::{Duration, Instant, SystemTime},
};

use vicinity_core::{
    MacAddress,
    interfaces::{InterfaceDetails, InterfaceReading, InterfaceState, Lease, Traffic},
    network::{Interface, InterfaceKind, Ipv4Network, Ipv6Network, NetworkConfiguration},
};

use super::{interface, office_interface};

/// The time between two readings.
const INTERVAL: Duration = Duration::from_secs(2);
const LEASE: Duration = Duration::from_hours(9);

fn details(
    (display_name, name): (&str, &str),
    index: u32,
    kind: InterfaceKind,
    state: InterfaceState,
) -> InterfaceDetails {
    let last = u8::try_from(index).expect("the numbers are small");
    let has_mac = !matches!(kind, InterfaceKind::Vpn | InterfaceKind::Loopback);
    InterfaceDetails {
        interface: Interface {
            name: name.into(),
            display_name: display_name.into(),
            index,
            kind,
            mac: has_mac.then(|| MacAddress::new([0x02, 0x00, 0x5E, 0x10, 0x00, last])),
            ipv4: Vec::new(),
            ipv6: Vec::new(),
            router: None,
            ipv6_router: None,
            dns_servers: Vec::new(),
        },
        state,
        temporary: Vec::new(),
        search_domains: Vec::new(),
        lease: None,
        mtu: Some(1_500),
        link_speed: None,
        traffic: Some(Traffic::default()),
    }
}

fn ipv4(address: [u8; 4], prefix: u8) -> Ipv4Network {
    let address = Ipv4Addr::from(address);
    Ipv4Network { address, prefix }
}

fn ipv6(address: &str) -> Ipv6Network {
    Ipv6Network {
        address: address.parse().expect("the address is valid"),
        prefix: 64,
    }
}

/// Returns the interfaces of a reading. The counters grow with each `round`.
pub fn interface_reading(start: Instant, round: u32) -> InterfaceReading {
    use InterfaceKind::{Ethernet, Loopback, Other, Vpn, WiFi};
    use InterfaceState::{Connected, NoAddress, NotConnected, Off};
    let time = u64::from(round);

    let mut wifi = details(("Wi-Fi", "en0"), 9, WiFi, Connected);
    wifi.interface = interface();
    let temporary: Ipv6Addr = ipv6("2001:db8:4:0:5c1d:7e02:93ab:41f6").address;
    let link_local = ipv6("fe80::4c6:21ff:fe08:9a23");
    wifi.interface.ipv6.insert(0, link_local);
    wifi.interface.ipv6.push(ipv6(&temporary.to_string()));
    wifi.temporary = vec![temporary];
    wifi.interface.ipv6_router = Some(ipv6("fe80::1").address);
    let name_server = ipv6("2001:db8:4::1").address;
    wifi.interface.dns_servers.push(name_server.into());
    wifi.search_domains = vec!["home.example".into()];
    wifi.lease = Some(Lease::Until(SystemTime::now() + LEASE));
    wifi.link_speed = Some(864_000_000);
    wifi.traffic = Some(Traffic {
        received: 48_213_000_000 + 2_310_000 * time,
        sent: 6_904_000_000 + 148_000 * time,
        ..Traffic::default()
    });

    let mut cable = details(("USB 10/100/1000 LAN", "en7"), 14, Ethernet, Connected);
    cable.interface = Interface {
        // Each interface has another hardware address.
        mac: cable.interface.mac,
        ..office_interface()
    };
    let router = cable.interface.router;
    cable.interface.dns_servers = router.map(Into::into).into_iter().collect();
    cable.lease = Some(Lease::Unlimited);
    cable.link_speed = Some(1_000_000_000);
    cable.traffic = Some(Traffic {
        received: 912_400_000 + 21_000 * time,
        sent: 87_300_000 + 9_000 * time,
        ..Traffic::default()
    });

    let mut vpn = details(("VPN", "utun4"), 20, Vpn, Connected);
    vpn.interface.ipv4 = vec![ipv4([10, 99, 0, 6], 32)];
    vpn.mtu = Some(1_400);
    vpn.traffic = Some(Traffic {
        received: 73_800_000 + 400 * time,
        sent: 12_100_000,
        ..Traffic::default()
    });

    let mut loopback = details(("Loopback", "lo0"), 1, Loopback, Connected);
    loopback.interface.ipv4 = vec![ipv4([127, 0, 0, 1], 8)];
    loopback.mtu = Some(16_384);

    let mut direct = details(
        ("Apple Wireless Direct Link", "awdl0"),
        11,
        Other,
        NoAddress,
    );
    direct.interface.ipv6 = vec![ipv6("fe80::2c5e:10ff:fe00:b")];

    let mut reading = InterfaceReading {
        at: start + INTERVAL * round,
        interfaces: vec![
            wifi,
            cable,
            vpn,
            loopback,
            direct,
            details(("Thunderbolt 1", "en1"), 5, Ethernet, NotConnected),
            details(("Thunderbolt Bridge", "bridge0"), 8, Other, NotConnected),
            details(("Wi-Fi access point", "ap1"), 10, Other, Off),
        ],
        default_interface: Some("en0".into()),
    };
    reading.sort();
    reading
}

/// Returns a reading with two problems of the interface `en7`.
pub fn problem_reading(start: Instant, round: u32) -> InterfaceReading {
    let mut reading = interface_reading(start, round);
    for details in &mut reading.interfaces {
        if details.interface.name == "en7" {
            let home = interface();
            details.interface.ipv4 = vec![ipv4([192, 168, 4, 40], 24)];
            details.interface.router = home.router;
            details.interface.dns_servers = home.dns_servers;
            details.traffic = details.traffic.map(|traffic| Traffic {
                receive_errors: 1_204 + 7 * u64::from(round),
                send_errors: 3,
                ..traffic
            });
        }
    }
    reading
}

/// Returns the configuration that belongs to the readings.
pub fn interface_configuration() -> NetworkConfiguration {
    let reading = interface_reading(Instant::now(), 0);
    let interfaces = reading.interfaces.into_iter();
    let interfaces: Vec<Interface> = interfaces
        .filter(|details| details.is_in_use())
        .map(|details| details.interface)
        .filter(|interface| interface.kind != InterfaceKind::Loopback)
        .collect();
    NetworkConfiguration {
        dns_servers: interfaces[0].dns_servers.clone(),
        default_interface: reading.default_interface,
        interfaces,
    }
}
