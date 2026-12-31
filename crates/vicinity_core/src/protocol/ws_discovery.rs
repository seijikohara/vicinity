//! Finds devices through WS-Discovery, which Windows computers, printers, and
//! scanners use.
//!
//! The devices answer a `Probe` with their types and addresses. The answer to a
//! `Get` describes a device. The questions use the version of April 2005, which
//! Windows uses. The version 1.1 has other namespaces.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};

use crate::{Error, protocol::ssdp::Location, text};

/// The IPv4 address that all devices listen to.
pub const GROUP: IpAddr = IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250));
/// The IPv6 address that all devices listen to. Routers do not forward the
/// messages.
pub const GROUP_IPV6: IpAddr = IpAddr::V6(Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xc));
/// The port that all devices listen to.
pub const PORT: u16 = 3702;

/// The number of seconds to wait for the answers to a question. A device waits
/// up to half a second, so that not all devices answer at the same time.
pub const ANSWER_SECONDS: u64 = 2;

/// The type of the content of a `Get`.
pub const CONTENT_TYPE: &str = "application/soap+xml";

/// The largest answer in bytes. The specification of the devices recommends at
/// most 32,767 bytes, but a computer with many shared folders can exceed the
/// value.
pub const LARGEST_ANSWER: usize = 64 * 1024;

/// The largest number of nodes in an answer. The value limits the memory for a
/// document of many small elements.
const MOST_NODES: u32 = 4096;
/// The largest number of nodes above another one. The deepest text of a
/// description has 8 elements above it.
const DEEPEST_NODE: usize = 32;
/// The largest number of characters of a text, which the specification of the
/// devices defines.
const LONGEST_TEXT: usize = 256;

/// The namespaces and the names of the known types.
const TYPES: [(&str, &str, DeviceType); 3] = [
    (
        "http://schemas.microsoft.com/windows/pub/2005/07",
        "Computer",
        DeviceType::Computer,
    ),
    (
        "http://schemas.microsoft.com/windows/2006/08/wdp/print",
        "PrintDeviceType",
        DeviceType::Printer,
    ),
    (
        "http://schemas.microsoft.com/windows/2006/08/wdp/scan",
        "ScanDeviceType",
        DeviceType::Scanner,
    ),
];

/// The kind of a device that answers through WS-Discovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceType {
    /// A computer with Windows, or a server that shares files with Windows.
    Computer,
    /// A printer.
    Printer,
    /// A scanner.
    Scanner,
}

/// The answer of a device to a `Probe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeMatch {
    /// The name of the device for other devices, such as `urn:uuid:…`.
    pub endpoint: String,
    /// The known types of the device.
    pub types: Vec<DeviceType>,
    /// The places that offer the description of the device.
    pub locations: Vec<Location>,
}

/// The description of a device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceDescription {
    /// The known types of the device.
    pub types: Vec<DeviceType>,
    /// The name of the computer.
    pub computer_name: Option<String>,
    /// The name for the user.
    pub name: Option<String>,
    /// The manufacturer.
    pub manufacturer: Option<String>,
    /// The model.
    pub model: Option<String>,
}

/// Builds the question that all devices answer. `message_id` is a new
/// `urn:uuid:…`, because a device can ignore a repeated number.
pub fn probe(message_id: &str) -> Vec<u8> {
    let message_id = escape(message_id);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\" \
         xmlns:wsa=\"http://schemas.xmlsoap.org/ws/2004/08/addressing\" \
         xmlns:wsd=\"http://schemas.xmlsoap.org/ws/2005/04/discovery\" \
         xmlns:wsdp=\"http://schemas.xmlsoap.org/ws/2006/02/devprof\">\
         <soap:Header>\
         <wsa:To>urn:schemas-xmlsoap-org:ws:2005:04:discovery</wsa:To>\
         <wsa:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</wsa:Action>\
         <wsa:MessageID>{message_id}</wsa:MessageID>\
         </soap:Header>\
         <soap:Body><wsd:Probe><wsd:Types>wsdp:Device</wsd:Types></wsd:Probe></soap:Body>\
         </soap:Envelope>"
    )
    .into_bytes()
}

/// Builds the question for the description of the device `endpoint`.
pub fn get(endpoint: &str, message_id: &str) -> Vec<u8> {
    let (endpoint, message_id) = (escape(endpoint), escape(message_id));
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\" \
         xmlns:wsa=\"http://schemas.xmlsoap.org/ws/2004/08/addressing\">\
         <soap:Header>\
         <wsa:To>{endpoint}</wsa:To>\
         <wsa:Action>http://schemas.xmlsoap.org/ws/2004/09/transfer/Get</wsa:Action>\
         <wsa:MessageID>{message_id}</wsa:MessageID>\
         <wsa:ReplyTo><wsa:Address>\
         http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous\
         </wsa:Address></wsa:ReplyTo>\
         </soap:Header>\
         <soap:Body/>\
         </soap:Envelope>"
    )
    .into_bytes()
}

/// Replaces the characters that would add elements to a message.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Reads the answer to a `Probe`.
///
/// # Errors
///
/// Returns an error if the message is not an answer to a `Probe`.
pub fn parse_probe_matches(message: &[u8]) -> Result<Vec<ProbeMatch>, Error> {
    const INVALID: Error = Error::Malformed("an invalid answer of WS-Discovery");
    let text = String::from_utf8_lossy(message);
    let document = parse(&text).ok_or(INVALID)?;
    let matches = find(document.root(), "ProbeMatches").ok_or(INVALID)?;
    Ok(matches
        .children()
        .filter(|node| node.tag_name().name() == "ProbeMatch")
        .filter_map(|node| {
            let endpoint = find(node, "Address")?.text()?.trim();
            let addresses = child(node, "XAddrs").and_then(|node| node.text());
            Some(ProbeMatch {
                endpoint: endpoint.to_owned(),
                types: types_of(node),
                locations: addresses
                    .unwrap_or_default()
                    .split_ascii_whitespace()
                    .filter_map(Location::parse)
                    .collect(),
            })
        })
        .filter(|found| !found.endpoint.is_empty())
        .collect())
}

/// Reads the answer to a `Get`.
///
/// # Errors
///
/// Returns an error if the message does not describe a device.
pub fn parse_description(message: &[u8]) -> Result<DeviceDescription, Error> {
    const INVALID: Error = Error::Malformed("an invalid description of WS-Discovery");
    let text = String::from_utf8_lossy(message);
    let document = parse(&text).ok_or(INVALID)?;
    let metadata = find(document.root(), "Metadata").ok_or(INVALID)?;
    let host = find(metadata, "Host");
    let types = host.map(types_of).unwrap_or_default();
    if types.contains(&DeviceType::Computer) {
        // The value has the form "NAME/Domain:…", "NAME\Workgroup:…", or
        // "NAME\NotJoined". The other values describe a component of Windows, and
        // not the computer.
        let computer_name = host
            .and_then(|host| child(host, "Computer")?.text())
            .and_then(|text| clean(text.split(['/', '\\']).next()?));
        return Ok(DeviceDescription {
            types,
            computer_name,
            ..DeviceDescription::default()
        });
    }
    let value = |section: &str, name: &str| {
        let section = find(metadata, section)?;
        clean(child(section, name)?.text()?)
    };
    Ok(DeviceDescription {
        types,
        computer_name: None,
        name: value("ThisDevice", "FriendlyName"),
        manufacturer: value("ThisModel", "Manufacturer"),
        model: value("ThisModel", "ModelName").or_else(|| value("ThisModel", "ModelNumber")),
    })
}

/// Reads a document from another device. The function refuses large and deep
/// documents, and all declarations of entities.
fn parse(text: &str) -> Option<Document<'_>> {
    if text.len() > LARGEST_ANSWER {
        return None;
    }
    let options = ParsingOptions {
        // Without declarations, a document can neither expand entities nor name
        // a file.
        allow_dtd: false,
        nodes_limit: MOST_NODES,
        entity_resolver: None,
    };
    let document = Document::parse_with_options(text.trim(), options).ok()?;
    let is_deep = |node: Node<'_, '_>| node.ancestors().nth(DEEPEST_NODE).is_some();
    let has_deep_node = document.descendants().any(is_deep);
    (!has_deep_node).then_some(document)
}

/// Returns the first element with the local name `name` below `node`.
fn find<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.descendants()
        .find(|node| node.tag_name().name() == name)
}

/// Returns the first child of `node` with the local name `name`.
fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|node| node.tag_name().name() == name)
}

/// Returns the known types in the element `Types` of `node`. A type consists of
/// the prefix of a namespace and a name.
fn types_of(node: Node<'_, '_>) -> Vec<DeviceType> {
    let Some(node) = child(node, "Types") else {
        return Vec::new();
    };
    let mut types: Vec<_> = node
        .text()
        .unwrap_or_default()
        .split_ascii_whitespace()
        .filter_map(|text| {
            let (prefix, name) = match text.split_once(':') {
                Some((prefix, name)) => (Some(prefix), name),
                None => (None, text),
            };
            let namespace = node.lookup_namespace_uri(prefix)?;
            TYPES
                .iter()
                .find(|known| (known.0, known.1) == (namespace, name))
                .map(|(.., kind)| *kind)
        })
        .collect();
    types.sort_unstable();
    types.dedup();
    types
}

/// Prepares a text of another device for the window.
fn clean(text: &str) -> Option<String> {
    text::clean(text, LONGEST_TEXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "urn:uuid:29cf10da-5c41-4d55-b184-5ee15e38ce23";
    const ENDPOINT: &str = "urn:uuid:37f86d35-e6ac-4241-964f-1d9ae46fb366";

    /// Builds an envelope with the prefixes of the examples from Microsoft.
    fn envelope(body: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope"
                xmlns:wsa="http://schemas.xmlsoap.org/ws/2004/08/addressing"
                xmlns:wsd="http://schemas.xmlsoap.org/ws/2005/04/discovery"
                xmlns:wsx="http://schemas.xmlsoap.org/ws/2004/09/mex"
                xmlns:wsdp="http://schemas.xmlsoap.org/ws/2006/02/devprof"
                xmlns:pnpx="http://schemas.microsoft.com/windows/pnpx/2005/10"
                xmlns:pub="http://schemas.microsoft.com/windows/pub/2005/07"
                xmlns:print="http://schemas.microsoft.com/windows/2006/08/wdp/print"
                xmlns:scan="http://schemas.microsoft.com/windows/2006/08/wdp/scan">
            <soap:Header><wsa:RelatesTo>{ID}</wsa:RelatesTo></soap:Header>
            <soap:Body>{body}</soap:Body></soap:Envelope>"#
        )
        .into_bytes()
    }

    fn matches(types: &str, addresses: &str) -> Vec<u8> {
        envelope(&format!(
            "<wsd:ProbeMatches><wsd:ProbeMatch>
                <wsa:EndpointReference><wsa:Address>
                    {ENDPOINT}
                </wsa:Address></wsa:EndpointReference>
                <wsd:Types>{types}</wsd:Types>
                <wsd:XAddrs>{addresses}</wsd:XAddrs>
                <wsd:MetadataVersion>2</wsd:MetadataVersion>
            </wsd:ProbeMatch></wsd:ProbeMatches>"
        ))
    }

    fn metadata(device: &str, model: &str, host: &str) -> Vec<u8> {
        const DIALECT: &str = "http://schemas.xmlsoap.org/ws/2006/02/devprof";
        envelope(&format!(
            r#"<wsx:Metadata>
            <wsx:MetadataSection Dialect="{DIALECT}/ThisDevice">
                <wsdp:ThisDevice>{device}</wsdp:ThisDevice>
            </wsx:MetadataSection>
            <wsx:MetadataSection Dialect="{DIALECT}/ThisModel">
                <wsdp:ThisModel>{model}</wsdp:ThisModel>
            </wsx:MetadataSection>
            <wsx:MetadataSection Dialect="{DIALECT}/Relationship">
                <wsdp:Relationship Type="{DIALECT}/host">{host}</wsdp:Relationship>
            </wsx:MetadataSection>
            </wsx:Metadata>"#
        ))
    }

    /// Returns the texts of all elements with their local names.
    fn texts(message: &[u8]) -> Vec<(String, String)> {
        let text = std::str::from_utf8(message).unwrap();
        let document = roxmltree::Document::parse(text).unwrap();
        let elements = document.descendants().filter(roxmltree::Node::is_element);
        elements
            .filter_map(|node| Some((node.tag_name().name().into(), node.text()?.into())))
            .collect()
    }

    #[test]
    fn asks_for_all_devices() {
        let expected = [
            ("To", "urn:schemas-xmlsoap-org:ws:2005:04:discovery"),
            (
                "Action",
                "http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe",
            ),
            ("MessageID", ID),
            ("Types", "wsdp:Device"),
        ];
        let expected = expected.map(|(name, text)| (name.to_owned(), text.to_owned()));
        assert_eq!(texts(&probe(ID)), expected);
    }

    #[test]
    fn asks_one_device_for_its_description() {
        let endpoint = "urn:uuid:1</wsa:To>&<wsa:To>";
        let expected = [
            ("To", endpoint),
            (
                "Action",
                "http://schemas.xmlsoap.org/ws/2004/09/transfer/Get",
            ),
            ("MessageID", ID),
            (
                "Address",
                "http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous",
            ),
        ];
        let expected = expected.map(|(name, text)| (name.to_owned(), text.to_owned()));
        // The text of a device must not add elements to the question.
        assert_eq!(texts(&get(endpoint, ID)), expected);
    }

    #[test]
    fn reads_the_answer_of_a_computer() {
        let answer = matches(
            "wsdp:Device pub:Computer",
            "http://192.0.2.7:5357/37f86d35-e6ac-4241-964f-1d9ae46fb366/",
        );
        let found = parse_probe_matches(&answer).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].endpoint, ENDPOINT);
        assert_eq!(found[0].types, [DeviceType::Computer]);
        let location = &found[0].locations[0];
        assert_eq!(location.server.to_string(), "192.0.2.7:5357");
        assert_eq!(location.path, "/37f86d35-e6ac-4241-964f-1d9ae46fb366/");
    }

    #[test]
    fn reads_the_answer_of_a_printer_with_several_addresses() {
        let answer = matches(
            "wsdp:Device print:PrintDeviceType scan:ScanDeviceType",
            "http://192.0.2.8:80/WSD/DEVICE http://[fe80::8]:80/WSD/DEVICE
             https://192.0.2.8/WSD/DEVICE http://printer.local/WSD/DEVICE",
        );
        let found = parse_probe_matches(&answer).unwrap().remove(0);
        assert_eq!(found.types, [DeviceType::Printer, DeviceType::Scanner]);
        let servers: Vec<_> = found
            .locations
            .iter()
            .map(|location| location.server.to_string())
            .collect();
        // Only unencrypted addresses without a host name are usable.
        assert_eq!(servers, ["192.0.2.8:80", "[fe80::8]:80"]);
    }

    #[test]
    fn identifies_a_type_by_its_namespace() {
        // The prefix can have any name, and a type can have no prefix.
        let answer = r#"<e:Envelope xmlns:e="http://www.w3.org/2003/05/soap-envelope"
            xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing"><e:Body>
            <ProbeMatches xmlns="http://schemas.xmlsoap.org/ws/2005/04/discovery"><ProbeMatch>
            <a:EndpointReference><a:Address>urn:uuid:1</a:Address></a:EndpointReference>
            <Types xmlns:n1="http://schemas.microsoft.com/windows/2006/08/wdp/print"
                xmlns:n2="http://example.com/other">
                n1:PrintDeviceType n2:ScanDeviceType n3:Computer Computer</Types>
            </ProbeMatch></ProbeMatches></e:Body></e:Envelope>"#;
        let found = parse_probe_matches(answer.as_bytes()).unwrap().remove(0);
        assert_eq!(found.types, [DeviceType::Printer]);
        assert!(found.locations.is_empty());
    }

    #[test]
    fn reads_the_name_of_a_computer() {
        // The specification MS-PBSD contains the example.
        let host = |name: &str| {
            format!(
                "<wsdp:Host>
                <wsa:EndpointReference><wsa:Address>{ENDPOINT}</wsa:Address></wsa:EndpointReference>
                <wsdp:Types>pub:Computer</wsdp:Types>
                <wsdp:ServiceId>{ENDPOINT}</wsdp:ServiceId>
                <pub:Computer>{name}</pub:Computer>
                </wsdp:Host>"
            )
        };
        let read = |name: &str| {
            let device = "<wsdp:FriendlyName>Publication Service Device Host</wsdp:FriendlyName>";
            let model = "<wsdp:Manufacturer>Contoso, Ltd</wsdp:Manufacturer>
                <wsdp:ModelName>Contoso Publication Service</wsdp:ModelName>
                <pnpx:DeviceCategory>Computers</pnpx:DeviceCategory>";
            parse_description(&metadata(device, model, &host(name))).unwrap()
        };
        for name in [
            "D-HAMILTON-1/Domain:CONTOSO_DOMAIN1",
            r"D-HAMILTON-1\Workgroup:WORKGROUP",
            "D-HAMILTON-1/Workgroup:WORKGROUP",
            r"D-HAMILTON-1\NotJoined",
            "D-HAMILTON-1",
        ] {
            // The other values describe a component of Windows.
            let expected = DeviceDescription {
                types: vec![DeviceType::Computer],
                computer_name: Some("D-HAMILTON-1".into()),
                ..DeviceDescription::default()
            };
            assert_eq!(read(name), expected, "{name}");
        }
        assert_eq!(read("/Workgroup:WORKGROUP").computer_name, None);
    }

    #[test]
    fn reads_the_description_of_a_printer() {
        // The answers have the form that DPWS defines. The names are examples.
        for (manufacturer, model, name) in [
            ("EPSON", "ET-2850 Series", "EPSON ET-2850 Series"),
            ("Brother", "DCP-J526N", "Brother DCP-J526N [0080920000aa]"),
            ("Canon", "TS8530 series", "Canon TS8530 series"),
        ] {
            let device = format!(
                "<wsdp:FriendlyName xml:lang=\"en-US\">
                    {name}
                </wsdp:FriendlyName>
                <wsdp:FriendlyName xml:lang=\"ja-JP\">プリンター</wsdp:FriendlyName>
                <wsdp:FirmwareVersion>1.0</wsdp:FirmwareVersion>"
            );
            let model_text = format!(
                "<wsdp:Manufacturer>{manufacturer}</wsdp:Manufacturer>
                <wsdp:ModelName>{model}</wsdp:ModelName>
                <wsdp:ModelNumber>1</wsdp:ModelNumber>
                <pnpx:DeviceCategory>Printers Scanners</pnpx:DeviceCategory>"
            );
            let host = "<wsdp:Host><wsdp:Types>
                wsdp:Device print:PrintDeviceType scan:ScanDeviceType</wsdp:Types></wsdp:Host>
                <wsdp:Hosted><wsdp:Types>print:PrinterServiceType</wsdp:Types></wsdp:Hosted>";
            let expected = DeviceDescription {
                types: vec![DeviceType::Printer, DeviceType::Scanner],
                computer_name: None,
                name: Some(name.into()),
                manufacturer: Some(manufacturer.into()),
                model: Some(model.into()),
            };
            let answer = metadata(&device, &model_text, host);
            assert_eq!(parse_description(&answer).unwrap(), expected);
        }
    }

    #[test]
    fn uses_the_model_number_without_a_model_name() {
        let model = "<wsdp:ModelName/><wsdp:ModelNumber>M-1</wsdp:ModelNumber>";
        let description = parse_description(&metadata("", model, "")).unwrap();
        assert_eq!(description.model.as_deref(), Some("M-1"));
        assert_eq!(description.name, None);
    }

    #[test]
    fn shortens_long_texts() {
        let device = format!(
            "<wsdp:FriendlyName>a&#9;b\n{}</wsdp:FriendlyName>",
            "é".repeat(1000)
        );
        let name = parse_description(&metadata(&device, "", "")).unwrap().name;
        let name = name.unwrap();
        assert!(name.starts_with("a b é") && name.ends_with('…'));
        assert_eq!(name.chars().count(), LONGEST_TEXT);
    }

    #[test]
    fn removes_characters_that_reverse_other_texts() {
        let device = "<wsdp:FriendlyName>Office &#x202e;printer</wsdp:FriendlyName>";
        let name = parse_description(&metadata(device, "", "")).unwrap().name;
        assert_eq!(name.as_deref(), Some("Office printer"));
    }

    #[test]
    fn rejects_other_messages() {
        let parsers: [fn(&[u8]) -> bool; 2] = [
            |message| parse_probe_matches(message).is_err(),
            |message| parse_description(message).is_err(),
        ];
        let truncated = matches("wsdp:Device", "http://192.0.2.7:5357/");
        for message in [
            b"".as_slice(),
            b"not a document",
            b"\xff\xfe\x00\x01",
            b"<html><body>404</body></html>",
            &truncated[..truncated.len() / 2],
            &probe(ID),
            &envelope("<soap:Fault/>"),
        ] {
            assert!(parsers.iter().all(|fails| fails(message)));
        }
        // An answer without the name of the device is not usable.
        let nameless =
            envelope("<wsd:ProbeMatches><wsd:ProbeMatch/><wsd:ProbeMatch/></wsd:ProbeMatches>");
        assert_eq!(parse_probe_matches(&nameless).unwrap(), []);
    }

    #[test]
    fn refuses_to_expand_entities() {
        let answer = |declarations: &str, name: &str| {
            let device = format!("<wsdp:FriendlyName>{name}</wsdp:FriendlyName>");
            let text = String::from_utf8(metadata(&device, "", "")).unwrap();
            text.replacen(
                "<soap:Envelope",
                &format!("<!DOCTYPE x [{declarations}]><soap:Envelope"),
                1,
            )
        };
        let expansion = r#"<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;">"#;
        let file = r#"<!ENTITY b SYSTEM "file:///etc/hosts">"#;
        for declarations in [expansion, file] {
            assert!(parse_description(answer(declarations, "&b;").as_bytes()).is_err());
        }
        assert!(parse_description(answer("", "x").as_bytes()).is_err());
    }

    #[test]
    fn refuses_large_and_deep_documents() {
        let device = "<wsdp:FriendlyName>Printer</wsdp:FriendlyName>";
        let nested = |depth: usize| {
            let content = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
            parse_description(&metadata(&format!("{device}{content}"), "", ""))
        };
        assert!(nested(4).is_ok());
        assert!(nested(DEEPEST_NODE).is_err());
        assert!(nested(9000).is_err());

        let repeated = |count: usize| {
            parse_description(&metadata(
                &(device.to_owned() + &"<a/>".repeat(count)),
                "",
                "",
            ))
        };
        assert!(repeated(100).is_ok());
        assert!(repeated(MOST_NODES as usize).is_err());

        let long = |length: usize| {
            let comment = format!("{device}<!--{}-->", "x".repeat(length));
            parse_description(&metadata(&comment, "", ""))
        };
        assert!(long(LARGEST_ANSWER / 2).is_ok());
        assert!(long(LARGEST_ANSWER).is_err());
    }
}
