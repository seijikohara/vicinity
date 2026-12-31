//! The access of Vicinity to macOS and to the network.
//!
//! 1. [`configuration::configuration`] returns the interfaces.
//!    [`NetworkConfiguration::local`] is the interface to scan.
//! 2. Before the first scan or diagnosis, [`local_network::request_access`]
//!    makes macOS ask for the permission.
//! 3. [`monitor::Monitor::start`] measures the connection on its own threads. It
//!    sends a [`monitor::Snapshot`] every second. Drop the monitor to stop.
//! 4. [`scan()`] finds the devices of a range, and [`Control`] cancels it. Pass the
//!    result to `vicinity_core::inventory::Inventory::update`.
//! 5. [`check_ports`], [`identify_services`], and [`wake()`] contact one device that
//!    the user selected.
//! 6. [`SpeedTest::start`] measures the speed with servers of Apple. Drop the test
//!    to stop.
//! 7. [`wifi::state`] and [`wifi::scan`] read the radio. On the main thread,
//!    [`location::LocationPermission`] requests the permission for the names.
//! 8. [`interfaces()`] reads all network interfaces with their counters.
//!
//! [`show_earlier_instance`], [`WindowFrame`], [`read_text`], and [`write_text`]
//! serve the window of the app. [`raise_file_limit`] prepares the process for many
//! connections.
//!
//! [`scan()`], [`check_ports`], [`identify_services`], and [`wifi::scan`] block for
//! several seconds or minutes, so call them on another thread. Each error text is a complete explanation for
//! the user. No function writes files or contacts other servers than the
//! documentation says.
//!
//! [`NetworkConfiguration::local`]: vicinity_core::network::NetworkConfiguration::local

mod collision;
pub mod configuration;
mod control;
mod defaults;
mod echo;
mod error;
mod file_limit;
mod identify;
mod instance;
mod interfaces;
pub mod local_network;
pub mod location;
mod lookup;
pub mod monitor;
mod neighbors;
mod ports;
mod scan;
mod socket;
mod speed;
#[cfg(test)]
mod testing;
mod wake;
mod web;
pub mod wifi;
mod window_frame;

pub use control::Control;
pub use defaults::{read_text, write_text};
pub use error::Error;
pub use file_limit::raise_file_limit;
pub use identify::identify_services;
pub use instance::show_earlier_instance;
pub use interfaces::interfaces;
pub use neighbors::neighbors;
pub use ports::{PortEvent, SelectedDevice, check_ports};
pub use scan::{ScanPace, ScanProgress, ScanResult, scan, scan_at};
pub use speed::{LONGEST_TEST, SpeedTest};
pub use wake::wake;
pub use window_frame::WindowFrame;
