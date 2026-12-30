//! Finds devices through UPnP, which televisions, routers, and media servers
//! use.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

use crate::{Error, protocol::http::parse_response};

/// The address that all UPnP devices listen to.
pub const GROUP: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900));

/// The number of seconds within which the devices answer.
pub const ANSWER_SECONDS: u64 = 2;

/// Builds the request that all devices answer.
pub fn search_request() -> Vec<u8> {
    format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {GROUP}\r\nMAN: \"ssdp:discover\"\r\n\
         MX: {ANSWER_SECONDS}\r\nST: upnp:rootdevice\r\n\r\n"
    )
    .into_bytes()
}

/// Reads an answer, and returns the address of the description of the device.
pub fn parse_answer(message: &[u8]) -> Option<String> {
    parse_response(message)?
        .header("location")
        .map(String::from)
}

/// The parts of an address such as `http://192.0.2.1:80/device.xml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The address and the port of the server.
    pub server: SocketAddr,
    /// The path of the description.
    pub path: String,
}

impl Location {
    /// Reads an address without a host name. A device describes itself, so a
    /// name of another server is not valid.
    pub fn parse(text: &str) -> Option<Self> {
        const DEFAULT_PORT: u16 = 80;
        let rest = text.trim().strip_prefix("http://")?;
        let (server, path) = match rest.find('/') {
            Some(start) => rest.split_at(start),
            None => (rest, "/"),
        };
        // A line break in the path would start a new header.
        if path.contains(|character: char| character.is_control() || character == ' ') {
            return None;
        }
        let server = server.parse().ok().or_else(|| {
            let address = server.trim_start_matches('[').trim_end_matches(']');
            Some(SocketAddr::new(address.parse().ok()?, DEFAULT_PORT))
        })?;
        Some(Self {
            server,
            path: path.into(),
        })
    }
}

/// The description of a UPnP device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpnpDescription {
    /// The name for the user.
    pub name: Option<String>,
    /// The manufacturer.
    pub manufacturer: Option<String>,
    /// The model.
    pub model: Option<String>,
    /// The kind of the device, such as `MediaRenderer`.
    pub kind: Option<String>,
}

/// Reads the description of a device.
///
/// # Errors
///
/// Returns an error if the text is not a description.
pub fn parse_description(xml: &str) -> Result<UpnpDescription, Error> {
    const INVALID: Error = Error::Malformed("an invalid UPnP description");
    let document = roxmltree::Document::parse(xml.trim()).map_err(|_| INVALID)?;
    let device = document
        .descendants()
        .find(|node| node.tag_name().name() == "device")
        .ok_or(INVALID)?;
    let text = |name: &str| {
        device
            .children()
            .find(|node| node.tag_name().name() == name)
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(String::from)
    };
    let model = match (text("modelName"), text("modelNumber")) {
        (Some(name), Some(number)) if !name.contains(&number) => Some(format!("{name} {number}")),
        (name, number) => name.or(number),
    };
    Ok(UpnpDescription {
        name: text("friendlyName"),
        manufacturer: text("manufacturer"),
        model,
        // The text has the form "urn:schemas-upnp-org:device:MediaRenderer:1".
        kind: text("deviceType").and_then(|kind| kind.split(':').nth_back(1).map(String::from)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_search_request() {
        let request = String::from_utf8(search_request()).unwrap();
        assert!(request.starts_with("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\n"));
        assert!(request.ends_with("ST: upnp:rootdevice\r\n\r\n"));
    }

    #[test]
    fn reads_the_location() {
        let answer = b"HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\n\
            Location: http://192.0.2.9:49152/desc.xml\r\nST: upnp:rootdevice\r\n\r\n";
        let location = Location::parse(&parse_answer(answer).unwrap()).unwrap();
        assert_eq!(location.server.to_string(), "192.0.2.9:49152");
        assert_eq!(location.path, "/desc.xml");
        assert_eq!(parse_answer(b"HTTP/1.1 200 OK\r\n\r\n"), None);
    }

    #[test]
    fn accepts_only_addresses_of_devices() {
        let server = |text| Location::parse(text).map(|location| location.server.to_string());
        assert_eq!(server("http://192.0.2.9"), Some("192.0.2.9:80".into()));
        assert_eq!(server("http://[fe80::1]:8/x"), Some("[fe80::1]:8".into()));
        assert_eq!(server("http://[fe80::1]/x"), Some("[fe80::1]:80".into()));
        for text in [
            "https://192.0.2.9/x",
            "http://example.com/x",
            "http://192.0.2.9/a b",
            "http://192.0.2.9/a\r\nHost: b",
            "file:///etc/passwd",
        ] {
            assert_eq!(server(text), None, "{text}");
        }
    }

    #[test]
    fn reads_a_description() {
        let description = parse_description(
            r#"<?xml version="1.0"?>
            <root xmlns="urn:schemas-upnp-org:device-1-0">
              <device>
                <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
                <friendlyName> Living room </friendlyName>
                <manufacturer>Example &amp; Co</manufacturer>
                <modelName>TV 55</modelName>
                <modelNumber>2024</modelNumber>
                <serialNumber/>
              </device>
            </root>"#,
        )
        .unwrap();
        assert_eq!(description.name.as_deref(), Some("Living room"));
        assert_eq!(description.manufacturer.as_deref(), Some("Example & Co"));
        assert_eq!(description.model.as_deref(), Some("TV 55 2024"));
        assert_eq!(description.kind.as_deref(), Some("MediaRenderer"));
    }

    #[test]
    fn rejects_other_documents() {
        assert!(parse_description("<html><body>404</body></html>").is_err());
        assert!(parse_description("not a document").is_err());
        assert!(parse_description("").is_err());
    }
}
