//! Estimates the kind of a device from the facts that a scan found.

use serde::{Deserialize, Serialize};

use crate::{MacAddress, device::Device, protocol::ws_discovery::DeviceType};

/// The kind of a device.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// A router or an access point.
    Router,
    /// A desktop or portable computer.
    Computer,
    /// A smartphone.
    Phone,
    /// A tablet.
    Tablet,
    /// A printer.
    Printer,
    /// A television or a box that plays on a television.
    Tv,
    /// A speaker.
    Speaker,
    /// A camera.
    Camera,
    /// A file server for a home or an office.
    Nas,
    /// A game console.
    GameConsole,
    /// A device with one purpose, such as a lamp or a sensor.
    Iot,
    /// The facts do not suggest a kind.
    #[default]
    Unknown,
}

impl DeviceKind {
    /// All kinds in the order for a menu.
    pub const ALL: [Self; 12] = [
        Self::Router,
        Self::Computer,
        Self::Phone,
        Self::Tablet,
        Self::Printer,
        Self::Tv,
        Self::Speaker,
        Self::Camera,
        Self::Nas,
        Self::GameConsole,
        Self::Iot,
        Self::Unknown,
    ];

    /// Returns the name for the user.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Router => "Router",
            Self::Computer => "Computer",
            Self::Phone => "Phone",
            Self::Tablet => "Tablet",
            Self::Printer => "Printer",
            Self::Tv => "TV",
            Self::Speaker => "Speaker",
            Self::Camera => "Camera",
            Self::Nas => "File server",
            Self::GameConsole => "Game console",
            Self::Iot => "Smart device",
            Self::Unknown => "Unknown",
        }
    }
}

/// The presumed kind of a device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Classification {
    /// The kind.
    pub kind: DeviceKind,
    /// The facts that suggest the kind, for the user to judge.
    pub reasons: Vec<String>,
}

/// How strongly a fact suggests a kind. One strong fact counts more than two
/// weaker facts.
const CERTAIN: u32 = 100;
const STRONG: u32 = 30;
const LIKELY: u32 = 10;
const WEAK: u32 = 3;

/// The start of a model that Apple uses.
const APPLE_MODELS: [(&str, DeviceKind); 14] = [
    ("MacBook", DeviceKind::Computer),
    ("Macmini", DeviceKind::Computer),
    ("MacPro", DeviceKind::Computer),
    ("iMac", DeviceKind::Computer),
    ("Mac1", DeviceKind::Computer),
    ("Mac2", DeviceKind::Computer),
    ("VirtualMac", DeviceKind::Computer),
    ("iPhone", DeviceKind::Phone),
    ("iPod", DeviceKind::Phone),
    ("iPad", DeviceKind::Tablet),
    ("AppleTV", DeviceKind::Tv),
    ("AudioAccessory", DeviceKind::Speaker),
    ("AirPort", DeviceKind::Router),
    ("TimeCapsule", DeviceKind::Router),
];

/// The services that suggest a kind.
const SERVICES: [(&str, DeviceKind, u32); 22] = [
    ("_ipp._tcp", DeviceKind::Printer, STRONG),
    ("_ipps._tcp", DeviceKind::Printer, STRONG),
    ("_printer._tcp", DeviceKind::Printer, STRONG),
    ("_pdl-datastream._tcp", DeviceKind::Printer, STRONG),
    ("_uscan._tcp", DeviceKind::Printer, LIKELY),
    ("_androidtvremote2._tcp", DeviceKind::Tv, CERTAIN),
    ("_amzn-wplay._tcp", DeviceKind::Tv, STRONG),
    ("_sonos._tcp", DeviceKind::Speaker, CERTAIN),
    ("_spotify-connect._tcp", DeviceKind::Speaker, LIKELY),
    ("_raop._tcp", DeviceKind::Speaker, WEAK),
    ("_rtsp._tcp", DeviceKind::Camera, LIKELY),
    ("_axis-video._tcp", DeviceKind::Camera, CERTAIN),
    ("_adisk._tcp", DeviceKind::Nas, STRONG),
    ("_nfs._tcp", DeviceKind::Nas, LIKELY),
    ("_nintendo._tcp", DeviceKind::GameConsole, STRONG),
    ("_hap._tcp", DeviceKind::Iot, LIKELY),
    ("_hap._udp", DeviceKind::Iot, LIKELY),
    ("_matter._tcp", DeviceKind::Iot, LIKELY),
    ("_workstation._tcp", DeviceKind::Computer, LIKELY),
    ("_rfb._tcp", DeviceKind::Computer, LIKELY),
    ("_smb._tcp", DeviceKind::Computer, WEAK),
    ("_ssh._tcp", DeviceKind::Computer, WEAK),
];

/// The services that Windows computers do not announce.
const FILE_SERVER_SERVICES: [&str; 2] = ["_adisk._tcp", "_nfs._tcp"];

/// The kind of a UPnP device that offers media files.
const MEDIA_SERVER: &str = "MediaServer";

/// The start of the manufacturer that the media library of Windows announces.
const WINDOWS_MAKER: &str = "Microsoft";

/// The kinds of UPnP devices.
const UPNP_KINDS: [(&str, DeviceKind, u32); 7] = [
    ("InternetGatewayDevice", DeviceKind::Router, STRONG),
    ("WLANAccessPointDevice", DeviceKind::Router, STRONG),
    ("MediaRenderer", DeviceKind::Tv, LIKELY),
    ("ZonePlayer", DeviceKind::Speaker, CERTAIN),
    (MEDIA_SERVER, DeviceKind::Nas, WEAK),
    ("Printer", DeviceKind::Printer, STRONG),
    ("DigitalSecurityCamera", DeviceKind::Camera, STRONG),
];

/// The words in a name or a model that suggest a kind. A word must match an
/// entire word of the text.
const WORDS: [(&str, DeviceKind); 41] = [
    ("iphone", DeviceKind::Phone),
    ("pixel", DeviceKind::Phone),
    ("galaxy", DeviceKind::Phone),
    ("android", DeviceKind::Phone),
    ("phone", DeviceKind::Phone),
    ("ipad", DeviceKind::Tablet),
    ("tablet", DeviceKind::Tablet),
    ("macbook", DeviceKind::Computer),
    ("imac", DeviceKind::Computer),
    ("desktop", DeviceKind::Computer),
    ("laptop", DeviceKind::Computer),
    ("notebook", DeviceKind::Computer),
    ("thinkpad", DeviceKind::Computer),
    ("raspberrypi", DeviceKind::Computer),
    ("printer", DeviceKind::Printer),
    ("laserjet", DeviceKind::Printer),
    ("officejet", DeviceKind::Printer),
    ("pixus", DeviceKind::Printer),
    ("tv", DeviceKind::Tv),
    ("bravia", DeviceKind::Tv),
    ("viera", DeviceKind::Tv),
    ("regza", DeviceKind::Tv),
    ("chromecast", DeviceKind::Tv),
    ("firetv", DeviceKind::Tv),
    ("roku", DeviceKind::Tv),
    ("homepod", DeviceKind::Speaker),
    ("echo", DeviceKind::Speaker),
    ("speaker", DeviceKind::Speaker),
    ("soundbar", DeviceKind::Speaker),
    ("camera", DeviceKind::Camera),
    ("cam", DeviceKind::Camera),
    ("webcam", DeviceKind::Camera),
    ("nas", DeviceKind::Nas),
    ("diskstation", DeviceKind::Nas),
    ("readynas", DeviceKind::Nas),
    ("playstation", DeviceKind::GameConsole),
    ("xbox", DeviceKind::GameConsole),
    ("ps5", DeviceKind::GameConsole),
    ("router", DeviceKind::Router),
    ("aterm", DeviceKind::Router),
    ("gateway", DeviceKind::Router),
];

/// The words in the name of a vendor that suggest a kind. Vendors with products
/// of many kinds are not in the list.
const VENDORS: [(&str, DeviceKind); 28] = [
    ("nintendo", DeviceKind::GameConsole),
    ("sony interactive", DeviceKind::GameConsole),
    ("sonos", DeviceKind::Speaker),
    ("bose", DeviceKind::Speaker),
    ("synology", DeviceKind::Nas),
    ("qnap", DeviceKind::Nas),
    ("brother industries", DeviceKind::Printer),
    ("seiko epson", DeviceKind::Printer),
    ("canon", DeviceKind::Printer),
    ("kyocera", DeviceKind::Printer),
    ("roku", DeviceKind::Tv),
    ("vizio", DeviceKind::Tv),
    ("hikvision", DeviceKind::Camera),
    ("dahua", DeviceKind::Camera),
    ("axis communications", DeviceKind::Camera),
    ("wyze", DeviceKind::Camera),
    ("espressif", DeviceKind::Iot),
    ("tuya", DeviceKind::Iot),
    ("signify", DeviceKind::Iot),
    ("philips lighting", DeviceKind::Iot),
    ("switchbot", DeviceKind::Iot),
    ("woan technology", DeviceKind::Iot),
    ("nature", DeviceKind::Iot),
    ("ubiquiti", DeviceKind::Router),
    ("aruba", DeviceKind::Router),
    ("ruckus", DeviceKind::Router),
    ("yamaha", DeviceKind::Router),
    ("raspberry pi", DeviceKind::Computer),
];

/// The reason for a device that announces the type of a Windows computer.
const WINDOWS_REASON: &str = "Announces itself as a Windows computer or a file server";

/// Estimates the kind of a device.
pub fn classify(device: &Device) -> Classification {
    let mut votes = Votes::default();
    if device.is_this_mac {
        votes.add(DeviceKind::Computer, CERTAIN, "This is your Mac".into());
    }
    if device.is_router {
        let reason = "Your traffic to the Internet passes through this device";
        votes.add(DeviceKind::Router, CERTAIN * 2, reason.into());
    }
    if let Some(model) = &device.model
        && let Some((_, kind)) = APPLE_MODELS
            .iter()
            .find(|(start, _)| model.starts_with(start))
    {
        votes.add(*kind, CERTAIN, format!("Announces the model {model}"));
    }
    for service in &device.services {
        for (_, kind, weight) in SERVICES.iter().filter(|(name, ..)| service.kind == *name) {
            let reason = format!("Offers the service “{}”", service.label());
            votes.add(*kind, *weight, reason);
        }
    }
    if let Some(upnp_kind) = &device.upnp_kind {
        for (_, kind, weight) in UPNP_KINDS.iter().filter(|(name, ..)| upnp_kind == name) {
            let reason = format!("Announces itself as {upnp_kind}");
            votes.add(*kind, *weight, reason);
        }
    }
    for (text, source) in [
        (&device.model, "model"),
        (&device.name, "name"),
        (&device.host_name, "name"),
    ] {
        let Some(text) = text else { continue };
        for (_, kind) in WORDS.iter().filter(|(word, _)| has_word(text, word)) {
            votes.add(*kind, STRONG, format!("Has the {source} “{text}”"));
        }
    }
    for (vendor, kind) in vendor_kinds(device) {
        votes.add(kind, LIKELY, format!("Made by {vendor}"));
    }
    for kind in &device.ws_discovery_types {
        let (kind, weight, reason) = match kind {
            // File servers imitate a Windows computer to appear in its list of
            // computers. The maker and the other services tell the difference.
            DeviceType::Computer
                if is_made_by_file_server_vendor(device) || offers_files(device) =>
            {
                (DeviceKind::Nas, LIKELY, WINDOWS_REASON)
            }
            DeviceType::Computer => (DeviceKind::Computer, LIKELY, WINDOWS_REASON),
            DeviceType::Printer => (DeviceKind::Printer, STRONG, "Announces itself as a printer"),
            // The app has no kind for scanners, so a scanner counts as a printer.
            DeviceType::Scanner => (DeviceKind::Printer, LIKELY, "Announces itself as a scanner"),
        };
        votes.add(kind, weight, reason.into());
    }
    if device.has_netbios {
        let reason = "Answers as a Windows computer or a file server";
        votes.add(DeviceKind::Computer, WEAK, reason.into());
    }
    if device.mac.is_some_and(MacAddress::is_private) {
        let reason = "Uses a private hardware address, as phones do";
        votes.add(DeviceKind::Phone, 1, reason.into());
    }
    votes.result()
}

/// Returns the makers of the device with the kinds that they suggest.
fn vendor_kinds(device: &Device) -> impl Iterator<Item = (&str, DeviceKind)> {
    let vendors = [&device.vendor, &device.manufacturer].into_iter().flatten();
    vendors.flat_map(|vendor| {
        let lowercase = vendor.to_lowercase();
        VENDORS
            .iter()
            .filter(move |(name, _)| lowercase.starts_with(name))
            .map(|(_, kind)| (vendor.as_str(), *kind))
    })
}

fn is_made_by_file_server_vendor(device: &Device) -> bool {
    vendor_kinds(device).any(|(_, kind)| kind == DeviceKind::Nas)
}

/// Returns whether the device offers a service that is typical for a file server.
fn offers_files(device: &Device) -> bool {
    let is_media_server = device.upnp_kind.as_deref() == Some(MEDIA_SERVER);
    // Windows itself is a media server if the user shares the media library.
    let is_windows = device
        .manufacturer
        .as_ref()
        .is_some_and(|maker| maker.starts_with(WINDOWS_MAKER));
    let mut services = device.services.iter();
    services.any(|service| FILE_SERVER_SERVICES.contains(&service.kind.as_str()))
        || (is_media_server && !is_windows)
}

/// Returns whether `text` contains `word` between characters that are not
/// letters. Digits can follow the word, for example "iPhone15".
fn has_word(text: &str, word: &str) -> bool {
    let text = text.to_lowercase();
    text.match_indices(word).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphabetic)
    })
}

#[derive(Default)]
struct Votes(Vec<(DeviceKind, u32, String)>);

impl Votes {
    fn add(&mut self, kind: DeviceKind, weight: u32, reason: String) {
        self.0.push((kind, weight, reason));
    }

    fn result(self) -> Classification {
        let total = |kind: DeviceKind| {
            self.0
                .iter()
                .filter(|(other, ..)| *other == kind)
                .map(|(_, weight, _)| weight)
                .sum::<u32>()
        };
        // The first kind of equal kinds wins, so the result does not vary.
        let kind = DeviceKind::ALL
            .into_iter()
            .rev()
            .max_by_key(|kind| total(*kind))
            .filter(|kind| total(*kind) > 0)
            .unwrap_or_default();
        let mut reasons = Vec::new();
        for (other, _, reason) in self.0 {
            if other == kind && !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        Classification { kind, reasons }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::{
        device::{DeviceCollector, Neighbor, Observation, Service},
        protocol::{
            mdns::BonjourHost,
            netbios::NodeStatus,
            ssdp::UpnpDescription,
            ws_discovery::{DeviceDescription, DeviceType},
        },
    };

    const ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 9));

    fn classify_all(observations: impl IntoIterator<Item = Observation>) -> Classification {
        let mut collector = DeviceCollector::default();
        for observation in observations {
            collector.observe(observation);
        }
        collector.devices().remove(0).classification
    }

    fn host(name: &str, model: Option<&str>, services: &[&str]) -> Observation {
        Observation::Bonjour(BonjourHost {
            host_name: name.into(),
            model: model.map(String::from),
            addresses: vec![ADDRESS],
            services: services
                .iter()
                .map(|kind| Service {
                    kind: (*kind).into(),
                    name: name.into(),
                    port: None,
                })
                .collect(),
            ..BonjourHost::default()
        })
    }

    fn mac(octets: [u8; 6]) -> Observation {
        Observation::Neighbor(Neighbor {
            address: ADDRESS,
            mac: MacAddress::new(octets),
        })
    }

    #[test]
    fn trusts_the_model_more_than_the_services() {
        let services = ["_airplay._tcp", "_raop._tcp", "_smb._tcp", "_ipp._tcp"];
        let result = classify_all([host("studio", Some("MacBookPro18,3"), &services)]);
        assert_eq!(result.kind, DeviceKind::Computer);
        assert_eq!(result.reasons[0], "Announces the model MacBookPro18,3");
        for (model, kind) in [
            ("AppleTV14,1", DeviceKind::Tv),
            ("AudioAccessory5,1", DeviceKind::Speaker),
            ("iPhone17,1", DeviceKind::Phone),
            ("iPad14,3", DeviceKind::Tablet),
            ("Mac16,1", DeviceKind::Computer),
        ] {
            let result = classify_all([host("device", Some(model), &services[..2])]);
            assert_eq!(result.kind, kind, "{model}");
        }
    }

    #[test]
    fn recognizes_devices_by_their_services() {
        for (service, kind) in [
            ("_ipp._tcp", DeviceKind::Printer),
            ("_sonos._tcp", DeviceKind::Speaker),
            ("_hap._tcp", DeviceKind::Iot),
            ("_adisk._tcp", DeviceKind::Nas),
            ("_unknown._tcp", DeviceKind::Unknown),
        ] {
            let result = classify_all([host("x", None, &[service])]);
            assert_eq!(result.kind, kind, "{service}");
            assert_eq!(result.reasons.is_empty(), kind == DeviceKind::Unknown);
        }
    }

    #[test]
    fn recognizes_devices_by_their_vendor() {
        // The IEEE assigned the prefix to Nintendo.
        let result = classify_all([mac([0x00, 0x09, 0xbf, 0, 0, 1])]);
        assert_eq!(result.kind, DeviceKind::GameConsole);
        assert!(result.reasons[0].starts_with("Made by Nintendo"));
    }

    #[test]
    fn presumes_a_phone_only_without_better_facts() {
        let private = [0x02, 0, 0, 0, 0, 1];
        assert_eq!(classify_all([mac(private)]).kind, DeviceKind::Phone);
        let result = classify_all([mac(private), host("nas-1", None, &[])]);
        assert_eq!(result.kind, DeviceKind::Nas);
    }

    #[test]
    fn combines_a_router_with_other_functions() {
        let upnp = Observation::Upnp {
            address: ADDRESS,
            description: UpnpDescription {
                kind: Some("MediaServer".into()),
                ..UpnpDescription::default()
            },
        };
        let result = classify_all([
            upnp,
            host("box", None, &["_smb._tcp", "_ipp._tcp"]),
            Observation::Router(ADDRESS),
        ]);
        assert_eq!(result.kind, DeviceKind::Router);
        assert_eq!(result.reasons.len(), 1);
    }

    fn ws_discovery(types: &[DeviceType]) -> Observation {
        Observation::WsDiscovery {
            address: ADDRESS,
            description: DeviceDescription {
                types: types.to_vec(),
                ..DeviceDescription::default()
            },
        }
    }

    #[test]
    fn recognizes_devices_by_their_types() {
        for (types, kind, reason) in [
            (
                &[DeviceType::Computer][..],
                DeviceKind::Computer,
                "Announces itself as a Windows computer or a file server",
            ),
            (
                &[DeviceType::Printer],
                DeviceKind::Printer,
                "Announces itself as a printer",
            ),
            (
                &[DeviceType::Scanner],
                DeviceKind::Printer,
                "Announces itself as a scanner",
            ),
        ] {
            let result = classify_all([ws_discovery(types)]);
            assert_eq!(result.kind, kind);
            assert_eq!(result.reasons, [reason]);
        }
        assert_eq!(classify_all([ws_discovery(&[])]), Classification::default());
    }

    #[test]
    fn recognizes_a_computer_that_also_plays_media() {
        let upnp = Observation::Upnp {
            address: ADDRESS,
            description: UpnpDescription {
                kind: Some("MediaRenderer".into()),
                ..UpnpDescription::default()
            },
        };
        assert_eq!(classify_all([upnp.clone()]).kind, DeviceKind::Tv);
        let result = classify_all([upnp, ws_discovery(&[DeviceType::Computer])]);
        assert_eq!(result.kind, DeviceKind::Computer);
    }

    #[test]
    fn recognizes_a_file_server_that_imitates_windows() {
        // The IEEE assigned the prefix to Synology.
        let result = classify_all([
            mac([0x00, 0x11, 0x32, 0, 0, 1]),
            host("storage", None, &["_smb._tcp"]),
            ws_discovery(&[DeviceType::Computer]),
        ]);
        assert_eq!(result.kind, DeviceKind::Nas);
        assert_eq!(result.reasons.len(), 2);
    }

    fn media_server(manufacturer: Option<&str>) -> Observation {
        Observation::Upnp {
            address: ADDRESS,
            description: UpnpDescription {
                manufacturer: manufacturer.map(String::from),
                kind: Some("MediaServer".into()),
                ..UpnpDescription::default()
            },
        }
    }

    fn netbios() -> Observation {
        Observation::NetBios {
            address: ADDRESS,
            status: NodeStatus {
                name: "STORAGE".into(),
                group: None,
                mac: None,
                is_file_server: true,
            },
        }
    }

    #[test]
    fn recognizes_a_file_server_of_another_maker() {
        let computer = ws_discovery(&[DeviceType::Computer]);
        for server in [
            host("storage", None, &["_smb._tcp", "_nfs._tcp"]),
            host("storage", None, &["_smb._tcp", "_adisk._tcp"]),
            media_server(Some("Example")),
            media_server(None),
        ] {
            let result = classify_all([server.clone(), netbios(), computer.clone()]);
            assert_eq!(result.kind, DeviceKind::Nas, "{server:?}");
            assert!(result.reasons.iter().any(|reason| reason == WINDOWS_REASON));
        }
        // A shared folder alone does not make a file server.
        let shared = host("studio", None, &["_smb._tcp"]);
        let result = classify_all([shared, netbios(), computer]);
        assert_eq!(result.kind, DeviceKind::Computer);
    }

    #[test]
    fn recognizes_a_windows_computer_that_shares_its_media() {
        let result = classify_all([
            media_server(Some("Microsoft Corporation")),
            netbios(),
            ws_discovery(&[DeviceType::Computer]),
        ]);
        assert_eq!(result.kind, DeviceKind::Computer);
    }

    #[test]
    fn matches_entire_words() {
        assert!(has_word("Living-Room TV", "tv"));
        assert!(has_word("Annas iPhone15", "iphone"));
        assert!(!has_word("Annas-Laptop", "nas"));
        assert!(!has_word("campus", "cam"));
        assert!(!has_word("mytv", "tv"));
    }
}
