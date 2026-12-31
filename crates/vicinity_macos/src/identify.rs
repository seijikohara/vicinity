//! Asks the open ports of one device which services they offer.

use std::{
    io::{self, Read, Write},
    net::{IpAddr, TcpStream},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, ring},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use vicinity_core::{
    identification::{
        Certificate, Identification, Note, accepts_requests, has_encrypted_greeting, is_complete,
        is_encrypted, read_answer, read_greeting, requires_encryption,
    },
    protocol::http,
};

use crate::{
    Control, Error,
    monitor::continuous_time,
    ports::{COMPARISON_INTERVAL, SelectedDevice, open_socket},
    web::{LARGEST_PAGE, host},
};

/// The number of ports at once. An encrypted connection costs a small device much
/// computing time.
const CONNECTIONS: usize = 4;
/// The time for a device to accept a connection to an open port.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(1);
/// The longest time until an operation notices a cancellation.
const LONGEST_WAIT: Duration = Duration::from_millis(100);
/// The start page of a web server.
const PATH: &str = "/";

/// The times for one port.
#[derive(Clone, Copy, Debug)]
struct Times {
    /// The time for the server to speak first.
    greeting: Duration,
    /// The time without more data that ends a greeting.
    pause: Duration,
    /// The time for all connections to the port.
    total: Duration,
}

const TIMES: Times = Times {
    greeting: Duration::from_millis(1_500),
    pause: Duration::from_millis(300),
    total: Duration::from_secs(5),
};

/// Asks each port which service it offers, and calls `on_result` after each one.
///
/// Call the function only after a request of the user, and only for open ports. It
/// connects to each port, and waits for a greeting. A silent port gets one web
/// request for the start page. The function connects again in two cases:
///
/// - The port requires encryption. The function repeats the request over TLS.
/// - A port that is known for TLS has none. The first connection contains only the
///   start of TLS, and the second one contains the request.
///
/// The function sends no names, no passwords, and no other requests. A port for
/// raw printing gets no request, because the printer would print the text.
///
/// # Errors
///
/// Returns an error if the address is not in the network of the interface, if
/// another device uses the address, if this Mac joins another network, or if the
/// user cancels the operation. A service without an answer is no error.
pub fn identify_services(
    device: &SelectedDevice,
    ports: &[u16],
    control: &Control,
    mut on_result: impl FnMut(u16, Identification),
) -> Result<(), Error> {
    device.compare(control)?;
    let compared_at = Mutex::new(continuous_time());
    let failure = Mutex::new(None);
    let next = AtomicUsize::new(0);
    let client = Client::new(TIMES)?;
    // Only one thread compares the device, and the others wait for the result.
    let compare = || {
        let mut compared_at = compared_at.lock().unwrap_or_else(PoisonError::into_inner);
        let mut failure = failure.lock().unwrap_or_else(PoisonError::into_inner);
        let time = continuous_time().saturating_sub(*compared_at);
        if failure.is_none() && time >= COMPARISON_INTERVAL {
            *failure = device.compare_again(control).err();
            *compared_at = continuous_time();
        }
        failure.is_none()
    };
    let (sender, receiver) = mpsc::channel();
    thread::scope(|scope| {
        for _ in 0..CONNECTIONS.min(ports.len()) {
            let sender = sender.clone();
            scope.spawn(|| {
                let sender = sender;
                while !control.is_canceled()
                    && let Some(port) = ports.get(next.fetch_add(1, Ordering::Relaxed))
                    && compare()
                {
                    let result = client.identify(device, *port, control);
                    // An interrupted answer proves nothing.
                    if !control.is_canceled() {
                        // The receiver lives until all threads end.
                        _ = sender.send((*port, result));
                    }
                }
            });
        }
        drop(sender);
        for (port, result) in receiver {
            on_result(port, result);
        }
    });
    let failure = failure.into_inner().unwrap_or_else(PoisonError::into_inner);
    match failure {
        _ if control.is_canceled() => Err(Error::Canceled),
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Speaks with one port after the other.
struct Client {
    times: Times,
    encryption: Arc<ClientConfig>,
}

/// Why an encrypted connection has no result.
enum Failure {
    /// The server does not use TLS on the port.
    Unencrypted,
    /// The server and this Mac have no common version or method.
    Incompatible,
    /// The server did not answer.
    Silent,
}

impl Client {
    fn new(times: Times) -> Result<Self, Error> {
        #[allow(
            deprecated,
            reason = "the request has no secret that needs a post-quantum method"
        )]
        let provider = Arc::new(ring::default_provider());
        let mut encryption = ClientConfig::builder_with_provider(Arc::clone(&provider))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
            .with_no_client_auth();
        encryption.resumption = Resumption::disabled();
        Ok(Self {
            times,
            encryption: Arc::new(encryption),
        })
    }

    fn identify(&self, device: &SelectedDevice, port: u16, control: &Control) -> Identification {
        let deadline = Instant::now() + self.times.total;
        let connect = || Connection::open(device, port, deadline, control);
        let request = http::request(&host(device.address, port), PATH);
        let Ok(mut connection) = connect() else {
            return Note::NoConnection.into();
        };
        let greeting = self.receive_greeting(&mut connection);
        if !greeting.is_empty() {
            return read_greeting(port, &greeting);
        }
        if !accepts_requests(port) {
            return Note::Printer.into();
        }
        if is_encrypted(port) {
            match self.ask_encrypted(connection, device.address, port, &request) {
                Ok(identification) => return identification,
                Err(Failure::Unencrypted) => {}
                Err(failure) => return failure.into(),
            }
            let Ok(second) = connect() else {
                return Note::NoConnection.into();
            };
            connection = second;
        }
        let answer = ask(&mut connection, &request);
        if !requires_encryption(&answer) {
            return read_answer(&answer);
        }
        drop(connection);
        match connect() {
            Ok(connection) => self
                .ask_encrypted(connection, device.address, port, &request)
                .unwrap_or_else(Identification::from),
            Err(_) => Note::NoConnection.into(),
        }
    }

    /// Reads what the server sends without a request.
    fn receive_greeting(&self, connection: &mut Connection<'_>) -> Vec<u8> {
        let deadline = connection.deadline;
        connection.deadline = deadline.min(Instant::now() + self.times.greeting);
        connection.pause = Some(self.times.pause);
        let greeting = receive(connection, |_| false);
        connection.deadline = deadline;
        connection.pause = None;
        greeting
    }

    fn ask_encrypted(
        &self,
        mut connection: Connection<'_>,
        address: IpAddr,
        port: u16,
        request: &[u8],
    ) -> Result<Identification, Failure> {
        // An address instead of a name is not part of the connection.
        let name = ServerName::from(address);
        let mut session = ClientConnection::new(Arc::clone(&self.encryption), name)
            .map_err(|_| Failure::Incompatible)?;
        while session.is_handshaking() {
            session
                .complete_io(&mut connection)
                .map_err(|error| Failure::of(&error))?;
        }
        let certificate = session
            .peer_certificates()
            .and_then(|chain| Certificate::read(chain.first()?));
        let mut identification = if has_encrypted_greeting(port) {
            let deadline = connection.deadline;
            connection.deadline = deadline.min(Instant::now() + self.times.greeting);
            connection.pause = Some(self.times.pause);
            let mut stream = rustls::Stream::new(&mut session, &mut connection);
            read_greeting(port, &receive(&mut stream, |_| false))
        } else {
            let mut stream = rustls::Stream::new(&mut session, &mut connection);
            read_answer(&ask(&mut stream, request))
        };
        if certificate.is_some() {
            identification.note = None;
        }
        identification.certificate = certificate;
        Ok(identification)
    }
}

impl Failure {
    fn of(error: &io::Error) -> Self {
        let error = error.get_ref().and_then(|error| error.downcast_ref());
        match error {
            Some(rustls::Error::InvalidMessage(_)) => Self::Unencrypted,
            Some(_) => Self::Incompatible,
            None => Self::Silent,
        }
    }
}

impl From<Failure> for Identification {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Unencrypted | Failure::Silent => Note::NoAnswer.into(),
            Failure::Incompatible => Note::NoEncryption.into(),
        }
    }
}

/// Sends a request, and returns the answer as far as it arrives.
fn ask(stream: &mut (impl Read + Write), request: &[u8]) -> Vec<u8> {
    let sent = stream.write_all(request).and_then(|()| stream.flush());
    if let Err(error) = sent {
        // The server can still explain why it closed the connection.
        log::info!("the service did not read the request: {error}");
    }
    receive(stream, is_complete)
}

/// Reads until the end, an error, or a complete answer. An incomplete answer also
/// identifies most services.
fn receive(stream: &mut impl Read, is_complete: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let mut answer = Vec::new();
    let mut buffer = [0; 8192];
    while let Ok(length @ 1..) = stream.read(&mut buffer) {
        answer.extend(&buffer[..length]);
        if is_complete(&answer) {
            break;
        }
    }
    answer
}

/// A connection with limits for the time and for the data.
struct Connection<'a> {
    stream: TcpStream,
    control: &'a Control,
    deadline: Instant,
    /// After the first data, the connection ends after a pause of the length.
    pause: Option<Duration>,
    received: usize,
}

impl<'a> Connection<'a> {
    fn open(
        device: &SelectedDevice,
        port: u16,
        deadline: Instant,
        control: &'a Control,
    ) -> io::Result<Self> {
        let rest = deadline.saturating_duration_since(Instant::now());
        if rest.is_zero() || control.is_canceled() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let (socket, target) = open_socket(device, port)?;
        socket.connect_timeout(&target, rest.min(CONNECTION_TIMEOUT))?;
        let stream = TcpStream::from(socket);
        stream.set_write_timeout(Some(CONNECTION_TIMEOUT))?;
        Ok(Self {
            stream,
            control,
            deadline,
            pause: None,
            received: 0,
        })
    }
}

impl Read for Connection<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        // An empty buffer returns the same result as the end of the connection.
        let most = LARGEST_PAGE.saturating_sub(self.received);
        let most = buffer.len().min(most);
        loop {
            let rest = self.deadline.saturating_duration_since(Instant::now());
            if rest.is_zero() || self.control.is_canceled() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let wait = rest.min(LONGEST_WAIT).max(Duration::from_millis(1));
            self.stream.set_read_timeout(Some(wait))?;
            match self.stream.read(&mut buffer[..most]) {
                Ok(length) => {
                    self.received += length;
                    if let Some(pause) = self.pause {
                        self.deadline = self.deadline.min(Instant::now() + pause);
                    }
                    return Ok(length);
                }
                Err(error) if is_pause(&error) => {}
                Err(error) => return Err(error),
            }
        }
    }
}

fn is_pause(error: &io::Error) -> bool {
    use io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
    matches!(error.kind(), Interrupted | TimedOut | WouldBlock)
}

impl Write for Connection<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Accepts every certificate.
///
/// Devices at home have certificates that no authority signed, and the app shows
/// their content without a judgment. Another device could answer instead of the
/// expected one, but would learn nothing: the request contains no secret.
#[derive(Debug)]
struct AnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        let algorithms = &self.0.signature_verification_algorithms;
        let mut schemes = algorithms.supported_schemes();
        // Old devices know no better methods.
        schemes.extend([
            SignatureScheme::RSA_PKCS1_SHA1,
            SignatureScheme::ECDSA_SHA1_Legacy,
        ]);
        schemes
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};

    use rcgen::{CertificateParams, DnType, KeyPair, date_time_ymd};
    use rustls::{ServerConfig, ServerConnection, pki_types::PrivatePkcs8KeyDer};
    use vicinity_core::network::Ipv6Network;

    use super::*;
    use crate::testing::loopback;

    /// Times that keep the tests short.
    const SHORT: Times = Times {
        greeting: Duration::from_millis(100),
        pause: Duration::from_millis(50),
        total: Duration::from_millis(600),
    };

    fn this_mac(address: IpAddr) -> SelectedDevice {
        let mut interface = loopback();
        interface.ipv6 = vec![Ipv6Network {
            address: Ipv6Addr::LOCALHOST,
            prefix: 128,
        }];
        SelectedDevice {
            interface,
            address,
            mac: None,
        }
    }

    fn listen() -> TcpListener {
        TcpListener::bind("127.0.0.1:0").unwrap()
    }

    /// Answers each connection with `serve`, and identifies the service.
    fn identify(
        listener: TcpListener,
        serve: impl Fn(TcpStream) + Send + 'static,
    ) -> Identification {
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                serve(stream);
            }
        });
        Client::new(SHORT).unwrap().identify(
            &this_mac(address.ip()),
            address.port(),
            &Control::default(),
        )
    }

    /// Reads one request, and checks that the request contains no more than the
    /// documentation says.
    fn read_request(stream: &mut impl Read, host: &str) -> bool {
        let mut request = [0; 1024];
        let length = stream.read(&mut request).unwrap_or(0);
        let request = String::from_utf8_lossy(&request[..length]);
        let expected = format!(
            "GET / HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Vicinity\r\nAccept: */*\r\n\
             Connection: close\r\n\r\n"
        );
        request == expected
    }

    #[test]
    fn sends_nothing_to_a_server_that_speaks_first() {
        let (sender, received) = mpsc::channel();
        let identification = identify(listen(), move |mut stream| {
            stream.write_all(b"SSH-2.0-Open").unwrap();
            stream.write_all(b"SSH_9.7\r\n").unwrap();
            let mut data = Vec::new();
            // The end of the connection can be a reset.
            _ = stream.read_to_end(&mut data);
            sender.send(data).unwrap();
        });
        assert_eq!(identification.product.as_deref(), Some("OpenSSH 9.7"));
        assert_eq!(received.recv().unwrap(), b"");
    }

    #[test]
    fn asks_a_silent_server_for_its_page() {
        for address in ["127.0.0.1:0", "[::1]:0"] {
            let listener = TcpListener::bind(address).unwrap();
            let host = listener.local_addr().unwrap().to_string();
            let identification = identify(listener, move |mut stream| {
                assert!(read_request(&mut stream, &host));
                let answer = b"HTTP/1.1 200 OK\r\nServer: nginx/1.27\r\n\r\n<title>Hall</title>";
                stream.write_all(answer).unwrap();
            });
            assert_eq!(identification.product.as_deref(), Some("nginx 1.27"));
            let title = identification.web.and_then(|web| web.title);
            assert_eq!(title.as_deref(), Some("Hall"));
        }
    }

    /// Returns a server with a certificate that no authority signed.
    fn encryption() -> Arc<ServerConfig> {
        let mut parameters = CertificateParams::new(["archive.example".to_owned()]).unwrap();
        parameters
            .distinguished_name
            .push(DnType::CommonName, "Archive");
        let signing_key = KeyPair::generate().unwrap();
        let certificate = parameters.self_signed(&signing_key).unwrap();
        let key = PrivatePkcs8KeyDer::from(signing_key.serialize_der());
        #[allow(deprecated, reason = "the app uses the same methods")]
        let provider = Arc::new(ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], key.into())
            .unwrap();
        Arc::new(config)
    }

    #[test]
    fn repeats_the_request_with_encryption_if_the_server_requires_it() {
        let listener = listen();
        let host = listener.local_addr().unwrap().to_string();
        let encryption = encryption();
        let identification = identify(listener, move |mut stream| {
            let mut session = ServerConnection::new(encryption.clone()).unwrap();
            while session.is_handshaking() {
                if session.complete_io(&mut stream).is_err() {
                    // The server explains its error with an alert.
                    _ = session.write_tls(&mut stream);
                    return;
                }
            }
            let mut stream = rustls::Stream::new(&mut session, &mut stream);
            assert!(read_request(&mut stream, &host));
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n<title>Safe</title>\n";
            stream.write_all(answer).unwrap();
            stream.flush().unwrap();
        });
        let title = identification.web.and_then(|web| web.title);
        assert_eq!(title.as_deref(), Some("Safe"));
        let certificate = identification.certificate.unwrap();
        assert_eq!(certificate.name, "Archive");
        assert_eq!(certificate.issuer, "Archive");
        assert!(certificate.is_self_signed);
    }

    #[test]
    fn reads_a_certificate_with_dates_outside_the_usual_range() {
        let read = |start, end| {
            let mut parameters = CertificateParams::new(["archive.example".to_owned()]).unwrap();
            parameters
                .distinguished_name
                .push(DnType::CommonName, "Archive");
            parameters.not_before = start;
            parameters.not_after = end;
            let signing_key = KeyPair::generate().unwrap();
            let certificate = parameters.self_signed(&signing_key).unwrap();
            let certificate = Certificate::read(certificate.der()).unwrap();
            assert_eq!(certificate.name, "Archive");
            certificate.valid_until.map(|end| end.to_string())
        };
        let start = date_time_ymd(2020, 1, 1);
        // The value for a certificate that never expires: 99991231235959Z.
        let never = date_time_ymd(9999, 12, 31) + Duration::from_secs(24 * 60 * 60 - 1);
        assert_eq!(read(start, never), None);
        let last_day = date_time_ymd(9999, 12, 30);
        let expected = Some("9999-12-30T00:00:00Z".to_owned());
        assert_eq!(read(start, last_day), expected);
        assert_eq!(read(date_time_ymd(1, 1, 1), last_day), expected);
        let past = date_time_ymd(1, 1, 2);
        let expected = Some("0001-01-02T00:00:00Z".to_owned());
        assert_eq!(read(date_time_ymd(1, 1, 1), past), expected);
    }

    #[test]
    fn asks_without_encryption_if_the_server_has_none() {
        // Another app can use some of the ports.
        let mut listeners = [8_443, 9_443, 8_006, 6_443]
            .into_iter()
            .map(|port| TcpListener::bind(("127.0.0.1", port)));
        let listener = listeners.find_map(Result::ok).unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let identification = identify(listener, move |mut stream| {
            let answer = if read_request(&mut stream, &host) {
                "HTTP/1.1 200 OK\r\nServer: plain/1\r\n\r\n<title>Plain</title>"
            } else {
                "HTTP/1.1 400 Bad Request\r\n\r\n"
            };
            stream.write_all(answer.as_bytes()).unwrap();
        });
        assert_eq!(identification.product.as_deref(), Some("plain 1"));
        assert_eq!(identification.certificate, None);
    }

    #[test]
    fn ends_an_answer_without_an_end() {
        // The server sends one byte after the other, and never closes the page.
        let start = Instant::now();
        let slow = identify(listen(), |mut stream| {
            assert!(stream.read(&mut [0; 1024]).unwrap() > 0);
            let head = b"HTTP/1.1 200 OK\r\nServer: slow/1\r\n\r\n";
            stream.write_all(head).unwrap();
            while stream.write_all(b"x").is_ok() {
                thread::sleep(Duration::from_millis(1));
            }
        });
        assert!(start.elapsed() < SHORT.total * 3);
        assert_eq!(slow.product.as_deref(), Some("slow 1"));

        let huge = identify(listen(), |mut stream| {
            assert!(stream.read(&mut [0; 1024]).unwrap() > 0);
            _ = stream.write_all(b"HTTP/1.1 200 OK\r\nServer: huge/1\r\n\r\n");
            while stream.write_all(&[b'x'; 65_536]).is_ok() {}
        });
        assert_eq!(huge.product.as_deref(), Some("huge 1"));
        assert_eq!(huge.web.map(|web| web.title), Some(None));
    }

    #[test]
    fn limits_the_data_of_one_connection() {
        let listener = listen();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            while stream.write_all(&[b'x'; 65_536]).is_ok() {}
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let control = Control::default();
        let device = this_mac(Ipv4Addr::LOCALHOST.into());
        let mut connection = Connection::open(&device, port, deadline, &control).unwrap();
        assert_eq!(receive(&mut connection, |_| false).len(), LARGEST_PAGE);
    }

    #[test]
    fn accepts_bytes_that_are_no_text() {
        let identification = identify(listen(), |mut stream| {
            stream.write_all(&[0xfe, 0x80, 0, 0x1b, 0xff]).unwrap();
        });
        assert_eq!(identification, Identification::default());
        let identification = identify(listen(), |mut stream| {
            assert!(stream.read(&mut [0; 1024]).unwrap() > 0);
            stream.write_all(&[0xfe, 0x80, 0, 0x1b, 0xff]).unwrap();
        });
        assert_eq!(identification.note, Some(Note::NoAnswer));
    }

    #[test]
    fn sends_nothing_to_a_printer() {
        // Another app can use some of the ports.
        let mut listeners = (9_100..=9_107).map(|port| TcpListener::bind(("127.0.0.1", port)));
        let listener = listeners.find_map(Result::ok).unwrap();
        let (sender, received) = mpsc::channel();
        let identification = identify(listener, move |mut stream| {
            let mut data = Vec::new();
            _ = stream.read_to_end(&mut data);
            sender.send(data).unwrap();
        });
        assert_eq!(identification.note, Some(Note::Printer));
        assert_eq!(received.recv().unwrap(), b"");
    }

    #[test]
    fn a_stop_keeps_the_earlier_results() {
        let (speaker, silent) = (listen(), listen());
        let ports = [&speaker, &silent].map(|listener| listener.local_addr().unwrap().port());
        thread::spawn(move || {
            let (mut stream, _) = speaker.accept().unwrap();
            stream.write_all(b"RFB 003.008\n").unwrap();
        });
        let control = Control::default();
        let device = this_mac(Ipv4Addr::LOCALHOST.into());
        let mut results = Vec::new();
        let mut stopped_at = None;
        let result = identify_services(&device, &ports, &control, |port, identification| {
            results.push((port, identification.product));
            control.cancel();
            stopped_at = Some(Instant::now());
        });
        assert!(matches!(result, Err(Error::Canceled)), "{result:?}");
        assert!(stopped_at.unwrap().elapsed() < Duration::from_secs(1));
        assert_eq!(results, [(ports[0], Some("VNC, protocol 3.8".into()))]);
        drop(silent);
    }

    #[test]
    fn refuses_a_device_that_took_the_address() {
        let listener = listen();
        let port = listener.local_addr().unwrap().port();
        let mut device = this_mac(Ipv4Addr::LOCALHOST.into());
        device.interface.mac = Some(vicinity_core::MacAddress::new([0, 0, 0, 0, 0, 1]));
        device.mac = Some(vicinity_core::MacAddress::new([0, 0, 0, 0, 0, 2]));
        let result = identify_services(&device, &[port], &Control::default(), |_, _| {
            panic!("the function must not connect")
        });
        assert!(matches!(result, Err(Error::AddressReused)));
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }
}
