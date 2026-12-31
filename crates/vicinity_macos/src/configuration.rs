//! Reads how this Mac is connected, and reports changes.

use std::{
    collections::HashMap,
    ffi::{CStr, c_void},
    fmt, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    ptr::{self, NonNull},
};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFArray, CFDictionary, CFRetained, CFString, CFType};
use objc2_system_configuration::{
    SCDynamicStore, SCDynamicStoreContext, SCNetworkInterface, kSCNetworkInterfaceTypeEthernet,
    kSCNetworkInterfaceTypeIEEE80211,
};
use vicinity_core::{
    MacAddress,
    network::{Interface, InterfaceKind, Ipv4Network, Ipv6Network, NetworkConfiguration},
};

use crate::{Error, neighbors::remove_scope};

const STORE_NAME: &str = "Vicinity";
const GLOBAL_DNS: &str = "State:/Network/Global/DNS";
const SERVICE_ORDER: &str = "Setup:/Network/Global/IPv4";
/// The keys that contain the addresses, the routers, and the DNS servers.
const SERVICE_PATTERN: &str = "State:/Network/Service/[^/]+/(IPv4|IPv6|DNS)";
/// The keys that contain the name servers of the user.
const ENTERED_DNS_PATTERN: &str = "Setup:/Network/Service/[^/]+/DNS";
/// The keys that change with the connection.
const WATCHED_PATTERNS: [&str; 4] = [
    "State:/Network/Global/(IPv4|IPv6|DNS)",
    "State:/Network/Interface/[^/]+/(IPv4|IPv6|Link)",
    SERVICE_PATTERN,
    ENTERED_DNS_PATTERN,
];
/// The names of the interfaces that tunnels use.
const TUNNEL_PREFIXES: [&str; 6] = ["utun", "ipsec", "ppp", "tun", "tap", "wg"];
/// An address on the Internet. The app only asks for the route to the address.
const INTERNET: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 53);
pub(crate) type Dictionary = CFRetained<CFDictionary<CFString, CFType>>;

/// Returns how this Mac is connected. The call sends nothing to the network and
/// takes a few milliseconds.
///
/// # Errors
///
/// Returns an error if macOS does not return the interfaces.
pub fn configuration() -> Result<NetworkConfiguration, Error> {
    // The monitor calls the function on a thread without a run loop, so nothing
    // else frees the autoreleased objects of the framework.
    autoreleasepool(|_| read_configuration())
}

fn read_configuration() -> Result<NetworkConfiguration, Error> {
    let store = create_store()?;
    let services = read_services(&store);
    let hardware = read_hardware();
    let mut interfaces: Vec<Interface> = Vec::new();
    for entry in read_addresses()?
        .into_iter()
        .filter(AddressEntry::is_running)
    {
        let position = interfaces
            .iter()
            .position(|interface| interface.name == entry.name);
        let position = position.unwrap_or_else(|| {
            interfaces.push(new_interface(&entry.name, hardware.get(&entry.name)));
            interfaces.len() - 1
        });
        let interface = &mut interfaces[position];
        match entry.content {
            Content::Link(mac) => interface.mac = mac,
            Content::V4(network) => interface.ipv4.push(network),
            Content::V6(network) => interface.ipv6.push(network),
        }
    }
    interfaces.retain(is_useful);
    for interface in &mut interfaces {
        add_services(interface, &services, Service::known_name_servers);
    }
    interfaces.sort_by_key(|interface| service_order(interface, &services));
    Ok(NetworkConfiguration {
        default_interface: default_interface(&interfaces),
        dns_servers: dictionary(&store, GLOBAL_DNS)
            .map(|dns| read_dns_servers(&dns))
            .unwrap_or_default(),
        interfaces,
    })
}

/// Adds the routers and the name servers of the services on the interface.
/// `name_servers` selects the name servers of a service.
pub(crate) fn add_services(
    interface: &mut Interface,
    services: &[Service],
    name_servers: impl Fn(&Service) -> Vec<IpAddr>,
) {
    for service in services
        .iter()
        .filter(|other| other.interface == interface.name)
    {
        // A tunnel names its own address as the router.
        let router = service
            .router
            .filter(|router| !interface.is_own_address((*router).into()));
        interface.router = interface.router.or(router);
        interface.ipv6_router = interface.ipv6_router.or(service.ipv6_router);
        for server in name_servers(service) {
            if !interface.dns_servers.contains(&server) {
                interface.dns_servers.push(server);
            }
        }
    }
}

/// Returns the position of the interface in the order that the user chose. The
/// interfaces without a service follow in the order of their numbers.
pub(crate) fn service_order(interface: &Interface, services: &[Service]) -> (usize, u32) {
    let order = services
        .iter()
        .position(|service| service.interface == interface.name);
    (order.unwrap_or(usize::MAX), interface.index)
}

/// Returns the name that the user gave to this Mac.
pub fn computer_name() -> Option<String> {
    autoreleasepool(|_| {
        // SAFETY: A null pointer for the encoding is valid.
        let name = unsafe { SCDynamicStore::computer_name(None, ptr::null_mut()) };
        name.map(|name| name.to_string())
    })
}

pub(crate) fn create_store() -> Result<CFRetained<SCDynamicStore>, Error> {
    let name = CFString::from_static_str(STORE_NAME);
    // SAFETY: The store has no callback, so it needs no context.
    unsafe { SCDynamicStore::new(None, &name, None, ptr::null_mut()) }.ok_or_else(store_error)
}

fn store_error() -> Error {
    Error::Io(io::Error::other(
        "the network configuration is not available",
    ))
}

pub(crate) fn dictionary(store: &SCDynamicStore, key: &str) -> Option<Dictionary> {
    let value = SCDynamicStore::value(Some(store), &CFString::from_str(key))?;
    let dictionary = value.downcast::<CFDictionary>().ok()?;
    // SAFETY: The keys of a property list are strings, and all values are
    // Core Foundation objects.
    Some(unsafe { CFRetained::cast_unchecked(dictionary) })
}

fn string(dictionary: &CFDictionary<CFString, CFType>, key: &'static str) -> Option<String> {
    let value = dictionary.get(&CFString::from_static_str(key))?;
    value
        .downcast::<CFString>()
        .ok()
        .map(|text| text.to_string())
}

fn strings(dictionary: &CFDictionary<CFString, CFType>, key: &'static str) -> Vec<String> {
    let Some(array) = dictionary
        .get(&CFString::from_static_str(key))
        .and_then(|value| value.downcast::<CFArray>().ok())
    else {
        return Vec::new();
    };
    // SAFETY: The values of a property list are Core Foundation objects.
    let array: CFRetained<CFArray<CFType>> = unsafe { CFRetained::cast_unchecked(array) };
    array
        .iter()
        .filter_map(|value| value.downcast::<CFString>().ok())
        .map(|text| text.to_string())
        .collect()
}

/// The name servers and the search domains from one source.
#[derive(Debug, Default)]
struct NameResolution {
    servers: Vec<IpAddr>,
    domains: Vec<String>,
}

impl NameResolution {
    fn read(dns: &CFDictionary<CFString, CFType>) -> Self {
        let mut domains = strings(dns, "SearchDomains");
        if domains.is_empty() {
            // macOS searches in the domain of the network without a list.
            domains.extend(string(dns, "DomainName"));
        }
        Self {
            servers: read_dns_servers(dns),
            domains,
        }
    }
}

/// The addresses that a network announced for an interface, and the entries of
/// the user.
#[derive(Debug, Default)]
pub(crate) struct Service {
    /// The identifier of the service in the settings.
    pub(crate) id: String,
    pub(crate) interface: String,
    router: Option<Ipv4Addr>,
    ipv6_router: Option<Ipv6Addr>,
    announced: NameResolution,
    /// The entries of the user in the settings.
    entered: NameResolution,
}

impl Service {
    /// Returns the name servers that macOS uses. The entries of the user replace
    /// the servers of the network.
    pub(crate) fn used_name_servers(&self) -> Vec<IpAddr> {
        let servers = if self.entered.servers.is_empty() {
            &self.announced.servers
        } else {
            &self.entered.servers
        };
        servers.clone()
    }

    /// Returns the name servers of the user, and then the servers of the
    /// network. Each of them can know the names of the devices.
    fn known_name_servers(&self) -> Vec<IpAddr> {
        [&*self.entered.servers, &*self.announced.servers].concat()
    }

    /// Returns the search domains that macOS uses.
    pub(crate) fn search_domains(&self) -> &[String] {
        if self.entered.domains.is_empty() {
            &self.announced.domains
        } else {
            &self.entered.domains
        }
    }
}

/// Returns the active services in the order that the user chose.
pub(crate) fn read_services(store: &SCDynamicStore) -> Vec<Service> {
    let pattern = CFString::from_static_str(SERVICE_PATTERN);
    let Some(keys) = SCDynamicStore::key_list(Some(store), &pattern) else {
        return Vec::new();
    };
    // SAFETY: The function returns an array of strings.
    let keys: CFRetained<CFArray<CFString>> = unsafe { CFRetained::cast_unchecked(keys) };
    let mut services: HashMap<String, Service> = HashMap::new();
    for key in keys.iter().map(|key| key.to_string()) {
        let mut parts = key.rsplit('/');
        let (Some(entity), Some(id)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some(content) = dictionary(store, &key) else {
            continue;
        };
        let service = services.entry(id.to_owned()).or_default();
        if let Some(name) = string(&content, "InterfaceName") {
            service.interface = name;
        }
        let router = string(&content, "Router");
        match entity {
            "IPv4" => service.router = router.and_then(|router| router.parse().ok()),
            "IPv6" => {
                service.ipv6_router = router.and_then(|router| match parse_address(&router)? {
                    IpAddr::V6(address) => Some(address),
                    IpAddr::V4(_) => None,
                });
            }
            _ => service.announced = NameResolution::read(&content),
        }
    }
    for (id, service) in &mut services {
        if let Some(dns) = dictionary(store, &format!("Setup:/Network/Service/{id}/DNS")) {
            service.entered = NameResolution::read(&dns);
        }
    }
    let order = dictionary(store, SERVICE_ORDER)
        .map(|setup| strings(&setup, "ServiceOrder"))
        .unwrap_or_default();
    let mut services: Vec<_> = services.into_iter().collect();
    services.sort_by_cached_key(|(id, _)| {
        let position = order.iter().position(|other| other == id);
        (position.unwrap_or(usize::MAX), id.clone())
    });
    let services = services.into_iter();
    services
        .map(|(id, service)| Service { id, ..service })
        .collect()
}

fn read_dns_servers(dns: &CFDictionary<CFString, CFType>) -> Vec<IpAddr> {
    strings(dns, "ServerAddresses")
        .iter()
        .filter_map(|address| parse_address(address))
        .collect()
}

/// Reads an address. A link-local address can end with the name of its
/// interface, such as `fe80::1%en0`.
fn parse_address(text: &str) -> Option<IpAddr> {
    text.split('%').next()?.parse().ok()
}

/// The name for the user and the kind of an interface.
pub(crate) type Hardware = (String, InterfaceKind);

pub(crate) fn read_hardware() -> HashMap<String, Hardware> {
    // SAFETY: The function returns an array of network interfaces.
    let interfaces: CFRetained<CFArray<SCNetworkInterface>> =
        unsafe { CFRetained::cast_unchecked(SCNetworkInterface::all()) };
    interfaces
        .iter()
        .filter_map(|interface| {
            let name = interface.bsd_name()?.to_string();
            let display_name = interface
                .localized_display_name()
                .map_or_else(|| name.clone(), |name| name.to_string());
            let kind = interface.interface_type();
            // SAFETY: The constants of the framework are valid strings.
            let (wifi, ethernet) = unsafe {
                (
                    kSCNetworkInterfaceTypeIEEE80211,
                    kSCNetworkInterfaceTypeEthernet,
                )
            };
            let kind = match kind.as_deref() {
                Some(kind) if kind == wifi => InterfaceKind::WiFi,
                Some(kind) if kind == ethernet => InterfaceKind::Ethernet,
                _ => InterfaceKind::Other,
            };
            Some((name, (display_name, kind)))
        })
        .collect()
}

pub(crate) fn new_interface(name: &str, hardware: Option<&Hardware>) -> Interface {
    let (display_name, kind) = hardware.cloned().unwrap_or_else(|| {
        let digits = |character: char| character.is_ascii_digit();
        let base = name.trim_end_matches(digits);
        match base {
            "lo" => ("Loopback".into(), InterfaceKind::Loopback),
            _ if TUNNEL_PREFIXES.contains(&base) => ("VPN".into(), InterfaceKind::Vpn),
            _ => (name.into(), InterfaceKind::Other),
        }
    });
    Interface {
        name: name.into(),
        display_name,
        index: interface_index(name),
        kind,
        mac: None,
        ipv4: Vec::new(),
        ipv6: Vec::new(),
        router: None,
        ipv6_router: None,
        dns_servers: Vec::new(),
    }
}

fn interface_index(name: &str) -> u32 {
    let Ok(name) = std::ffi::CString::new(name) else {
        return 0;
    };
    // SAFETY: `name` is a string with a zero at the end.
    unsafe { libc::if_nametoindex(name.as_ptr()) }
}

/// Returns whether the interface connects this Mac to other devices.
fn is_useful(interface: &Interface) -> bool {
    interface.kind != InterfaceKind::Loopback && interface.has_network_address()
}

/// Returns the interface on the route to the Internet. Some VPNs add a route
/// without a change of the primary interface, so only the route is reliable.
pub(crate) fn default_interface(interfaces: &[Interface]) -> Option<String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // The connection of a UDP socket selects the route and sends nothing.
    socket.connect(INTERNET).ok()?;
    let address = socket.local_addr().ok()?.ip();
    interfaces
        .iter()
        .find(|interface| interface.is_own_address(address))
        .map(|interface| interface.name.clone())
}

/// An entry of `getifaddrs`.
pub(crate) struct AddressEntry {
    /// The name of the interface.
    pub(crate) name: String,
    /// The flags of the interface.
    flags: libc::c_int,
    pub(crate) content: Content,
}

impl AddressEntry {
    /// Returns whether the interface is on.
    pub(crate) fn is_on(&self) -> bool {
        self.flags & libc::IFF_UP != 0
    }

    /// Returns whether the interface is on and can carry data.
    pub(crate) fn is_running(&self) -> bool {
        self.is_on() && self.flags & libc::IFF_RUNNING != 0
    }
}

pub(crate) enum Content {
    /// Each interface has one entry of the kind. A tunnel has no hardware
    /// address.
    Link(Option<MacAddress>),
    V4(Ipv4Network),
    V6(Ipv6Network),
}

/// Frees the list of `getifaddrs`.
struct AddressList(*mut libc::ifaddrs);

impl Drop for AddressList {
    fn drop(&mut self) {
        // SAFETY: `getifaddrs` allocated the list, and nothing refers to it.
        unsafe { libc::freeifaddrs(self.0) };
    }
}

/// Reads the addresses of all interfaces, also of those that are off.
pub(crate) fn read_addresses() -> Result<Vec<AddressEntry>, Error> {
    let mut first = ptr::null_mut();
    // SAFETY: `first` is a valid place for the result.
    if unsafe { libc::getifaddrs(&raw mut first) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let list = AddressList(first);
    let mut entries = Vec::new();
    let mut next = list.0;
    // SAFETY: Each pointer is null, or refers to an entry of the list, which
    // `list` keeps alive.
    while let Some(entry) = unsafe { next.as_ref() } {
        next = entry.ifa_next;
        // SAFETY: The name is a string with a zero at the end.
        let name = unsafe { CStr::from_ptr(entry.ifa_name) };
        // SAFETY: The addresses belong to the entry.
        if let Some(content) = unsafe { read_content(entry.ifa_addr, entry.ifa_netmask) } {
            entries.push(AddressEntry {
                name: name.to_string_lossy().into_owned(),
                flags: entry.ifa_flags as libc::c_int,
                content,
            });
        }
    }
    Ok(entries)
}

/// Reads an address and its mask.
///
/// # Safety
///
/// The pointers must be null or refer to valid socket addresses.
unsafe fn read_content(
    address: *const libc::sockaddr,
    mask: *const libc::sockaddr,
) -> Option<Content> {
    if address.is_null() {
        return None;
    }
    // SAFETY: The caller guarantees a valid address. The kind of the address
    // determines its type. The reads do not require an alignment.
    unsafe {
        match i32::from((*address).sa_family) {
            libc::AF_LINK => {
                let link = address.cast::<libc::sockaddr_dl>().read_unaligned();
                let octets: [u8; 6] = std::array::from_fn(|index| {
                    let position = usize::from(link.sdl_nlen) + index;
                    link.sdl_data.get(position).map_or(0, |byte| *byte as u8)
                });
                let mac = MacAddress::new(octets);
                let has_mac = usize::from(link.sdl_alen) == octets.len() && mac.is_device();
                Some(Content::Link(has_mac.then_some(mac)))
            }
            libc::AF_INET => {
                let bits = |address: *const libc::sockaddr| {
                    let address = address.cast::<libc::sockaddr_in>().read_unaligned();
                    u32::from_be(address.sin_addr.s_addr)
                };
                let prefix = if mask.is_null() {
                    u32::BITS
                } else {
                    bits(mask).count_ones()
                };
                Some(Content::V4(Ipv4Network {
                    address: bits(address).into(),
                    prefix: u8::try_from(prefix).ok()?,
                }))
            }
            libc::AF_INET6 => {
                let read = |address: *const libc::sockaddr| {
                    let address = address.cast::<libc::sockaddr_in6>().read_unaligned();
                    Ipv6Addr::from(address.sin6_addr.s6_addr)
                };
                let prefix = if mask.is_null() {
                    u128::BITS
                } else {
                    read(mask).to_bits().count_ones()
                };
                Some(Content::V6(Ipv6Network {
                    address: remove_scope(read(address)),
                    prefix: u8::try_from(prefix).ok()?,
                }))
            }
            _ => None,
        }
    }
}

type Callback = Box<dyn Fn() + Send + Sync>;

/// Calls a function after each change of the network. Drop the watcher to stop
/// the calls.
pub struct ConfigurationWatcher {
    store: CFRetained<SCDynamicStore>,
    queue: DispatchRetained<DispatchQueue>,
    callback: NonNull<Callback>,
}

// SAFETY: The functions of the store are safe on all threads, and the callback
// is `Send` and `Sync`.
unsafe impl Send for ConfigurationWatcher {}

impl fmt::Debug for ConfigurationWatcher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("ConfigurationWatcher").finish()
    }
}

impl ConfigurationWatcher {
    /// Starts to watch. macOS calls `on_change` on another thread. One change of
    /// the network causes several calls.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not report changes.
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Result<Self, Error> {
        let callback: Box<Callback> = Box::new(Box::new(on_change));
        let callback = NonNull::from(Box::leak(callback));
        let mut context = SCDynamicStoreContext {
            version: 0,
            info: callback.as_ptr().cast(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        let name = CFString::from_static_str(STORE_NAME);
        // SAFETY: The store copies the context. `Drop` stops the calls before it
        // frees the callback.
        let store = unsafe { SCDynamicStore::new(None, &name, Some(call_back), &raw mut context) };
        let Some(store) = store else {
            // SAFETY: Nothing else refers to the callback.
            drop(unsafe { Box::from_raw(callback.as_ptr()) });
            return Err(store_error());
        };
        // `Drop` frees the callback from here on.
        let watcher = Self {
            store,
            queue: DispatchQueue::new("vicinity.configuration", DispatchQueueAttr::SERIAL),
            callback,
        };
        let patterns = WATCHED_PATTERNS.map(CFString::from_static_str);
        let patterns = CFArray::from_retained_objects(&patterns);
        // SAFETY: The array contains strings.
        let is_watching = unsafe {
            watcher
                .store
                .set_notification_keys(None, Some(patterns.as_opaque()))
                && watcher.store.set_dispatch_queue(Some(&watcher.queue))
        };
        if is_watching {
            Ok(watcher)
        } else {
            Err(store_error())
        }
    }
}

impl Drop for ConfigurationWatcher {
    fn drop(&mut self) {
        // SAFETY: No queue is a valid argument, which stops new calls.
        unsafe { self.store.set_dispatch_queue(None) };
        // The queue runs one block at a time, so this block waits for a call that
        // is in progress.
        self.queue.exec_sync(|| {});
        // SAFETY: The store does not call the function any more.
        drop(unsafe { Box::from_raw(self.callback.as_ptr()) });
    }
}

unsafe extern "C-unwind" fn call_back(
    _store: NonNull<SCDynamicStore>,
    _keys: NonNull<CFArray>,
    info: *mut c_void,
) {
    // SAFETY: `info` is the callback of a watcher that still exists.
    if let Some(callback) = unsafe { info.cast::<Callback>().as_ref() } {
        callback();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_configuration_of_this_mac() {
        // A computer without a network has no interfaces, so the test only
        // compares the parts with each other.
        let configuration = configuration().unwrap();
        for interface in &configuration.interfaces {
            assert_ne!(interface.index, 0);
            assert_ne!(interface.kind, InterfaceKind::Loopback);
            assert!(!interface.ipv4.is_empty() || !interface.ipv6.is_empty());
            if let Some(router) = interface.router {
                assert!(!interface.is_own_address(router.into()));
            }
        }
        if let Some(name) = &configuration.default_interface {
            assert!(configuration.interface(name).is_some());
        }
    }

    #[test]
    fn recognizes_interfaces_without_hardware_by_their_name() {
        assert_eq!(new_interface("utun4", None).kind, InterfaceKind::Vpn);
        assert_eq!(new_interface("lo0", None).kind, InterfaceKind::Loopback);
        assert_eq!(new_interface("bridge100", None).kind, InterfaceKind::Other);
        let hardware = ("Wi-Fi".into(), InterfaceKind::WiFi);
        let interface = new_interface("en0", Some(&hardware));
        assert_eq!(interface.display_name, "Wi-Fi");
    }

    #[test]
    fn ignores_the_tunnels_of_macos() {
        let mut interface = new_interface("utun0", None);
        interface
            .ipv6
            .push(Ipv6Network::new("fe80::1".parse().unwrap(), 64).unwrap());
        assert!(!is_useful(&interface));
        interface
            .ipv4
            .push(Ipv4Network::new(Ipv4Addr::new(192, 0, 2, 1), 32).unwrap());
        assert!(is_useful(&interface));
    }

    #[test]
    fn reads_addresses_with_an_interface() {
        assert_eq!(parse_address("fe80::1%en0"), "fe80::1".parse().ok());
        assert_eq!(parse_address("192.0.2.1"), "192.0.2.1".parse().ok());
        assert_eq!(parse_address("router"), None);
    }

    /// Returns a service whose user entered `entered`, and whose network
    /// announced `announced`.
    fn service(entered: &[&str], announced: &[&str]) -> Service {
        let resolution = |servers: &[&str]| NameResolution {
            servers: servers
                .iter()
                .map(|server| server.parse().unwrap())
                .collect(),
            domains: Vec::new(),
        };
        Service {
            interface: "en0".into(),
            entered: resolution(entered),
            announced: resolution(announced),
            ..Service::default()
        }
    }

    #[test]
    fn a_scan_knows_the_name_servers_of_the_user_and_of_the_network() {
        let name_servers = |services: &[Service], of: fn(&Service) -> Vec<IpAddr>| {
            let mut interface = new_interface("en0", None);
            add_services(&mut interface, services, of);
            let servers = interface.dns_servers.iter();
            servers.map(ToString::to_string).collect::<Vec<_>>()
        };
        let user = ["192.0.2.53", "192.0.2.1"];
        let both = [service(&user, &["192.0.2.1", "192.0.2.2"])];
        // The servers of the user come first, and no server appears twice.
        assert_eq!(
            name_servers(&both, Service::known_name_servers),
            ["192.0.2.53", "192.0.2.1", "192.0.2.2"]
        );
        assert_eq!(name_servers(&both, Service::used_name_servers), user);
        let automatic = [service(&[], &["192.0.2.1"])];
        for of in [Service::known_name_servers, Service::used_name_servers] {
            assert_eq!(name_servers(&automatic, of), ["192.0.2.1"]);
        }
    }

    #[test]
    fn the_search_domains_of_the_user_replace_the_domains_of_the_network() {
        let mut service = service(&[], &[]);
        service.announced.domains = vec!["network.example".into()];
        assert_eq!(service.search_domains(), ["network.example"]);
        service.entered.domains = vec!["user.example".into()];
        assert_eq!(service.search_domains(), ["user.example"]);
    }

    #[test]
    fn reads_the_name_resolution_of_a_service() {
        let read = |entries: &[(&'static str, &[&str])]| {
            let keys: Vec<_> = entries
                .iter()
                .map(|(key, _)| CFString::from_static_str(key))
                .collect();
            let values: Vec<_> = entries
                .iter()
                .map(|(_, values)| {
                    let values: Vec<_> = values
                        .iter()
                        .map(|value| CFString::from_str(value))
                        .collect();
                    CFArray::from_retained_objects(&values)
                })
                .collect();
            let keys: Vec<&CFString> = keys.iter().map(|key| &**key).collect();
            let values: Vec<&CFType> = values.iter().map(|value| value.as_ref()).collect();
            NameResolution::read(&CFDictionary::from_slices(&keys, &values))
        };
        let both = read(&[
            ("ServerAddresses", &["192.0.2.53", "fe80::1%en0", "invalid"]),
            ("SearchDomains", &["home.example"]),
        ]);
        let servers: Vec<_> = both.servers.iter().map(ToString::to_string).collect();
        assert_eq!(servers, ["192.0.2.53", "fe80::1"]);
        assert_eq!(both.domains, ["home.example"]);
        assert!(read(&[]).servers.is_empty());
    }

    #[test]
    fn starts_and_stops_to_watch() {
        for _ in 0..3 {
            drop(ConfigurationWatcher::new(|| {}).unwrap());
        }
    }
}
