//! Functions that all sockets share.

use std::{
    io,
    mem::MaybeUninit,
    net::{IpAddr, SocketAddr, SocketAddrV6},
    num::NonZeroU32,
    os::fd::AsRawFd as _,
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket, Type};

/// The largest message that a socket receives. A larger message is not valid
/// for the protocols of this crate.
const LARGEST_MESSAGE: usize = 9000;

/// The start of the addresses that name a group of devices in the local network.
const LINK_LOCAL_GROUP: u16 = 0xff02;

/// Creates a UDP or ICMP socket that uses only the given interface.
///
/// Without an interface, macOS selects the route, which can pass through a VPN.
pub(crate) fn datagram_socket(
    domain: Domain,
    protocol: Protocol,
    interface: Option<u32>,
) -> io::Result<Socket> {
    let socket = Socket::new(domain, Type::DGRAM, Some(protocol))?;
    bind_to_interface(&socket, domain, interface)?;
    Ok(socket)
}

pub(crate) fn bind_to_interface(
    socket: &Socket,
    domain: Domain,
    interface: Option<u32>,
) -> io::Result<()> {
    let interface = interface.and_then(NonZeroU32::new);
    if domain == Domain::IPV4 {
        socket.bind_device_by_index_v4(interface)
    } else {
        socket.bind_device_by_index_v6(interface)
    }
}

/// Combines an address and a port. A link-local address and the address of a
/// link-local group are only valid together with their interface.
pub(crate) fn socket_address(address: IpAddr, port: u16, interface: u32) -> SocketAddr {
    match address {
        IpAddr::V6(address)
            if address.is_unicast_link_local() || address.segments()[0] == LINK_LOCAL_GROUP =>
        {
            SocketAddrV6::new(address, port, 0, interface).into()
        }
        address => SocketAddr::new(address, port),
    }
}

/// Waits for a message until `deadline`. Returns `None` if no message arrives.
pub(crate) fn receive(
    socket: &Socket,
    deadline: Instant,
) -> io::Result<Option<(SocketAddr, Vec<u8>)>> {
    loop {
        let timeout = deadline.saturating_duration_since(Instant::now());
        // A timeout of zero would wait without a limit.
        if timeout < Duration::from_micros(1) {
            return Ok(None);
        }
        socket.set_read_timeout(Some(timeout))?;
        let mut buffer = [MaybeUninit::uninit(); LARGEST_MESSAGE];
        match socket.recv_from(&mut buffer) {
            Ok((length, source)) => {
                // SAFETY: The system initialized the first `length` bytes.
                let message = unsafe { buffer[..length].assume_init_ref() }.to_vec();
                if let Some(source) = source.as_socket() {
                    return Ok(Some((source, message)));
                }
            }
            Err(error) if is_temporary(&error) => {}
            Err(error) => return Err(error),
        }
    }
}

/// Waits until a socket can send data or failed, at most for `timeout`. Returns
/// for each socket whether the wait is over.
pub(crate) fn wait_until_writable<'a>(
    sockets: impl Iterator<Item = &'a Socket>,
    timeout: Duration,
) -> io::Result<Vec<bool>> {
    let mut entries: Vec<_> = sockets
        .map(|socket| libc::pollfd {
            fd: socket.as_raw_fd(),
            events: libc::POLLOUT,
            revents: 0,
        })
        .collect();
    let count = libc::nfds_t::try_from(entries.len()).map_err(io::Error::other)?;
    // A rounded-down time would end the wait too early, again and again.
    let timeout = timeout.as_micros().div_ceil(1_000);
    let timeout = libc::c_int::try_from(timeout).unwrap_or(libc::c_int::MAX);
    // SAFETY: `entries` has `count` entries, and lives until the end of the call.
    let result = unsafe { libc::poll(entries.as_mut_ptr(), count, timeout) };
    if result < 0 {
        let error = io::Error::last_os_error();
        // A signal ends the wait without a result.
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(entries.iter().map(|entry| entry.revents != 0).collect())
}

/// Returns whether the socket still works after the error.
fn is_temporary(error: &io::Error) -> bool {
    use io::ErrorKind::{
        ConnectionRefused, HostUnreachable, Interrupted, NetworkUnreachable, TimedOut, WouldBlock,
    };
    // An earlier message can cause an error of a later call.
    matches!(
        error.kind(),
        Interrupted
            | WouldBlock
            | TimedOut
            | ConnectionRefused
            | HostUnreachable
            | NetworkUnreachable
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_interface_of_addresses_without_a_route() {
        let scope = |address: &str| match socket_address(address.parse().unwrap(), 0, 7) {
            SocketAddr::V6(address) => Some(address.scope_id()),
            SocketAddr::V4(_) => None,
        };
        assert_eq!(scope("fe80::1"), Some(7));
        assert_eq!(scope("ff02::1"), Some(7));
        assert_eq!(scope("2001:db8::1"), Some(0));
        assert_eq!(scope("192.0.2.1"), None);
    }
}
