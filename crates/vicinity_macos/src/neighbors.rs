//! Reads the tables that translate IP addresses to hardware addresses. Reading
//! sends nothing to the network.

use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr},
    ptr,
};

use vicinity_core::{MacAddress, device::Neighbor};

/// The positions of the fields in `rt_msghdr`.
const INDEX_OFFSET: usize = 4;
const ADDRESSES_OFFSET: usize = 12;
/// The kernel aligns the addresses after the header to 4 bytes.
const ALIGNMENT: usize = 4;
/// The table can grow between the question for its size and the copy.
const SPARE_BYTES: usize = 4096;
const ATTEMPTS: usize = 4;

/// Returns the neighbors of the interface with the given number, from the ARP
/// table for IPv4 and the neighbor discovery table for IPv6.
///
/// The tables can contain a device for up to 20 minutes after it left.
///
/// # Errors
///
/// Returns an error if macOS does not return the tables.
pub fn neighbors(interface: u32) -> io::Result<Vec<Neighbor>> {
    let mut neighbors = Vec::new();
    for family in [libc::AF_INET, libc::AF_INET6] {
        let table = read_table(family)?;
        neighbors.extend(
            parse_table(&table)
                .filter(|(index, _)| *index == interface)
                .map(|(_, neighbor)| neighbor),
        );
    }
    Ok(neighbors)
}

fn read_table(family: i32) -> io::Result<Vec<u8>> {
    let mut name = [
        libc::CTL_NET,
        libc::PF_ROUTE,
        0,
        family,
        libc::NET_RT_FLAGS,
        libc::RTF_LLINFO,
    ];
    let mut read = |buffer: *mut u8, length: &mut usize| {
        // SAFETY: `name` has the length that the call receives. The kernel writes
        // at most `length` bytes, which the caller allocated.
        let result = unsafe {
            libc::sysctl(
                name.as_mut_ptr(),
                name.len() as libc::c_uint,
                buffer.cast(),
                length,
                ptr::null_mut(),
                0,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    };
    for _ in 0..ATTEMPTS {
        let mut length = 0;
        read(ptr::null_mut(), &mut length)?;
        length += SPARE_BYTES;
        let mut table = vec![0; length];
        match read(table.as_mut_ptr(), &mut length) {
            Ok(()) => {
                table.truncate(length);
                return Ok(table);
            }
            Err(error) if error.raw_os_error() == Some(libc::ENOMEM) => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::OutOfMemory.into())
}

/// Splits the table into the number of the interface and the neighbor of each
/// entry. The function skips entries without a hardware address.
fn parse_table(mut table: &[u8]) -> impl Iterator<Item = (u32, Neighbor)> {
    std::iter::from_fn(move || {
        loop {
            let length = usize::from(read_u16(table, 0)?);
            if length == 0 {
                return None;
            }
            let (message, rest) = table.split_at_checked(length)?;
            table = rest;
            if let Some(entry) = parse_message(message) {
                return Some(entry);
            }
        }
    })
}

fn parse_message(message: &[u8]) -> Option<(u32, Neighbor)> {
    let index = u32::from(read_u16(message, INDEX_OFFSET)?);
    let addresses = i32::from_ne_bytes(*message.get(ADDRESSES_OFFSET..)?.first_chunk()?);
    let required = libc::RTA_DST | libc::RTA_GATEWAY;
    if addresses & required != required {
        return None;
    }
    let destination = message.get(size_of::<libc::rt_msghdr>()..)?;
    // The first byte of each address is its length.
    let length = usize::from(*destination.first()?);
    let gateway = destination.get(length.next_multiple_of(ALIGNMENT)..)?;
    Some((
        index,
        Neighbor {
            address: match i32::from(*destination.get(1)?) {
                libc::AF_INET => Ipv4Addr::from(*destination.get(4..)?.first_chunk()?).into(),
                libc::AF_INET6 => {
                    remove_scope(Ipv6Addr::from(*destination.get(8..)?.first_chunk()?)).into()
                }
                _ => return None,
            },
            mac: parse_link_address(gateway).filter(|mac| mac.is_device())?,
        },
    ))
}

/// Reads the hardware address of a `sockaddr_dl`. The name of the interface
/// precedes the address.
fn parse_link_address(address: &[u8]) -> Option<MacAddress> {
    const NAME_LENGTH_OFFSET: usize = 5;
    const ADDRESS_LENGTH_OFFSET: usize = 6;
    const DATA_OFFSET: usize = 8;
    if i32::from(*address.get(1)?) != libc::AF_LINK
        || usize::from(*address.get(ADDRESS_LENGTH_OFFSET)?) != size_of::<MacAddress>()
    {
        return None;
    }
    let start = DATA_OFFSET + usize::from(*address.get(NAME_LENGTH_OFFSET)?);
    address
        .get(start..)?
        .first_chunk()
        .map(|octets| MacAddress::new(*octets))
}

/// The kernel stores the number of the interface inside a link-local address.
pub(crate) fn remove_scope(address: Ipv6Addr) -> Ipv6Addr {
    if !address.is_unicast_link_local() {
        return address;
    }
    let mut segments = address.segments();
    segments[1] = 0;
    segments.into()
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(*bytes.get(offset..)?.first_chunk()?))
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::*;

    const HEADER_LENGTH: usize = size_of::<libc::rt_msghdr>();

    fn entry(destination: &[u8], mac: Option<[u8; 6]>) -> Vec<u8> {
        let mut message = vec![0; HEADER_LENGTH];
        message[INDEX_OFFSET] = 11;
        message[ADDRESSES_OFFSET] = 0b11;
        message.extend(destination);
        message.resize(message.len().next_multiple_of(ALIGNMENT), 0);
        let length = if mac.is_some() { 6 } else { 0 };
        let family = u8::try_from(libc::AF_LINK).unwrap();
        message.extend([20, family, 11, 0, 6, 0, length, 0]);
        message.extend(mac.unwrap_or_default());
        message.extend([0; 6]);
        let total = u16::try_from(message.len()).unwrap();
        message[..2].copy_from_slice(&total.to_ne_bytes());
        message
    }

    fn ipv4(last: u8) -> Vec<u8> {
        let mut address = vec![
            16,
            u8::try_from(libc::AF_INET).unwrap(),
            0,
            0,
            192,
            0,
            2,
            last,
        ];
        address.resize(16, 0);
        address
    }

    #[test]
    fn reads_complete_entries_only() {
        let table = [
            entry(&ipv4(1), Some([0, 1, 2, 3, 4, 5])),
            entry(&ipv4(2), None),
            entry(&ipv4(3), Some([0, 1, 2, 3, 4, 6])),
        ]
        .concat();
        let entries: Vec<_> = parse_table(&table).collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, 11);
        assert_eq!(entries[1].1.address, IpAddr::from([192, 0, 2, 3]));
        assert_eq!(entries[1].1.mac, MacAddress::new([0, 1, 2, 3, 4, 6]));
    }

    #[test]
    fn removes_the_interface_from_link_local_addresses() {
        let mut address = vec![28, u8::try_from(libc::AF_INET6).unwrap(), 0, 0, 0, 0, 0, 0];
        address.extend("fe80:b::1".parse::<Ipv6Addr>().unwrap().octets());
        address.extend([0; 4]);
        let table = entry(&address, Some([0, 1, 2, 3, 4, 5]));
        let (_, neighbor) = parse_table(&table).next().unwrap();
        assert_eq!(neighbor.address, "fe80::1".parse::<IpAddr>().unwrap());
        let global = "2001:db8::1".parse().unwrap();
        assert_eq!(remove_scope(global), global);
    }

    #[test]
    fn survives_incomplete_tables() {
        let table = entry(&ipv4(1), Some([0, 1, 2, 3, 4, 5]));
        for length in 0..table.len() {
            assert_eq!(parse_table(&table[..length]).count(), 0);
        }
    }

    #[test]
    fn reads_the_tables_of_this_mac() {
        // The messages must not contain the addresses of real devices.
        for index in 1..32 {
            for neighbor in neighbors(index).unwrap() {
                assert!(neighbor.mac.is_device(), "interface {index}");
                assert!(!neighbor.address.is_loopback(), "interface {index}");
            }
        }
    }
}
