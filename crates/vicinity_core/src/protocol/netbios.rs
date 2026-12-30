//! Asks Windows computers and file servers for their names.

use crate::{Error, MacAddress};

/// The UDP port for the names.
pub const PORT: u16 = 137;

const HEADER_LENGTH: usize = 12;
/// The kind of the question for all names of a computer.
const NODE_STATUS: u16 = 0x21;
const CLASS_INTERNET: u16 = 1;
/// A name has 15 characters and a byte for its purpose.
const NAME_LENGTH: usize = 15;
const ENTRY_LENGTH: usize = NAME_LENGTH + 3;
/// Marks the name of a group, such as `WORKGROUP`.
const GROUP_FLAG: u8 = 0x80;
/// The purpose of the name that identifies the computer.
const WORKSTATION: u8 = 0x00;
/// The purpose of the name that offers files.
const FILE_SERVER: u8 = 0x20;

/// The answer of a computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeStatus {
    /// The name of the computer.
    pub name: String,
    /// The name of its group.
    pub group: Option<String>,
    /// The hardware address. File servers often omit the address.
    pub mac: Option<MacAddress>,
    /// Whether the computer offers files.
    pub is_file_server: bool,
}

/// Builds the question for all names of a computer.
pub fn node_status_request(id: u16) -> Vec<u8> {
    let mut message = Vec::with_capacity(50);
    for number in [id, 0, 1, 0, 0, 0] {
        message.extend(number.to_be_bytes());
    }
    // The name is "*", filled with zeros. Two letters encode each byte.
    message.push(32);
    message.extend(b"CK");
    message.extend([b'A'; 30]);
    message.push(0);
    message.extend(NODE_STATUS.to_be_bytes());
    message.extend(CLASS_INTERNET.to_be_bytes());
    message
}

/// Reads the answer of a computer.
///
/// # Errors
///
/// Returns an error if the message is incomplete or contains no name.
pub fn parse_node_status(message: &[u8]) -> Result<NodeStatus, Error> {
    const INVALID: Error = Error::Malformed("an incomplete NetBIOS answer");
    // The name of the question follows the header.
    let mut offset = HEADER_LENGTH;
    while let length @ 1.. = *message.get(offset).ok_or(INVALID)? {
        offset += usize::from(length) + 1;
    }
    let kind = message.get(offset + 1..offset + 3).ok_or(INVALID)?;
    if kind != NODE_STATUS.to_be_bytes() {
        return Err(Error::Malformed("another NetBIOS answer"));
    }
    // The end of the name, the kind, the class, the lifetime, and the length.
    offset += 1 + 2 + 2 + 4 + 2;
    let count = usize::from(*message.get(offset).ok_or(INVALID)?);
    let entries = message
        .get(offset + 1..offset + 1 + count * ENTRY_LENGTH)
        .ok_or(INVALID)?;

    let names = entries.as_chunks::<ENTRY_LENGTH>().0.iter().map(|entry| {
        let name = String::from_utf8_lossy(&entry[..NAME_LENGTH]);
        let name = name.trim_end_matches([' ', '\0']).to_owned();
        (
            name,
            entry[NAME_LENGTH],
            entry[NAME_LENGTH + 1] & GROUP_FLAG != 0,
        )
    });
    let find = |purpose: u8, is_group: bool| {
        names
            .clone()
            .find(|(name, other, group)| {
                *other == purpose && *group == is_group && !name.is_empty()
            })
            .map(|(name, _, _)| name)
    };
    let mac = message
        .get(offset + 1 + count * ENTRY_LENGTH..)
        .and_then(|rest| rest.first_chunk::<6>())
        .map(|octets| MacAddress::new(*octets))
        .filter(|mac| mac.is_device());
    Ok(NodeStatus {
        name: find(WORKSTATION, false)
            .or_else(|| find(FILE_SERVER, false))
            .ok_or(INVALID)?,
        group: find(WORKSTATION, true),
        mac,
        is_file_server: find(FILE_SERVER, false).is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(names: &[(&str, u8, u8)], mac: [u8; 6]) -> Vec<u8> {
        let mut message = node_status_request(1);
        message[2] = 0x84;
        message.extend([0; 6]);
        message.push(u8::try_from(names.len()).unwrap());
        for (name, purpose, flags) in names {
            message.extend(format!("{name:<15}").bytes());
            message.extend([*purpose, *flags, 0]);
        }
        message.extend(mac);
        message
    }

    #[test]
    fn asks_for_all_names() {
        let request = node_status_request(0x0102);
        assert_eq!(request.len(), 50);
        assert_eq!(request[..6], [1, 2, 0, 0, 0, 1]);
        assert_eq!(request[46..], [0, 0x21, 0, 1]);
    }

    #[test]
    fn reads_the_names_of_a_computer() {
        let message = answer(
            &[
                ("OFFICE-PC", 0x00, 0x04),
                ("WORKGROUP", 0x00, 0x84),
                ("OFFICE-PC", 0x20, 0x04),
            ],
            [0, 0x1a, 0x2b, 0, 0, 1],
        );
        assert_eq!(
            parse_node_status(&message),
            Ok(NodeStatus {
                name: "OFFICE-PC".into(),
                group: Some("WORKGROUP".into()),
                mac: Some(MacAddress::new([0, 0x1a, 0x2b, 0, 0, 1])),
                is_file_server: true,
            })
        );
        let message = answer(&[("NAS", 0x00, 0x04)], [0; 6]);
        let status = parse_node_status(&message).unwrap();
        assert_eq!(status.mac, None);
        assert!(!status.is_file_server);
    }

    #[test]
    fn survives_incomplete_messages() {
        let message = answer(&[("OFFICE-PC", 0x00, 0x04)], [0; 6]);
        for length in 0..message.len() - 6 {
            assert!(parse_node_status(&message[..length]).is_err(), "{length}");
        }
        assert!(parse_node_status(&answer(&[], [0; 6])).is_err());
    }
}
