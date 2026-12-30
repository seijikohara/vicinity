//! Wakes a sleeping device.

use crate::MacAddress;

/// The UDP port for the message. The network card looks only at the content, so
/// the number does not matter.
pub const PORT: u16 = 9;

const MARK: [u8; 6] = [0xff; 6];
const REPETITIONS: usize = 16;

/// Builds the message that wakes the device with the given address.
pub fn magic_packet(address: MacAddress) -> Vec<u8> {
    [MARK.as_slice(), &address.octets().repeat(REPETITIONS)].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_the_address() {
        let packet = magic_packet(MacAddress::new([0, 1, 2, 3, 4, 5]));
        assert_eq!(packet.len(), 102);
        assert_eq!(packet[..8], [255, 255, 255, 255, 255, 255, 0, 1]);
        assert_eq!(packet[96..], [0, 1, 2, 3, 4, 5]);
    }
}
