//! Many devices and networks, which show the speed of the lists.

use std::{net::Ipv4Addr, time::Duration};

use vicinity_core::{
    MacAddress,
    channel::{Band, Channel, ChannelWidth},
    device::{Device, DeviceCollector, Neighbor, Observation},
    wifi::{Security, Standard, WifiNetwork},
};

/// Returns a hardware address that no manufacturer uses.
fn mac(kind: u8, index: u16) -> MacAddress {
    let [high, low] = index.to_be_bytes();
    MacAddress::new([0x02, 0x00, 0x00, kind, high, low])
}

/// Returns devices in the network for measurements of the speed, 198.18.0.0/15.
pub fn crowd_of_devices(count: u16) -> Vec<Device> {
    let mut collector = DeviceCollector::default();
    for index in 0..count {
        let [high, low] = index.to_be_bytes();
        let address = Ipv4Addr::new(198, 18, high, low).into();
        let mac = mac(1, index);
        collector.observe(Observation::Neighbor(Neighbor { address, mac }));
        collector.observe(Observation::Echo {
            address,
            latency: Duration::from_millis(4),
        });
    }
    collector.devices()
}

/// Returns networks with a weak signal.
pub fn crowd_of_networks(count: u16) -> Vec<WifiNetwork> {
    (0..count)
        .map(|index| WifiNetwork {
            ssid: Some(format!("Tower {index:04}")),
            bssid: Some(mac(2, index)),
            channel: Channel::new(Band::Ghz5, 149, ChannelWidth::Mhz20),
            standard: Some(Standard::Ax),
            security: Security::Wpa3,
            rssi: -88 - i32::from(index / 100),
            noise: Some(-93),
            is_current: false,
        })
        .collect()
}
