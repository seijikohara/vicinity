//! Functions that all sockets share.

use std::{
    io,
    mem::MaybeUninit,
    net::{IpAddr, SocketAddr, SocketAddrV6},
    num::NonZeroU32,
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket, Type};

/// The largest message that a socket receives. A larger message is not valid
/// for the protocols of this crate.
const LARGEST_MESSAGE: usize = 9000;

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

/// Combines an address and a port. A link-local address is only valid together
/// with its interface.
pub(crate) fn socket_address(address: IpAddr, port: u16, interface: u32) -> SocketAddr {
    match address {
        IpAddr::V6(address) if address.is_unicast_link_local() => {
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
