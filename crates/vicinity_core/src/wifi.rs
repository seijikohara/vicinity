//! The Wi-Fi connection of this Mac and the networks around it.

use crate::{MacAddress, channel::Channel};

/// The generation of a Wi-Fi connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Standard {
    /// 802.11b.
    B,
    /// 802.11a.
    A,
    /// 802.11g.
    G,
    /// 802.11n.
    N,
    /// 802.11ac.
    Ac,
    /// 802.11ax.
    Ax,
    /// 802.11be.
    Be,
}

impl Standard {
    /// Returns the name for the user, such as `Wi-Fi 6 (802.11ax)`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::B => "802.11b",
            Self::A => "802.11a",
            Self::G => "802.11g",
            Self::N => "Wi-Fi 4 (802.11n)",
            Self::Ac => "Wi-Fi 5 (802.11ac)",
            Self::Ax => "Wi-Fi 6 (802.11ax)",
            Self::Be => "Wi-Fi 7 (802.11be)",
        }
    }
}

/// How a network protects its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Security {
    /// The network does not encrypt the data.
    Open,
    /// The network encrypts the data without a password.
    EnhancedOpen,
    /// WEP, which is easy to break.
    Wep,
    /// WPA, which is outdated.
    Wpa,
    /// WPA2 with a password.
    Wpa2,
    /// WPA2 and WPA3 with a password.
    Wpa2Wpa3,
    /// WPA3 with a password.
    Wpa3,
    /// WPA, WPA2, or WPA3 with an account for each user.
    Enterprise,
    /// macOS does not know the protection.
    Unknown,
}

impl Security {
    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Open => "None",
            Self::EnhancedOpen => "Enhanced Open",
            Self::Wep => "WEP",
            Self::Wpa => "WPA",
            Self::Wpa2 => "WPA2",
            Self::Wpa2Wpa3 => "WPA2/WPA3",
            Self::Wpa3 => "WPA3",
            Self::Enterprise => "Enterprise",
            Self::Unknown => "Unknown",
        }
    }

    /// Returns why the protection is not sufficient.
    pub const fn weakness(self) -> Option<&'static str> {
        match self {
            Self::Open => Some("Everyone nearby can read data that apps do not encrypt."),
            Self::Wep => Some("Everyone nearby can break WEP within minutes."),
            Self::Wpa => Some("WPA is outdated. Set the access point to WPA2 or WPA3."),
            _ => None,
        }
    }
}

/// The Wi-Fi connection of this Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct WifiConnection {
    /// The name of the network. `None` without permission to use the location.
    pub ssid: Option<String>,
    /// The hardware address of the access point. `None` without permission to
    /// use the location.
    pub bssid: Option<MacAddress>,
    /// The channel.
    pub channel: Option<Channel>,
    /// The generation.
    pub standard: Option<Standard>,
    /// The protection.
    pub security: Security,
    /// The received signal strength in dBm.
    pub rssi: i32,
    /// The noise in dBm.
    pub noise: Option<i32>,
    /// The transmit rate in Mbit/s.
    pub rate: Option<f64>,
}

/// A Wi-Fi network near this Mac. Each access point and each band is a separate
/// network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    /// The name. `None` for a hidden network, or if macOS hides the name.
    pub ssid: Option<String>,
    /// The hardware address of the access point. `None` without permission to
    /// use the location.
    pub bssid: Option<MacAddress>,
    /// The channel.
    pub channel: Channel,
    /// The latest generation that the network supports.
    pub standard: Option<Standard>,
    /// The protection.
    pub security: Security,
    /// The received signal strength in dBm.
    pub rssi: i32,
    /// The noise in dBm.
    pub noise: Option<i32>,
    /// Whether this Mac uses the network.
    pub is_current: bool,
}

/// The quality of a received signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SignalQuality {
    /// The connection breaks at times.
    Poor,
    /// Web pages work. Video and calls can stop.
    Fair,
    /// Video and calls work.
    Good,
    /// The connection reaches its full speed.
    Excellent,
}

impl SignalQuality {
    /// Judges a signal strength in dBm.
    pub const fn of(rssi: i32) -> Self {
        match rssi {
            -55.. => Self::Excellent,
            -67..-55 => Self::Good,
            -78..-67 => Self::Fair,
            _ => Self::Poor,
        }
    }

    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Poor => "Poor",
            Self::Fair => "Fair",
            Self::Good => "Good",
            Self::Excellent => "Excellent",
        }
    }
}

/// Marks the network that this Mac uses.
///
/// Without the address of the access point, the network with the same channel
/// and the most similar signal is the current network.
pub fn mark_current(networks: &mut [WifiNetwork], connection: &WifiConnection) {
    /// The signal changes by a few decibels between two measurements.
    const LARGEST_DIFFERENCE: u32 = 12;

    for network in &mut *networks {
        network.is_current = connection.bssid.is_some() && network.bssid == connection.bssid;
    }
    let Some(channel) = connection.channel else {
        return;
    };
    if networks.iter().any(|network| network.is_current) {
        return;
    }
    let difference = |network: &WifiNetwork| network.rssi.abs_diff(connection.rssi);
    let similar = networks
        .iter_mut()
        .filter(|network| network.bssid.is_none())
        .filter(|network| {
            (network.channel.band, network.channel.number) == (channel.band, channel.number)
        })
        .filter(|network| difference(network) <= LARGEST_DIFFERENCE)
        .min_by_key(|network| {
            let has_same_width = network.channel.width == channel.width;
            (!has_same_width, difference(network))
        });
    if let Some(network) = similar {
        network.is_current = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::{Band, ChannelWidth};

    fn network(number: u8, rssi: i32, bssid: Option<u8>) -> WifiNetwork {
        WifiNetwork {
            ssid: None,
            bssid: bssid.map(|last| MacAddress::new([0, 0, 0, 0, 0, last])),
            channel: Channel::new(Band::Ghz5, number, ChannelWidth::Mhz80),
            standard: None,
            security: Security::Wpa3,
            rssi,
            noise: None,
            is_current: false,
        }
    }

    fn current(mut networks: Vec<WifiNetwork>, connected: &WifiNetwork) -> Vec<usize> {
        let connection = WifiConnection {
            ssid: None,
            bssid: connected.bssid,
            channel: Some(connected.channel),
            standard: None,
            security: Security::Wpa3,
            rssi: connected.rssi,
            noise: None,
            rate: None,
        };
        mark_current(&mut networks, &connection);
        (0..networks.len())
            .filter(|index| networks[*index].is_current)
            .collect()
    }

    #[test]
    fn finds_the_current_network_by_its_address() {
        let networks = vec![network(36, -40, Some(1)), network(36, -60, Some(2))];
        assert_eq!(current(networks, &network(36, -41, Some(2))), [1]);
    }

    #[test]
    fn finds_the_current_network_by_its_signal() {
        let networks = vec![
            network(36, -80, None),
            network(36, -44, None),
            network(44, -41, None),
        ];
        let connected = network(36, -41, None);
        assert_eq!(current(networks.clone(), &connected), [1]);
        assert!(current(networks[..1].to_vec(), &connected).is_empty());
    }

    #[test]
    fn judges_the_signal() {
        for (rssi, quality) in [
            (-30, SignalQuality::Excellent),
            (-55, SignalQuality::Excellent),
            (-56, SignalQuality::Good),
            (-67, SignalQuality::Good),
            (-68, SignalQuality::Fair),
            (-78, SignalQuality::Fair),
            (-79, SignalQuality::Poor),
        ] {
            assert_eq!(SignalQuality::of(rssi), quality, "{rssi}");
        }
    }
}
