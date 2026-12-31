//! Remembers the devices of each network.
//!
//! The types are the content of a JSON file. The crate does not write the file.

use std::{collections::BTreeSet, net::IpAddr};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    MacAddress,
    classification::DeviceKind,
    device::{Device, DeviceKey, Neighbor},
    network::{Interface, ScanRange},
};

/// The number of scans without a device before the device counts as gone. A
/// phone that sleeps does not answer each scan.
const MISSED_SCANS: u32 = 3;
/// The number of changes to keep for each network.
const MOST_EVENTS: usize = 1000;

/// Identifies a network. Two networks often use the same addresses, so the
/// hardware address of the router distinguishes them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkId {
    /// The hardware address of the router.
    Router(MacAddress),
    /// The addresses of a network without a router, such as `192.0.2.0/24`.
    Range(String),
}

impl NetworkId {
    /// Identifies the network of `interface`. `neighbors` contains the hardware
    /// address of the router after the first contact.
    ///
    /// Returns `None` if the interface has no IPv4 address.
    pub fn of(interface: &Interface, neighbors: &[Neighbor]) -> Option<Self> {
        let router = interface.router.map(IpAddr::from);
        neighbors
            .iter()
            .find(|neighbor| Some(neighbor.address) == router)
            .map(|neighbor| Self::Router(neighbor.mac))
            .or_else(|| Some(Self::Range(interface.ipv4.first()?.to_string())))
    }
}

/// The devices of all networks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inventory {
    /// The networks in the order of their first scan.
    pub networks: Vec<NetworkRecord>,
}

/// The devices of one network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkRecord {
    /// Identifies the network.
    pub id: NetworkId,
    /// The name for the user, such as the name of the Wi-Fi network.
    pub name: Option<String>,
    /// The devices in the order of their first scan.
    pub devices: Vec<DeviceRecord>,
    /// The changes. The latest is the last.
    pub events: Vec<Event>,
    /// The ranges that a scan covered completely. A device in another range is
    /// not new, because no scan asked for the device before.
    #[serde(default)]
    scanned: Vec<ScanRange>,
    /// Whether a scan asked all devices over IPv6, and did not end early. The
    /// scans of earlier versions did not ask, so their files have no value.
    #[serde(default)]
    has_scanned_ipv6: bool,
}

/// What Vicinity remembers about a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRecord {
    /// Identifies the device.
    pub key: DeviceKey,
    /// The name that the user gave to the device.
    #[serde(default)]
    pub custom_name: Option<String>,
    /// The kind that the user chose.
    #[serde(default)]
    pub custom_kind: Option<DeviceKind>,
    /// What the user wrote about the device.
    #[serde(default)]
    pub notes: Option<String>,
    /// Whether the user knows the device. The devices of the first complete scan
    /// are known.
    pub is_known: bool,
    /// The name, the model, or the vendor in the latest scan.
    pub label: String,
    /// The name in the network in the latest scan.
    #[serde(default)]
    pub host_name: Option<String>,
    /// The presumed kind in the latest scan.
    pub kind: DeviceKind,
    /// The addresses in the latest scan.
    pub addresses: Vec<IpAddr>,
    /// The time of the first scan with the device.
    pub first_seen: Timestamp,
    /// The time of the latest scan that asked the device or got its answer. The
    /// time of the first scan with the device if no scan did.
    pub last_seen: Timestamp,
    /// Whether the device is in the network.
    pub is_present: bool,
    /// The number of scans since the latest scan with the device.
    #[serde(default)]
    missed_scans: u32,
    /// What the scans know about the presence of the device.
    #[serde(default)]
    pub reaction: Reaction,
    /// An older record that probably describes the same device. A device that
    /// changes its private hardware address looks like a new device.
    #[serde(default)]
    pub resembles: Option<DeviceKey>,
}

impl DeviceRecord {
    /// Returns the name to show.
    pub fn display_name(&self) -> &str {
        self.custom_name.as_deref().unwrap_or(&self.label)
    }

    /// Returns the kind to show.
    pub fn display_kind(&self) -> DeviceKind {
        self.custom_kind.unwrap_or(self.kind)
    }

    fn has_private_mac(&self) -> bool {
        matches!(self.key, DeviceKey::Mac(mac) if mac.is_private())
    }

    fn ipv4_addresses(&self) -> BTreeSet<IpAddr> {
        ipv4_addresses(&self.addresses)
    }
}

fn ipv4_addresses(addresses: &[IpAddr]) -> BTreeSet<IpAddr> {
    addresses.iter().copied().filter(IpAddr::is_ipv4).collect()
}

/// The reaction of a device to the latest scan that asked it.
///
/// The address table of macOS contains a device for up to 20 minutes after the
/// device left, so an entry of the table does not prove the presence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    /// The device answered. A file of an earlier version contains no reaction.
    #[default]
    Answered,
    /// The device gave no answer, but the address table contains it.
    Silent,
    /// No scan asked the device so far. Only the address table contains it.
    Unasked,
    /// The device gave no answer, and a later scan did not find it.
    Missing,
}

impl Reaction {
    /// Returns `None` if the scan proves nothing.
    fn of(device: &Device, is_asked: bool) -> Option<Self> {
        if device.has_answered {
            Some(Self::Answered)
        } else {
            is_asked.then_some(Self::Silent)
        }
    }
}

/// A change in a network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// The time of the scan that found the change.
    pub at: Timestamp,
    /// The device.
    pub device: DeviceKey,
    /// The change.
    pub change: Change,
}

/// The kind of a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// The device is in the network for the first time.
    Appeared,
    /// The device is in the network again.
    Returned,
    /// The device is no longer in the network.
    Disappeared,
    /// The device has other IPv4 addresses.
    AddressChanged {
        /// The addresses before.
        from: Vec<IpAddr>,
        /// The addresses now.
        to: Vec<IpAddr>,
    },
}

/// The part of the network that a scan covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// The scan asked all addresses of the network, so a missing device is
    /// absent.
    Complete(ScanRange),
    /// The scan asked a part of the addresses. A missing device can be in
    /// another part.
    Part(ScanRange),
    /// The scan ended early, so a missing device proves nothing.
    Canceled,
}

impl Coverage {
    /// Returns whether the scan asked `device` for an answer.
    fn has_asked(self, device: &Device) -> bool {
        let mut ipv4 = device.addresses.iter().filter_map(|address| match address {
            IpAddr::V4(address) => Some(*address),
            IpAddr::V6(_) => None,
        });
        let has_ipv4 = ipv4.clone().next().is_some();
        match self {
            Self::Canceled => false,
            // The range contains only IPv4 addresses.
            _ if !has_ipv4 => device.is_asked_over_ipv6,
            Self::Complete(_) => true,
            Self::Part(range) => ipv4.any(|address| range.contains(address)),
        }
    }
}

impl Inventory {
    /// Returns the record of a network.
    pub fn network(&self, id: &NetworkId) -> Option<&NetworkRecord> {
        self.networks.iter().find(|network| network.id == *id)
    }

    /// Returns the record of a network for a change.
    pub fn network_mut(&mut self, id: &NetworkId) -> Option<&mut NetworkRecord> {
        self.networks.iter_mut().find(|network| network.id == *id)
    }

    /// Adds the result of a scan, and returns the changes since the latest scan.
    ///
    /// The first complete scan of a range returns no new devices, because all
    /// devices are new.
    pub fn update(
        &mut self,
        id: &NetworkId,
        name: Option<&str>,
        devices: &[Device],
        coverage: Coverage,
        now: Timestamp,
    ) -> Vec<Event> {
        let index = self.networks.iter().position(|network| network.id == *id);
        let index = index.unwrap_or_else(|| {
            self.networks.push(NetworkRecord {
                id: id.clone(),
                name: None,
                devices: Vec::new(),
                events: Vec::new(),
                scanned: Vec::new(),
                has_scanned_ipv6: false,
            });
            self.networks.len() - 1
        });
        let network = &mut self.networks[index];
        if let Some(name) = name {
            network.name = Some(name.into());
        }
        let events = network.update(devices, coverage, now);
        network.events.extend(events.iter().cloned());
        let excess = network.events.len().saturating_sub(MOST_EVENTS);
        network.events.drain(..excess);
        events
    }
}

impl NetworkRecord {
    /// Returns the record of a device.
    pub fn device(&self, key: &DeviceKey) -> Option<&DeviceRecord> {
        self.devices.iter().find(|device| device.key == *key)
    }

    /// Returns the record of a device for a change.
    pub fn device_mut(&mut self, key: &DeviceKey) -> Option<&mut DeviceRecord> {
        self.devices.iter_mut().find(|device| device.key == *key)
    }

    /// Returns the devices that the user does not know.
    pub fn unknown_devices(&self) -> impl Iterator<Item = &DeviceRecord> {
        self.devices.iter().filter(|device| !device.is_known)
    }

    /// Removes a device. The device is new if it appears again.
    pub fn forget(&mut self, key: &DeviceKey) {
        self.devices.retain(|device| device.key != *key);
        self.events.retain(|event| event.device != *key);
    }

    /// Returns whether an earlier scan asked for the device.
    fn has_asked_for(&self, device: &Device) -> bool {
        let mut addresses = device.addresses.iter().filter_map(|address| match address {
            IpAddr::V4(address) => Some(*address),
            IpAddr::V6(_) => None,
        });
        let is_scanned = |address| self.scanned.iter().any(|range| range.contains(address));
        // The range does not matter for a device without an IPv4 address, because
        // each scan asks all devices over IPv6.
        let has_ipv4 = addresses.clone().next().is_some();
        addresses.any(is_scanned) || (!has_ipv4 && self.has_scanned_ipv6)
    }

    fn add_range(&mut self, range: ScanRange) {
        if !self.scanned.iter().any(|other| other.includes(range)) {
            self.scanned.retain(|other| !range.includes(*other));
            self.scanned.push(range);
        }
    }

    fn update(&mut self, devices: &[Device], coverage: Coverage, now: Timestamp) -> Vec<Event> {
        let mut events = Vec::new();
        let mut add = |device: DeviceKey, change: Change| {
            events.push(Event {
                at: now,
                device,
                change,
            });
        };
        let seen: BTreeSet<_> = devices.iter().map(Device::key).collect();
        for device in devices {
            let key = device.key();
            let reaction = Reaction::of(device, coverage.has_asked(device));
            let resembles = self.find_similar(device, &seen);
            if let Some(record) = self.device_mut(&key) {
                if !record.is_present {
                    add(key, Change::Returned);
                }
                let from = record.ipv4_addresses();
                let to = ipv4_addresses(&device.addresses);
                if from != to && !from.is_empty() && !to.is_empty() {
                    add(
                        key,
                        Change::AddressChanged {
                            from: from.into_iter().collect(),
                            to: to.into_iter().collect(),
                        },
                    );
                }
                record.refresh(device, reaction, now);
            } else {
                let is_new = self.has_asked_for(device);
                if is_new {
                    add(key, Change::Appeared);
                }
                self.devices.push(DeviceRecord {
                    key,
                    custom_name: None,
                    custom_kind: None,
                    notes: None,
                    is_known: !is_new || device.is_this_mac,
                    label: device.label(),
                    host_name: device.host_name.clone(),
                    kind: device.kind(),
                    addresses: device.addresses.clone(),
                    first_seen: now,
                    last_seen: now,
                    is_present: true,
                    missed_scans: 0,
                    reaction: reaction.unwrap_or(Reaction::Unasked),
                    resembles,
                });
            }
        }
        if let Coverage::Complete(range) | Coverage::Part(range) = coverage {
            self.add_range(range);
            self.has_scanned_ipv6 = true;
            for record in &mut self.devices {
                // The latest answer of a device stays valid for some minutes.
                if record.reaction != Reaction::Answered && !seen.contains(&record.key) {
                    record.reaction = Reaction::Missing;
                }
            }
        }
        if let Coverage::Complete(_) = coverage {
            for record in &mut self.devices {
                if !record.is_present || seen.contains(&record.key) {
                    continue;
                }
                record.missed_scans += 1;
                if record.missed_scans >= MISSED_SCANS {
                    record.is_present = false;
                    record.reaction = Reaction::Missing;
                    add(record.key, Change::Disappeared);
                }
            }
        }
        events
    }

    /// Finds the older record of a device that changed its private address. The
    /// device keeps its name in the network.
    fn find_similar(&self, device: &Device, seen: &BTreeSet<DeviceKey>) -> Option<DeviceKey> {
        let name = device
            .host_name
            .as_ref()
            .filter(|_| device.has_private_mac())?;
        self.devices
            .iter()
            .filter(|record| record.has_private_mac() && !seen.contains(&record.key))
            .filter(|record| record.host_name.as_ref() == Some(name))
            .max_by_key(|record| record.last_seen)
            .map(|record| record.key)
    }
}

impl DeviceRecord {
    /// Adds the result of a scan.
    fn refresh(&mut self, device: &Device, reaction: Option<Reaction>, now: Timestamp) {
        // A device does not announce its name in each scan. A label from the
        // address or the vendor does not replace a name.
        if device.name.is_some() || device.host_name.is_some() || self.host_name.is_none() {
            self.label = device.label();
        }
        if device.host_name.is_some() {
            self.host_name.clone_from(&device.host_name);
        }
        if device.kind() != DeviceKind::Unknown {
            self.kind = device.kind();
        }
        self.addresses.clone_from(&device.addresses);
        self.is_present = true;
        self.missed_scans = 0;
        // Without a question and an answer, the earlier result stays valid.
        if let Some(reaction) = reaction {
            self.reaction = reaction;
            self.last_seen = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{Ipv4Addr, Ipv6Addr},
        time::Duration,
    };

    use super::*;
    use crate::{
        device::{DeviceCollector, Observation},
        network::{InterfaceKind, Ipv4Network},
    };

    fn mac(last: u8) -> MacAddress {
        MacAddress::new([0x00, 0x03, 0x93, 0, 0, last])
    }

    fn private_mac(last: u8) -> MacAddress {
        MacAddress::new([0x02, 0, 0, 0, 0, last])
    }

    fn devices(list: &[(MacAddress, u8, Option<&str>)]) -> Vec<Device> {
        let mut collector = DeviceCollector::default();
        for (mac, last, name) in list {
            let address = Ipv4Addr::new(192, 0, 2, *last).into();
            collector.observe(Observation::Neighbor(Neighbor { address, mac: *mac }));
            if let Some(name) = name {
                collector.observe(Observation::ReverseName {
                    address,
                    name: (*name).into(),
                });
            }
        }
        collector.devices()
    }

    /// Returns a device that answers.
    fn answer(last: u8) -> Vec<Device> {
        let mut collector = DeviceCollector::default();
        let address = Ipv4Addr::new(192, 0, 2, last).into();
        let mac = mac(last);
        collector.observe(Observation::Neighbor(Neighbor { address, mac }));
        collector.observe(Observation::Echo {
            address,
            latency: Duration::from_millis(3),
        });
        collector.devices()
    }

    fn range(first: u8, last: u8) -> ScanRange {
        let address = |last| Ipv4Addr::new(192, 0, 2, last);
        let network = Ipv4Network::new(address(1), 24).unwrap();
        ScanRange::new(network, address(first), address(last)).unwrap()
    }

    fn complete() -> Coverage {
        Coverage::Complete(range(1, 254))
    }

    fn time(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    /// Scans a network again and again.
    struct Scans {
        inventory: Inventory,
        second: i64,
    }

    impl Scans {
        const ID: NetworkId = NetworkId::Router(MacAddress::new([0, 0, 0, 0, 0, 0xfe]));

        fn new() -> Self {
            Self {
                inventory: Inventory::default(),
                second: 0,
            }
        }

        fn scan(&mut self, devices: &[Device], coverage: Coverage) -> Vec<Change> {
            self.second += 1;
            self.inventory
                .update(&Self::ID, None, devices, coverage, time(self.second))
                .into_iter()
                .map(|event| event.change)
                .collect()
        }

        fn network(&self) -> &NetworkRecord {
            self.inventory.network(&Self::ID).unwrap()
        }

        fn reaction(&self, last: u8) -> Reaction {
            let key = DeviceKey::Mac(mac(last));
            self.network().device(&key).unwrap().reaction
        }
    }

    #[test]
    fn reports_new_devices_after_the_first_scan() {
        let mut scans = Scans::new();
        let first = devices(&[(mac(1), 1, None)]);
        assert_eq!(scans.scan(&first, complete()), []);
        assert_eq!(scans.network().unknown_devices().count(), 0);

        let second = devices(&[(mac(1), 1, None), (mac(2), 2, Some("visitor"))]);
        assert_eq!(scans.scan(&second, complete()), [Change::Appeared]);
        let unknown: Vec<_> = scans.network().unknown_devices().collect();
        assert_eq!(unknown.len(), 1);
        assert_eq!(unknown[0].display_name(), "visitor");
        assert_eq!(unknown[0].first_seen, time(2));
        assert_eq!(scans.scan(&second, complete()), []);
    }

    #[test]
    fn a_canceled_first_scan_does_not_make_the_other_devices_new() {
        let list: Vec<_> = (1..=20).map(|last| (mac(last), last, None)).collect();
        let mut scans = Scans::new();
        assert_eq!(scans.scan(&devices(&list[..2]), Coverage::Canceled), []);
        assert_eq!(scans.scan(&devices(&list[..19]), complete()), []);
        assert_eq!(scans.network().devices.len(), 19);
        assert_eq!(scans.network().unknown_devices().count(), 0);
        assert!(scans.network().events.is_empty());
        // A canceled scan can also find a new device.
        let changes = scans.scan(&devices(&list), Coverage::Canceled);
        assert_eq!(changes, [Change::Appeared]);
        assert_eq!(scans.network().unknown_devices().count(), 1);
    }

    #[test]
    fn the_first_scan_of_each_part_finds_known_devices() {
        let (low, high) = (range(1, 99), range(100, 254));
        let mut scans = Scans::new();
        let first = [(mac(1), 1, None), (mac(101), 101, None)];
        assert_eq!(scans.scan(&devices(&first), Coverage::Part(low)), []);
        // The scan of the first part did not ask for .102.
        let second = [first[0], first[1], (mac(102), 102, None)];
        assert_eq!(scans.scan(&devices(&second), Coverage::Part(low)), []);
        let third = [second[0], second[1], second[2], (mac(103), 103, None)];
        assert_eq!(scans.scan(&devices(&third), Coverage::Part(high)), []);
        assert_eq!(scans.network().unknown_devices().count(), 0);
        for (last, part) in [(2, low), (104, high)] {
            let visitor = devices(&[(mac(last), last, None)]);
            let changes = scans.scan(&visitor, Coverage::Part(part));
            assert_eq!(changes, [Change::Appeared]);
        }
    }

    #[test]
    fn remembers_each_scanned_range_once() {
        let mut scans = Scans::new();
        for (first, last) in [(10, 20), (12, 14), (30, 40), (10, 20), (1, 25)] {
            scans.scan(&[], Coverage::Part(range(first, last)));
        }
        assert_eq!(scans.network().scanned, [range(30, 40), range(1, 25)]);
        scans.scan(&[], complete());
        assert_eq!(scans.network().scanned, [range(1, 254)]);
    }

    #[test]
    fn a_device_without_an_ipv4_address_is_new_after_the_first_scan() {
        let device = |last: u8| {
            let mut collector = DeviceCollector::default();
            collector.observe(Observation::Neighbor(Neighbor {
                address: IpAddr::from([0xfe80, 0, 0, 0, 0, 0, 0, last.into()]),
                mac: mac(last),
            }));
            collector.devices()
        };
        let mut scans = Scans::new();
        assert_eq!(scans.scan(&device(1), complete()), []);
        assert_eq!(scans.scan(&device(2), complete()), [Change::Appeared]);
    }

    #[test]
    fn waits_before_a_device_counts_as_gone() {
        let mut scans = Scans::new();
        let all = devices(&[(mac(1), 1, None), (mac(2), 2, None)]);
        let one = devices(&[(mac(1), 1, None)]);
        scans.scan(&all, complete());
        for _ in 0..MISSED_SCANS - 1 {
            assert_eq!(scans.scan(&one, complete()), []);
        }
        for _ in 0..5 {
            assert_eq!(scans.scan(&one, Coverage::Canceled), []);
        }
        assert_eq!(scans.scan(&one, complete()), [Change::Disappeared]);
        assert_eq!(scans.scan(&one, complete()), []);
        assert_eq!(scans.scan(&all, Coverage::Canceled), [Change::Returned]);
        assert_eq!(scans.network().events.len(), 2);
    }

    #[test]
    fn marks_the_devices_that_do_not_answer() {
        let table = devices(&[(mac(1), 1, None)]);
        let mut scans = Scans::new();
        // A canceled scan and a scan of another part did not ask the device.
        for coverage in [Coverage::Canceled, Coverage::Part(range(100, 254))] {
            scans.scan(&table, coverage);
            assert_eq!(scans.reaction(1), Reaction::Unasked);
        }
        scans.scan(&table, Coverage::Part(range(1, 99)));
        assert_eq!(scans.reaction(1), Reaction::Silent);
        assert!(scans.network().devices[0].is_present);
        // The device also stays silent if a later scan does not ask it.
        scans.scan(&table, Coverage::Canceled);
        assert_eq!(scans.reaction(1), Reaction::Silent);
        scans.scan(&answer(1), Coverage::Canceled);
        assert_eq!(scans.reaction(1), Reaction::Answered);
        scans.scan(&table, complete());
        assert_eq!(scans.reaction(1), Reaction::Silent);
        // The first scan with a device also marks the device.
        scans.scan(&devices(&[(mac(2), 2, None)]), complete());
        assert_eq!(scans.reaction(2), Reaction::Silent);
        scans.scan(&answer(3), complete());
        assert_eq!(scans.reaction(3), Reaction::Answered);
    }

    #[test]
    fn a_missing_device_is_not_silent() {
        for coverage in [complete(), Coverage::Part(range(1, 99))] {
            let mut scans = Scans::new();
            scans.scan(&devices(&[(mac(1), 1, None)]), coverage);
            assert_eq!(scans.reaction(1), Reaction::Silent);
            // A canceled scan does not know whether the device is missing.
            scans.scan(&[], Coverage::Canceled);
            assert_eq!(scans.reaction(1), Reaction::Silent);
            scans.scan(&[], coverage);
            assert_eq!(scans.reaction(1), Reaction::Missing);
            let record = &scans.network().devices[0];
            assert!(record.is_present);
            assert_eq!(record.last_seen, time(1));
        }
    }

    #[test]
    fn an_old_entry_of_the_address_table_does_not_prove_a_return() {
        let mut scans = Scans::new();
        scans.scan(&answer(1), complete());
        for _ in 0..MISSED_SCANS {
            assert_eq!(scans.reaction(1), Reaction::Answered);
            scans.scan(&[], complete());
        }
        scans.scan(&devices(&[(mac(1), 1, None)]), Coverage::Canceled);
        assert_eq!(scans.reaction(1), Reaction::Missing);
        assert_eq!(scans.network().devices[0].last_seen, time(1));
    }

    #[test]
    fn a_device_without_a_question_and_an_answer_keeps_its_last_time() {
        let mut scans = Scans::new();
        let table = devices(&[(mac(1), 1, None)]);
        let other_part = Coverage::Part(range(100, 254));
        scans.scan(&table, other_part);
        assert_eq!(scans.network().devices[0].last_seen, time(1));
        for coverage in [Coverage::Canceled, other_part] {
            scans.scan(&table, coverage);
            assert_eq!(scans.network().devices[0].last_seen, time(1));
        }
        scans.scan(&table, complete());
        assert_eq!(scans.network().devices[0].last_seen, time(4));
    }

    #[test]
    fn the_first_scan_after_an_update_finds_known_ipv6_devices() {
        let device = |last: u8| {
            let mut collector = DeviceCollector::default();
            let address = IpAddr::from([0xfe80, 0, 0, 0, 0, 0, 0, last.into()]);
            let mac = mac(last);
            collector.observe(Observation::Neighbor(Neighbor { address, mac }));
            collector.devices()
        };
        let mut scans = Scans::new();
        scans.scan(&[], complete());
        // An earlier version wrote the file, and did not ask over IPv6.
        let mut json = serde_json::to_value(&scans.inventory).unwrap();
        let network = json["networks"][0].as_object_mut().unwrap();
        assert!(network.remove("has_scanned_ipv6").is_some());
        scans.inventory = serde_json::from_value(json).unwrap();

        assert_eq!(scans.scan(&device(1), Coverage::Canceled), []);
        assert_eq!(scans.scan(&device(2), complete()), []);
        assert_eq!(scans.network().unknown_devices().count(), 0);
        assert_eq!(scans.scan(&device(3), complete()), [Change::Appeared]);
    }

    #[test]
    fn a_device_without_an_ipv4_address_is_silent_only_after_a_request() {
        let address = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
        for coverage in [complete(), Coverage::Part(range(1, 99))] {
            let mut collector = DeviceCollector::default();
            collector.observe(Observation::Neighbor(Neighbor {
                address: address.into(),
                mac: mac(1),
            }));
            let mut scans = Scans::new();
            scans.scan(&collector.devices(), coverage);
            assert_eq!(scans.reaction(1), Reaction::Unasked);
            collector.observe(Observation::AskedOverIpv6(address));
            scans.scan(&collector.devices(), coverage);
            assert_eq!(scans.reaction(1), Reaction::Silent);
        }
    }

    #[test]
    fn reports_another_address() {
        let mut scans = Scans::new();
        scans.scan(&devices(&[(mac(1), 1, None)]), complete());
        assert_eq!(
            scans.scan(&devices(&[(mac(1), 7, None)]), complete()),
            [Change::AddressChanged {
                from: vec![Ipv4Addr::new(192, 0, 2, 1).into()],
                to: vec![Ipv4Addr::new(192, 0, 2, 7).into()],
            }]
        );
    }

    #[test]
    fn keeps_the_choices_of_the_user() {
        let mut scans = Scans::new();
        scans.scan(&devices(&[(mac(1), 1, Some("dhcp-1"))]), complete());
        let key = DeviceKey::Mac(mac(1));
        let network = scans.inventory.network_mut(&Scans::ID).unwrap();
        let record = network.device_mut(&key).unwrap();
        record.custom_name = Some("Kitchen".into());
        record.custom_kind = Some(DeviceKind::Speaker);
        record.notes = Some("Below the shelf".into());

        // The next scan does not find the name.
        scans.scan(&devices(&[(mac(1), 1, None)]), complete());
        let record = scans.network().device(&key).unwrap();
        assert_eq!(record.display_name(), "Kitchen");
        assert_eq!(record.display_kind(), DeviceKind::Speaker);
        assert_eq!(record.notes.as_deref(), Some("Below the shelf"));
        assert_eq!(record.label, "dhcp-1");
    }

    #[test]
    fn recognizes_a_device_that_changes_its_private_address() {
        let mut scans = Scans::new();
        scans.scan(&devices(&[(private_mac(1), 1, Some("phone"))]), complete());
        scans.scan(&devices(&[(private_mac(2), 2, Some("phone"))]), complete());
        let record = &scans.network().devices[1];
        assert_eq!(record.resembles, Some(DeviceKey::Mac(private_mac(1))));

        // Two present devices with the same name are different devices.
        let both = devices(&[
            (private_mac(2), 2, Some("phone")),
            (private_mac(3), 3, Some("phone")),
        ]);
        scans.scan(&both, complete());
        let record = &scans.network().devices[2];
        assert_eq!(record.resembles, Some(DeviceKey::Mac(private_mac(1))));
    }

    #[test]
    fn separates_networks() {
        let mut inventory = Inventory::default();
        let list = devices(&[(mac(1), 1, None)]);
        for id in [
            Scans::ID,
            NetworkId::Range("192.0.2.0/24".into()),
            Scans::ID,
        ] {
            inventory.update(&id, Some("Home"), &list, complete(), time(1));
        }
        assert_eq!(inventory.networks.len(), 2);
        assert_eq!(inventory.networks[0].name.as_deref(), Some("Home"));
    }

    #[test]
    fn identifies_a_network_by_its_router() {
        let router = Ipv4Addr::new(192, 0, 2, 254);
        let interface = Interface {
            name: "en0".into(),
            display_name: "Wi-Fi".into(),
            index: 1,
            kind: InterfaceKind::WiFi,
            mac: None,
            ipv4: vec![Ipv4Network::new(Ipv4Addr::new(192, 0, 2, 7), 24).unwrap()],
            ipv6: Vec::new(),
            router: Some(router),
            ipv6_router: None,
            dns_servers: Vec::new(),
        };
        let neighbor = Neighbor {
            address: router.into(),
            mac: mac(9),
        };
        assert_eq!(
            NetworkId::of(&interface, &[neighbor]),
            Some(NetworkId::Router(mac(9)))
        );
        assert_eq!(
            NetworkId::of(&interface, &[]),
            Some(NetworkId::Range("192.0.2.0/24".into()))
        );
    }

    #[test]
    fn survives_a_file() {
        let mut scans = Scans::new();
        scans.scan(&devices(&[(mac(1), 1, None)]), complete());
        scans.scan(
            &devices(&[(mac(1), 2, None), (private_mac(2), 3, Some("phone"))]),
            complete(),
        );
        let json = serde_json::to_string(&scans.inventory).unwrap();
        let read: Inventory = serde_json::from_str(&json).unwrap();
        assert_eq!(read, scans.inventory);
        // A file of an earlier version has no ranges.
        let ranges = serde_json::to_string(&scans.network().scanned).unwrap();
        let old = json.replace(&format!(",\"scanned\":{ranges}"), "");
        assert_ne!(old, json);
        let old = old.replace(",\"reaction\":\"silent\"", "");
        assert!(!old.contains("reaction"));
        let read: Inventory = serde_json::from_str(&old).unwrap();
        assert!(read.networks[0].scanned.is_empty());
        let reaction = read.networks[0].devices[0].reaction;
        assert_eq!(reaction, Reaction::Answered);
        assert_eq!(
            serde_json::from_str::<Inventory>("{}").unwrap(),
            Inventory::default()
        );
    }

    #[test]
    fn forgets_a_device() {
        let mut scans = Scans::new();
        scans.scan(&[], complete());
        let list = devices(&[(mac(1), 1, None)]);
        assert_eq!(scans.scan(&list, complete()), [Change::Appeared]);
        let network = scans.inventory.network_mut(&Scans::ID).unwrap();
        network.forget(&DeviceKey::Mac(mac(1)));
        assert!(network.devices.is_empty() && network.events.is_empty());
        assert_eq!(scans.scan(&list, complete()), [Change::Appeared]);
    }
}
