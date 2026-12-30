//! Receives a message from macOS if another device uses an address of this Mac.

use std::{
    io::{self, Read as _},
    net::{IpAddr, Ipv4Addr},
    os::fd::AsRawFd as _,
};

use socket2::{Domain, Protocol, Socket, Type};
use vicinity_core::MacAddress;

const VENDOR_APPLE: u32 = 1;
const NETWORK_CLASS: u32 = 1;
const INET_SUBCLASS: u32 = 1;
/// macOS received an answer from another device for an address of this Mac.
const ARP_COLLISION: u32 = 7;
/// `SIOCSKEVFILT` from `sys/kern_event.h`.
const SET_FILTER: libc::c_ulong = 0x800c_6502;

/// The positions of the fields in `kern_event_msg` with `kev_in_collision`.
const CODE_OFFSET: usize = 20;
const HEADER_LENGTH: usize = 24;
/// The kind, the number, and the name of the interface.
const INTERFACE_LENGTH: usize = 24;
const ADDRESS_OFFSET: usize = HEADER_LENGTH + INTERFACE_LENGTH;
const MAC_LENGTH_OFFSET: usize = ADDRESS_OFFSET + 4;
const MAC_OFFSET: usize = MAC_LENGTH_OFFSET + 1;

/// Another device that uses an address of this Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Collision {
    pub(crate) address: IpAddr,
    pub(crate) other: MacAddress,
}

/// Receives the messages of the kernel.
#[derive(Debug)]
pub(crate) struct CollisionWatcher(Socket);

impl CollisionWatcher {
    pub(crate) fn new() -> io::Result<Self> {
        let socket = Socket::new(
            Domain::from(libc::PF_SYSTEM),
            Type::from(libc::SOCK_RAW),
            Some(Protocol::from(libc::SYSPROTO_EVENT)),
        )?;
        let filter = [VENDOR_APPLE, NETWORK_CLASS, INET_SUBCLASS];
        // SAFETY: The request reads three numbers from a valid address.
        let result = unsafe { libc::ioctl(socket.as_raw_fd(), SET_FILTER, &raw const filter) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        socket.set_nonblocking(true)?;
        Ok(Self(socket))
    }

    /// Returns the collisions since the latest call. The call does not wait.
    pub(crate) fn collisions(&mut self) -> Vec<Collision> {
        let mut collisions = Vec::new();
        let mut buffer = [0; 1024];
        // The kernel returns one message at a time, and then an error.
        while let Ok(length @ 1..) = self.0.read(&mut buffer) {
            collisions.extend(parse(&buffer[..length]));
        }
        collisions
    }
}

fn parse(message: &[u8]) -> Option<Collision> {
    let code = u32::from_ne_bytes(*message.get(CODE_OFFSET..)?.first_chunk()?);
    let mac_length = usize::from(*message.get(MAC_LENGTH_OFFSET)?);
    if code != ARP_COLLISION || mac_length != size_of::<MacAddress>() {
        return None;
    }
    let address: [u8; 4] = *message.get(ADDRESS_OFFSET..)?.first_chunk()?;
    let mac: [u8; 6] = *message.get(MAC_OFFSET..)?.first_chunk()?;
    Some(Collision {
        address: Ipv4Addr::from(address).into(),
        other: MacAddress::new(mac),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(code: u32) -> Vec<u8> {
        let mut message = vec![0; HEADER_LENGTH + INTERFACE_LENGTH];
        message[CODE_OFFSET..CODE_OFFSET + 4].copy_from_slice(&code.to_ne_bytes());
        message.extend([192, 0, 2, 7, 6, 0, 1, 2, 3, 4, 5]);
        message
    }

    #[test]
    fn reads_a_collision() {
        assert_eq!(
            parse(&message(ARP_COLLISION)),
            Some(Collision {
                address: Ipv4Addr::new(192, 0, 2, 7).into(),
                other: MacAddress::new([0, 1, 2, 3, 4, 5]),
            })
        );
        assert_eq!(parse(&message(1)), None);
        let message = message(ARP_COLLISION);
        for length in 0..message.len() {
            assert_eq!(parse(&message[..length]), None);
        }
    }

    #[test]
    fn opens_the_socket_without_administrator_rights() {
        let mut watcher = CollisionWatcher::new().unwrap();
        // The call returns immediately even if there is no message.
        watcher.collisions();
    }
}
