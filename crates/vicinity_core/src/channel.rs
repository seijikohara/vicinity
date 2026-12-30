//! The frequencies of Wi-Fi channels, and the channels that each country
//! permits.

use std::fmt;

/// A frequency band for Wi-Fi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Band {
    /// 2.4 GHz. The signal reaches far, but there are few channels.
    Ghz2,
    /// 5 GHz.
    Ghz5,
    /// 6 GHz. Only new devices use the band.
    Ghz6,
}

impl Band {
    /// All bands.
    pub const ALL: [Self; 3] = [Self::Ghz2, Self::Ghz5, Self::Ghz6];

    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ghz2 => "2.4 GHz",
            Self::Ghz5 => "5 GHz",
            Self::Ghz6 => "6 GHz",
        }
    }

    /// Returns the center of a channel in MHz.
    pub const fn frequency(self, number: u8) -> u16 {
        /// The channel for Japan has its own distance to the others.
        const LAST_GHZ2_CHANNEL: u8 = 14;
        const LAST_GHZ2_FREQUENCY: u16 = 2484;
        match self {
            Self::Ghz2 if number == LAST_GHZ2_CHANNEL => LAST_GHZ2_FREQUENCY,
            Self::Ghz2 => 2407 + 5 * number as u16,
            Self::Ghz5 => 5000 + 5 * number as u16,
            Self::Ghz6 => 5950 + 5 * number as u16,
        }
    }
}

/// The width of a channel. A wide channel is faster, but it overlaps more
/// networks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelWidth {
    /// 20 MHz.
    Mhz20,
    /// 40 MHz.
    Mhz40,
    /// 80 MHz.
    Mhz80,
    /// 160 MHz.
    Mhz160,
    /// 320 MHz, which only Wi-Fi 7 uses.
    Mhz320,
}

impl ChannelWidth {
    /// All widths.
    pub const ALL: [Self; 5] = [
        Self::Mhz20,
        Self::Mhz40,
        Self::Mhz80,
        Self::Mhz160,
        Self::Mhz320,
    ];

    /// Returns the width in MHz.
    pub const fn mhz(self) -> u16 {
        match self {
            Self::Mhz20 => 20,
            Self::Mhz40 => 40,
            Self::Mhz80 => 80,
            Self::Mhz160 => 160,
            Self::Mhz320 => 320,
        }
    }

    /// Returns the number of 20 MHz channels.
    #[allow(clippy::cast_possible_truncation)]
    const fn parts(self) -> u8 {
        (self.mhz() / Self::Mhz20.mhz()) as u8
    }
}

/// The distance between the numbers of two neighboring 20 MHz channels in the
/// 5 GHz and 6 GHz bands.
const PART_STEP: u8 = 4;

/// The frequencies that a network uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Channel {
    /// The band.
    pub band: Band,
    /// The number of the 20 MHz part that all devices of the network understand.
    pub number: u8,
    /// The width.
    pub width: ChannelWidth,
    /// The number at the center of all parts.
    pub center: u8,
}

impl Channel {
    /// Creates a channel. The number and the width determine the center, except
    /// for 40 MHz at 2.4 GHz and 320 MHz at 6 GHz. For these channels, the
    /// function assumes the usual center.
    pub const fn new(band: Band, number: u8, width: ChannelWidth) -> Self {
        let center = match band {
            Band::Ghz2 => match width {
                ChannelWidth::Mhz20 => number,
                // The second part must stay inside the band.
                _ if number <= 7 => number + 2,
                _ => number - 2,
            },
            Band::Ghz5 | Band::Ghz6 => {
                let first = first_part(band, number, width);
                first.saturating_add((width.parts() - 1) * (PART_STEP / 2))
            }
        };
        Self {
            band,
            number,
            width,
            center,
        }
    }

    /// Creates a channel with the center that the network announces.
    pub const fn with_center(band: Band, number: u8, width: ChannelWidth, center: u8) -> Self {
        Self {
            band,
            number,
            width,
            center,
        }
    }

    /// Returns the lowest and the highest frequency in MHz.
    pub const fn frequencies(self) -> (u16, u16) {
        let center = self.band.frequency(self.center);
        let half = self.width.mhz() / 2;
        (center - half, center + half)
    }

    /// Returns the width in MHz that both channels use.
    pub fn overlap(self, other: Self) -> u16 {
        if self.band != other.band {
            return 0;
        }
        let (low, high) = self.frequencies();
        let (other_low, other_high) = other.frequencies();
        high.min(other_high).saturating_sub(low.max(other_low))
    }

    /// Returns the numbers of the 20 MHz parts. At 2.4 GHz, the parts of a
    /// 40 MHz channel are the primary and the secondary channel.
    pub fn parts(self) -> Vec<u8> {
        if self.band == Band::Ghz2 {
            let other = (self.center * 2).saturating_sub(self.number);
            let mut parts = vec![self.number];
            if other != self.number {
                parts.push(other);
                parts.sort_unstable();
            }
            return parts;
        }
        let first = self
            .center
            .saturating_sub((self.width.parts() - 1) * (PART_STEP / 2));
        (0..self.width.parts())
            .map(|part| first.saturating_add(part * PART_STEP))
            .collect()
    }

    /// Returns whether an access point must look for radar before it uses the
    /// channel (DFS). It must leave the channel if it finds a radar.
    pub fn needs_radar_check(self) -> bool {
        self.band == Band::Ghz5 && self.parts().into_iter().any(is_radar_channel)
    }
}

impl fmt::Display for Channel {
    /// Writes one number, or the first and the last part, such as `36–48`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts = self.parts();
        match (parts.first(), parts.last()) {
            (Some(first), Some(last)) if first != last => write!(formatter, "{first}–{last}"),
            _ => write!(formatter, "{}", self.number),
        }
    }
}

/// Returns whether the 5 GHz channel shares its frequency with radars.
fn is_radar_channel(number: u8) -> bool {
    (52..=144).contains(&number)
}

/// Returns the number of the first 20 MHz part of the wide channel that
/// contains `number`.
const fn first_part(band: Band, number: u8, width: ChannelWidth) -> u8 {
    // Each group of channels starts at its own number.
    let base = match (band, number) {
        (Band::Ghz5, 149..) => 149,
        (Band::Ghz5, 100..149) => 100,
        (Band::Ghz5, _) => 36,
        _ => 1,
    };
    let part = number.saturating_sub(base) / PART_STEP;
    base + part / width.parts() * width.parts() * PART_STEP
}

/// The channels that a country permits for indoor access points.
///
/// The rules change from time to time, and they depend on the transmit power. If
/// the rules are not certain, the table omits the channel. The analysis also
/// omits the channels that this Mac does not support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regulation {
    /// The last channel at 2.4 GHz.
    ghz2_last: u8,
    /// The first and the last channel of each group at 5 GHz.
    ghz5: &'static [(u8, u8)],
    /// The last channel at 6 GHz. Zero if the country does not permit the band.
    ghz6_last: u8,
}

const LOWER_GHZ5: (u8, u8) = (36, 64);
/// The upper limit of the lower half of the 6 GHz band.
const LOWER_GHZ6: u8 = 93;
const ENTIRE_GHZ6: u8 = 233;

const UNITED_STATES: Regulation = Regulation {
    ghz2_last: 11,
    ghz5: &[LOWER_GHZ5, (100, 144), (149, 165)],
    ghz6_last: ENTIRE_GHZ6,
};
/// Weather radars use the channels 120 to 128.
const CANADA: Regulation = Regulation {
    ghz5: &[LOWER_GHZ5, (100, 116), (132, 144), (149, 165)],
    ..UNITED_STATES
};
const TAIWAN: Regulation = Regulation {
    ghz6_last: LOWER_GHZ6,
    ..UNITED_STATES
};
const JAPAN: Regulation = Regulation {
    ghz2_last: 13,
    ghz5: &[LOWER_GHZ5, (100, 144)],
    ghz6_last: LOWER_GHZ6,
};
const EUROPE: Regulation = Regulation {
    ghz2_last: 13,
    ghz5: &[LOWER_GHZ5, (100, 140)],
    ghz6_last: LOWER_GHZ6,
};
const KOREA: Regulation = Regulation {
    ghz2_last: 13,
    ghz5: &[LOWER_GHZ5, (100, 144), (149, 165)],
    ghz6_last: ENTIRE_GHZ6,
};
const AUSTRALIA: Regulation = Regulation {
    ghz2_last: 13,
    ghz5: &[LOWER_GHZ5, (100, 116), (132, 140), (149, 165)],
    ghz6_last: LOWER_GHZ6,
};
/// Several countries in Asia and America use these channels.
const WIDE_GHZ5: Regulation = Regulation {
    ghz2_last: 13,
    ghz5: &[LOWER_GHZ5, (100, 140), (149, 165)],
    ghz6_last: LOWER_GHZ6,
};
const CHINA: Regulation = Regulation {
    ghz2_last: 13,
    ghz5: &[LOWER_GHZ5, (149, 165)],
    ghz6_last: 0,
};
/// The channels that almost all countries permit.
const UNKNOWN_COUNTRY: Regulation = Regulation {
    ghz2_last: 11,
    ghz5: &[LOWER_GHZ5],
    ghz6_last: 0,
};

const EUROPEAN_COUNTRIES: [&str; 32] = [
    "AT", "BE", "BG", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GB", "GR", "HR", "HU",
    "IE", "IS", "IT", "LI", "LT", "LU", "LV", "MT", "NL", "NO", "PL", "PT", "RO", "SE", "SI", "SK",
];

impl Regulation {
    /// Returns the rules of a country. `country` has two letters, such as `JP`.
    pub fn of(country: Option<&str>) -> Self {
        let country = country.unwrap_or_default().to_ascii_uppercase();
        match country.as_str() {
            "US" | "PR" => UNITED_STATES,
            "CA" => CANADA,
            "TW" => TAIWAN,
            "JP" => JAPAN,
            "KR" => KOREA,
            "AU" | "NZ" => AUSTRALIA,
            "BR" | "HK" | "MY" | "SG" | "TH" => WIDE_GHZ5,
            "CN" => CHINA,
            country if EUROPEAN_COUNTRIES.contains(&country) => EUROPE,
            _ => UNKNOWN_COUNTRY,
        }
    }

    /// Returns the numbers of all 20 MHz channels of a band.
    pub fn channels(self, band: Band) -> Vec<u8> {
        let step = usize::from(PART_STEP);
        match band {
            Band::Ghz2 => (1..=self.ghz2_last).collect(),
            Band::Ghz5 => self
                .ghz5
                .iter()
                .flat_map(|(first, last)| (*first..=*last).step_by(step))
                .collect(),
            Band::Ghz6 => (1..=self.ghz6_last).step_by(step).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(band: Band, number: u8, width: ChannelWidth) -> String {
        Channel::new(band, number, width).to_string()
    }

    #[test]
    fn finds_the_parts_of_wide_channels() {
        use Band::{Ghz2, Ghz5, Ghz6};
        use ChannelWidth::{Mhz20, Mhz40, Mhz80, Mhz160, Mhz320};
        for (band, number, width, expected) in [
            (Ghz5, 44, Mhz20, "44"),
            (Ghz5, 44, Mhz40, "44–48"),
            (Ghz5, 44, Mhz80, "36–48"),
            (Ghz5, 44, Mhz160, "36–64"),
            (Ghz5, 104, Mhz160, "100–128"),
            (Ghz5, 144, Mhz80, "132–144"),
            (Ghz5, 157, Mhz80, "149–161"),
            (Ghz5, 165, Mhz20, "165"),
            (Ghz6, 37, Mhz160, "33–61"),
            (Ghz6, 37, Mhz320, "1–61"),
            (Ghz6, 233, Mhz20, "233"),
            (Ghz2, 1, Mhz40, "1–5"),
            (Ghz2, 11, Mhz40, "7–11"),
        ] {
            assert_eq!(text(band, number, width), expected, "{number} {width:?}");
        }
    }

    #[test]
    fn calculates_frequencies() {
        let channel = Channel::new(Band::Ghz5, 36, ChannelWidth::Mhz80);
        assert_eq!(channel.center, 42);
        assert_eq!(channel.frequencies(), (5170, 5250));
        let channel = Channel::new(Band::Ghz2, 14, ChannelWidth::Mhz20);
        assert_eq!(channel.frequencies(), (2474, 2494));
        let channel = Channel::new(Band::Ghz6, 1, ChannelWidth::Mhz320);
        assert_eq!(channel.frequencies(), (5945, 6265));
        // The second kind of 320 MHz channels starts at channel 33.
        let channel = Channel::with_center(Band::Ghz6, 37, ChannelWidth::Mhz320, 63);
        assert_eq!(channel.to_string(), "33–93");
    }

    #[test]
    fn calculates_the_overlap() {
        let channel = |number, width| Channel::new(Band::Ghz2, number, width);
        let narrow = ChannelWidth::Mhz20;
        assert_eq!(channel(1, narrow).overlap(channel(1, narrow)), 20);
        assert_eq!(channel(1, narrow).overlap(channel(3, narrow)), 10);
        assert_eq!(channel(1, narrow).overlap(channel(5, narrow)), 0);
        assert_eq!(channel(1, narrow).overlap(channel(6, narrow)), 0);
        let wide = Channel::new(Band::Ghz5, 36, ChannelWidth::Mhz160);
        let other = Channel::new(Band::Ghz5, 52, ChannelWidth::Mhz80);
        assert_eq!(wide.overlap(other), 80);
        assert_eq!(wide.overlap(channel(1, narrow)), 0);
    }

    #[test]
    fn knows_the_channels_with_radars() {
        let needs_check =
            |number, width| Channel::new(Band::Ghz5, number, width).needs_radar_check();
        assert!(!needs_check(48, ChannelWidth::Mhz80));
        assert!(needs_check(48, ChannelWidth::Mhz160));
        assert!(needs_check(52, ChannelWidth::Mhz20));
        assert!(needs_check(144, ChannelWidth::Mhz20));
        assert!(!needs_check(149, ChannelWidth::Mhz80));
        assert!(!Channel::new(Band::Ghz6, 61, ChannelWidth::Mhz20).needs_radar_check());
    }

    #[test]
    fn follows_the_rules_of_each_country() {
        let count = |country, band| Regulation::of(country).channels(band).len();
        assert_eq!(count(Some("JP"), Band::Ghz2), 13);
        assert_eq!(count(Some("JP"), Band::Ghz5), 20);
        assert_eq!(count(Some("JP"), Band::Ghz6), 24);
        assert_eq!(count(Some("us"), Band::Ghz2), 11);
        assert_eq!(count(Some("US"), Band::Ghz5), 25);
        assert_eq!(count(Some("US"), Band::Ghz6), 59);
        assert_eq!(count(Some("CN"), Band::Ghz6), 0);
        assert_eq!(count(None, Band::Ghz5), 8);
        assert!(
            !Regulation::of(Some("JP"))
                .channels(Band::Ghz5)
                .contains(&149)
        );
        assert_eq!(Regulation::of(Some("DE")), EUROPE);
    }
}
