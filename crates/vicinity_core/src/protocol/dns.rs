//! Messages of the Domain Name System, which Bonjour also uses.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

use crate::Error;

const HEADER_LENGTH: usize = 12;
const LONGEST_LABEL: usize = 63;
/// The largest number of labels in a name. A name has at most 255 bytes.
const MOST_LABELS: usize = 128;
/// The class of addresses on the Internet.
const CLASS_INTERNET: u16 = 1;
/// Asks a Bonjour device to answer only to the sender.
const UNICAST_ANSWER: u16 = 1 << 15;
/// Asks the server to find the answer on other servers.
const RECURSION_DESIRED: u16 = 1 << 8;
/// Marks a message as an answer.
const RESPONSE: u16 = 1 << 15;
/// Selects the error in the flags of an answer.
const ERROR_MASK: u16 = 0x0f;

/// A name, which consists of labels such as `www`, `example`, and `com`.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(Vec<String>);

impl Name {
    /// Splits a host name at its dots.
    pub fn from_host(host: &str) -> Self {
        Self(
            host.split('.')
                .filter(|label| !label.is_empty())
                .map(String::from)
                .collect(),
        )
    }

    /// Returns the name that finds the host name of `address`.
    pub fn reverse(address: IpAddr) -> Self {
        match address {
            IpAddr::V4(address) => {
                let [a, b, c, d] = address.octets();
                Self::from_host(&format!("{d}.{c}.{b}.{a}.in-addr.arpa"))
            }
            IpAddr::V6(address) => {
                let digits = address
                    .octets()
                    .into_iter()
                    .rev()
                    .flat_map(|octet| [octet & 0x0f, octet >> 4])
                    .map(|digit| format!("{digit:x}"));
                Self(digits.chain(["ip6".into(), "arpa".into()]).collect())
            }
        }
    }

    /// Returns the labels.
    pub fn labels(&self) -> &[String] {
        &self.0
    }

    /// Returns the name in lower case, which identifies the name in a map.
    pub fn to_lowercase(&self) -> Self {
        Self(
            self.0
                .iter()
                .map(|label| label.to_ascii_lowercase())
                .collect(),
        )
    }

    /// Returns whether both names are equal. The case does not matter.
    pub fn matches(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.ends_with(other)
    }

    /// Returns whether the name is `suffix` or a part of `suffix`.
    pub fn ends_with(&self, suffix: &Self) -> bool {
        self.0.len() >= suffix.0.len()
            && self
                .0
                .iter()
                .rev()
                .zip(suffix.0.iter().rev())
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    }
}

impl fmt::Display for Name {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.join("."))
    }
}

/// The kind of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum RecordKind {
    /// An IPv4 address.
    A = 1,
    /// Another name.
    Ptr = 12,
    /// Properties of a service.
    Txt = 16,
    /// An IPv6 address.
    Aaaa = 28,
    /// The host and the port of a service.
    Srv = 33,
}

/// A question for a server.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Question {
    /// The name to look up.
    pub name: Name,
    /// The kind of the records.
    pub kind: RecordKind,
}

/// The data of a record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordData {
    /// An IPv4 or IPv6 address.
    Address(IpAddr),
    /// Another name.
    Pointer(Name),
    /// Properties of a service, such as `model=J314`.
    Text(Vec<(String, String)>),
    /// The host and the port of a service.
    Service {
        /// The name of the host.
        host: Name,
        /// The TCP or UDP port.
        port: u16,
    },
    /// A kind that Vicinity does not use.
    Other,
}

/// A record of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The name that the record describes.
    pub name: Name,
    /// The data.
    pub data: RecordData,
}

/// A message from another device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// The number of the question.
    pub id: u16,
    /// Whether the message is an answer and not a question.
    pub is_response: bool,
    /// The error code. Zero is a success, and 3 is an unknown name.
    pub error: u8,
    /// The records of all sections.
    pub records: Vec<Record>,
}

/// Builds a question for a name server.
pub fn query(id: u16, question: &Question) -> Vec<u8> {
    build(
        id,
        RECURSION_DESIRED,
        std::slice::from_ref(question),
        CLASS_INTERNET,
    )
}

/// Builds questions for all Bonjour devices, which answer only to the sender.
pub fn multicast_query(questions: &[Question]) -> Vec<u8> {
    build(0, 0, questions, CLASS_INTERNET | UNICAST_ANSWER)
}

fn build(id: u16, flags: u16, questions: &[Question], class: u16) -> Vec<u8> {
    // Callers send a few questions at once, so the number fits.
    let count = u16::try_from(questions.len()).unwrap_or(u16::MAX);
    let mut message = Vec::with_capacity(HEADER_LENGTH + questions.len() * 32);
    for number in [id, flags, count, 0, 0, 0] {
        message.extend(number.to_be_bytes());
    }
    for question in questions.iter().take(usize::from(count)) {
        for label in &question.name.0 {
            let bytes = &label.as_bytes()[..label.len().min(LONGEST_LABEL)];
            // The minimum keeps the length below 64.
            #[allow(clippy::cast_possible_truncation)]
            message.push(bytes.len() as u8);
            message.extend(bytes);
        }
        message.push(0);
        message.extend((question.kind as u16).to_be_bytes());
        message.extend(class.to_be_bytes());
    }
    message
}

/// Reads a message.
///
/// # Errors
///
/// Returns an error if the message is incomplete or has an invalid name.
pub fn parse(message: &[u8]) -> Result<Message, Error> {
    let mut reader = Reader { message, offset: 0 };
    let id = reader.u16()?;
    let flags = reader.u16()?;
    let questions = reader.u16()?;
    let records = [reader.u16()?, reader.u16()?, reader.u16()?]
        .into_iter()
        .map(usize::from)
        .sum::<usize>();
    for _ in 0..questions {
        reader.name()?;
        reader.bytes(4)?;
    }
    let records = (0..records)
        .map(|_| reader.record())
        .collect::<Result<_, _>>()?;
    Ok(Message {
        id,
        is_response: flags & RESPONSE != 0,
        // The mask keeps the value below 16.
        #[allow(clippy::cast_possible_truncation)]
        error: (flags & ERROR_MASK) as u8,
        records,
    })
}

const TRUNCATED: Error = Error::Malformed("an incomplete DNS message");

struct Reader<'a> {
    message: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let bytes = self
            .message
            .get(self.offset..self.offset + length)
            .ok_or(TRUNCATED)?;
        self.offset += length;
        Ok(bytes)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_be_bytes([self.u8()?, self.u8()?]))
    }

    /// Reads a name. A name can end with a pointer to an earlier name.
    fn name(&mut self) -> Result<Name, Error> {
        const POINTER: u8 = 0b1100_0000;

        let mut labels = Vec::new();
        // The position after the first pointer, where the next field starts.
        let mut end = None;
        loop {
            let length = self.u8()?;
            if length & POINTER == POINTER {
                let target = usize::from(length & !POINTER) << 8 | usize::from(self.u8()?);
                end.get_or_insert(self.offset);
                // The number of labels limits a loop of labels and pointers.
                if target >= self.offset - 2 {
                    return Err(Error::Malformed("an endless DNS name"));
                }
                self.offset = target;
            } else if length == 0 {
                break;
            } else if usize::from(length) > LONGEST_LABEL || labels.len() == MOST_LABELS {
                return Err(Error::Malformed("a DNS name that is too long"));
            } else {
                let label = self.bytes(length.into())?;
                labels.push(String::from_utf8_lossy(label).into_owned());
            }
        }
        if let Some(end) = end {
            self.offset = end;
        }
        Ok(Name(labels))
    }

    fn record(&mut self) -> Result<Record, Error> {
        let name = self.name()?;
        let kind = self.u16()?;
        // The class and the lifetime.
        self.bytes(6)?;
        let length = usize::from(self.u16()?);
        let start = self.offset;
        let bytes = self.bytes(length)?;
        let end = self.offset;

        self.offset = start;
        let data = if kind == RecordKind::A as u16 {
            let octets: [u8; 4] = bytes.try_into().map_err(|_| TRUNCATED)?;
            RecordData::Address(Ipv4Addr::from(octets).into())
        } else if kind == RecordKind::Aaaa as u16 {
            let octets: [u8; 16] = bytes.try_into().map_err(|_| TRUNCATED)?;
            RecordData::Address(Ipv6Addr::from(octets).into())
        } else if kind == RecordKind::Ptr as u16 {
            RecordData::Pointer(self.name()?)
        } else if kind == RecordKind::Srv as u16 {
            // The priority and the weight.
            self.bytes(4)?;
            let port = self.u16()?;
            RecordData::Service {
                port,
                host: self.name()?,
            }
        } else if kind == RecordKind::Txt as u16 {
            RecordData::Text(properties(bytes))
        } else {
            RecordData::Other
        };
        self.offset = end;
        Ok(Record { name, data })
    }
}

/// Reads the properties of a service. Each property has a length and a text.
fn properties(mut bytes: &[u8]) -> Vec<(String, String)> {
    let mut properties = Vec::new();
    while let Some((length, rest)) = bytes.split_first() {
        let (text, rest) = rest.split_at(usize::from(*length).min(rest.len()));
        bytes = rest;
        let text = String::from_utf8_lossy(text);
        let (key, value) = text.split_once('=').unwrap_or((&text, ""));
        if !key.is_empty() {
            properties.push((key.to_ascii_lowercase(), value.to_owned()));
        }
    }
    properties
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(host: &str, kind: RecordKind) -> Question {
        Question {
            name: Name::from_host(host),
            kind,
        }
    }

    /// An answer with a pointer to the name in the question.
    fn answer(kind: RecordKind, data: &[u8]) -> Vec<u8> {
        let mut message = query(7, &question("www.example.com", RecordKind::A));
        message[2] |= 0x80;
        message[7] = 1;
        message.extend([0xc0, 12]);
        message.extend((kind as u16).to_be_bytes());
        message.extend([0, 1, 0, 0, 0, 60]);
        message.extend(u16::try_from(data.len()).unwrap().to_be_bytes());
        message.extend(data);
        message
    }

    #[test]
    fn builds_a_question() {
        let message = query(7, &question("example.com.", RecordKind::Aaaa));
        assert_eq!(
            message,
            [
                &[0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 7][..],
                b"example\x03com\0",
                &[0, 28, 0, 1],
            ]
            .concat()
        );
        let message = multicast_query(&[
            question("_http._tcp.local", RecordKind::Ptr),
            question("_ipp._tcp.local", RecordKind::Ptr),
        ]);
        assert_eq!(message[5], 2);
        assert_eq!(message[message.len() - 2..], [0x80, 1]);
    }

    #[test]
    fn reads_an_answer() {
        let message = parse(&answer(RecordKind::A, &[192, 0, 2, 1])).unwrap();
        assert_eq!(message.id, 7);
        assert!(message.is_response);
        assert_eq!(message.error, 0);
        assert_eq!(message.records[0].name.to_string(), "www.example.com");
        assert_eq!(
            message.records[0].data,
            RecordData::Address(Ipv4Addr::new(192, 0, 2, 1).into())
        );
    }

    #[test]
    fn reads_services_and_their_properties() {
        // The host is "printer" and a pointer to "example.com".
        let data = [&[0, 0, 0, 0, 0x02, 0x77][..], b"\x07printer", &[0xc0, 16]].concat();
        let message = parse(&answer(RecordKind::Srv, &data)).unwrap();
        assert_eq!(
            message.records[0].data,
            RecordData::Service {
                host: Name::from_host("printer.example.com"),
                port: 631
            }
        );
        let message = parse(&answer(RecordKind::Txt, b"\x04TY=A\x01b\0\x09cut=short")).unwrap();
        let expected = [("ty", "A"), ("b", ""), ("cut", "short")];
        assert_eq!(
            message.records[0].data,
            RecordData::Text(
                expected
                    .map(|(key, value)| (key.into(), value.into()))
                    .to_vec()
            )
        );
    }

    #[test]
    fn rejects_names_without_an_end() {
        let start = query(7, &question("www.example.com", RecordKind::A)).len();
        // The pointer refers to itself.
        let own = [0xc0, u8::try_from(start + 12).unwrap()];
        assert!(parse(&answer(RecordKind::Ptr, &own)).is_err());
        // The pointer refers to a later position.
        assert!(parse(&answer(RecordKind::Ptr, &[0xc0, 0xff])).is_err());
        // The label is followed by a pointer to the label.
        let label = u8::try_from(start + 12).unwrap();
        assert!(parse(&answer(RecordKind::Ptr, &[1, b'a', 0xc0, label])).is_err());
    }

    #[test]
    fn survives_incomplete_messages() {
        let message = answer(RecordKind::A, &[192, 0, 2, 1]);
        for length in 0..message.len() {
            assert!(parse(&message[..length]).is_err(), "{length}");
        }
    }

    #[test]
    fn builds_names_for_the_reverse_lookup() {
        assert_eq!(
            Name::reverse(Ipv4Addr::new(192, 0, 2, 1).into()).to_string(),
            "1.2.0.192.in-addr.arpa"
        );
        let name = Name::reverse("2001:db8::1".parse().unwrap());
        assert_eq!(name.labels().len(), 34);
        assert!(name.to_string().starts_with("1.0.0.0."));
        assert!(name.to_string().ends_with("8.b.d.0.1.0.0.2.ip6.arpa"));
    }

    #[test]
    fn compares_names_without_the_case() {
        let name = Name::from_host("Printer._IPP._tcp.local");
        assert!(name.ends_with(&Name::from_host("_ipp._tcp.local")));
        assert!(name.matches(&Name::from_host("printer._ipp._tcp.local")));
        assert!(!Name::from_host("local").ends_with(&name));
    }
}
