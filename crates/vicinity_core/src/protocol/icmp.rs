//! Echo requests, which measure the time to another device.

use std::net::IpAddr;

/// The length of the header of an echo message.
const HEADER_LENGTH: usize = 8;
/// The shortest header of an IPv4 packet.
const IPV4_HEADER_LENGTH: usize = 20;
const IPV6_HEADER_LENGTH: usize = 40;

/// The numbers that ICMP uses for each kind of message.
struct Numbers {
    request: u8,
    reply: u8,
    time_exceeded: u8,
}

const IPV4: Numbers = Numbers {
    request: 8,
    reply: 0,
    time_exceeded: 11,
};
const IPV6: Numbers = Numbers {
    request: 128,
    reply: 129,
    time_exceeded: 3,
};

fn numbers(destination: IpAddr) -> &'static Numbers {
    match destination {
        IpAddr::V4(_) => &IPV4,
        IpAddr::V6(_) => &IPV6,
    }
}

/// Identifies an echo request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EchoId {
    /// The number of the sender.
    pub identifier: u16,
    /// The number of the request.
    pub sequence: u16,
}

/// The answer to an echo request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EchoAnswer {
    /// The destination answered.
    Reply(EchoId),
    /// A router on the way discarded the request, because it passed through too
    /// many routers.
    TimeExceeded(EchoId),
}

/// Builds an echo request to `destination`.
pub fn echo_request(destination: IpAddr, id: EchoId) -> [u8; HEADER_LENGTH] {
    let mut message = [0; HEADER_LENGTH];
    message[0] = numbers(destination).request;
    message[4..6].copy_from_slice(&id.identifier.to_be_bytes());
    message[6..8].copy_from_slice(&id.sequence.to_be_bytes());
    // The system adds the checksum of an ICMPv6 message, because the checksum
    // includes the addresses.
    if destination.is_ipv4() {
        let checksum = checksum(&message);
        message[2..4].copy_from_slice(&checksum.to_be_bytes());
    }
    message
}

/// Reads an answer from `source`. For IPv4, `packet` starts with the header of
/// the packet, as macOS returns it.
pub fn parse_answer(source: IpAddr, packet: &[u8]) -> Option<EchoAnswer> {
    let numbers = numbers(source);
    let message = match source {
        IpAddr::V4(_) => skip_ipv4_header(packet)?,
        IpAddr::V6(_) => packet,
    };
    let kind = *message.first()?;
    if kind == numbers.reply {
        return read_id(message).map(EchoAnswer::Reply);
    }
    if kind != numbers.time_exceeded {
        return None;
    }
    // The router returns the start of the discarded packet.
    let discarded = message.get(HEADER_LENGTH..)?;
    let request = match source {
        IpAddr::V4(_) => skip_ipv4_header(discarded)?,
        IpAddr::V6(_) => discarded.get(IPV6_HEADER_LENGTH..)?,
    };
    (*request.first()? == numbers.request)
        .then(|| read_id(request))
        .flatten()
        .map(EchoAnswer::TimeExceeded)
}

fn skip_ipv4_header(packet: &[u8]) -> Option<&[u8]> {
    let length = usize::from(packet.first()? & 0x0f) * 4;
    packet.get(length.max(IPV4_HEADER_LENGTH)..)
}

fn read_id(message: &[u8]) -> Option<EchoId> {
    let number = |offset| {
        Some(u16::from_be_bytes([
            message.get(offset).copied()?,
            *message.get(offset + 1)?,
        ]))
    };
    Some(EchoId {
        identifier: number(4)?,
        sequence: number(6)?,
    })
}

/// Calculates the checksum of RFC 1071.
fn checksum(message: &[u8]) -> u16 {
    let mut sum: u32 = message
        .chunks(2)
        .map(|pair| u32::from(pair[0]) << 8 | pair.get(1).map_or(0, |byte| u32::from(*byte)))
        .sum();
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    #[allow(clippy::cast_possible_truncation)]
    let sum = sum as u16;
    !sum
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    const V4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const V6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);
    const ID: EchoId = EchoId {
        identifier: 0x1234,
        sequence: 0xfffe,
    };

    fn ipv4_packet(payload: &[u8]) -> Vec<u8> {
        let mut packet = vec![0; IPV4_HEADER_LENGTH];
        packet[0] = 0x45;
        packet.extend_from_slice(payload);
        packet
    }

    #[test]
    fn builds_a_request_with_a_valid_checksum() {
        let request = echo_request(V4, ID);
        assert_eq!(request[0], 8);
        // The sum over a message with a correct checksum is zero.
        assert_eq!(checksum(&request), 0);
        assert_eq!(echo_request(V6, ID)[..4], [128, 0, 0, 0]);
    }

    #[test]
    fn reads_replies() {
        let mut reply = echo_request(V4, ID);
        reply[0] = 0;
        assert_eq!(
            parse_answer(V4, &ipv4_packet(&reply)),
            Some(EchoAnswer::Reply(ID))
        );
        let mut reply = echo_request(V6, ID);
        reply[0] = 129;
        assert_eq!(parse_answer(V6, &reply), Some(EchoAnswer::Reply(ID)));
        // The request itself arrives on the loopback interface.
        assert_eq!(parse_answer(V4, &ipv4_packet(&echo_request(V4, ID))), None);
    }

    #[test]
    fn reads_the_answer_of_a_router_on_the_way() {
        let mut message = vec![11, 0, 0, 0, 0, 0, 0, 0];
        message.extend(ipv4_packet(&echo_request(V4, ID)));
        assert_eq!(
            parse_answer(V4, &ipv4_packet(&message)),
            Some(EchoAnswer::TimeExceeded(ID))
        );
        let mut message = vec![3, 0, 0, 0, 0, 0, 0, 0];
        message.extend([0; IPV6_HEADER_LENGTH]);
        message.extend(echo_request(V6, ID));
        assert_eq!(
            parse_answer(V6, &message),
            Some(EchoAnswer::TimeExceeded(ID))
        );
    }

    #[test]
    fn survives_incomplete_messages() {
        let mut message = vec![11, 0, 0, 0, 0, 0, 0, 0];
        message.extend(ipv4_packet(&echo_request(V4, ID)));
        let packet = ipv4_packet(&message);
        for length in 0..packet.len() {
            assert_eq!(parse_answer(V4, &packet[..length]), None);
        }
    }
}
