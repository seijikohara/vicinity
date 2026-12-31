//! Reads small web pages.

use std::{
    io::{self, Read as _, Write as _},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs as _},
    time::{Duration, Instant},
};

use vicinity_core::{
    diagnosis::Portal,
    protocol::http::{self, PORTAL_HOST, PORTAL_PATH, Response, parse_response},
};

/// The largest answer in bytes. A device can send data without an end.
pub(crate) const LARGEST_PAGE: usize = 256 * 1024;
const PORTAL_PORT: u16 = 80;

/// Returns the address of a device for the header `Host`. The number of the
/// interface in a link-local address is not valid in a request.
pub(crate) fn host(address: IpAddr, port: u16) -> String {
    SocketAddr::new(address, port).to_string()
}

/// Requests a page. The function ends after `timeout` in any case.
pub(crate) fn fetch(
    server: SocketAddr,
    host: &str,
    path: &str,
    timeout: Duration,
) -> io::Result<Response> {
    exchange(server, &http::request(host, path), LARGEST_PAGE, timeout)
}

/// Sends `content` to a page of the device at `server`, and returns the answer.
/// The function ends after `timeout` in any case, and reads about `largest`
/// bytes.
pub(crate) fn post(
    server: SocketAddr,
    path: &str,
    content_type: &str,
    content: &[u8],
    largest: usize,
    timeout: Duration,
) -> io::Result<Response> {
    let host = host(server.ip(), server.port());
    let request = http::post_request(&host, path, content_type, content);
    exchange(server, &request, largest, timeout)
}

/// Sends a request, and reads the answer until the server closes the connection.
fn exchange(
    server: SocketAddr,
    request: &[u8],
    largest: usize,
    timeout: Duration,
) -> io::Result<Response> {
    let deadline = Instant::now() + timeout;
    let mut stream = TcpStream::connect_timeout(&server, timeout)?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(request)?;
    let mut page = Vec::new();
    let mut buffer = [0; 8192];
    while page.len() < largest {
        let rest = deadline.saturating_duration_since(Instant::now());
        if rest.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(rest))?;
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => page.extend(&buffer[..length]),
            // Some devices reset the connection after the last byte.
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => break,
            Err(error) => return Err(error),
        }
    }
    parse_response(&page).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Finds out whether the network waits for a sign-in. macOS requests the same
/// page of Apple when it joins a network.
pub(crate) fn check_portal(timeout: Duration) -> Portal {
    let Ok(mut servers) = (PORTAL_HOST, PORTAL_PORT).to_socket_addrs() else {
        return Portal::Unreachable;
    };
    servers.next().map_or(Portal::Unreachable, |server| {
        check_portal_at(server, timeout)
    })
}

fn check_portal_at(server: SocketAddr, timeout: Duration) -> Portal {
    match fetch(server, PORTAL_HOST, PORTAL_PATH, timeout) {
        Ok(response) => http::portal(&response),
        Err(_) => Portal::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    const TIMEOUT: Duration = Duration::from_millis(500);

    /// Starts a server that answers one request, and keeps the connection open
    /// if `closes` is false.
    fn start_server(answer: &'static str, closes: bool) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let length = stream.read(&mut request).unwrap();
            assert!(request[..length].starts_with(b"GET /hotspot-detect.html HTTP/1.1"));
            stream.write_all(answer.as_bytes()).unwrap();
            if !closes {
                thread::sleep(TIMEOUT * 4);
            }
        });
        address
    }

    #[test]
    fn distinguishes_an_open_network_from_a_sign_in_page() {
        let open = start_server("HTTP/1.1 200 OK\r\n\r\n<HTML>Success</HTML>", true);
        assert_eq!(check_portal_at(open, TIMEOUT), Portal::Open);
        let captive = start_server(
            "HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1/\r\n\r\n",
            true,
        );
        assert_eq!(
            check_portal_at(captive, TIMEOUT),
            Portal::Captive {
                page: Some("http://192.0.2.1/".into())
            }
        );
    }

    #[test]
    fn gives_up_after_the_timeout() {
        let server = start_server("HTTP/1.1 200 OK\r\n", false);
        let start = Instant::now();
        assert_eq!(check_portal_at(server, TIMEOUT), Portal::Unreachable);
        assert!(start.elapsed() < TIMEOUT * 3);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = listener.local_addr().unwrap();
        drop(listener);
        assert_eq!(check_portal_at(closed, TIMEOUT), Portal::Unreachable);
    }
}
