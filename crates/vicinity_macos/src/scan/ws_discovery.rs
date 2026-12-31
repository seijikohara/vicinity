//! Finds Windows computers, printers, and scanners through WS-Discovery.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    io,
    net::{IpAddr, SocketAddr},
    thread,
    time::{Duration, Instant},
};

use uuid::Uuid;
use vicinity_core::{
    device::{Neighbor, Observation},
    protocol::{
        ssdp::Location,
        ws_discovery::{self, DeviceDescription, DeviceType},
    },
};

use super::{
    DESCRIPTION_TIMEOUT, DESCRIPTIONS_AT_ONCE, MOST_DESCRIPTIONS, PASSES, POLL_INTERVAL, Report,
    Reports, Scan, report,
};
use crate::{
    Error,
    local_network::explain_send_error,
    socket::{receive, socket_address},
    web,
};

/// The largest number of descriptions for one address. A computer can contain
/// several devices, but a faulty device can invent more.
const MOST_DESCRIPTIONS_PER_ADDRESS: usize = 4;
/// The time to read all descriptions. Many devices that accept a connection and
/// send nothing must not extend the scan further.
const DESCRIPTIONS_TIME: Duration = Duration::from_secs(10);

/// The devices that answered. The key is the address and the name for other
/// devices.
type Answers = BTreeMap<(IpAddr, String), Answer>;

/// The answer of a device to the question to all devices.
#[derive(Debug)]
struct Answer {
    types: Vec<DeviceType>,
    /// The place of the description on the device itself.
    location: Option<Location>,
}

impl Scan<'_> {
    /// Asks all devices for their types, and then each device for its
    /// description. `table` returns the address table of macOS.
    ///
    /// The function reports an IPv6 device only with its hardware address, as
    /// [`Scan::ask_ipv6`] does.
    pub(super) fn ask_ws_discovery(
        &self,
        reports: &Reports,
        table: impl Fn() -> io::Result<Vec<Neighbor>>,
    ) -> Result<(), Error> {
        let (ipv4, ipv6) = thread::scope(|scope| {
            let ipv6 = scope.spawn(|| self.find_ws_devices_over_ipv6());
            let ipv4 = self.find_ws_devices(self.endpoints.ws_discovery);
            match ipv6.join() {
                Ok(ipv6) => (ipv4, ipv6),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        });
        let mut answers = ipv4?;
        let neighbors = read_table(&table, !ipv6.is_empty());
        let mac = |address: IpAddr| {
            let entry = neighbors.iter().find(|entry| entry.address == address);
            entry.map(|entry| entry.mac)
        };
        for (key, answer) in ipv6 {
            // A device with both kinds of addresses describes itself only once.
            // Another device can use the same name, for example a copy of a
            // virtual machine, so only the hardware address proves the identity.
            let is_known = mac(key.0).is_some_and(|own| {
                answers.iter().any(|((address, endpoint), known)| {
                    *endpoint == key.1 && known.location.is_some() && mac(*address) == Some(own)
                })
            });
            if !is_known {
                answers.insert(key, answer);
            }
        }
        self.report_ws_devices(answers, Instant::now() + DESCRIPTIONS_TIME, reports, table);
        Ok(())
    }

    fn find_ws_devices_over_ipv6(&self) -> Answers {
        if self.interface.ipv6.is_empty() {
            return Answers::new();
        }
        let target = self.endpoints.ws_discovery_ipv6;
        let target = socket_address(target.ip(), target.port(), self.interface.index);
        self.find_ws_devices(target).unwrap_or_else(|error| {
            // The network can block IPv6. The other methods still work.
            log::info!("WS-Discovery is not available over IPv6: {error}");
            Answers::new()
        })
    }

    /// Asks all devices that listen to `target`, and collects their answers.
    fn find_ws_devices(&self, target: SocketAddr) -> Result<Answers, Error> {
        let socket = self.group_socket(target)?;
        let mut answers = Answers::new();
        for _ in 0..PASSES {
            if !self.may_send() {
                break;
            }
            socket
                .send_to(&ws_discovery::probe(&message_id()), &target.into())
                .map_err(explain_send_error)?;
            let end = Instant::now() + Duration::from_secs(ws_discovery::ANSWER_SECONDS);
            while Instant::now() < end && !self.control.is_canceled() {
                let deadline = end.min(Instant::now() + POLL_INTERVAL);
                let Some((source, message)) = receive(&socket, deadline)? else {
                    continue;
                };
                if self.may_contact(source.ip()) {
                    self.add_answers(&mut answers, source.ip(), &message);
                }
            }
        }
        Ok(answers)
    }

    /// Returns whether the scan contacts a device that answered from `address`.
    fn may_contact(&self, address: IpAddr) -> bool {
        match address {
            IpAddr::V4(_) => self.is_in_range(address),
            IpAddr::V6(_) => self.interface.contains(address),
        }
    }

    /// Adds the devices in `message`, which came from `source`.
    fn add_answers(&self, answers: &mut Answers, source: IpAddr, message: &[u8]) {
        for found in ws_discovery::parse_probe_matches(message).unwrap_or_default() {
            let is_from_source = |(address, _): &&(IpAddr, String)| *address == source;
            let is_full = answers.len() >= MOST_DESCRIPTIONS
                || answers.keys().filter(is_from_source).count() >= MOST_DESCRIPTIONS_PER_ADDRESS;
            if let Entry::Vacant(entry) = answers.entry((source, found.endpoint))
                && !is_full
            {
                // A device describes only itself. Another address could make this
                // Mac send requests to other servers.
                let location = found
                    .locations
                    .into_iter()
                    .find(|location| location.server.ip() == source);
                entry.insert(Answer {
                    types: found.types,
                    location: location.map(|location| Location {
                        // The device can name another interface than this Mac.
                        server: socket_address(
                            source,
                            location.server.port(),
                            self.interface.index,
                        ),
                        ..location
                    }),
                });
            }
        }
    }

    /// Reads the descriptions until `deadline`, and reports all devices. A device
    /// without a description still has its types.
    fn report_ws_devices(
        &self,
        answers: Answers,
        deadline: Instant,
        reports: &Reports,
        table: impl Fn() -> io::Result<Vec<Neighbor>>,
    ) {
        let answers: Vec<_> = answers.into_iter().collect();
        for group in answers.chunks(DESCRIPTIONS_AT_ONCE) {
            let descriptions = thread::scope(|scope| {
                let threads: Vec<_> = group
                    .iter()
                    .map(|((_, endpoint), answer)| {
                        scope.spawn(move || {
                            let location = answer.location.as_ref()?;
                            let has_time = Instant::now() < deadline;
                            has_time.then(|| self.read_ws_description(endpoint, location))?
                        })
                    })
                    .collect();
                threads
                    .into_iter()
                    .map(|thread| match thread.join() {
                        Ok(description) => description.unwrap_or_default(),
                        Err(panic) => std::panic::resume_unwind(panic),
                    })
                    .collect::<Vec<_>>()
            });
            // macOS adds a device to the table before it connects to the device.
            let has_ipv6 = group.iter().any(|((address, _), _)| address.is_ipv6());
            let neighbors = read_table(&table, has_ipv6);
            for (((address, _), answer), mut description) in group.iter().zip(descriptions) {
                if address.is_ipv6() {
                    let entry = neighbors.iter().find(|entry| entry.address == *address);
                    let Some(entry) = entry else { continue };
                    report(reports, Report::Found(Observation::Neighbor(*entry)));
                }
                description.types.extend(&answer.types);
                description.types.sort_unstable();
                description.types.dedup();
                let device = Observation::WsDiscovery {
                    address: *address,
                    description,
                };
                report(reports, Report::Found(device));
            }
        }
    }

    fn read_ws_description(
        &self,
        endpoint: &str,
        location: &Location,
    ) -> Option<DeviceDescription> {
        if !self.may_send() {
            return None;
        }
        let page = web::post(
            location.server,
            self.interface.index,
            &location.path,
            ws_discovery::CONTENT_TYPE,
            &ws_discovery::get(endpoint, &message_id()),
            ws_discovery::LARGEST_ANSWER,
            DESCRIPTION_TIMEOUT,
        );
        ws_discovery::parse_description(&page.ok()?.body).ok()
    }
}

/// Reads the address table, but only if the scan `needs` the table.
fn read_table(table: impl Fn() -> io::Result<Vec<Neighbor>>, needs: bool) -> Vec<Neighbor> {
    if !needs {
        return Vec::new();
    }
    table().unwrap_or_else(|error| {
        log::info!("the address table is not available: {error}");
        Vec::new()
    })
}

/// Returns a new number for a message.
fn message_id() -> String {
    Uuid::new_v4().urn().to_string()
}

#[cfg(test)]
pub(super) mod tests {
    use std::{
        io::{Read as _, Write as _},
        net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream, UdpSocket},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
    };

    use vicinity_core::{
        MacAddress,
        network::{Interface, ScanRange},
    };

    use super::*;
    use crate::{
        Control,
        scan::{Endpoints, MESSAGES_PER_SECOND, Pacer},
        testing::{ipv6_loopback, loopback},
    };

    const ENDPOINT: &str = "urn:uuid:37f86d35-e6ac-4241-964f-1d9ae46fb366";
    const PRINTER: &str = "wsdp:Device print:PrintDeviceType";
    /// The time for the questions to all devices.
    const PROBE_TIME: Duration = Duration::from_secs(ws_discovery::ANSWER_SECONDS * PASSES as u64);
    const TOLERANCE: Duration = Duration::from_secs(1);

    fn envelope(body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope"
                xmlns:wsa="http://schemas.xmlsoap.org/ws/2004/08/addressing"
                xmlns:wsd="http://schemas.xmlsoap.org/ws/2005/04/discovery"
                xmlns:wsx="http://schemas.xmlsoap.org/ws/2004/09/mex"
                xmlns:wsdp="http://schemas.xmlsoap.org/ws/2006/02/devprof"
                xmlns:pub="http://schemas.microsoft.com/windows/pub/2005/07"
                xmlns:print="http://schemas.microsoft.com/windows/2006/08/wdp/print">
            <soap:Body>{body}</soap:Body></soap:Envelope>"#
        )
    }

    /// Builds the answer of devices with the names, types, and addresses.
    pub(in crate::scan) fn probe_matches(devices: &[(&str, &str, &str)]) -> Vec<u8> {
        let matches: String = devices
            .iter()
            .map(|(endpoint, types, addresses)| {
                format!(
                    "<wsd:ProbeMatch><wsa:EndpointReference><wsa:Address>{endpoint}</wsa:Address>\
                     </wsa:EndpointReference><wsd:Types>{types}</wsd:Types>\
                     <wsd:XAddrs>{addresses}</wsd:XAddrs></wsd:ProbeMatch>"
                )
            })
            .collect();
        envelope(&format!("<wsd:ProbeMatches>{matches}</wsd:ProbeMatches>")).into_bytes()
    }

    fn printer_metadata() -> String {
        envelope(
            "<wsx:Metadata><wsdp:ThisDevice><wsdp:FriendlyName>Office</wsdp:FriendlyName>\
             </wsdp:ThisDevice><wsdp:ThisModel><wsdp:Manufacturer>Example</wsdp:Manufacturer>\
             <wsdp:ModelName>P-100</wsdp:ModelName></wsdp:ThisModel></wsx:Metadata>",
        )
    }

    /// Counts the questions of a scan.
    type Count = Arc<AtomicUsize>;

    /// Answers each question to all devices at `address`.
    fn respond(address: &str, answer: Vec<u8>) -> (SocketAddr, Count) {
        let socket = UdpSocket::bind(address).unwrap();
        let address = socket.local_addr().unwrap();
        let count = Count::default();
        let counter = Arc::clone(&count);
        thread::spawn(move || {
            let mut identifiers = Vec::new();
            let mut buffer = [0; 2048];
            while let Ok((length, client)) = socket.recv_from(&mut buffer) {
                let question = String::from_utf8(buffer[..length].to_vec()).unwrap();
                assert!(question.contains("<wsd:Types>wsdp:Device</wsd:Types>"));
                let start = question.find("urn:uuid:").unwrap();
                let identifier = question[start..start + ENDPOINT.len()].to_owned();
                // A device can ignore a question with a known number.
                assert!(!identifiers.contains(&identifier));
                identifiers.push(identifier);
                counter.fetch_add(1, Ordering::Relaxed);
                socket.send_to(&answer, client).unwrap();
            }
        });
        (address, count)
    }

    /// Starts a server for descriptions.
    fn describe(
        address: &str,
        answer: impl Fn(&str, &mut TcpStream) -> io::Result<()> + Send + Sync + 'static,
    ) -> (SocketAddr, Count) {
        let listener = TcpListener::bind(address).unwrap();
        let address = listener.local_addr().unwrap();
        let count = Count::default();
        let counter = Arc::clone(&count);
        let answer = Arc::new(answer);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                counter.fetch_add(1, Ordering::Relaxed);
                let answer = Arc::clone(&answer);
                thread::spawn(move || {
                    let mut request = String::new();
                    let mut buffer = [0; 2048];
                    while !request.ends_with("</soap:Envelope>") {
                        let length = stream.read(&mut buffer).unwrap();
                        assert_ne!(length, 0, "{request}");
                        request.push_str(std::str::from_utf8(&buffer[..length]).unwrap());
                    }
                    // The scan can close the connection before the end.
                    _ = answer(&request, &mut stream);
                });
            }
        });
        (address, count)
    }

    fn send_page(stream: &mut TcpStream, page: &str) -> io::Result<()> {
        let length = page.len();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{page}"
        )
    }

    /// Returns the endpoints of a network in which nobody listens.
    fn silence() -> Endpoints {
        let free = |address: &str| {
            let socket = UdpSocket::bind(address).unwrap();
            socket.local_addr().unwrap()
        };
        Endpoints {
            ws_discovery: free("127.0.0.1:0"),
            ws_discovery_ipv6: free("[::1]:0"),
            ..Endpoints::default()
        }
    }

    /// Asks the devices at `endpoints`, and returns the observations.
    fn ask(
        interface: &Interface,
        first: u8,
        endpoints: Endpoints,
        control: &Control,
        table: &[Neighbor],
    ) -> Vec<Observation> {
        let address = |last| Ipv4Addr::new(127, 0, 0, last);
        let scan = Scan {
            interface,
            range: ScanRange::new(interface.ipv4[0], address(first), address(3)).unwrap(),
            control,
            endpoints,
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let (sender, receiver) = mpsc::channel();
        scan.ask_ws_discovery(&sender, || Ok(table.to_vec()))
            .unwrap();
        drop(sender);
        receiver
            .into_iter()
            .map(|report| match report {
                Report::Found(observation) => observation,
                Report::Progress(_) => panic!("an unexpected report"),
            })
            .collect()
    }

    fn ask_ipv4(ws_discovery: SocketAddr) -> Vec<Observation> {
        let endpoints = Endpoints {
            ws_discovery,
            ..silence()
        };
        ask(&loopback(), 1, endpoints, &Control::default(), &[])
    }

    /// The address of this Mac in the tests. `::1` counts as another device.
    const THIS_MAC: &str = "::9";

    fn found(address: IpAddr, description: DeviceDescription) -> Observation {
        Observation::WsDiscovery {
            address,
            description,
        }
    }

    fn only_types() -> DeviceDescription {
        DeviceDescription {
            types: vec![DeviceType::Printer],
            ..DeviceDescription::default()
        }
    }

    fn printer() -> DeviceDescription {
        DeviceDescription {
            name: Some("Office".into()),
            manufacturer: Some("Example".into()),
            model: Some("P-100".into()),
            ..only_types()
        }
    }

    #[test]
    fn asks_a_device_for_its_description() {
        let (server, requests) = describe("127.0.0.1:0", |request, stream| {
            assert!(request.starts_with("POST /WSD/DEVICE HTTP/1.1\r\nHost: 127.0.0.1:"));
            assert!(request.contains("Content-Type: application/soap+xml\r\n"));
            assert!(request.contains(&format!("<wsa:To>{ENDPOINT}</wsa:To>")));
            send_page(stream, &printer_metadata())
        });
        let address = format!("http://{server}/WSD/DEVICE");
        let answer = probe_matches(&[(ENDPOINT, PRINTER, &address)]);
        let (device, questions) = respond("127.0.0.1:0", answer);
        let expected = found(Ipv4Addr::LOCALHOST.into(), printer());
        assert_eq!(ask_ipv4(device), [expected]);
        assert_eq!(questions.load(Ordering::Relaxed), PASSES);
        // The device answered both questions, but the scan reads one description.
        assert_eq!(requests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn contacts_only_the_device_that_answered() {
        let (other, requests) = describe("[::1]:0", |_, stream| {
            send_page(stream, &printer_metadata())
        });
        let addresses = format!("http://{other}/x http://192.0.2.7:5357/x http://example.com/x");
        let answer = probe_matches(&[(ENDPOINT, PRINTER, &addresses)]);
        let (device, _) = respond("127.0.0.1:0", answer);
        // The scan still knows the types of the device.
        let expected = found(Ipv4Addr::LOCALHOST.into(), only_types());
        assert_eq!(ask_ipv4(device), [expected]);
        assert_eq!(requests.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn ignores_devices_outside_the_range() {
        let (server, requests) = describe("127.0.0.1:0", |_, stream| {
            send_page(stream, &printer_metadata())
        });
        let address = format!("http://{server}/");
        let answer = probe_matches(&[(ENDPOINT, PRINTER, &address)]);
        let endpoints = Endpoints {
            ws_discovery: respond("127.0.0.1:0", answer).0,
            ..silence()
        };
        assert_eq!(ask(&loopback(), 2, endpoints, &Control::default(), &[]), []);
        assert_eq!(requests.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_faulty_description_does_not_extend_a_scan() {
        let (server, requests) = describe("127.0.0.1:0", |request, stream| {
            let is_for = |path: &str| request.starts_with(&format!("POST {path} "));
            if is_for("/silent") {
                thread::sleep(DESCRIPTION_TIMEOUT * 2);
                Ok(())
            } else if is_for("/endless") {
                write!(stream, "HTTP/1.1 200 OK\r\n\r\n")?;
                loop {
                    stream.write_all(&[b'<'; 4096])?;
                }
            } else if is_for("/slow") {
                write!(stream, "HTTP/1.1 200 OK\r\n\r\n")?;
                loop {
                    stream.write_all(b" ")?;
                    thread::sleep(Duration::from_millis(100));
                }
            } else {
                stream.write_all(b"\0\xff\r\n\r\n")
            }
        });
        let addresses = ["silent", "endless", "slow", "invalid"]
            .map(|path| (format!("urn:{path}"), format!("http://{server}/{path}")));
        let devices = addresses
            .each_ref()
            .map(|(endpoint, address)| (endpoint.as_str(), PRINTER, address.as_str()));
        let (device, _) = respond("127.0.0.1:0", probe_matches(&devices));
        let start = Instant::now();
        let expected = found(Ipv4Addr::LOCALHOST.into(), only_types());
        assert_eq!(ask_ipv4(device), vec![expected; devices.len()]);
        assert!(start.elapsed() < PROBE_TIME + DESCRIPTION_TIMEOUT + TOLERANCE);
        assert_eq!(requests.load(Ordering::Relaxed), devices.len());
    }

    #[test]
    fn ignores_faulty_answers_to_the_question() {
        for answer in [
            b"\0\xff".to_vec(),
            b"<Envelope>".to_vec(),
            Vec::new(),
            vec![b'<'; 9000],
            envelope("").into_bytes(),
        ] {
            assert_eq!(ask_ipv4(respond("127.0.0.1:0", answer).0), []);
        }
    }

    #[test]
    fn limits_the_descriptions_of_one_address() {
        let (server, requests) = describe("127.0.0.1:0", |_, stream| {
            send_page(stream, &printer_metadata())
        });
        let address = format!("http://{server}/");
        let endpoints: Vec<_> = (0..20).map(|index| format!("urn:{index}")).collect();
        let devices: Vec<_> = endpoints
            .iter()
            .map(|endpoint| (endpoint.as_str(), PRINTER, address.as_str()))
            .collect();
        let (device, _) = respond("127.0.0.1:0", probe_matches(&devices));
        assert_eq!(ask_ipv4(device).len(), MOST_DESCRIPTIONS_PER_ADDRESS);
        let count = requests.load(Ordering::Relaxed);
        assert_eq!(count, MOST_DESCRIPTIONS_PER_ADDRESS);
    }

    #[test]
    fn reports_ipv6_devices_with_their_hardware_address() {
        let (server, requests) = describe("[::1]:0", |request, stream| {
            assert!(request.contains("Host: [::1]:"));
            send_page(stream, &printer_metadata())
        });
        let address = format!("http://{server}/");
        let answer = probe_matches(&[(ENDPOINT, PRINTER, &address)]);
        let neighbor = Neighbor {
            address: Ipv6Addr::LOCALHOST.into(),
            mac: MacAddress::new([0x00, 0x03, 0x93, 0, 0, 1]),
        };
        let run = |interface: &Interface, table: &[Neighbor]| {
            let endpoints = Endpoints {
                ws_discovery_ipv6: respond("[::1]:0", answer.clone()).0,
                ..silence()
            };
            ask(interface, 1, endpoints, &Control::default(), table)
        };
        let expected = [
            Observation::Neighbor(neighbor),
            found(neighbor.address, printer()),
        ];
        assert_eq!(run(&ipv6_loopback(THIS_MAC), &[neighbor]), expected);
        assert_eq!(requests.load(Ordering::Relaxed), 1);
        // The device could be a known device with another address.
        assert_eq!(run(&ipv6_loopback(THIS_MAC), &[]), []);
        // The scan sends nothing over IPv6 if the network has no IPv6.
        assert_eq!(run(&loopback(), &[neighbor]), []);
        assert_eq!(requests.load(Ordering::Relaxed), 2);
    }

    /// Runs a scan in which `127.0.0.1` and `::1` answer with the same name for
    /// other devices. Returns the addresses with a description, and the number of
    /// requests over IPv4 and IPv6.
    fn ask_with_one_endpoint(table: &[Neighbor]) -> (Vec<IpAddr>, [usize; 2]) {
        let answer = |_: &str, stream: &mut TcpStream| send_page(stream, &printer_metadata());
        let (ipv4, ipv4_requests) = describe("127.0.0.1:0", answer);
        let (ipv6, ipv6_requests) = describe("[::1]:0", answer);
        let addresses = format!("http://{ipv4}/ http://{ipv6}/");
        let answer = probe_matches(&[(ENDPOINT, PRINTER, &addresses)]);
        let endpoints = Endpoints {
            ws_discovery: respond("127.0.0.1:0", answer.clone()).0,
            ws_discovery_ipv6: respond("[::1]:0", answer).0,
            ..silence()
        };
        let interface = ipv6_loopback(THIS_MAC);
        let observations = ask(&interface, 1, endpoints, &Control::default(), table);
        let described = observations.into_iter().filter_map(|other| match other {
            Observation::WsDiscovery {
                address,
                description,
            } => {
                assert_eq!(description, printer());
                Some(address)
            }
            _ => None,
        });
        let requests = [ipv4_requests, ipv6_requests];
        (
            described.collect(),
            requests.map(|count| count.load(Ordering::Relaxed)),
        )
    }

    fn neighbors_with(ipv4: u8, ipv6: u8) -> [Neighbor; 2] {
        let neighbor = |address, last| Neighbor {
            address,
            mac: MacAddress::new([0x00, 0x03, 0x93, 0, 0, last]),
        };
        [
            neighbor(Ipv4Addr::LOCALHOST.into(), ipv4),
            neighbor(Ipv6Addr::LOCALHOST.into(), ipv6),
        ]
    }

    #[test]
    fn asks_a_device_with_both_kinds_of_addresses_once() {
        let (described, requests) = ask_with_one_endpoint(&neighbors_with(1, 1));
        assert_eq!(described, [IpAddr::from(Ipv4Addr::LOCALHOST)]);
        assert_eq!(requests, [1, 0]);
    }

    #[test]
    fn keeps_another_device_with_the_same_endpoint() {
        let both: [IpAddr; 2] = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
        let (described, requests) = ask_with_one_endpoint(&neighbors_with(1, 2));
        assert_eq!(described, both);
        assert_eq!(requests, [1, 1]);
        // Without a hardware address, the answers can come from two devices.
        let table = neighbors_with(1, 1);
        assert_eq!(ask_with_one_endpoint(&table[1..]).0, both);
    }

    #[test]
    fn sends_nothing_after_a_cancellation() {
        let (server, requests) = describe("127.0.0.1:0", |_, _| Ok(()));
        let address = format!("http://{server}/");
        let answer = probe_matches(&[(ENDPOINT, PRINTER, &address)]);
        let (device, questions) = respond("127.0.0.1:0", answer);
        let endpoints = Endpoints {
            ws_discovery: device,
            ..silence()
        };
        let control = Control::default();
        let start = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| ask(&loopback(), 1, endpoints, &control, &[]));
            thread::sleep(POLL_INTERVAL * 5);
            control.cancel();
        });
        assert!(start.elapsed() < TOLERANCE + POLL_INTERVAL * 5);
        assert_eq!(questions.load(Ordering::Relaxed), 1);
        assert_eq!(requests.load(Ordering::Relaxed), 0);

        ask(&loopback(), 1, endpoints, &control, &[]);
        assert_eq!(questions.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn asks_for_a_description_only_through_the_interface_of_the_scan() {
        let (server, requests) = describe("127.0.0.1:0", |_, stream| {
            send_page(stream, &printer_metadata())
        });
        let location = Location::parse(&format!("http://{server}/")).unwrap();
        let read = |index| {
            let interface = Interface {
                index,
                ..loopback()
            };
            let scan = Scan {
                interface: &interface,
                range: interface.ipv4[0].default_range(),
                control: &Control::default(),
                endpoints: silence(),
                pacer: Pacer::new(MESSAGES_PER_SECOND),
            };
            (
                scan.read_ws_description(ENDPOINT, &location).is_some(),
                requests.load(Ordering::Relaxed),
            )
        };
        assert_eq!(read(loopback().index), (true, 1));
        // No interface has the number, so macOS sends nothing.
        assert_eq!(read(u32::MAX), (false, 1));
    }

    #[test]
    fn reports_the_types_after_the_time_for_the_descriptions() {
        let (server, requests) = describe("127.0.0.1:0", |_, _| Ok(()));
        let interface = loopback();
        let scan = Scan {
            interface: &interface,
            range: interface.ipv4[0].default_range(),
            control: &Control::default(),
            endpoints: silence(),
            pacer: Pacer::new(MESSAGES_PER_SECOND),
        };
        let answer = Answer {
            types: vec![DeviceType::Printer],
            location: Location::parse(&format!("http://{server}/")),
        };
        let answers = Answers::from([((server.ip(), ENDPOINT.to_owned()), answer)]);
        let (sender, receiver) = mpsc::channel();
        scan.report_ws_devices(answers, Instant::now(), &sender, || Ok(Vec::new()));
        drop(sender);
        assert_eq!(receiver.into_iter().count(), 1);
        assert_eq!(requests.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn uses_the_addresses_of_the_specification() {
        let endpoints = Endpoints::default();
        assert_eq!(endpoints.ws_discovery.to_string(), "239.255.255.250:3702");
        assert_eq!(endpoints.ws_discovery_ipv6.to_string(), "[ff02::c]:3702");
    }
}
