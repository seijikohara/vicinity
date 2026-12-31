//! The errors of this crate.

/// Explains why a value of the user or of the network is not usable.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The text is not a MAC address.
    #[error("“{0}” is not a MAC address. Enter six pairs of digits, such as 00:1a:2b:3c:4d:5e")]
    InvalidMacAddress(String),
    /// The length of a network prefix is too large for the kind of the address.
    #[error("/{0} is not the size of a network")]
    InvalidPrefix(u8),
    /// The range contains addresses outside the network.
    #[error("The range is not part of your network. Choose addresses inside {0}")]
    OutsideNetwork(String),
    /// The last address comes before the first.
    #[error("The range is empty. Enter a last address that comes after the first address")]
    EmptyRange,
    /// The range contains too many addresses.
    #[error("The range contains {count} addresses. Choose {limit} addresses or fewer")]
    RangeTooLarge {
        /// The number of addresses in the range.
        count: u32,
        /// The largest permitted number.
        limit: u32,
    },
    /// Another device sent something that does not follow the protocol.
    #[error("A device sent an answer that Vicinity does not understand ({0})")]
    Malformed(&'static str),
    /// The speed test of macOS ended with an error.
    #[error("the test reported the error {domain} {code}")]
    SpeedTest {
        /// The part of macOS that failed.
        domain: String,
        /// The number of the error.
        code: String,
    },
    /// The speed test of macOS returned no speed.
    #[error("the test returned no speed")]
    NoSpeed,
}
