//! The messages that Vicinity exchanges with other devices.
//!
//! The functions build and read messages. `vicinity_macos` sends them. The
//! functions that read a message accept any input, because every device on the
//! network can send one.

pub mod dns;
pub mod http;
pub mod icmp;
pub mod mdns;
pub mod netbios;
pub mod ssdp;
pub mod wake;
pub mod ws_discovery;
