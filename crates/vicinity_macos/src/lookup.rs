//! Asks name servers.

use std::{
    io,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket};
use vicinity_core::protocol::dns::{Message, Question, parse, query};

use crate::socket::{datagram_socket, receive};

/// The port of all name servers.
pub(crate) const PORT: u16 = 53;
/// The error code of a server that cannot find an answer, usually because it
/// does not reach other servers.
const SERVER_FAILURE: u8 = 2;

/// A question that waits for its answer.
#[derive(Debug)]
pub(crate) struct Lookup {
    socket: Socket,
    server: SocketAddr,
    id: u16,
    start: Instant,
}

impl Lookup {
    /// Sends a question to `server`.
    pub(crate) fn send(
        server: SocketAddr,
        question: &Question,
        interface: Option<u32>,
    ) -> io::Result<Self> {
        let socket = datagram_socket(Domain::for_address(server), Protocol::UDP, interface)?;
        let id = random_id();
        let start = Instant::now();
        socket.send_to(&query(id, question), &server.into())?;
        Ok(Self {
            socket,
            server,
            id,
            start,
        })
    }

    /// Waits for the answer until `timeout` after the question.
    pub(crate) fn finish(&self, timeout: Duration) -> io::Result<Option<(Message, Duration)>> {
        let deadline = self.start + timeout;
        while let Some((source, message)) = receive(&self.socket, deadline)? {
            // Another device can send an answer too, so the source must match.
            if source.ip() != self.server.ip() || source.port() != self.server.port() {
                continue;
            }
            if let Ok(message) = parse(&message)
                && message.is_response
                && message.id == self.id
            {
                return Ok(Some((message, self.start.elapsed())));
            }
        }
        Ok(None)
    }
}

/// Measures how long each server needs to answer `question`. The results have
/// the order of `servers`. `None` stands for a server that does not answer or
/// that cannot answer.
pub(crate) fn measure_servers(
    servers: &[SocketAddr],
    question: &Question,
    timeout: Duration,
) -> Vec<Option<Duration>> {
    std::thread::scope(|scope| {
        let threads: Vec<_> = servers
            .iter()
            .map(|server| {
                scope.spawn(move || {
                    let lookup = Lookup::send(*server, question, None).ok()?;
                    let (message, time) = lookup.finish(timeout).ok()??;
                    (message.error != SERVER_FAILURE).then_some(time)
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().ok().flatten())
            .collect()
    })
}

/// Returns a number that other devices cannot guess.
fn random_id() -> u16 {
    let mut bytes = [0; 2];
    // SAFETY: The function writes exactly the length of the buffer.
    unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
    u16::from_ne_bytes(bytes)
}

/// Returns whether questions about local addresses can go to the server. A
/// public server would learn the addresses of the local network.
pub(crate) fn is_local_server(server: IpAddr) -> bool {
    match server {
        IpAddr::V4(server) => server.is_private() || server.is_link_local() || server.is_loopback(),
        IpAddr::V6(server) => {
            server.is_unique_local() || server.is_unicast_link_local() || server.is_loopback()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{net::UdpSocket, thread};

    use vicinity_core::protocol::dns::{Name, RecordKind};

    use super::*;

    const TIMEOUT: Duration = Duration::from_millis(300);

    /// Starts a server that answers one question with the given error code. The
    /// server first sends an answer with a wrong number.
    fn start_server(error: Option<u8>) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        thread::spawn(move || {
            let mut buffer = [0; 512];
            let (length, client) = socket.recv_from(&mut buffer).unwrap();
            let Some(error) = error else { return };
            let answer = &mut buffer[..length];
            answer[2] |= 0x80;
            answer[3] |= error;
            answer[0] ^= 0xff;
            socket.send_to(answer, client).unwrap();
            answer[0] ^= 0xff;
            socket.send_to(answer, client).unwrap();
        });
        address
    }

    fn question() -> Question {
        Question {
            name: Name::from_host("example.com"),
            kind: RecordKind::A,
        }
    }

    #[test]
    fn measures_the_servers_that_work() {
        const UNKNOWN_NAME: u8 = 3;
        let servers = [
            start_server(Some(0)),
            start_server(None),
            start_server(Some(SERVER_FAILURE)),
            start_server(Some(UNKNOWN_NAME)),
        ];
        let start = Instant::now();
        let results = measure_servers(&servers, &question(), TIMEOUT);
        let works: Vec<_> = results.iter().map(Option::is_some).collect();
        assert_eq!(works, [true, false, false, true]);
        assert!(start.elapsed() < TIMEOUT * 3);
    }

    #[test]
    fn keeps_local_addresses_in_the_local_network() {
        for (server, is_local) in [
            ("192.168.0.1", true),
            ("fe80::1", true),
            ("fd00::1", true),
            ("8.8.8.8", false),
            ("2001:4860:4860::8888", false),
        ] {
            assert_eq!(is_local_server(server.parse().unwrap()), is_local);
        }
    }
}
