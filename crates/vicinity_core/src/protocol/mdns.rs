//! Finds devices through Bonjour (multicast DNS).
//!
//! [`ServiceBrowser`] first asks for the kinds of services, then for the devices
//! that offer each kind, and then for the details of each service.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4},
};

use crate::{
    device::Service,
    protocol::dns::{Message, Name, Question, RecordData, RecordKind},
};

/// The address that all Bonjour devices listen to.
pub const GROUP: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353));

/// The name that returns all kinds of services.
const ALL_SERVICES: &str = "_services._dns-sd._udp.local";
/// The kinds to ask for in any case. Some devices do not answer the question for
/// all kinds.
const COMMON_SERVICES: [&str; 14] = [
    "_airplay._tcp.local",
    "_raop._tcp.local",
    "_companion-link._tcp.local",
    "_device-info._tcp.local",
    "_googlecast._tcp.local",
    "_hap._tcp.local",
    "_http._tcp.local",
    "_ipp._tcp.local",
    "_printer._tcp.local",
    "_smb._tcp.local",
    "_ssh._tcp.local",
    "_sonos._tcp.local",
    "_spotify-connect._tcp.local",
    "_workstation._tcp.local",
];
/// This service only describes a device, so it has no host and no port.
const DEVICE_INFO: &str = "_device-info._tcp";
/// The services whose names are the names that the user gave to the devices. The
/// first match wins.
const NAMING_SERVICES: [&str; 9] = [
    "_airplay._tcp",
    "_companion-link._tcp",
    "_smb._tcp",
    "_rfb._tcp",
    "_sftp-ssh._tcp",
    "_raop._tcp",
    "_ipp._tcp",
    "_ipps._tcp",
    "_printer._tcp",
];
/// The number of labels in the name of a kind, such as `_ipp`, `_tcp`, `local`.
const KIND_LABELS: usize = 3;
/// The largest number of names of each kind. A device can send invented names to
/// fill the memory.
const MOST_NAMES: usize = 4096;
/// The largest number of addresses of a device, for the same reason. A device
/// has a few IPv6 addresses for each of its networks.
const MOST_ADDRESSES: usize = 32;

/// A device that uses Bonjour.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BonjourHost {
    /// The host name without `.local`.
    pub host_name: String,
    /// The name that the user gave to the device.
    pub name: Option<String>,
    /// The model, such as `MacBookPro18,3`.
    pub model: Option<String>,
    /// The name of the manufacturer.
    pub manufacturer: Option<String>,
    /// The addresses.
    pub addresses: Vec<IpAddr>,
    /// The services.
    pub services: Vec<Service>,
}

/// Collects the answers of all Bonjour devices.
#[derive(Clone, Debug)]
pub struct ServiceBrowser {
    asked: HashSet<Question>,
    pending: Vec<Question>,
    instances: BTreeMap<Name, Instance>,
    /// The devices by their names in lower case.
    hosts: BTreeMap<Name, Host>,
}

#[derive(Clone, Debug, Default)]
struct Instance {
    /// The kind, such as `_ipp._tcp`.
    kind: String,
    location: Option<(Name, u16)>,
    properties: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
struct Host {
    /// The name as the device writes it.
    name: Name,
    addresses: BTreeSet<IpAddr>,
}

impl Default for ServiceBrowser {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceBrowser {
    /// Creates a browser that has the first questions ready.
    pub fn new() -> Self {
        let mut browser = Self {
            asked: HashSet::new(),
            pending: Vec::new(),
            instances: BTreeMap::new(),
            hosts: BTreeMap::new(),
        };
        for service in [ALL_SERVICES].into_iter().chain(COMMON_SERVICES) {
            browser.ask(Name::from_host(service), RecordKind::Ptr);
        }
        browser
    }

    /// Returns at most `limit` questions that the browser did not ask yet.
    pub fn take_questions(&mut self, limit: usize) -> Vec<Question> {
        let count = self.pending.len().min(limit);
        self.pending.drain(..count).collect()
    }

    fn ask(&mut self, name: Name, kind: RecordKind) {
        let question = Question { name, kind };
        if self.asked.len() < MOST_NAMES && self.asked.insert(question.clone()) {
            self.pending.push(question);
        }
    }

    /// Reads a message from the device at `source`.
    pub fn receive(&mut self, source: IpAddr, message: &Message) {
        if !message.is_response {
            return;
        }
        let mut described = BTreeSet::new();
        for record in &message.records {
            match &record.data {
                RecordData::Pointer(target) => self.receive_pointer(&record.name, target),
                RecordData::Service { host, port } => {
                    if let Some(instance) = self.instance(&record.name) {
                        instance.location = Some((host.clone(), *port));
                        described.insert(host.clone());
                    }
                }
                RecordData::Text(properties) => {
                    if let Some(instance) = self.instance(&record.name) {
                        instance.properties.clone_from(properties);
                    }
                }
                RecordData::Address(address) => {
                    self.add_address(&record.name, *address);
                }
                RecordData::Other => {}
            }
        }
        // Most devices describe only themselves, so the sender is the host.
        if described.len() == 1 {
            for host in described {
                if !self.hosts.contains_key(&host.to_lowercase()) {
                    self.add_address(&host, source);
                }
                self.ask(host, RecordKind::A);
            }
        }
    }

    fn receive_pointer(&mut self, name: &Name, target: &Name) {
        if !is_service(target) {
            return;
        }
        if name.matches(&Name::from_host(ALL_SERVICES)) {
            if target.labels().len() == KIND_LABELS {
                self.ask(target.clone(), RecordKind::Ptr);
            }
        } else if target.ends_with(name) && self.instance(target).is_some() {
            self.ask(target.clone(), RecordKind::Txt);
            if service_kind(target) != DEVICE_INFO {
                self.ask(target.clone(), RecordKind::Srv);
            }
        }
    }

    /// Returns the instance with the name, or `None` if the name is not the name
    /// of an instance.
    fn instance(&mut self, name: &Name) -> Option<&mut Instance> {
        let has_label = name.labels().len() > KIND_LABELS;
        let is_known = self.instances.contains_key(name);
        (has_label && is_service(name) && (is_known || self.instances.len() < MOST_NAMES)).then(
            || {
                let instance = self.instances.entry(name.clone());
                instance.or_insert_with(|| Instance {
                    kind: service_kind(name),
                    ..Instance::default()
                })
            },
        )
    }

    fn add_address(&mut self, host: &Name, address: IpAddr) {
        let key = host.to_lowercase();
        if self.hosts.contains_key(&key) || self.hosts.len() < MOST_NAMES {
            let host = self.hosts.entry(key).or_insert_with(|| Host {
                name: host.clone(),
                addresses: BTreeSet::new(),
            });
            if host.addresses.len() < MOST_ADDRESSES {
                host.addresses.insert(address);
            }
        }
    }

    /// Returns all devices that have an address.
    ///
    /// The time grows in proportion to the number of names. A scan calls the
    /// function several times in a second, also for a network with thousands of
    /// names.
    pub fn hosts(&self) -> Vec<BonjourHost> {
        let mut instances: HashMap<Name, Vec<(&Name, &Instance)>> = HashMap::new();
        let mut descriptions: HashMap<&str, &Instance> = HashMap::new();
        for (name, instance) in &self.instances {
            if let Some((host, _)) = &instance.location {
                let instances = instances.entry(host.to_lowercase()).or_default();
                instances.push((name, instance));
            }
            if instance.kind == DEVICE_INFO {
                descriptions.entry(instance_name(name)).or_insert(instance);
            }
        }
        self.hosts
            .iter()
            .filter(|(name, _)| !name.labels().is_empty())
            .map(|(key, host)| {
                let instances = instances.get(key).map_or(&[][..], Vec::as_slice);
                describe(host, instances, &descriptions)
            })
            .collect()
    }
}

/// Combines the facts about a device. `descriptions` contains the descriptions
/// of all devices by the names of their services.
fn describe(
    host: &Host,
    instances: &[(&Name, &Instance)],
    descriptions: &HashMap<&str, &Instance>,
) -> BonjourHost {
    let property = |keys: &[(&str, &str)]| {
        keys.iter().find_map(|(service, key)| {
            let descriptions = instances
                .iter()
                .filter_map(|(name, _)| descriptions.get(instance_name(name)));
            descriptions
                .chain(instances.iter().map(|(_, instance)| instance))
                .filter(|instance| instance.kind.starts_with(service))
                .find_map(|instance| value(instance, key))
        })
    };
    let name = property(&[("_googlecast", "fn")]).or_else(|| {
        NAMING_SERVICES.iter().find_map(|kind| {
            instances
                .iter()
                .find(|(_, instance)| instance.kind == *kind)
                .map(|(name, _)| device_name(name))
        })
    });
    BonjourHost {
        host_name: host.name.labels()[0].clone(),
        name,
        model: property(&[
            (DEVICE_INFO, "model"),
            ("_airplay", "model"),
            ("_raop", "am"),
            ("_googlecast", "md"),
            ("_ipp", "ty"),
            ("_printer", "ty"),
            ("_hap", "md"),
        ]),
        manufacturer: property(&[
            ("_airplay", "manufacturer"),
            ("_ipp", "usb_mfg"),
            ("_printer", "usb_mfg"),
        ]),
        addresses: host.addresses.iter().copied().collect(),
        services: instances
            .iter()
            .map(|(name, instance)| Service {
                kind: instance.kind.clone(),
                name: instance_name(name).to_owned(),
                port: instance.location.as_ref().map(|(_, port)| *port),
            })
            .collect(),
    }
}

fn is_service(name: &Name) -> bool {
    match name.labels() {
        [.., service, protocol, domain] => {
            service.starts_with('_')
                && ["_tcp", "_udp"]
                    .iter()
                    .any(|known| protocol.eq_ignore_ascii_case(known))
                && domain.eq_ignore_ascii_case("local")
        }
        _ => false,
    }
}

/// Returns the kind of a service, such as `_ipp._tcp`.
fn service_kind(name: &Name) -> String {
    match name.labels() {
        [.., service, protocol, _] => format!("{service}.{protocol}").to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn instance_name(name: &Name) -> &str {
    name.labels().first().map_or("", String::as_str)
}

/// Returns the name of the device from the name of its service. AirPlay speakers
/// put their hardware address before the name.
fn device_name(name: &Name) -> String {
    let kind = service_kind(name);
    let label = instance_name(name);
    match label.split_once('@') {
        Some((_, name)) if kind == "_raop._tcp" => name.to_owned(),
        _ => label.to_owned(),
    }
}

fn value(instance: &Instance, key: &str) -> Option<String> {
    instance
        .properties
        .iter()
        .find(|(name, value)| name == key && !value.is_empty())
        .map(|(_, value)| value.clone())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::protocol::dns::Record;

    const SOURCE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 20));

    fn message(records: Vec<(Name, RecordData)>) -> Message {
        Message {
            id: 0,
            is_response: true,
            error: 0,
            records: records
                .into_iter()
                .map(|(name, data)| Record { name, data })
                .collect(),
        }
    }

    fn pointer(from: &str, to: &str) -> (Name, RecordData) {
        (
            Name::from_host(from),
            RecordData::Pointer(Name::from_host(to)),
        )
    }

    fn service(name: &str, host: &str, port: u16) -> (Name, RecordData) {
        let host = Name::from_host(host);
        (Name::from_host(name), RecordData::Service { host, port })
    }

    fn text(name: &str, properties: &[(&str, &str)]) -> (Name, RecordData) {
        let properties = properties
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect();
        (Name::from_host(name), RecordData::Text(properties))
    }

    fn started() -> ServiceBrowser {
        let mut browser = ServiceBrowser::new();
        assert_eq!(
            browser.take_questions(usize::MAX).len(),
            1 + COMMON_SERVICES.len()
        );
        browser
    }

    #[test]
    fn follows_the_answers_from_kinds_to_details() {
        let mut browser = started();
        browser.receive(
            SOURCE,
            &message(vec![pointer(ALL_SERVICES, "_scanner._tcp.local")]),
        );
        let questions = browser.take_questions(usize::MAX);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].name.to_string(), "_scanner._tcp.local");

        let answer = message(vec![pointer(
            "_scanner._tcp.local",
            "Office._scanner._tcp.local",
        )]);
        browser.receive(SOURCE, &answer);
        let kinds: Vec<_> = browser
            .take_questions(usize::MAX)
            .iter()
            .map(|question| question.kind)
            .collect();
        assert_eq!(kinds, [RecordKind::Txt, RecordKind::Srv]);
        // The same answer causes no new questions.
        browser.receive(SOURCE, &answer);
        assert_eq!(browser.take_questions(usize::MAX), []);
    }

    #[test]
    fn describes_a_printer() {
        let mut browser = started();
        browser.receive(
            SOURCE,
            &message(vec![
                pointer("_ipp._tcp.local", "Office._ipp._tcp.local"),
                service("Office._ipp._tcp.local", "PRN123.local", 631),
                text(
                    "Office._ipp._tcp.local",
                    &[("ty", "Laser 9000"), ("usb_mfg", "Example")],
                ),
                (Name::from_host("PRN123.local"), RecordData::Address(SOURCE)),
            ]),
        );
        let hosts = browser.hosts();
        assert_eq!(hosts.len(), 1);
        let host = &hosts[0];
        assert_eq!(host.host_name, "PRN123");
        assert_eq!(host.name.as_deref(), Some("Office"));
        assert_eq!(host.model.as_deref(), Some("Laser 9000"));
        assert_eq!(host.manufacturer.as_deref(), Some("Example"));
        assert_eq!(host.addresses, [SOURCE]);
        assert_eq!(host.services[0].kind, "_ipp._tcp");
        assert_eq!(host.services[0].port, Some(631));
    }

    #[test]
    fn combines_the_description_with_other_services() {
        let mut browser = started();
        browser.receive(
            SOURCE,
            &message(vec![
                service("0A1B@Kitchen._raop._tcp.local", "kitchen.local", 7000),
                service("Kitchen._airplay._tcp.local", "kitchen.local", 7000),
                text(
                    "Kitchen._device-info._tcp.local",
                    &[("model", "AudioAccessory5,1")],
                ),
            ]),
        );
        // The message contains no address, so the sender is the host.
        let hosts = browser.hosts();
        assert_eq!(hosts[0].addresses, [SOURCE]);
        assert_eq!(hosts[0].name.as_deref(), Some("Kitchen"));
        assert_eq!(hosts[0].model.as_deref(), Some("AudioAccessory5,1"));
        assert_eq!(hosts[0].services.len(), 2);
    }

    #[test]
    fn removes_the_hardware_address_from_the_name() {
        let name = |text: &str| device_name(&Name::from_host(text));
        assert_eq!(name("0A1B@Kitchen._raop._tcp.local"), "Kitchen");
        assert_eq!(name("me@home._smb._tcp.local"), "me@home");
    }

    #[test]
    fn ignores_questions_and_names_outside_the_local_network() {
        let mut browser = started();
        let mut question = message(vec![pointer(ALL_SERVICES, "_x._tcp.local")]);
        question.is_response = false;
        browser.receive(SOURCE, &question);
        browser.receive(
            SOURCE,
            &message(vec![
                pointer(ALL_SERVICES, "www.example.com"),
                pointer(ALL_SERVICES, "_x._tcp.example.com"),
                pointer("_ipp._tcp.local", "Office._other._tcp.local"),
                service("example.com", "example.com", 1),
            ]),
        );
        assert_eq!(browser.take_questions(usize::MAX), []);
        assert_eq!(browser.hosts(), []);
    }

    #[test]
    fn limits_invented_names() {
        let mut browser = started();
        for index in 0..MOST_NAMES + 10 {
            let host = format!("host{index}.local");
            browser.receive(
                SOURCE,
                &message(vec![(Name::from_host(&host), RecordData::Address(SOURCE))]),
            );
        }
        assert_eq!(browser.hosts().len(), MOST_NAMES);
    }

    #[test]
    fn limits_the_addresses_of_a_device() {
        let mut browser = started();
        let host = Name::from_host("studio.local");
        let records = (0..=u8::MAX).map(|last| {
            let address = IpAddr::from([192, 0, 2, last]);
            (host.clone(), RecordData::Address(address))
        });
        browser.receive(SOURCE, &message(records.collect()));
        assert_eq!(browser.hosts()[0].addresses.len(), MOST_ADDRESSES);
    }

    #[test]
    fn the_case_of_a_host_name_does_not_matter() {
        let mut browser = started();
        let address = |last| RecordData::Address([192, 0, 2, last].into());
        browser.receive(
            SOURCE,
            &message(vec![
                service("Files._smb._tcp.local", "STUDIO.local", 445),
                (Name::from_host("Studio.local"), address(20)),
                (Name::from_host("studio.local"), address(21)),
            ]),
        );
        let hosts = browser.hosts();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].addresses.len(), 2);
        assert_eq!(hosts[0].services.len(), 1);
    }

    #[test]
    fn describes_the_largest_number_of_devices_in_a_short_time() {
        // The time for one description must not depend on the number of the other
        // devices. A comparison of all pairs needs more than ten seconds.
        const LIMIT: Duration = Duration::from_secs(2);
        type HostOf = fn(usize) -> String;
        let hosts: [HostOf; 2] = [|index| format!("host{index}.local"), |_| "one.local".into()];
        for host in hosts {
            let mut browser = started();
            for index in 0..MOST_NAMES {
                let host = host(index);
                // The same first label belongs to many descriptions.
                let name = format!("Office.{index}");
                let kind = if index % 2 == 0 {
                    "_http"
                } else {
                    "_device-info"
                };
                browser.receive(
                    SOURCE,
                    &message(vec![
                        service(&format!("{name}.{kind}._tcp.local"), &host, 80),
                        (Name::from_host(&host), RecordData::Address(SOURCE)),
                    ]),
                );
            }
            let start = Instant::now();
            let services: usize = browser.hosts().iter().map(|host| host.services.len()).sum();
            assert_eq!(services, MOST_NAMES);
            assert!(start.elapsed() < LIMIT, "{:?}", start.elapsed());
        }
    }
}
