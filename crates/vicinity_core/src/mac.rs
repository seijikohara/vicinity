//! Hardware addresses.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::Error;

/// Marks a group address in the first octet.
const GROUP_BIT: u8 = 0b01;
/// Marks an address that software chose in the first octet.
const LOCAL_BIT: u8 = 0b10;

/// The hardware address of a network interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MacAddress([u8; 6]);

impl MacAddress {
    /// Creates an address from its octets.
    pub const fn new(octets: [u8; 6]) -> Self {
        Self(octets)
    }

    /// Returns the octets of the address.
    pub const fn octets(self) -> [u8; 6] {
        self.0
    }

    /// Returns whether the device chose the address itself. Phones and computers
    /// do so to prevent tracking, so the address does not tell the vendor.
    pub const fn is_private(self) -> bool {
        self.0[0] & LOCAL_BIT != 0 && !self.is_group()
    }

    /// Returns whether the address is a multicast or broadcast address.
    pub const fn is_group(self) -> bool {
        self.0[0] & GROUP_BIT != 0
    }

    /// Returns whether the address can belong to one device.
    pub fn is_device(self) -> bool {
        !self.is_group() && self.0 != [0; 6]
    }
}

impl fmt::Display for MacAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, f] = self.0;
        write!(formatter, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}")
    }
}

impl FromStr for MacAddress {
    type Err = Error;

    /// Accepts colons and hyphens. macOS omits leading zeros in some places.
    fn from_str(text: &str) -> Result<Self, Error> {
        let invalid = || Error::InvalidMacAddress(text.to_owned());
        let mut octets = [0; 6];
        let mut parts = text.trim().split([':', '-']);
        for octet in &mut octets {
            let part = parts.next().ok_or_else(invalid)?;
            let is_hexadecimal = part.bytes().all(|byte| byte.is_ascii_hexdigit());
            if !(1..=2).contains(&part.len()) || !is_hexadecimal {
                return Err(invalid());
            }
            *octet = u8::from_str_radix(part, 16).map_err(|_| invalid())?;
        }
        match parts.next() {
            None => Ok(Self(octets)),
            Some(_) => Err(invalid()),
        }
    }
}

impl TryFrom<String> for MacAddress {
    type Error = Error;

    fn try_from(text: String) -> Result<Self, Error> {
        text.parse()
    }
}

impl From<MacAddress> for String {
    fn from(address: MacAddress) -> Self {
        address.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_notations_of_other_programs() {
        let expected = MacAddress::new([0x00, 0x1a, 0x02, 0x3c, 0x4d, 0x5e]);
        for text in [
            "00:1a:02:3c:4d:5e",
            "0:1A:2:3c:4d:5e",
            "00-1A-02-3C-4D-5E",
            " 00:1a:02:3c:4d:5e\n",
        ] {
            assert_eq!(text.parse(), Ok(expected), "{text}");
        }
        assert_eq!(expected.to_string(), "00:1a:02:3c:4d:5e");
    }

    #[test]
    fn rejects_other_texts() {
        for text in [
            "",
            "00:1a:02:3c:4d",
            "00:1a:02:3c:4d:5e:6f",
            "00:1a:02:3c:4d:zz",
            "+1:1a:02:3c:4d:5e",
            "001:a:02:3c:4d:5e",
        ] {
            assert!(text.parse::<MacAddress>().is_err(), "{text}");
        }
    }

    #[test]
    fn distinguishes_private_addresses_from_groups() {
        assert!(MacAddress::new([0x02, 0, 0, 0, 0, 1]).is_private());
        assert!(MacAddress::new([0xde, 0, 0, 0, 0, 1]).is_private());
        assert!(!MacAddress::new([0x00, 0x1a, 0, 0, 0, 1]).is_private());
        assert!(!MacAddress::new([0xff; 6]).is_private());
        assert!(!MacAddress::new([0xff; 6]).is_device());
        assert!(!MacAddress::new([0; 6]).is_device());
    }

    #[test]
    fn stores_the_address_as_text() {
        let address = MacAddress::new([0x02, 0, 0, 0, 0, 1]);
        let json = serde_json::to_string(&address).unwrap();
        assert_eq!(json, "\"02:00:00:00:00:01\"");
        assert_eq!(serde_json::from_str::<MacAddress>(&json).unwrap(), address);
    }
}
