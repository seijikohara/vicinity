//! Reads the exact channel from the information that an access point sends.
//!
//! macOS returns the information only with permission to use the location.

use crate::channel::{Band, Channel, ChannelWidth};

/// The kinds of information elements that describe the channel.
const HT_OPERATION: u8 = 61;
const VHT_OPERATION: u8 = 192;
const EXTENSION: u8 = 255;
const HE_OPERATION: u8 = 36;
const EHT_OPERATION: u8 = 106;

/// Returns `channel` with the width and the center that the access point
/// announces.
///
/// macOS reports at most 160 MHz, and does not report the second half of a
/// 40 MHz channel at 2.4 GHz.
pub fn refine_channel(channel: Channel, elements: &[u8]) -> Channel {
    let Channel { band, number, .. } = channel;
    let find = |kind: u8| self::elements(elements).find(|(other, _)| *other == kind);
    let find_extension = |kind: u8| {
        self::elements(elements)
            .filter(|(other, _)| *other == EXTENSION)
            .find_map(|(_, content)| content.split_first().filter(|(first, _)| **first == kind))
            .map(|(_, content)| content)
    };
    let refined = match band {
        Band::Ghz2 => find(HT_OPERATION).and_then(|(_, content)| ht_channel(number, content)),
        Band::Ghz5 => find(VHT_OPERATION).and_then(|(_, content)| vht_channel(number, content)),
        Band::Ghz6 => find_extension(EHT_OPERATION)
            .and_then(|content| eht_channel(number, content))
            .or_else(|| {
                find_extension(HE_OPERATION).and_then(|content| he_channel(number, content))
            }),
    };
    refined
        .filter(|refined| refined.parts().contains(&number))
        .unwrap_or(channel)
}

/// Splits the information into its elements. Each element has a kind, a length,
/// and a content.
fn elements(mut bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let [kind, length, rest @ ..] = bytes else {
            return None;
        };
        let (content, rest) = rest.split_at_checked(usize::from(*length))?;
        bytes = rest;
        Some((*kind, content))
    })
}

fn ht_channel(number: u8, content: &[u8]) -> Option<Channel> {
    const OFFSET_MASK: u8 = 0b11;
    const ABOVE: u8 = 1;
    const BELOW: u8 = 3;
    let wide = |center| Channel::with_center(Band::Ghz2, number, ChannelWidth::Mhz40, center);
    match content.get(1)? & OFFSET_MASK {
        ABOVE => Some(wide(number.checked_add(2)?)),
        BELOW => Some(wide(number.checked_sub(2)?)),
        _ => Some(Channel::new(Band::Ghz2, number, ChannelWidth::Mhz20)),
    }
}

/// Reads the centers of the 80 MHz part and of the 160 MHz channel.
fn vht_channel(number: u8, content: &[u8]) -> Option<Channel> {
    /// The distance between the centers if both halves form one channel.
    const HALVES: u8 = 8;
    let [width, part, entire, ..] = content else {
        return None;
    };
    let with_center = |width, center| Channel::with_center(Band::Ghz5, number, width, center);
    match width {
        1 if *entire != 0 && part.abs_diff(*entire) == HALVES => {
            Some(with_center(ChannelWidth::Mhz160, *entire))
        }
        1 => Some(with_center(ChannelWidth::Mhz80, *part)),
        2 => Some(with_center(ChannelWidth::Mhz160, *part)),
        // The HT information describes 20 MHz and 40 MHz, and macOS reads it.
        _ => None,
    }
}

fn he_channel(number: u8, content: &[u8]) -> Option<Channel> {
    /// The third byte tells which optional fields follow.
    const HAS_VHT: u8 = 1 << 6;
    const HAS_OTHER_NETWORKS: u8 = 1 << 7;
    const HAS_GHZ6: u8 = 1 << 1;
    /// The parameters, the color of the network, and the basic rates.
    const FIXED_LENGTH: usize = 6;
    const VHT_LENGTH: usize = 3;
    const WIDTH_MASK: u8 = 0b11;
    /// The distance between the centers of the two halves.
    const HALVES: u8 = 8;

    if content.get(2)? & HAS_GHZ6 == 0 {
        return None;
    }
    let mut offset = FIXED_LENGTH;
    if content[1] & HAS_VHT != 0 {
        offset += VHT_LENGTH;
    }
    if content[1] & HAS_OTHER_NETWORKS != 0 {
        offset += 1;
    }
    let [_, control, part, entire, ..] = content.get(offset..)? else {
        return None;
    };
    let with_center = |width, center| Channel::with_center(Band::Ghz6, number, width, center);
    Some(match control & WIDTH_MASK {
        0 => with_center(ChannelWidth::Mhz20, *part),
        1 => with_center(ChannelWidth::Mhz40, *part),
        2 => with_center(ChannelWidth::Mhz80, *part),
        _ if part.abs_diff(*entire) == HALVES => with_center(ChannelWidth::Mhz160, *entire),
        _ => with_center(ChannelWidth::Mhz80, *part),
    })
}

fn eht_channel(number: u8, content: &[u8]) -> Option<Channel> {
    const HAS_CHANNEL: u8 = 1;
    /// The parameters and the basic rates.
    const FIXED_LENGTH: usize = 5;
    const WIDTH_MASK: u8 = 0b111;

    if content.first()? & HAS_CHANNEL == 0 {
        return None;
    }
    let [control, part, entire, ..] = content.get(FIXED_LENGTH..)? else {
        return None;
    };
    let with_center = |width, center| Channel::with_center(Band::Ghz6, number, width, center);
    Some(match control & WIDTH_MASK {
        0 => with_center(ChannelWidth::Mhz20, *part),
        1 => with_center(ChannelWidth::Mhz40, *part),
        2 => with_center(ChannelWidth::Mhz80, *part),
        3 => with_center(ChannelWidth::Mhz160, *entire),
        4 => with_center(ChannelWidth::Mhz320, *entire),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refine(band: Band, number: u8, elements: &[&[u8]]) -> String {
        let channel = Channel::new(band, number, ChannelWidth::Mhz40);
        let refined = refine_channel(channel, &elements.concat());
        format!("{refined} ({} MHz)", refined.width.mhz())
    }

    #[test]
    fn reads_the_second_half_at_2_4_ghz() {
        let element = |offset: u8| [61, 3, 6, offset, 0];
        let ssid = [0, 1, b'x'];
        let refine = |offset| refine(Band::Ghz2, 6, &[&ssid, &element(offset)]);
        assert_eq!(refine(1), "6–10 (40 MHz)");
        assert_eq!(refine(3), "2–6 (40 MHz)");
        assert_eq!(refine(0), "6 (20 MHz)");
    }

    #[test]
    fn reads_wide_channels_at_5_ghz() {
        let refine = |content: [u8; 3]| refine(Band::Ghz5, 44, &[&[192, 5], &content, &[0, 0]]);
        assert_eq!(refine([1, 42, 0]), "36–48 (80 MHz)");
        assert_eq!(refine([1, 42, 50]), "36–64 (160 MHz)");
        // The network does not use one of the wide widths.
        assert_eq!(refine([0, 0, 0]), "44–48 (40 MHz)");
        // The center does not match the primary channel.
        assert_eq!(refine([1, 155, 0]), "44–48 (40 MHz)");
    }

    #[test]
    fn reads_wide_channels_at_6_ghz() {
        let he = [255, 12, 36, 0, 0, 2, 0, 0, 0, 37, 0b11, 39, 47, 0];
        assert_eq!(refine(Band::Ghz6, 37, &[&he]), "33–61 (160 MHz)");
        let eht = [255, 9, 106, 1, 0, 0, 0, 0, 4, 47, 63];
        assert_eq!(refine(Band::Ghz6, 37, &[&he, &eht]), "33–93 (320 MHz)");
    }

    #[test]
    fn survives_incomplete_information() {
        let eht = [255, 9, 106, 1, 0, 0, 0, 0, 4, 47, 63];
        for length in 0..eht.len() {
            assert_eq!(refine(Band::Ghz6, 37, &[&eht[..length]]), "33–37 (40 MHz)");
        }
        for kind in [36, 106] {
            for length in 1..12_u8 {
                let mut bytes = vec![255, length, kind];
                bytes.resize(usize::from(length) + 2, 0xff);
                refine(Band::Ghz6, 37, &[&bytes]);
            }
        }
    }
}
