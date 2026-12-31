//! The errors of this crate.

use std::io;

/// Explains why a function of this crate failed. The texts are for the user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// macOS blocks the access to the devices of the local network.
    #[error(
        "macOS does not let Vicinity reach the devices on your network. Turn on Vicinity in \
         System Settings > Privacy & Security > Local Network"
    )]
    LocalNetworkDenied,
    /// The interface has no IPv4 address.
    #[error("{0} is not connected to a network. Connect to a network, and try again")]
    NotConnected(String),
    /// The destination is not a device of the local network.
    #[error("The address is not part of your network. Choose a device from the list")]
    NotLocal,
    /// This Mac is not in the network of the operation any more.
    #[error(
        "The connection of this Mac changed, so Vicinity sent nothing. Look at the devices of \
         the current network, and try again"
    )]
    NetworkChanged,
    /// Another device uses the address of the selected device.
    #[error(
        "Another device uses the address of this device now, so Vicinity opens no more \
         connections. Scan the network again"
    )]
    AddressReused,
    /// The device does not answer at all.
    #[error("The device does not answer. Make sure that it is on, and scan the network again")]
    Unreachable,
    /// The device answered at first, and then left the network.
    #[error(
        "The device stopped answering during the check, so the list is not complete. Make sure \
         that the device is on, and check the ports again"
    )]
    StoppedAnswering,
    /// None of the first ports of the device answers. The value is their number.
    #[error("The device does not answer. None of the first {0} ports answered")]
    NoAnswer(usize),
    /// This Mac has no Wi-Fi interface.
    #[error("This Mac has no Wi-Fi interface")]
    NoWifi,
    /// Wi-Fi is off.
    #[error("Wi-Fi is off. Turn on Wi-Fi in the menu bar, and try again")]
    WifiOff,
    /// macOS did not return the networks nearby.
    #[error("The search for Wi-Fi networks failed ({0}). Wait for a few seconds, and try again")]
    WifiScan(String),
    /// The speed test returned no result.
    #[error(
        "The speed test failed: {0}. Make sure that this Mac reaches the Internet, and try again"
    )]
    SpeedTest(String),
    /// The user canceled the operation.
    #[error("The operation was canceled")]
    Canceled,
    /// The operating system returned an error.
    #[error("macOS reported an error: {0}")]
    Io(#[from] io::Error),
}
