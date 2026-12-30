//! The permission to reach the devices of the local network.
//!
//! macOS has no function that returns the permission. macOS asks the user at
//! the first access, and blocks the access until the user agrees.

use std::{
    io,
    net::{IpAddr, Ipv6Addr},
};

use socket2::{Domain, Protocol};
use vicinity_core::{diagnosis::LocalNetworkAccess, network::Interface};

use crate::{
    Error,
    socket::{datagram_socket, socket_address},
};

/// Opens the page of System Settings for the permission.
pub const SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork";

/// macOS uses this error for a request that the permission blocks.
const BLOCKED: i32 = libc::EHOSTUNREACH;
/// A port that no device uses.
const DISCARD_PORT: u16 = 9;

/// Makes macOS ask the user for the permission if the user did not decide yet.
/// The function sends nothing to the network.
///
/// Call the function after the user starts the first scan or the diagnosis, so
/// the question has a visible reason. The function returns before the user
/// answers.
///
/// # Errors
///
/// Returns an error if macOS does not create a socket.
pub fn request_access(interface: &Interface) -> Result<(), Error> {
    /// An invented address in the local network. No device has the address.
    const ADDRESS: Ipv6Addr = Ipv6Addr::new(0xfe80, 0, 0, 0, 0x5669, 0x6369, 0x6e69, 0x7479);

    let socket = datagram_socket(Domain::IPV6, Protocol::UDP, Some(interface.index))?;
    let address = socket_address(IpAddr::V6(ADDRESS), DISCARD_PORT, interface.index);
    // The connection fails if the user denied the access, or if the interface
    // has no IPv6. macOS does not tell the difference.
    if let Err(error) = socket.connect(&address.into()) {
        log::info!("the request for the local network access failed: {error}");
    }
    Ok(())
}

/// Returns whether macOS sent nothing, because the device is off or the permission
/// is missing.
pub(crate) fn is_blocked(error: &io::Error) -> bool {
    error.raw_os_error() == Some(BLOCKED)
}

/// Derives the permission from an attempt to reach a device.
///
/// A device that is off causes the same error as a missing permission. The
/// address table contains a device only if it is on, so the error then proves a
/// missing permission.
pub(crate) fn access(
    has_answered: bool,
    error: Option<&io::Error>,
    is_in_table: bool,
) -> LocalNetworkAccess {
    if has_answered {
        LocalNetworkAccess::Allowed
    } else if error.is_some_and(is_blocked) && is_in_table {
        LocalNetworkAccess::Denied
    } else {
        LocalNetworkAccess::Unknown
    }
}

/// Explains an error of a message to all devices. Such a message needs no
/// device that is on, so the error proves a missing permission.
pub(crate) fn explain_send_error(error: io::Error) -> Error {
    if is_blocked(&error) {
        Error::LocalNetworkDenied
    } else {
        Error::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_a_missing_permission_from_a_missing_device() {
        let blocked = io::Error::from_raw_os_error(BLOCKED);
        let other = io::Error::from_raw_os_error(libc::ENETDOWN);
        for (has_answered, error, is_in_table, expected) in [
            (true, None, true, LocalNetworkAccess::Allowed),
            (false, Some(&blocked), true, LocalNetworkAccess::Denied),
            (false, Some(&blocked), false, LocalNetworkAccess::Unknown),
            (false, Some(&other), true, LocalNetworkAccess::Unknown),
            (false, None, true, LocalNetworkAccess::Unknown),
        ] {
            assert_eq!(access(has_answered, error, is_in_table), expected);
        }
    }

    #[test]
    fn explains_a_blocked_message() {
        let blocked = io::Error::from_raw_os_error(BLOCKED);
        assert!(matches!(
            explain_send_error(blocked),
            Error::LocalNetworkDenied
        ));
        let other = io::Error::from_raw_os_error(libc::ENOBUFS);
        assert!(matches!(explain_send_error(other), Error::Io(_)));
    }
}
