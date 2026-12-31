//! The access to the network.
//!
//! The tests and the pictures replace the access, so they send nothing.

use std::any::Any;

use futures_channel::{mpsc::UnboundedReceiver, oneshot};
use vicinity_core::{
    MacAddress,
    channel::Band,
    identification::Identification,
    interfaces::InterfaceReading,
    inventory::NetworkId,
    network::{Interface, NetworkConfiguration, ScanRange},
    ports::Port,
    speed::Speed,
    wifi::WifiNetwork,
};
use vicinity_macos::{
    Control, Error, PortEvent, ScanPace, ScanProgress, ScanResult, SelectedDevice, SpeedTest,
    configuration::configuration,
    local_network,
    location::{LocationAccess, LocationPermission},
    monitor::{Monitor, MonitorOptions, Snapshot},
    wifi::{self, WifiState},
};

/// The functions of macOS that the pages need.
///
/// All functions except [`Engine::location`] and [`Engine::test_speed`] can
/// block, so call them on another thread.
pub trait Engine: Send + Sync + 'static {
    /// Starts the measurements of the connection.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not report changes of the network.
    fn measure(&self, options: MonitorOptions) -> Result<Measuring, Error>;

    /// Starts a test of the speed, which transfers much data. Call the function
    /// only after a request of the user.
    ///
    /// # Errors
    ///
    /// See [`SpeedTest::start`].
    fn test_speed(&self) -> Result<SpeedTesting, Error>;

    /// Returns how this Mac is connected.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not return the configuration.
    fn configuration(&self) -> Result<NetworkConfiguration, Error>;

    /// Returns all interfaces of this Mac with their counters.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not return the interfaces.
    fn interfaces(&self) -> Result<InterfaceReading, Error>;

    /// Identifies the network of an interface without a scan.
    fn network(&self, interface: &Interface) -> Option<NetworkId>;

    /// Finds the devices in a range.
    ///
    /// # Errors
    ///
    /// See [`vicinity_macos::scan`].
    fn scan(
        &self,
        request: &ScanRequest,
        control: &Control,
        on_progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanResult, Error>;

    /// Finds out which ports of a device accept connections.
    ///
    /// # Errors
    ///
    /// See [`vicinity_macos::check_ports`].
    fn check_ports(
        &self,
        device: &SelectedDevice,
        ports: &[u16],
        skipped: usize,
        control: &Control,
        on_event: &mut dyn FnMut(PortEvent),
    ) -> Result<Vec<Port>, Error>;

    /// Asks open ports of a device which services they offer.
    ///
    /// # Errors
    ///
    /// See [`vicinity_macos::identify_services`].
    fn identify_services(
        &self,
        device: &SelectedDevice,
        ports: &[u16],
        control: &Control,
        on_result: &mut dyn FnMut(u16, Identification),
    ) -> Result<(), Error>;

    /// Asks a sleeping device to wake up.
    ///
    /// # Errors
    ///
    /// See [`vicinity_macos::wake`].
    fn wake(&self, interface: &Interface, device: MacAddress) -> Result<(), Error>;

    /// Returns the state of Wi-Fi and the channels that this Mac supports.
    fn radio(&self) -> Radio;

    /// Finds the Wi-Fi networks nearby.
    ///
    /// # Errors
    ///
    /// See [`vicinity_macos::wifi::scan`].
    fn scan_wifi(&self) -> Result<Vec<WifiNetwork>, Error>;

    /// Returns the access to the location, which the names of Wi-Fi networks
    /// need. Call the function on the main thread.
    fn location(&self, on_change: Box<dyn Fn(LocationAccess)>) -> Location;
}

/// The running measurements.
pub struct Measuring {
    /// Gets a snapshot about every second.
    pub snapshots: UnboundedReceiver<Snapshot>,
    /// The measurements end when this value is dropped.
    pub monitor: Box<dyn Any + Send>,
}

/// The running test of the speed.
pub struct SpeedTesting {
    pub result: oneshot::Receiver<Result<Speed, Error>>,
    /// The test ends when this value is dropped.
    pub test: Box<dyn Any + Send>,
}

/// The addresses to scan.
#[derive(Clone, Debug, PartialEq)]
pub struct ScanRequest {
    pub interface: Interface,
    pub range: ScanRange,
    pub pace: ScanPace,
}

/// The state of the Wi-Fi interface.
#[derive(Clone, Debug, PartialEq)]
pub struct Radio {
    pub state: WifiState,
    /// The country whose rules apply, such as `JP`.
    pub country: Option<String>,
    /// The channels that this Mac supports.
    pub channels: Vec<(Band, u8)>,
}

/// The permission to use the location.
pub struct Location {
    pub access: LocationAccess,
    /// Makes macOS ask the user.
    pub request: Box<dyn Fn()>,
}

/// The network of this Mac.
#[derive(Clone, Copy, Debug)]
pub struct SystemEngine;

impl Engine for SystemEngine {
    fn measure(&self, options: MonitorOptions) -> Result<Measuring, Error> {
        if let Some(interface) = configuration()?.local()
            && let Err(error) = local_network::request_access(interface)
        {
            log::warn!("macOS does not ask for the local network access: {error}");
        }
        let (monitor, snapshots) = Monitor::start(options)?;
        Ok(Measuring {
            snapshots,
            monitor: Box::new(monitor),
        })
    }

    fn test_speed(&self) -> Result<SpeedTesting, Error> {
        let (test, result) = SpeedTest::start()?;
        Ok(SpeedTesting {
            result,
            test: Box::new(test),
        })
    }

    fn configuration(&self) -> Result<NetworkConfiguration, Error> {
        configuration()
    }

    fn interfaces(&self) -> Result<InterfaceReading, Error> {
        vicinity_macos::interfaces()
    }

    fn network(&self, interface: &Interface) -> Option<NetworkId> {
        let neighbors = vicinity_macos::neighbors(interface.index)
            .inspect_err(|error| log::warn!("the address table is not available: {error}"))
            .unwrap_or_default();
        NetworkId::of(interface, &neighbors)
    }

    fn scan(
        &self,
        request: &ScanRequest,
        control: &Control,
        on_progress: &mut dyn FnMut(ScanProgress),
    ) -> Result<ScanResult, Error> {
        let ScanRequest {
            interface,
            range,
            pace,
        } = request;
        vicinity_macos::scan_at(*pace, interface, *range, control, on_progress)
    }

    fn check_ports(
        &self,
        device: &SelectedDevice,
        ports: &[u16],
        skipped: usize,
        control: &Control,
        on_event: &mut dyn FnMut(PortEvent),
    ) -> Result<Vec<Port>, Error> {
        vicinity_macos::check_ports(device, ports, skipped, control, on_event)
    }

    fn identify_services(
        &self,
        device: &SelectedDevice,
        ports: &[u16],
        control: &Control,
        on_result: &mut dyn FnMut(u16, Identification),
    ) -> Result<(), Error> {
        vicinity_macos::identify_services(device, ports, control, on_result)
    }

    fn wake(&self, interface: &Interface, device: MacAddress) -> Result<(), Error> {
        vicinity_macos::wake(interface, device)
    }

    fn radio(&self) -> Radio {
        Radio {
            state: wifi::state(),
            country: wifi::country(),
            channels: wifi::supported_channels(),
        }
    }

    fn scan_wifi(&self) -> Result<Vec<WifiNetwork>, Error> {
        wifi::scan()
    }

    fn location(&self, on_change: Box<dyn Fn(LocationAccess)>) -> Location {
        match LocationPermission::new(on_change) {
            Some(permission) => Location {
                access: permission.access(),
                request: Box::new(move || permission.request()),
            },
            // Only the main thread can ask macOS.
            None => Location {
                access: LocationAccess::Restricted,
                request: Box::new(|| {}),
            },
        }
    }
}
