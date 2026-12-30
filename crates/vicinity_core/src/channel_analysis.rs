//! Finds the channels that the networks nearby use least.

use crate::{
    channel::{Band, Channel, ChannelWidth, Regulation},
    wifi::WifiNetwork,
};

/// A signal of this strength, in dBm, does not disturb another network.
const HARMLESS_SIGNAL: i32 = -92;
/// A signal of this strength, in dBm, occupies a channel completely.
const STRONG_SIGNAL: i32 = -52;
/// The additional load of a channel with a radar check. The access point can
/// lose the channel at any time.
const RADAR_PENALTY: f32 = 0.2;
/// The improvement that is worth a change of the channel.
const WORTHWHILE: f32 = 0.3;
/// The channels at 2.4 GHz that do not overlap each other.
const SEPARATE_CHANNELS: [u8; 3] = [1, 6, 11];

/// How much the networks nearby use a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Occupancy {
    /// No network disturbs the channel.
    Free,
    /// The networks are weak or use a small part.
    Light,
    /// At least one strong network uses the channel.
    Busy,
    /// Several strong networks use the channel.
    Crowded,
}

impl Occupancy {
    const fn of(load: f32) -> Self {
        if load < 0.05 {
            Self::Free
        } else if load < 0.5 {
            Self::Light
        } else if load < 1.5 {
            Self::Busy
        } else {
            Self::Crowded
        }
    }

    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Light => "Lightly used",
            Self::Busy => "Busy",
            Self::Crowded => "Crowded",
        }
    }
}

/// The use of a channel by other networks. The network of this Mac does not
/// count.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelLoad {
    /// The channel.
    pub channel: Channel,
    /// The number of networks that overlap the channel.
    pub networks: usize,
    /// The signal of the strongest of these networks in dBm.
    pub strongest: Option<i32>,
    /// The sum of the overlapping networks. A strong network that covers the
    /// entire channel counts as 1.
    pub load: f32,
    /// The judgment of `load`.
    pub occupancy: Occupancy,
    /// Whether the access point must look for radar (DFS).
    pub needs_radar_check: bool,
}

/// The analysis of one band.
#[derive(Clone, Debug, PartialEq)]
pub struct BandAnalysis {
    /// The band.
    pub band: Band,
    /// The width of the channels in `candidates`.
    pub width: ChannelWidth,
    /// All 20 MHz channels in ascending order.
    pub channels: Vec<ChannelLoad>,
    /// The channels to choose from. The best is the first. Empty if the country
    /// or this Mac does not permit the width.
    pub candidates: Vec<ChannelLoad>,
    /// The channel that this Mac uses, if it is in the band.
    pub current: Option<ChannelLoad>,
    /// The advice for the user, with the reason.
    pub advice: String,
}

impl BandAnalysis {
    /// Returns the best channel if it is worth a change. Returns `None` if the
    /// current channel is as good, or if there is no candidate.
    pub fn better_channel(&self) -> Option<&ChannelLoad> {
        let best = self.candidates.first()?;
        let Some(current) = &self.current else {
            return Some(best);
        };
        let is_same = current.channel.overlap(best.channel) == best.channel.width.mhz();
        (!is_same && score(current) - score(best) >= WORTHWHILE).then_some(best)
    }
}

/// Returns the width that suits most homes.
pub const fn usual_width(band: Band) -> ChannelWidth {
    match band {
        Band::Ghz2 => ChannelWidth::Mhz20,
        Band::Ghz5 => ChannelWidth::Mhz80,
        Band::Ghz6 => ChannelWidth::Mhz160,
    }
}

/// Analyzes a band.
///
/// `supported` contains the channels of this Mac. If the list is empty, the
/// analysis uses only the rules of the country.
pub fn analyze(
    band: Band,
    width: ChannelWidth,
    networks: &[WifiNetwork],
    regulation: Regulation,
    supported: &[(Band, u8)],
) -> BandAnalysis {
    let numbers: Vec<u8> = regulation
        .channels(band)
        .into_iter()
        .filter(|number| supported.is_empty() || supported.contains(&(band, *number)))
        .collect();
    let channels = numbers
        .iter()
        .map(|number| Channel::new(band, *number, ChannelWidth::Mhz20))
        .map(|channel| load(channel, networks))
        .collect();
    let mut candidates: Vec<_> = candidates(band, width, &numbers)
        .into_iter()
        .map(|channel| load(channel, networks))
        .collect();
    // The sort is stable, so the lowest of equal channels is the first.
    candidates.sort_by(|a, b| score(a).total_cmp(&score(b)));
    let current = networks
        .iter()
        .find(|network| network.is_current && network.channel.band == band)
        .map(|network| load(network.channel, networks));
    let mut analysis = BandAnalysis {
        band,
        width,
        channels,
        candidates,
        current,
        advice: String::new(),
    };
    analysis.advice = advice(&analysis);
    analysis
}

/// Returns all channels of the given width that consist of permitted parts.
fn candidates(band: Band, width: ChannelWidth, numbers: &[u8]) -> Vec<Channel> {
    let mut candidates: Vec<Channel> = Vec::new();
    for number in numbers {
        let channel = Channel::new(band, *number, width);
        let is_permitted = channel.parts().iter().all(|part| numbers.contains(part));
        let is_separate = band != Band::Ghz2 || SEPARATE_CHANNELS.contains(number);
        let is_new = band == Band::Ghz2
            || candidates
                .iter()
                .all(|candidate| candidate.center != channel.center);
        if is_permitted && is_separate && is_new {
            candidates.push(channel);
        }
    }
    candidates
}

fn load(channel: Channel, networks: &[WifiNetwork]) -> ChannelLoad {
    let overlapping: Vec<_> = networks
        .iter()
        .filter(|network| !network.is_current)
        .map(|network| (network, channel.overlap(network.channel)))
        .filter(|(_, overlap)| *overlap > 0)
        .collect();
    let load = overlapping
        .iter()
        .map(|(network, overlap)| {
            strength(network.rssi) * f32::from(*overlap) / f32::from(channel.width.mhz())
        })
        .sum();
    ChannelLoad {
        channel,
        networks: overlapping.len(),
        strongest: overlapping.iter().map(|(network, _)| network.rssi).max(),
        load,
        occupancy: Occupancy::of(load),
        needs_radar_check: channel.needs_radar_check(),
    }
}

/// Returns how much a signal disturbs, from 0 to 1.
fn strength(rssi: i32) -> f32 {
    // The range has fewer than 100 values, so f32 is exact.
    #[allow(clippy::cast_precision_loss)]
    let strength = (rssi - HARMLESS_SIGNAL) as f32 / (STRONG_SIGNAL - HARMLESS_SIGNAL) as f32;
    strength.clamp(0., 1.)
}

fn score(load: &ChannelLoad) -> f32 {
    load.load
        + if load.needs_radar_check {
            RADAR_PENALTY
        } else {
            0.
        }
}

fn advice(analysis: &BandAnalysis) -> String {
    let band = analysis.band.name();
    let Some(best) = analysis.candidates.first() else {
        return format!(
            "No channel of {} MHz is available at {band}. Choose a smaller width.",
            analysis.width.mhz()
        );
    };
    let mut sentences = Vec::new();
    match (&analysis.current, analysis.better_channel()) {
        (Some(current), None) => {
            sentences.push(format!("Stay on channel {}.", current.channel));
            sentences.push(describe(current));
            sentences.push("No other channel is clearly better.".into());
            return sentences.join(" ");
        }
        (Some(current), Some(_)) => {
            sentences.push(format!("Change to channel {}.", best.channel));
            sentences.push(describe(best));
            sentences.push(describe(current));
        }
        (None, _) => {
            sentences.push(format!("Channel {} is the best at {band}.", best.channel));
            sentences.push(describe(best));
        }
    }
    if best.needs_radar_check {
        sentences.push(
            "The access point must look for radar on this channel, so it can interrupt the \
             connection at times."
                .into(),
        );
    }
    if analysis.band == Band::Ghz2 {
        sentences.push("The channels 1, 6, and 11 do not disturb each other.".into());
    }
    sentences.join(" ")
}

fn describe(load: &ChannelLoad) -> String {
    let channel = load.channel;
    match (load.networks, load.strongest) {
        (1, Some(rssi)) => {
            format!("Channel {channel} has 1 other network, with a signal of {rssi} dBm.")
        }
        (count @ 2.., Some(rssi)) => format!(
            "Channel {channel} has {count} other networks, and the strongest signal is \
             {rssi} dBm."
        ),
        _ => format!("Channel {channel} has no other network."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wifi::Security;

    const JAPAN: &str = "JP";

    fn network(band: Band, number: u8, width: ChannelWidth, rssi: i32) -> WifiNetwork {
        WifiNetwork {
            ssid: None,
            bssid: None,
            channel: Channel::new(band, number, width),
            standard: None,
            security: Security::Wpa2,
            rssi,
            noise: None,
            is_current: false,
        }
    }

    fn current(network: WifiNetwork) -> WifiNetwork {
        WifiNetwork {
            is_current: true,
            ..network
        }
    }

    fn analyze_usual(band: Band, networks: &[WifiNetwork]) -> BandAnalysis {
        analyze(
            band,
            usual_width(band),
            networks,
            Regulation::of(Some(JAPAN)),
            &[],
        )
    }

    fn names(candidates: &[ChannelLoad]) -> Vec<String> {
        candidates
            .iter()
            .map(|load| load.channel.to_string())
            .collect()
    }

    #[test]
    fn recommends_the_free_channel_at_2_4_ghz() {
        let width = ChannelWidth::Mhz20;
        let networks = [
            current(network(Band::Ghz2, 6, width, -50)),
            network(Band::Ghz2, 6, width, -48),
            network(Band::Ghz2, 4, width, -60),
            network(Band::Ghz2, 1, width, -55),
        ];
        let analysis = analyze_usual(Band::Ghz2, &networks);
        assert_eq!(names(&analysis.candidates)[0], "11");
        assert_eq!(analysis.channels.len(), 13);
        assert_eq!(analysis.candidates[0].occupancy, Occupancy::Free);
        assert_eq!(analysis.current.as_ref().unwrap().networks, 2);
        assert_eq!(
            analysis.advice,
            "Change to channel 11. Channel 11 has no other network. \
             Channel 6 has 2 other networks, and the strongest signal is -48 dBm. \
             The channels 1, 6, and 11 do not disturb each other."
        );
    }

    #[test]
    fn avoids_radar_channels_if_another_channel_is_as_good() {
        let analysis = analyze_usual(Band::Ghz5, &[]);
        assert_eq!(
            names(&analysis.candidates),
            ["36–48", "52–64", "100–112", "116–128", "132–144"]
        );
        // A busy channel without radar is worse than a free channel with radar.
        let busy = [network(Band::Ghz5, 40, ChannelWidth::Mhz80, -50)];
        let analysis = analyze_usual(Band::Ghz5, &busy);
        assert_eq!(names(&analysis.candidates)[0], "52–64");
        assert!(analysis.advice.contains("radar"));
    }

    #[test]
    fn stays_on_a_good_channel() {
        let networks = [
            current(network(Band::Ghz5, 40, ChannelWidth::Mhz80, -50)),
            network(Band::Ghz5, 44, ChannelWidth::Mhz20, -88),
        ];
        let analysis = analyze_usual(Band::Ghz5, &networks);
        assert_eq!(analysis.better_channel(), None);
        assert!(analysis.advice.starts_with("Stay on channel 36–48."));
        assert_eq!(analysis.current.unwrap().occupancy, Occupancy::Free);
    }

    #[test]
    fn counts_wide_networks_on_all_their_parts() {
        let networks = [network(Band::Ghz5, 36, ChannelWidth::Mhz160, -50)];
        let analysis = analyze_usual(Band::Ghz5, &networks);
        let occupied: Vec<_> = analysis
            .channels
            .iter()
            .filter(|load| load.networks > 0)
            .map(|load| load.channel.number)
            .collect();
        assert_eq!(occupied, [36, 40, 44, 48, 52, 56, 60, 64]);
        assert_eq!(names(&analysis.candidates)[0], "100–112");
    }

    #[test]
    fn respects_the_country_and_this_mac() {
        let analyze = |country, width, supported: &[(Band, u8)]| {
            let regulation = Regulation::of(Some(country));
            names(&analyze(Band::Ghz6, width, &[], regulation, supported).candidates)
        };
        assert_eq!(
            analyze(JAPAN, ChannelWidth::Mhz160, &[]),
            ["1–29", "33–61", "65–93"]
        );
        assert_eq!(analyze(JAPAN, ChannelWidth::Mhz320, &[]), ["1–61"]);
        assert_eq!(analyze("US", ChannelWidth::Mhz320, &[]).len(), 3);
        assert_eq!(analyze("CN", ChannelWidth::Mhz160, &[]).len(), 0);
        let supported = [1, 5, 9, 13].map(|number| (Band::Ghz6, number));
        assert_eq!(analyze(JAPAN, ChannelWidth::Mhz80, &supported), ["1–13"]);
        assert!(analyze(JAPAN, ChannelWidth::Mhz160, &supported).is_empty());
    }

    #[test]
    fn explains_a_width_that_is_not_available() {
        let analysis = analyze(
            Band::Ghz2,
            ChannelWidth::Mhz80,
            &[],
            Regulation::of(Some("CN")),
            &[(Band::Ghz2, 1)],
        );
        assert!(analysis.candidates.is_empty());
        assert!(analysis.advice.contains("smaller width"));
        assert_eq!(analysis.better_channel(), None);
    }

    #[test]
    fn judges_the_strength_of_a_signal() {
        for (rssi, expected) in [(-100, 0.), (-92, 0.), (-72, 0.5), (-52, 1.), (-20, 1.)] {
            assert!((strength(rssi) - expected).abs() < 0.001, "{rssi}");
        }
    }
}
