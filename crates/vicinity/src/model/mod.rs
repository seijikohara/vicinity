//! The state behind the pages.

mod connection;
mod devices;
mod history;
mod interfaces;
mod report;
mod speed;
mod storage;
mod wifi;

pub use connection::Connection;
pub use devices::{
    DeviceEntry, Devices, DevicesEvent, PortCheck, Presence, SHOWN_PORTS, Scan, csv,
};
pub use history::{History, Point, SPAN, Series};
pub use interfaces::{Fact, Interfaces};
pub use report::report;
pub use speed::{AFTER_EFFECT, SpeedMeter, SpeedRecord, SpeedResult};
pub use storage::Storage;
pub use wifi::Wifi;
