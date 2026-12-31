//! The analysis that Vicinity needs, without access to the network.
//!
//! `vicinity_macos` collects the facts, and this crate draws the conclusions.
//! All functions are fast enough for the main thread.
//!
//! - Diagnosis page: [`diagnosis::Diagnosis`] has a headline, the state of each
//!   [`diagnosis::Stage`], and the findings. Each [`diagnosis::Finding`] contains
//!   complete English sentences. The texts need no further formatting.
//! - Speed test: pass the output of `networkQuality` to [`speed::Speed::parse`],
//!   and show the values with [`speed::Speed::explain`].
//! - Devices page: [`inventory::Inventory`] remembers the devices. Pass the
//!   result of each scan to [`inventory::Inventory::update`], show the returned
//!   events, and store the inventory as JSON. The type
//!   [`inventory::DeviceRecord`] also has the names that the user gave.
//!   [`device::Device`] has the details of the current scan.
//! - Ports: pass the numbers of a [`ports::PortScope`] to
//!   `vicinity_macos::check_ports`, and open a service with
//!   [`ports::OpenWith::url`]. [`identification::Identification`] has the product
//!   behind an open port.
//! - Wi-Fi page: pass the networks nearby to [`channel_analysis::analyze`] for
//!   each [`channel::Band`]. [`channel::Channel::frequencies`] returns the
//!   edges of a network for the chart.
//! - Interfaces page: pass each [`interfaces::InterfaceReading`] to
//!   [`interfaces::TrafficMeter::observe`]. The meter returns the speed of each
//!   interface and the sentences about its problems.

#![forbid(unsafe_code)]

pub mod beacon;
pub mod channel;
pub mod channel_analysis;
pub mod classification;
pub mod conflict;
pub mod device;
pub mod diagnosis;
mod error;
pub mod identification;
pub mod interfaces;
pub mod inventory;
mod mac;
pub mod network;
pub mod port_pace;
pub mod ports;
pub mod protocol;
pub mod route;
pub mod speed;
pub mod statistics;
mod text;
mod vendor;
pub mod wifi;

pub use error::Error;
pub use mac::MacAddress;
pub use vendor::vendor;
