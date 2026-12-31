//! Reads the state and the counters of all network interfaces. Reading sends
//! nothing to the network.

use std::{
    ffi::CStr,
    io,
    net::Ipv6Addr,
    os::fd::AsRawFd as _,
    ptr,
    time::{Duration, Instant, SystemTime},
};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFBoolean, CFString};
use objc2_system_configuration::{
    DHCPInfoGetLeaseExpirationTime, DHCPInfoGetLeaseStartTime, SCDynamicStore,
};
use socket2::{Domain, Socket, Type};
use vicinity_core::{
    interfaces::{InterfaceDetails, InterfaceReading, InterfaceState, Lease, Traffic},
    network::{Interface, InterfaceKind},
};

use crate::{
    Error,
    configuration::{
        Content, Service, add_services, create_store, default_interface, dictionary, new_interface,
        read_addresses, read_dns_servers, read_hardware, read_services, service_order, string,
        strings,
    },
};

/// The seconds from 1970 to 2001, where the times of Core Foundation start.
const CORE_FOUNDATION_EPOCH: f64 = 978_307_200.;
/// The names of the interfaces that macOS creates without a name for the user.
const SYSTEM_NAMES: [(&str, &str); 7] = [
    ("ap", "Wi-Fi access point"),
    ("awdl", "Apple Wireless Direct Link"),
    ("bridge", "Shared network"),
    ("gif", "Generic tunnel"),
    ("llw", "Low-latency Wi-Fi"),
    ("stf", "6to4 tunnel"),
    ("vmenet", "Virtual machine"),
];
/// The name of a tunnel without an address that reaches other devices.
const SYSTEM_TUNNEL: &str = "Tunnel";

/// Returns all interfaces of this Mac, also those without a connection. The call
/// takes a few milliseconds.
///
/// # Errors
///
/// Returns an error if macOS does not return the interfaces.
pub fn interfaces() -> Result<InterfaceReading, Error> {
    // The app calls the function on a thread without a run loop, so nothing else
    // frees the autoreleased objects of the framework.
    autoreleasepool(|_| read_interfaces())
}

fn read_interfaces() -> Result<InterfaceReading, Error> {
    let store = create_store()?;
    let mut services = read_services(&store);
    let mut search_domains = Vec::with_capacity(services.len());
    for service in &mut services {
        search_domains.push(read_name_resolution(&store, service));
    }
    let hardware = read_hardware();
    let mut found: Vec<(Interface, bool, bool)> = Vec::new();
    for entry in read_addresses()? {
        let position = found
            .iter()
            .position(|(interface, ..)| interface.name == entry.name);
        let position = position.unwrap_or_else(|| {
            let interface = new_interface(&entry.name, hardware.get(&entry.name));
            found.push((interface, entry.is_on(), entry.is_running()));
            found.len() - 1
        });
        let interface = &mut found[position].0;
        match entry.content {
            Content::Link(mac) => interface.mac = mac,
            Content::V4(network) => interface.ipv4.push(network),
            Content::V6(network) => interface.ipv6.push(network),
        }
    }
    found.sort_by_key(|(interface, ..)| service_order(interface, &services));
    // One socket answers the questions about the addresses of all interfaces.
    let socket = Socket::new(Domain::IPV6, Type::DGRAM, None)?;
    let at = Instant::now();
    let counters: Vec<_> = found
        .iter()
        .map(|(interface, ..)| read_counters(interface))
        .collect();
    let interfaces: Vec<_> = found
        .into_iter()
        .zip(counters)
        .map(|((mut interface, is_on, is_running), counters)| {
            add_system_name(&mut interface);
            add_services(&mut interface, &services);
            let own = |service: &&Service| service.interface == interface.name;
            let has_link = is_running && has_link(&store, &interface.name) != Some(false);
            let mut domains: Vec<String> = Vec::new();
            let names = services.iter().zip(&search_domains);
            for name in names
                .filter(|(service, _)| own(service))
                .flat_map(|(_, names)| names)
            {
                if !domains.contains(name) {
                    domains.push(name.clone());
                }
            }
            InterfaceDetails {
                state: InterfaceState::of(&interface, is_on, has_link),
                temporary: interface
                    .ipv6
                    .iter()
                    .map(|network| network.address)
                    .filter(|address| is_temporary(&socket, &interface.name, *address))
                    .collect(),
                search_domains: domains,
                lease: services
                    .iter()
                    .filter(own)
                    .find_map(|service| read_lease(&store, &service.id)),
                mtu: counters.and_then(|counters| counters.mtu),
                link_speed: counters.and_then(|counters| counters.link_speed),
                traffic: counters.map(|counters| counters.traffic),
                interface,
            }
        })
        .collect();
    let connected: Vec<Interface> = interfaces
        .iter()
        .filter(|details| details.is_in_use())
        .map(|details| details.interface.clone())
        .collect();
    let mut reading = InterfaceReading {
        at,
        default_interface: default_interface(&connected),
        interfaces,
    };
    reading.sort();
    Ok(reading)
}

/// Names an interface that has only the name of the system. Call the function
/// after all addresses are known.
fn add_system_name(interface: &mut Interface) {
    if interface.kind == InterfaceKind::Vpn && !interface.has_network_address() {
        // Services of macOS use such tunnels without a VPN of the user.
        SYSTEM_TUNNEL.clone_into(&mut interface.display_name);
    }
    if interface.kind != InterfaceKind::Other || interface.display_name != interface.name {
        return;
    }
    let base = interface
        .name
        .trim_end_matches(|character: char| character.is_ascii_digit());
    if let Some((_, name)) = SYSTEM_NAMES.iter().find(|(prefix, _)| *prefix == base) {
        interface.display_name = (*name).to_owned();
    }
}

/// Replaces the name servers of the network with the servers that the user
/// entered, and returns the search domains. macOS also prefers the entries of
/// the user.
fn read_name_resolution(store: &SCDynamicStore, service: &mut Service) -> Vec<String> {
    let mut domains = Vec::new();
    for source in ["State", "Setup"] {
        let key = format!("{source}:/Network/Service/{}/DNS", service.id);
        let Some(dns) = dictionary(store, &key) else {
            continue;
        };
        let servers = read_dns_servers(&dns);
        if !servers.is_empty() {
            service.dns_servers = servers;
        }
        let mut names = strings(&dns, "SearchDomains");
        if names.is_empty() {
            // macOS searches in the domain of the network without a list.
            names.extend(string(&dns, "DomainName"));
        }
        if !names.is_empty() {
            domains = names;
        }
    }
    domains
}

/// Returns whether a cable or a wireless network is connected. A tunnel has no
/// such state.
fn has_link(store: &SCDynamicStore, name: &str) -> Option<bool> {
    let link = dictionary(store, &format!("State:/Network/Interface/{name}/Link"))?;
    let active = link.get(&CFString::from_static_str("Active"))?;
    let active = active.downcast::<CFBoolean>().ok()?;
    Some(active.as_bool())
}

/// Returns the end of the address that DHCP assigned to a service.
fn read_lease(store: &SCDynamicStore, service: &str) -> Option<Lease> {
    let info = SCDynamicStore::dhcp_info(Some(store), Some(&CFString::from_str(service)))?;
    // SAFETY: The dictionary comes from the function that the header names.
    let (start, end) = unsafe {
        (
            DHCPInfoGetLeaseStartTime(&info),
            DHCPInfoGetLeaseExpirationTime(&info),
        )
    };
    match end {
        Some(end) => system_time(end.absolute_time()).map(Lease::Until),
        // The header defines a start without an end as a lease without a limit.
        None => start.map(|_| Lease::Unlimited),
    }
}

/// Converts seconds since 2001.
fn system_time(seconds: f64) -> Option<SystemTime> {
    let since_1970 = Duration::try_from_secs_f64(seconds + CORE_FOUNDATION_EPOCH).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(since_1970)
}

/// The values that the kernel counts for an interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counters {
    mtu: Option<u32>,
    link_speed: Option<u64>,
    traffic: Traffic,
}

/// Reads the counters of an interface. The function returns `None` if the
/// interface disappeared after macOS returned the list.
///
/// The table `NET_RT_IFLIST2` of the routing socket has fields with 64 bits, but
/// macOS 26 fills only their lower 32 bits for the byte counters. The counters of
/// `net.link.generic.ifdata` (`net/if_mib.h`) are complete.
fn read_counters(interface: &Interface) -> Option<Counters> {
    let mut name = [
        libc::CTL_NET,
        libc::PF_LINK,
        libc::NETLINK_GENERIC,
        libc::IFMIB_IFDATA,
        i32::try_from(interface.index).ok()?,
        libc::IFDATA_GENERAL,
    ];
    // SAFETY: All fields are numbers, so zeros are valid.
    let mut data: libc::ifmibdata = unsafe { std::mem::zeroed() };
    let mut length = size_of::<libc::ifmibdata>();
    // SAFETY: `name` has the length that the call receives. The kernel writes at
    // most `length` bytes, which is the size of `data`.
    let result = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            name.len() as libc::c_uint,
            (&raw mut data).cast(),
            &raw mut length,
            ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        let error = io::Error::last_os_error();
        // The number of a removed interface has no entry.
        if error.raw_os_error() != Some(libc::ENOENT) {
            log::warn!("the counters of an interface are not available: {error}");
        }
        return None;
    }
    if length < size_of::<libc::ifmibdata>() {
        return None;
    }
    counters_of(&data, &interface.name)
}

/// Converts the answer of the kernel. The function returns `None` if another
/// interface got the number.
fn counters_of(data: &libc::ifmibdata, name: &str) -> Option<Counters> {
    let owner: Vec<u8> = data.ifmd_name.iter().map(|byte| *byte as u8).collect();
    let owner = CStr::from_bytes_until_nul(&owner).ok()?;
    if owner.to_bytes() != name.as_bytes() {
        return None;
    }
    let data = data.ifmd_data;
    // An interface without the value reports zero.
    Some(Counters {
        mtu: Some(data.ifi_mtu).filter(|mtu| *mtu > 0),
        link_speed: Some(data.ifi_baudrate).filter(|speed| *speed > 0),
        traffic: Traffic {
            received: data.ifi_ibytes,
            sent: data.ifi_obytes,
            receive_errors: data.ifi_ierrors,
            send_errors: data.ifi_oerrors,
        },
    })
}

/// Returns whether macOS replaces the address regularly.
fn is_temporary(socket: &Socket, name: &str, address: Ipv6Addr) -> bool {
    // SAFETY: All fields are numbers and pointers, so zeros are valid.
    let mut request: libc::in6_ifreq = unsafe { std::mem::zeroed() };
    // The last byte stays zero, which ends the name.
    if name.len() >= request.ifr_name.len() {
        return false;
    }
    for (target, byte) in request.ifr_name.iter_mut().zip(name.bytes()) {
        *target = byte as libc::c_char;
    }
    // SAFETY: The socket address of the union has no invalid values.
    let target = unsafe { &mut request.ifr_ifru.ifru_addr };
    target.sin6_len = size_of::<libc::sockaddr_in6>() as u8;
    target.sin6_family = libc::AF_INET6 as libc::sa_family_t;
    // The kernel adds the number of the interface to a link-local address.
    target.sin6_addr.s6_addr = address.octets();
    // SAFETY: The request has the type that the command requires.
    let result =
        unsafe { libc::ioctl(socket.as_raw_fd(), libc::SIOCGIFAFLAG_IN6, &raw mut request) };
    if result != 0 {
        // The address can disappear after macOS returned the list.
        log::debug!(
            "the flags of an address are not available: {}",
            io::Error::last_os_error()
        );
        return false;
    }
    // SAFETY: The kernel wrote the flags after the successful call.
    let flags = unsafe { request.ifr_ifru.ifru_flags6 };
    flags & libc::IN6_IFF_TEMPORARY != 0
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use vicinity_core::network::Ipv4Network;

    use super::*;

    /// Creates the answer of the kernel for the interface `en7`.
    fn data() -> libc::ifmibdata {
        // SAFETY: All fields are numbers, so zeros are valid.
        let mut data: libc::ifmibdata = unsafe { std::mem::zeroed() };
        for (target, byte) in data.ifmd_name.iter_mut().zip(b"en7") {
            *target = *byte as libc::c_char;
        }
        data
    }

    #[test]
    fn reads_counters_above_four_gibibytes() {
        let mut data = data();
        data.ifmd_data.ifi_mtu = 1_500;
        data.ifmd_data.ifi_baudrate = 10_000_000_000;
        data.ifmd_data.ifi_ibytes = 7 << 32 | 5;
        data.ifmd_data.ifi_obytes = 9 << 32;
        data.ifmd_data.ifi_ierrors = 3;
        let counters = counters_of(&data, "en7").unwrap();
        assert_eq!(counters.mtu, Some(1_500));
        assert_eq!(counters.link_speed, Some(10_000_000_000));
        let expected = Traffic {
            received: 30_064_771_077,
            sent: 38_654_705_664,
            receive_errors: 3,
            send_errors: 0,
        };
        assert_eq!(counters.traffic, expected);
    }

    #[test]
    fn ignores_the_counters_of_another_interface() {
        assert_eq!(counters_of(&data(), "en0"), None);
        assert_eq!(counters_of(&data(), "en"), None);
        let counters = counters_of(&data(), "en7").unwrap();
        // Zero means that the interface has no value.
        assert_eq!((counters.mtu, counters.link_speed), (None, None));
    }

    #[test]
    fn an_absent_interface_has_no_counters() {
        let mut interface = new_interface("en999", None);
        interface.index = 9_999;
        assert_eq!(read_counters(&interface), None);
    }

    #[test]
    fn reads_the_interfaces_of_this_mac() {
        // The messages must not contain the addresses of this Mac.
        let reading = interfaces().unwrap();
        let names: HashSet<_> = reading
            .interfaces
            .iter()
            .map(|details| &details.interface.name)
            .collect();
        assert_eq!(names.len(), reading.interfaces.len());
        let loopback = reading
            .interfaces
            .iter()
            .find(|details| details.interface.kind == InterfaceKind::Loopback)
            .unwrap();
        assert_eq!(loopback.state, InterfaceState::Connected);
        assert!(loopback.mtu.is_some());
        assert!(loopback.traffic.is_some());
        assert!(loopback.temporary.is_empty());
        for details in &reading.interfaces {
            let interface = &details.interface;
            assert_ne!(interface.index, 0, "{}", interface.name);
            // An interface that is off can still have addresses.
            let is_useful = details.is_in_use();
            assert!(!is_useful || interface.has_network_address());
        }
        if let Some(name) = &reading.default_interface {
            assert_eq!(&reading.interfaces[0].interface.name, name);
        }
    }

    #[test]
    fn names_the_interfaces_of_macos() {
        let name = |name: &str| {
            let mut interface = new_interface(name, None);
            add_system_name(&mut interface);
            interface.display_name
        };
        assert_eq!(name("awdl0"), "Apple Wireless Direct Link");
        assert_eq!(name("bridge100"), "Shared network");
        assert_eq!(name("anpi0"), "anpi0");
        assert_eq!(name("utun4"), "Tunnel");
        let mut vpn = new_interface("utun4", None);
        let address = Ipv4Network::new([192, 0, 2, 1].into(), 32).unwrap();
        vpn.ipv4.push(address);
        add_system_name(&mut vpn);
        assert_eq!(vpn.display_name, "VPN");
        let mut thunderbolt = new_interface(
            "bridge0",
            Some(&("Thunderbolt Bridge".into(), InterfaceKind::Other)),
        );
        add_system_name(&mut thunderbolt);
        assert_eq!(thunderbolt.display_name, "Thunderbolt Bridge");
    }

    #[test]
    fn converts_the_times_of_core_foundation() {
        let time = system_time(86_400.).unwrap();
        let since_1970 = time.duration_since(SystemTime::UNIX_EPOCH).unwrap();
        // 2 January 2001, 00:00 UTC.
        assert_eq!(since_1970.as_secs(), 978_393_600);
        assert_eq!(system_time(f64::NAN), None);
    }
}
