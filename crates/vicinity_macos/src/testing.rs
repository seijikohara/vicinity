//! Shared parts of the tests.

use std::net::Ipv4Addr;

use vicinity_core::network::{Interface, InterfaceKind, Ipv4Network};

/// The number of the loopback interface on every Mac.
const LOOPBACK_INDEX: u32 = 1;

/// Returns the interface that connects this Mac to itself. Nothing that a test
/// sends over the interface reaches another device.
pub(crate) fn loopback() -> Interface {
    Interface {
        name: "lo0".into(),
        display_name: "Loopback".into(),
        index: LOOPBACK_INDEX,
        kind: InterfaceKind::Loopback,
        mac: None,
        ipv4: vec![Ipv4Network::new(Ipv4Addr::LOCALHOST, 8).unwrap()],
        ipv6: Vec::new(),
        router: None,
        ipv6_router: None,
        dns_servers: Vec::new(),
    }
}

/// Returns whether this Mac answers echo requests. The stealth mode of the
/// firewall also hides this Mac from itself.
pub(crate) fn answers_itself() -> bool {
    std::process::Command::new("/sbin/ping")
        .args(["-c", "1", "-t", "1", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}
