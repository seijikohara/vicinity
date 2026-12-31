//! The devices of the network.

use std::{collections::HashMap, net::IpAddr, path::PathBuf, sync::Arc, time::Duration};

use futures_channel::mpsc;
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Subscription, Task};
use jiff::{SignedDuration, Timestamp};
use vicinity_core::{
    classification::DeviceKind,
    conflict::AddressConflict,
    device::{Device, DeviceKey},
    identification::Identification,
    inventory::{DeviceRecord, Inventory, NetworkId, NetworkRecord, Reaction},
    network::{Interface, ScanRange},
    ports::Port,
    vendor,
};
use vicinity_macos::{Control, Error, PortEvent, ScanProgress, ScanResult, SelectedDevice};

use super::{Connection, Storage};
use crate::{
    engine::{Engine, ScanRequest},
    format,
    settings::Settings,
};

/// Finds the devices, and remembers them.
pub struct Devices {
    engine: Arc<dyn Engine>,
    storage: Storage,
    connection: Entity<Connection>,
    inventory: Inventory,
    /// Increases with each change of the inventory.
    version: u64,
    interface: Option<Interface>,
    network: Option<NetworkId>,
    /// The range that the user selected.
    range: Option<ScanRange>,
    scan: Option<Scan>,
    /// The devices of the latest scan with all details.
    found: Vec<Device>,
    /// The networks that the app scanned since its start.
    scanned: Vec<NetworkId>,
    ports: HashMap<DeviceKey, PortCheck>,
    /// Why the latest scan failed.
    error: Option<Error>,
    /// What the user must know about the file.
    warning: Option<String>,
    _subscriptions: [Subscription; 2],
}

/// A running scan.
pub struct Scan {
    /// The finished share, from 0 to 1.
    pub fraction: f32,
    control: Control,
    _task: Task<()>,
}

/// The number of open ports that the page shows, and that the app identifies. Some
/// firewalls accept connections on every port, and thousands of rows make the
/// window slow.
pub const SHOWN_PORTS: usize = 200;

/// The check of the ports of a device.
pub struct PortCheck {
    /// All ports of the check.
    numbers: Arc<[u16]>,
    /// The number of finished ports.
    pub done: usize,
    /// The estimated time until the end.
    pub time_left: Option<Duration>,
    /// The ports that accept connections, in ascending order.
    pub open: Vec<Port>,
    /// Whether the check paused because the device did not answer.
    pub is_silent: bool,
    /// What the services behind the open ports told about themselves.
    pub services: HashMap<u16, Identification>,
    /// Why the check or the identification failed.
    pub error: Option<String>,
    /// `None` after the end of the check.
    running: Option<Operation>,
    /// `None` except during the identification of the services.
    identifying: Option<Operation>,
}

/// A running operation with one device. The operation ends when the value is
/// dropped, because a check of all ports would otherwise continue for minutes.
struct Operation {
    control: Control,
    _task: Task<()>,
}

impl Drop for Operation {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

/// Something that the user must notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevicesEvent {
    /// An operation ended.
    Done { title: String, message: String },
    /// An operation failed.
    Failed { title: String, message: String },
}

impl EventEmitter<DevicesEvent> for Devices {}

/// Whether a device is in the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// The device answered a recent scan.
    Here,
    /// The device gave no answer to a recent scan, but the address table of macOS
    /// contains it.
    Silent,
    /// Only the address table of macOS contains the device. No scan asked the
    /// device so far, or the running scan still waits for an answer.
    Waiting,
    /// The latest result is too old for a statement, or a scan did not find a
    /// device that was silent before.
    Unknown,
    /// The latest scans did not find the device.
    Gone,
}

/// The time in which the result of a scan describes the present.
const FRESH: SignedDuration = SignedDuration::from_mins(15);

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceEntry {
    pub key: DeviceKey,
    pub name: String,
    pub kind: DeviceKind,
    pub vendor: Option<String>,
    /// The IPv4 address, or else the first address.
    pub address: Option<IpAddr>,
    pub presence: Presence,
    pub is_new: bool,
    /// `None` for a device that the running scan found.
    pub last_seen: Option<Timestamp>,
    pub is_this_mac: bool,
    /// Whether another device uses the same address.
    pub has_conflict: bool,
}

impl PortCheck {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn is_identifying(&self) -> bool {
        self.identifying.is_some()
    }

    /// Returns the open ports that the page shows.
    pub fn shown(&self) -> &[Port] {
        &self.open[..self.open.len().min(SHOWN_PORTS)]
    }

    /// Returns the number of all ports.
    pub fn total(&self) -> usize {
        self.numbers.len()
    }

    fn receive(&mut self, event: PortEvent) {
        match event {
            PortEvent::Open(port) => {
                let index = self
                    .open
                    .partition_point(|other| other.number < port.number);
                self.open.insert(index, port);
            }
            PortEvent::Checked {
                done, time_left, ..
            } => {
                self.done = done;
                self.time_left = time_left;
            }
        }
    }

    fn finish(&mut self, result: Result<Vec<Port>, Error>) {
        self.running = None;
        match result {
            Ok(open) => {
                self.done = self.total();
                self.open = open;
            }
            Err(Error::Canceled) => {}
            Err(Error::NoAnswer(done)) => {
                self.done = done;
                self.is_silent = true;
            }
            Err(error) => self.fail(&error),
        }
    }

    fn fail(&mut self, error: &Error) {
        if matches!(error, Error::AddressReused) {
            // The open ports can be those of the other device.
            self.open.clear();
            self.services.clear();
        }
        self.error = Some(error.to_string());
    }
}

/// Returns the address that the user recognizes best.
fn main_address(addresses: &[IpAddr]) -> Option<IpAddr> {
    let ipv4 = addresses.iter().find(|address| address.is_ipv4());
    ipv4.or(addresses.first()).copied()
}

fn mac_vendor(key: &DeviceKey) -> Option<String> {
    match key {
        DeviceKey::Mac(mac) => vendor(*mac).map(str::to_owned),
        DeviceKey::Address(_) => None,
    }
}

/// Returns the current interface if it is still in the network of `expected`.
///
/// Call the function directly before an operation sends messages. The list shows
/// an earlier network if the network changed during a pause of the measurements.
fn current_interface(engine: &dyn Engine, expected: &Interface) -> Result<Interface, Error> {
    let configuration = engine.configuration()?;
    let current = configuration.local().cloned();
    current
        .filter(|current| current.is_same_network(expected))
        .ok_or(Error::NetworkChanged)
}

/// Returns the presence without the results of a running scan.
fn remembered_presence(record: &DeviceRecord, now: Timestamp) -> Presence {
    if !record.is_present {
        return Presence::Gone;
    }
    if now.duration_since(record.last_seen) >= FRESH {
        return Presence::Unknown;
    }
    match record.reaction {
        Reaction::Answered => Presence::Here,
        Reaction::Silent => Presence::Silent,
        Reaction::Unasked => Presence::Waiting,
        Reaction::Missing => Presence::Unknown,
    }
}

impl Devices {
    pub fn new(
        engine: Arc<dyn Engine>,
        mut storage: Storage,
        connection: Entity<Connection>,
        cx: &mut Context<Self>,
    ) -> Self {
        let loaded = storage.load();
        let subscriptions = [
            cx.observe(&connection, |this, connection, cx| {
                let configuration = connection
                    .read(cx)
                    .snapshot()
                    .map(|snapshot| snapshot.configuration.local().cloned());
                if let Some(interface) = configuration {
                    this.set_interface(interface, cx);
                }
            }),
            cx.on_app_quit(|this, _| {
                // The last change can be on its way to the file.
                if let Err(error) = this.storage.save(&this.inventory, this.version) {
                    log::error!("the devices are not saved: {error}");
                }
                async {}
            }),
        ];
        let mut devices = Self {
            engine,
            storage,
            connection,
            inventory: loaded.inventory,
            version: 0,
            interface: None,
            network: None,
            range: None,
            scan: None,
            found: Vec::new(),
            scanned: Vec::new(),
            ports: HashMap::new(),
            error: None,
            warning: loaded.warning,
            _subscriptions: subscriptions,
        };
        devices.read_configuration(cx);
        devices
    }

    /// Reads the configuration, because the measurements can be paused.
    fn read_configuration(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let reading = cx.background_spawn(async move { engine.configuration() });
        cx.spawn(async move |this, cx| {
            let result = reading.await;
            // The window can be closed.
            let _ = this.update(cx, |this, cx| match result {
                Ok(configuration) => this.set_interface(configuration.local().cloned(), cx),
                Err(error) => log::warn!("the network configuration is not available: {error}"),
            });
        })
        .detach();
    }

    fn set_interface(&mut self, interface: Option<Interface>, cx: &mut Context<Self>) {
        let has_changed = match (&self.interface, &interface) {
            (Some(before), Some(after)) => !before.is_same_network(after),
            (before, after) => before.is_some() || after.is_some(),
        };
        self.interface = interface;
        if has_changed {
            self.stop_scan();
            self.network = None;
            self.range = None;
            self.found.clear();
            self.ports.clear();
            self.error = None;
            cx.notify();
        }
        // The address table contains the router only after the first contact.
        if has_changed || matches!(self.network, Some(NetworkId::Range(_))) {
            self.identify(cx);
        }
    }

    fn identify(&mut self, cx: &mut Context<Self>) {
        let Some(interface) = self.interface.clone() else {
            return;
        };
        let engine = self.engine.clone();
        let index = interface.index;
        let task = cx.background_spawn(async move { engine.network(&interface) });
        cx.spawn(async move |this, cx| {
            let network = task.await;
            let _ = this.update(cx, |this, cx| {
                let is_current = this.interface.as_ref().map(|other| other.index) == Some(index);
                if is_current && network.is_some() && network != this.network {
                    this.network = network;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn interface(&self) -> Option<&Interface> {
        self.interface.as_ref()
    }

    /// Returns all ranges that a scan can cover.
    pub fn ranges(&self) -> Vec<ScanRange> {
        let networks = self.interface.iter().flat_map(|interface| &interface.ipv4);
        networks.flat_map(|network| network.ranges()).collect()
    }

    /// Returns the range of the next scan.
    pub fn range(&self) -> Option<ScanRange> {
        let network = self.interface.as_ref()?.ipv4.first()?;
        Some(self.range.unwrap_or_else(|| network.default_range()))
    }

    /// Describes a range, such as "192.168.4.0/24".
    pub fn range_label(&self, range: ScanRange) -> String {
        let networks = self.interface.iter().flat_map(|interface| &interface.ipv4);
        networks
            .into_iter()
            .find(|network| network.ranges().eq([range]))
            .map_or_else(|| range.to_string(), ToString::to_string)
    }

    pub fn select_range(&mut self, range: ScanRange, cx: &mut Context<Self>) {
        self.range = Some(range);
        cx.notify();
    }

    /// Scans a network again that the user already scanned, if the settings
    /// permit it. Call the function when the page appears.
    pub fn visit(&mut self, cx: &mut Context<Self>) {
        let is_allowed = Settings::get(cx).scans_automatically;
        if is_allowed && self.record().is_some() && !self.is_scanned() {
            self.start_scan(cx);
        }
    }

    /// Returns whether the app scanned the network since its start.
    pub fn is_scanned(&self) -> bool {
        let network = self.network.as_ref();
        network.is_some_and(|network| self.scanned.contains(network))
    }

    pub fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        let (Some(interface), Some(range)) = (self.interface.clone(), self.range()) else {
            return;
        };
        self.error = None;
        let pace = Settings::get(cx).pace.into();
        let control = Control::default();
        let (sender, mut progress) = mpsc::unbounded();
        let work = cx.background_spawn({
            let (engine, control) = (self.engine.clone(), control.clone());
            async move {
                let request = ScanRequest {
                    interface: current_interface(&*engine, &interface)?,
                    range,
                    pace,
                };
                engine.scan(&request, &control, &mut |progress| {
                    // The receiver is gone after the network changed.
                    let _ = sender.unbounded_send(progress);
                })
            }
        });
        let task = cx.spawn(async move |this, cx| {
            while let Ok(progress) = progress.recv().await {
                let _ = this.update(cx, |this, cx| this.advance(progress, cx));
            }
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_scan(result, Timestamp::now(), cx)
            });
        });
        self.scan = Some(Scan {
            fraction: 0.,
            control,
            _task: task,
        });
        cx.notify();
    }

    fn advance(&mut self, progress: ScanProgress, cx: &mut Context<Self>) {
        if let Some(scan) = &mut self.scan {
            scan.fraction = progress.fraction;
            self.found = progress.devices;
            cx.notify();
        }
    }

    /// Adds the result of a scan to the remembered devices.
    pub fn finish_scan(
        &mut self,
        result: Result<ScanResult, Error>,
        now: Timestamp,
        cx: &mut Context<Self>,
    ) {
        self.scan = None;
        match result {
            Ok(result) => {
                let name = self.network_name(cx);
                self.inventory.update(
                    &result.network,
                    name.as_deref(),
                    &result.devices,
                    result.coverage,
                    now,
                );
                if !self.scanned.contains(&result.network) {
                    self.scanned.push(result.network.clone());
                }
                self.network = Some(result.network);
                self.found = result.devices;
                self.save(cx);
            }
            Err(Error::Canceled) => {}
            Err(error @ Error::NetworkChanged) => {
                self.leave_network("Vicinity did not scan the network".into(), &error, cx);
            }
            Err(error) => {
                log::warn!("the scan failed: {error}");
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    /// Tells the user why an operation sent nothing, and shows the current
    /// network.
    fn leave_network(&mut self, title: String, error: &Error, cx: &mut Context<Self>) {
        cx.emit(DevicesEvent::Failed {
            title,
            message: error.to_string(),
        });
        self.read_configuration(cx);
    }

    fn network_name(&self, cx: &Context<Self>) -> Option<String> {
        let snapshot = self.connection.read(cx).snapshot();
        let ssid = snapshot.and_then(|snapshot| snapshot.wifi.as_ref()?.ssid.clone());
        ssid.or_else(|| Some(self.interface.as_ref()?.display_name.clone()))
    }

    /// Ends the scan. The devices so far stay in the list.
    pub fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(scan) = &self.scan {
            scan.control.cancel();
            cx.notify();
        }
    }

    /// Ends the scan, and ignores its result.
    fn stop_scan(&mut self) {
        if let Some(scan) = self.scan.take() {
            scan.control.cancel();
        }
    }

    pub fn scan(&self) -> Option<&Scan> {
        self.scan.as_ref()
    }

    pub fn error(&self) -> Option<&Error> {
        self.error.as_ref()
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// Returns what the app remembers about the current network.
    pub fn record(&self) -> Option<&NetworkRecord> {
        self.inventory.network(self.network.as_ref()?)
    }

    pub fn device(&self, key: &DeviceKey) -> Option<&DeviceRecord> {
        self.record()?.device(key)
    }

    /// Returns the details of the latest scan.
    pub fn details(&self, key: &DeviceKey) -> Option<&Device> {
        self.found.iter().find(|device| device.key() == *key)
    }

    /// Returns the number of devices that the latest scan found so far.
    pub fn found_count(&self) -> usize {
        self.found.len()
    }

    pub fn conflicts<'a>(&self, cx: &'a App) -> &'a [AddressConflict] {
        let snapshot = self.connection.read(cx).snapshot();
        snapshot.map_or(&[], |snapshot| &snapshot.measurements.conflicts)
    }

    pub fn new_count(&self) -> usize {
        self.record()
            .map_or(0, |record| record.unknown_devices().count())
    }

    fn presence(&self, record: &DeviceRecord, now: Timestamp) -> Presence {
        let has_answered = |device: &Device| device.has_answered;
        if self.scan.is_some() && self.details(&record.key).is_some_and(has_answered) {
            Presence::Here
        } else {
            remembered_presence(record, now)
        }
    }

    /// Returns the rows of the list in the order of the first scan.
    pub fn entries(&self, now: Timestamp, cx: &App) -> Vec<DeviceEntry> {
        let conflicts = self.conflicts(cx);
        let has_conflict = |addresses: &[IpAddr]| {
            conflicts
                .iter()
                .any(|conflict| addresses.contains(&conflict.address))
        };
        let records = self.record().map_or(&[][..], |record| &record.devices);
        let known = records.iter().map(|record| {
            let details = self.details(&record.key);
            DeviceEntry {
                key: record.key,
                name: record.display_name().to_owned(),
                kind: record.display_kind(),
                vendor: details
                    .and_then(|device| device.manufacturer.clone().or(device.vendor.clone()))
                    .or_else(|| mac_vendor(&record.key)),
                address: main_address(&record.addresses),
                presence: self.presence(record, now),
                is_new: !record.is_known,
                last_seen: Some(record.last_seen),
                is_this_mac: details.is_some_and(|device| device.is_this_mac),
                has_conflict: has_conflict(&record.addresses),
            }
        });
        // The running scan found these devices for the first time.
        let is_known = |device: &&Device| self.device(&device.key()).is_some();
        let found = self
            .found
            .iter()
            .filter(|device| !is_known(device))
            .map(|device| DeviceEntry {
                key: device.key(),
                name: device.label(),
                kind: device.kind(),
                vendor: device.manufacturer.clone().or(device.vendor.clone()),
                address: main_address(&device.addresses),
                presence: if device.has_answered {
                    Presence::Here
                } else {
                    Presence::Waiting
                },
                is_new: false,
                last_seen: None,
                is_this_mac: device.is_this_mac,
                has_conflict: has_conflict(&device.addresses),
            });
        known.chain(found).collect()
    }

    /// Changes what the user decided about a device.
    pub fn edit(
        &mut self,
        key: &DeviceKey,
        change: impl FnOnce(&mut DeviceRecord),
        cx: &mut Context<Self>,
    ) {
        let network = self.network.clone();
        let record =
            network.and_then(|network| self.inventory.network_mut(&network)?.device_mut(key));
        if let Some(record) = record {
            let before = record.clone();
            change(record);
            if *record != before {
                self.save(cx);
                cx.notify();
            }
        }
    }

    pub fn mark_all_known(&mut self, cx: &mut Context<Self>) {
        let network = self.network.clone();
        if let Some(record) = network.and_then(|network| self.inventory.network_mut(&network)) {
            for device in &mut record.devices {
                device.is_known = true;
            }
            self.save(cx);
            cx.notify();
        }
    }

    /// Removes a device from the list. The device is new if it appears again.
    pub fn forget(&mut self, key: &DeviceKey, cx: &mut Context<Self>) {
        let network = self.network.clone();
        if let Some(record) = network.and_then(|network| self.inventory.network_mut(&network)) {
            record.forget(key);
            self.found.retain(|device| device.key() != *key);
            self.ports.remove(key);
            self.save(cx);
            cx.notify();
        }
    }

    /// Removes the devices of all networks.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.stop_scan();
        self.inventory = Inventory::default();
        self.found.clear();
        self.scanned.clear();
        self.ports.clear();
        self.save(cx);
        cx.notify();
    }

    pub fn has_records(&self) -> bool {
        !self.inventory.networks.is_empty()
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        let (storage, inventory, version) =
            (self.storage.clone(), self.inventory.clone(), self.version);
        let saving = cx.background_spawn(async move { storage.save(&inventory, version) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = saving.await {
                log::error!("the devices are not saved: {error}");
                let _ = this.update(cx, |_, cx| {
                    cx.emit(DevicesEvent::Failed {
                        title: "The change is not saved".to_owned(),
                        message: format!("macOS did not write the file: {error}"),
                    });
                });
            }
        })
        .detach();
    }

    pub fn port_check(&self, key: &DeviceKey) -> Option<&PortCheck> {
        self.ports.get(key)
    }

    /// Asks one device for its open ports among `numbers`.
    pub fn check_ports(&mut self, key: DeviceKey, numbers: Vec<u16>, cx: &mut Context<Self>) {
        self.start_port_check(key, numbers.into(), 0, cx);
    }

    /// Continues the check of a device that did not answer so far.
    pub fn continue_port_check(&mut self, key: DeviceKey, cx: &mut Context<Self>) {
        if let Some(check) = self.ports.get(&key).filter(|check| check.is_silent) {
            self.start_port_check(key, check.numbers.clone(), check.done, cx);
        }
    }

    /// Returns the device for an operation with its current interface.
    fn selected_device(&self, key: &DeviceKey) -> Option<SelectedDevice> {
        Some(SelectedDevice {
            interface: self.interface.clone()?,
            address: main_address(&self.device(key)?.addresses)?,
            mac: match key {
                DeviceKey::Mac(mac) => Some(*mac),
                DeviceKey::Address(_) => None,
            },
        })
    }

    fn start_port_check(
        &mut self,
        key: DeviceKey,
        numbers: Arc<[u16]>,
        skipped: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(mut device) = self.selected_device(&key) else {
            return;
        };
        let control = Control::default();
        let (sender, mut events) = mpsc::unbounded();
        let work = cx.background_spawn({
            let (engine, control) = (self.engine.clone(), control.clone());
            let numbers = numbers.clone();
            async move {
                device.interface = current_interface(&*engine, &device.interface)?;
                engine.check_ports(&device, &numbers, skipped, &control, &mut |event| {
                    // The receiver is gone after the network changed.
                    let _ = sender.unbounded_send(event);
                })
            }
        });
        let task = cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(check) = this.ports.get_mut(&key) {
                        check.receive(event);
                        cx.notify();
                    }
                });
            }
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error @ Error::NetworkChanged) = &result {
                    this.leave_ports(&key, error, cx);
                }
                if let Some(check) = this.ports.get_mut(&key) {
                    check.finish(result);
                    cx.notify();
                }
            });
        });
        let check = PortCheck {
            numbers,
            done: skipped,
            time_left: None,
            open: Vec::new(),
            is_silent: false,
            services: HashMap::new(),
            error: None,
            running: Some(Operation {
                control,
                _task: task,
            }),
            identifying: None,
        };
        self.ports.insert(key, check);
        cx.notify();
    }

    /// Removes the ports of a device after this Mac left the network.
    fn leave_ports(&mut self, key: &DeviceKey, error: &Error, cx: &mut Context<Self>) {
        let name = self
            .device(key)
            .map_or("the device", DeviceRecord::display_name);
        let title = format!("Vicinity did not check the ports of {name}");
        self.leave_network(title, error, cx);
        self.ports.remove(key);
    }

    /// Asks the open ports of one device which services they offer. The operation
    /// sends requests, so call the function only after a request of the user.
    pub fn identify_services(&mut self, key: DeviceKey, cx: &mut Context<Self>) {
        let Some(mut device) = self.selected_device(&key) else {
            return;
        };
        let engine = self.engine.clone();
        let Some(check) = self.ports.get_mut(&key).filter(|check| !check.is_running()) else {
            return;
        };
        let ports: Vec<u16> = check.shown().iter().map(|port| port.number).collect();
        let control = Control::default();
        let (sender, mut results) = mpsc::unbounded();
        let work = cx.background_spawn({
            let control = control.clone();
            async move {
                device.interface = current_interface(&*engine, &device.interface)?;
                engine.identify_services(&device, &ports, &control, &mut |port, service| {
                    // The receiver is gone after the network changed.
                    let _ = sender.unbounded_send((port, service));
                })
            }
        });
        let task = cx.spawn(async move |this, cx| {
            while let Ok((port, service)) = results.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(check) = this.ports.get_mut(&key) {
                        check.services.insert(port, service);
                        cx.notify();
                    }
                });
            }
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error @ Error::NetworkChanged) = &result {
                    this.leave_ports(&key, error, cx);
                }
                if let Some(check) = this.ports.get_mut(&key) {
                    check.identifying = None;
                    match result {
                        Ok(()) | Err(Error::Canceled) => {}
                        Err(error) => check.fail(&error),
                    }
                    cx.notify();
                }
            });
        });
        check.services.clear();
        check.error = None;
        check.identifying = Some(Operation {
            control,
            _task: task,
        });
        cx.notify();
    }

    /// Ends the identification. The results so far stay visible.
    pub fn cancel_identification(&mut self, key: &DeviceKey) {
        let check = self.ports.get(key);
        if let Some(operation) = check.and_then(|check| check.identifying.as_ref()) {
            operation.control.cancel();
        }
    }

    pub fn cancel_port_check(&mut self, key: &DeviceKey) {
        let check = self.ports.get(key);
        if let Some(operation) = check.and_then(|check| check.running.as_ref()) {
            operation.control.cancel();
        }
    }

    /// Sends the message that wakes a sleeping device.
    pub fn wake(&mut self, key: DeviceKey, cx: &mut Context<Self>) {
        let (Some(interface), DeviceKey::Mac(mac)) = (self.interface.clone(), key) else {
            return;
        };
        let name = self
            .device(&key)
            .map(|record| record.display_name().to_owned())
            .unwrap_or_default();
        let engine = self.engine.clone();
        let work = cx.background_spawn(async move {
            let interface = current_interface(&*engine, &interface)?;
            engine.wake(&interface, mac)
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(Error::NetworkChanged) = &result {
                    this.read_configuration(cx);
                }
                cx.emit(match result {
                    Ok(()) => DevicesEvent::Done {
                        title: format!("Sent a wake message to {name}"),
                        message: "The device needs about a minute. It answers only if its \
                                  settings permit it to wake for the network."
                            .to_owned(),
                    },
                    Err(error) => DevicesEvent::Failed {
                        title: format!("Vicinity cannot wake {name}"),
                        message: error.to_string(),
                    },
                });
            });
        })
        .detach();
    }

    /// Writes the list to a file.
    pub fn export(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let text = csv(self.record().map_or(&[][..], |record| &record.devices));
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let work = cx.background_spawn(async move { std::fs::write(path, text) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |_, cx| {
                cx.emit(match result {
                    Ok(()) => DevicesEvent::Done {
                        title: format!("Exported {name}"),
                        message: String::new(),
                    },
                    Err(error) => DevicesEvent::Failed {
                        title: format!("Vicinity cannot write {name}"),
                        message: format!("{error}. Select another folder."),
                    },
                });
            });
        })
        .detach();
    }
}

/// Returns the devices as a table with commas.
pub fn csv(devices: &[DeviceRecord]) -> String {
    let header = [
        "Name",
        "Kind",
        "Vendor",
        "Addresses",
        "MAC address",
        "State",
        "First seen",
        "Last seen",
        "Notes",
    ];
    let rows = devices.iter().map(|device| {
        let mac = match device.key {
            DeviceKey::Mac(mac) => mac.to_string(),
            DeviceKey::Address(_) => String::new(),
        };
        let addresses: Vec<_> = device.addresses.iter().map(ToString::to_string).collect();
        [
            device.display_name().to_owned(),
            device.display_kind().name().to_owned(),
            mac_vendor(&device.key).unwrap_or_default(),
            addresses.join(" "),
            mac,
            match (device.is_present, device.reaction) {
                (false, _) => "Gone",
                (true, Reaction::Answered) => "Here",
                (true, Reaction::Silent | Reaction::Missing) => "No answer",
                (true, Reaction::Unasked) => "No answer yet",
            }
            .to_owned(),
            format::date_time(device.first_seen),
            format::date_time(device.last_seen),
            device.notes.clone().unwrap_or_default(),
        ]
    });
    let line = |fields: &[String]| {
        let fields: Vec<_> = fields.iter().map(|field| csv_field(field)).collect();
        fields.join(",") + "\r\n"
    };
    std::iter::once(header.map(str::to_owned))
        .chain(rows)
        .map(|fields| line(&fields))
        .collect()
}

fn csv_field(text: &str) -> String {
    // A spreadsheet runs a text with such a start as a formula. The device
    // chooses its own name, so the name can be an attack.
    let is_formula = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let text = if is_formula {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use vicinity_core::inventory::Coverage;

    use super::*;

    /// Returns the presence of an invented device after scans that ended some
    /// minutes ago. `None` stands for a scan without the device.
    fn presence_after(scans: &[(i64, Option<Device>, Coverage)]) -> Presence {
        let now = crate::demo::now();
        let mut inventory = Inventory::default();
        let id = crate::demo::network_id();
        for (minutes, device, coverage) in scans {
            let at = now - SignedDuration::from_mins(*minutes);
            inventory.update(&id, None, device.as_slice(), *coverage, at);
        }
        remembered_presence(&inventory.networks[0].devices[0], now)
    }

    #[test]
    fn only_an_answer_proves_the_presence() {
        let network = crate::demo::interface().ipv4[0];
        let all = Coverage::Complete(network.default_range());
        let mut devices = crate::demo::new_devices().into_iter().map(Some);
        // The second device sleeps.
        let (answers, sleeps) = (devices.next().unwrap(), devices.next().unwrap());
        let canceled = Coverage::Canceled;
        for (scans, expected) in [
            (vec![(3, answers.clone(), all)], Presence::Here),
            (vec![(16, answers.clone(), all)], Presence::Unknown),
            (vec![(3, sleeps.clone(), all)], Presence::Silent),
            // An old result does not describe the present.
            (vec![(16, sleeps.clone(), all)], Presence::Unknown),
            (
                vec![(3, sleeps.clone(), all), (1, None, all)],
                Presence::Unknown,
            ),
            // The scans did not ask the device.
            (vec![(3, sleeps.clone(), canceled)], Presence::Waiting),
            (vec![(16, sleeps.clone(), canceled)], Presence::Unknown),
            (
                vec![(16, answers, all), (1, sleeps, canceled)],
                Presence::Unknown,
            ),
        ] {
            assert_eq!(presence_after(&scans), expected, "{scans:?}");
        }
    }

    #[test]
    fn a_dropped_operation_ends() {
        let control = Control::default();
        let operation = Operation {
            control: control.clone(),
            _task: Task::ready(()),
        };
        assert!(!control.is_canceled());
        drop(operation);
        assert!(control.is_canceled());
    }

    #[test]
    fn the_ports_of_another_device_disappear() {
        let mut check = PortCheck {
            numbers: [80, 443, 22].into(),
            done: 0,
            time_left: None,
            open: Vec::new(),
            is_silent: false,
            services: HashMap::new(),
            error: None,
            running: None,
            identifying: None,
        };
        for number in [80, 443, 22] {
            check.receive(PortEvent::Open(Port::of(number)));
        }
        let numbers = |check: &PortCheck| {
            let numbers = check.open.iter().map(|port| port.number);
            numbers.collect::<Vec<_>>()
        };
        assert_eq!(numbers(&check), [22, 80, 443]);
        check.finish(Err(Error::Canceled));
        assert_eq!(numbers(&check), [22, 80, 443]);
        check.finish(Err(Error::AddressReused));
        assert!(check.open.is_empty() && check.error.is_some());
    }

    #[test]
    fn a_table_protects_special_characters() {
        assert_eq!(csv_field("Printer"), "Printer");
        assert_eq!(
            csv_field("Mina's \"Mac\", old"),
            "\"Mina's \"\"Mac\"\", old\""
        );
        assert_eq!(csv_field("=1+1"), "'=1+1");
        assert_eq!(csv(&[]).lines().count(), 1);
    }

    #[test]
    fn a_table_has_a_line_for_each_device() {
        let inventory = crate::demo::inventory();
        let devices = &inventory.networks[0].devices;
        let table = csv(devices);
        assert_eq!(table.lines().count(), devices.len() + 1);
        assert!(table.contains("Living room"));
        assert_eq!(table.matches(",No answer,").count(), 1);
    }
}
