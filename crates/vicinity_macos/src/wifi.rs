//! Reads the Wi-Fi connection and the networks nearby.
//!
//! Without permission to use the location, macOS omits the names and the
//! addresses of the networks. See [`crate::location`].
//!
//! CoreWLAN returns autoreleased objects. Each public function drains its own
//! pool, because the threads of this crate have no run loop that does so.

use objc2::rc::{Retained, autoreleasepool};
use objc2_core_wlan::{
    CWChannel, CWChannelBand, CWChannelWidth, CWInterface, CWNetwork, CWPHYMode, CWSecurity,
    CWWiFiClient,
};
use objc2_foundation::{NSLocale, NSString};
use vicinity_core::{
    beacon::refine_channel,
    channel::{Band, Channel, ChannelWidth},
    wifi::{Security, Standard, WifiConnection, WifiNetwork, mark_current},
};

use crate::Error;

/// The state of the Wi-Fi interface.
#[derive(Clone, Debug, PartialEq)]
pub enum WifiState {
    /// This Mac has no Wi-Fi interface.
    Missing,
    /// Wi-Fi is off.
    Off,
    /// Wi-Fi is on, but not connected.
    NotConnected,
    /// This Mac uses a Wi-Fi network.
    Connected(WifiConnection),
}

/// Returns the state of the Wi-Fi interface. The call takes a few milliseconds.
pub fn state() -> WifiState {
    autoreleasepool(|_| read_state())
}

fn read_state() -> WifiState {
    let Some(interface) = interface() else {
        return WifiState::Missing;
    };
    // SAFETY: The methods have no requirements.
    unsafe {
        if !interface.powerOn() {
            return WifiState::Off;
        }
        let rssi = interface.rssiValue();
        // The interface reports no signal without a connection.
        if rssi == 0 {
            return WifiState::NotConnected;
        }
        let rate = interface.transmitRate();
        WifiState::Connected(WifiConnection {
            ssid: interface.ssid().map(|ssid| ssid.to_string()),
            bssid: interface.bssid().and_then(|bssid| parse(&bssid)),
            channel: interface
                .wlanChannel()
                .and_then(|channel| convert(&channel)),
            standard: standard(interface.activePHYMode()),
            security: security(interface.security()),
            rssi: decibels(rssi),
            noise: noise(interface.noiseMeasurement()),
            rate: (rate > 0.).then_some(rate),
        })
    }
}

/// Searches for the networks nearby. The strongest is the first.
///
/// The search takes about 5 seconds. During the search, the connection of this
/// Mac is slower. Do not search more often than every 15 seconds.
///
/// # Errors
///
/// Returns an error if this Mac has no Wi-Fi, if Wi-Fi is off, or if macOS
/// refuses the search. macOS refuses a search while another search runs.
pub fn scan() -> Result<Vec<WifiNetwork>, Error> {
    autoreleasepool(|_| find_networks())
}

fn find_networks() -> Result<Vec<WifiNetwork>, Error> {
    let interface = interface().ok_or(Error::NoWifi)?;
    // SAFETY: The methods have no requirements.
    let networks = unsafe {
        if !interface.powerOn() {
            return Err(Error::WifiOff);
        }
        interface
            .scanForNetworksWithName_error(None)
            .map_err(|error| Error::WifiScan(error.localizedDescription().to_string()))?
    };
    let mut networks: Vec<_> = networks
        .iter()
        .filter_map(|network| convert_network(&network))
        .collect();
    networks.sort_by_key(|network| (std::cmp::Reverse(network.rssi), network.channel.number));
    if let WifiState::Connected(connection) = read_state() {
        mark_current(&mut networks, &connection);
    }
    Ok(networks)
}

/// Returns the 20 MHz channels that this Mac supports in the current country.
pub fn supported_channels() -> Vec<(Band, u8)> {
    autoreleasepool(|_| read_channels())
}

fn read_channels() -> Vec<(Band, u8)> {
    // SAFETY: The method has no requirements.
    let channels = interface().and_then(|interface| unsafe { interface.supportedWLANChannels() });
    let mut channels: Vec<_> = channels
        .iter()
        .flat_map(|channels| channels.iter())
        .filter_map(|channel| convert(&channel))
        .map(|channel| (channel.band, channel.number))
        .collect();
    channels.sort_unstable();
    channels.dedup();
    channels
}

/// Returns the code of the country, such as `JP`. The access point announces the
/// country. Without permission to use the location, the function returns the
/// region of the user from System Settings.
pub fn country() -> Option<String> {
    autoreleasepool(|_| read_country())
}

fn read_country() -> Option<String> {
    // SAFETY: The method has no requirements.
    let announced = interface().and_then(|interface| unsafe { interface.countryCode() });
    let country = announced.or_else(|| NSLocale::currentLocale().regionCode())?;
    // An access point can add a third character for indoor or outdoor use.
    let country: String = country.to_string().chars().take(2).collect();
    (country.len() == 2).then_some(country)
}

fn interface() -> Option<Retained<CWInterface>> {
    // SAFETY: The methods have no requirements.
    unsafe { CWWiFiClient::sharedWiFiClient().interface() }
}

fn parse(bssid: &NSString) -> Option<vicinity_core::MacAddress> {
    bssid.to_string().parse().ok()
}

fn convert_network(network: &CWNetwork) -> Option<WifiNetwork> {
    // SAFETY: The methods have no requirements.
    unsafe {
        let mut channel = convert(&*network.wlanChannel()?)?;
        if let Some(elements) = network.informationElementData() {
            channel = refine_channel(channel, &elements.to_vec());
        }
        let ssid = network.ssid().map(|ssid| ssid.to_string());
        Some(WifiNetwork {
            ssid: ssid.filter(|ssid| !ssid.is_empty()),
            bssid: network.bssid().and_then(|bssid| parse(&bssid)),
            channel,
            standard: NETWORK_STANDARDS
                .into_iter()
                .find(|mode| network.supportsPHYMode(*mode))
                .and_then(standard),
            security: NETWORK_SECURITIES
                .into_iter()
                .find(|kind| network.supportsSecurity(*kind))
                .map_or(Security::Unknown, security),
            rssi: decibels(network.rssiValue()),
            noise: noise(network.noiseMeasurement()),
            is_current: false,
        })
    }
}

/// `kCWPHYMode11be` from `CoreWLANTypes.h`. The bindings do not have the value.
const MODE_11BE: CWPHYMode = CWPHYMode(7);

/// The generations from the latest to the oldest.
const NETWORK_STANDARDS: [CWPHYMode; 7] = [
    MODE_11BE,
    CWPHYMode::Mode11ax,
    CWPHYMode::Mode11ac,
    CWPHYMode::Mode11n,
    CWPHYMode::Mode11g,
    CWPHYMode::Mode11a,
    CWPHYMode::Mode11b,
];

/// The protections in the order of the questions. A network that supports two
/// kinds matches the combined kind first.
const NETWORK_SECURITIES: [CWSecurity; 15] = [
    CWSecurity::WPA3Transition,
    CWSecurity::WPA3Personal,
    CWSecurity::WPA2Personal,
    CWSecurity::WPAPersonalMixed,
    CWSecurity::WPAPersonal,
    CWSecurity::Personal,
    CWSecurity::WPA3Enterprise,
    CWSecurity::WPA2Enterprise,
    CWSecurity::WPAEnterpriseMixed,
    CWSecurity::WPAEnterprise,
    CWSecurity::Enterprise,
    CWSecurity::OWE,
    CWSecurity::OWETransition,
    CWSecurity::WEP,
    CWSecurity::None,
];

fn convert(channel: &CWChannel) -> Option<Channel> {
    // SAFETY: The methods have no requirements.
    let (band, number, width) = unsafe {
        (
            channel.channelBand(),
            channel.channelNumber(),
            channel.channelWidth(),
        )
    };
    let band = match band {
        CWChannelBand::Band2GHz => Band::Ghz2,
        CWChannelBand::Band5GHz => Band::Ghz5,
        CWChannelBand::Band6GHz => Band::Ghz6,
        _ => return None,
    };
    let width = match width {
        CWChannelWidth::Width40MHz => ChannelWidth::Mhz40,
        CWChannelWidth::Width80MHz => ChannelWidth::Mhz80,
        CWChannelWidth::Width160MHz => ChannelWidth::Mhz160,
        _ => ChannelWidth::Mhz20,
    };
    Some(Channel::new(band, u8::try_from(number).ok()?, width))
}

fn standard(mode: CWPHYMode) -> Option<Standard> {
    Some(match mode {
        CWPHYMode::Mode11a => Standard::A,
        CWPHYMode::Mode11b => Standard::B,
        CWPHYMode::Mode11g => Standard::G,
        CWPHYMode::Mode11n => Standard::N,
        CWPHYMode::Mode11ac => Standard::Ac,
        CWPHYMode::Mode11ax => Standard::Ax,
        MODE_11BE => Standard::Be,
        _ => return None,
    })
}

fn security(security: CWSecurity) -> Security {
    match security {
        CWSecurity::None => Security::Open,
        CWSecurity::OWE | CWSecurity::OWETransition => Security::EnhancedOpen,
        CWSecurity::WEP | CWSecurity::DynamicWEP => Security::Wep,
        CWSecurity::WPAPersonal => Security::Wpa,
        CWSecurity::WPAPersonalMixed | CWSecurity::WPA2Personal | CWSecurity::Personal => {
            Security::Wpa2
        }
        CWSecurity::WPA3Transition => Security::Wpa2Wpa3,
        CWSecurity::WPA3Personal => Security::Wpa3,
        CWSecurity::WPAEnterprise
        | CWSecurity::WPAEnterpriseMixed
        | CWSecurity::WPA2Enterprise
        | CWSecurity::WPA3Enterprise
        | CWSecurity::Enterprise => Security::Enterprise,
        _ => Security::Unknown,
    }
}

/// macOS returns zero if the noise is unknown.
fn noise(value: isize) -> Option<i32> {
    Some(decibels(value)).filter(|noise| *noise < 0)
}

fn decibels(value: isize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_state_of_this_mac() {
        // A build server has no Wi-Fi, so the test only checks the values.
        if let WifiState::Connected(connection) = state() {
            assert!((-120..0).contains(&connection.rssi));
            assert!(connection.channel.is_some());
            assert!(connection.noise.is_none_or(|noise| noise < 0));
        }
        let channels = supported_channels();
        assert!(channels.is_sorted());
        for (band, number) in channels {
            assert!(band.frequency(number) > 2400);
        }
        assert!(country().is_none_or(|country| country.len() == 2));
    }

    #[test]
    fn omits_an_unknown_noise() {
        assert_eq!(noise(0), None);
        assert_eq!(noise(-92), Some(-92));
    }

    #[test]
    fn names_the_protections() {
        assert_eq!(security(CWSecurity::None), Security::Open);
        assert_eq!(security(CWSecurity::WPA3Transition), Security::Wpa2Wpa3);
        assert_eq!(security(CWSecurity::Unknown), Security::Unknown);
        // Each kind that a network can support has a name.
        for kind in NETWORK_SECURITIES {
            assert_ne!(security(kind), Security::Unknown);
        }
        for mode in NETWORK_STANDARDS {
            assert!(standard(mode).is_some());
        }
    }
}
