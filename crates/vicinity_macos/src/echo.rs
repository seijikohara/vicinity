//! Measures the time to other devices with echo requests. macOS permits these
//! requests without administrator rights.

use std::{
    collections::HashMap,
    io,
    net::IpAddr,
    sync::atomic::{AtomicU16, Ordering},
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket};
use vicinity_core::protocol::icmp::{EchoAnswer, EchoId, echo_request, parse_answer};

use crate::socket::{datagram_socket, receive, socket_address};

/// The largest number of routers on the way.
const USUAL_HOPS: u8 = 64;

/// Sends echo requests and receives the answers.
#[derive(Debug)]
pub(crate) struct EchoSocket {
    socket: Socket,
    identifier: u16,
    interface: u32,
}

impl EchoSocket {
    /// Opens a socket for the kind of `destination`. See [`datagram_socket`] for
    /// the interface.
    pub(crate) fn open(destination: IpAddr, interface: Option<u32>) -> io::Result<Self> {
        /// macOS delivers each answer to all sockets, so each socket needs its
        /// own identifier.
        static NEXT: AtomicU16 = AtomicU16::new(0);

        let (domain, protocol) = match destination {
            IpAddr::V4(_) => (Domain::IPV4, Protocol::ICMPV4),
            IpAddr::V6(_) => (Domain::IPV6, Protocol::ICMPV6),
        };
        // The lower half of the process number separates two running copies.
        #[allow(clippy::cast_possible_truncation)]
        let process = std::process::id() as u16;
        Ok(Self {
            socket: datagram_socket(domain, protocol, interface)?,
            identifier: process.wrapping_add(NEXT.fetch_add(0x101, Ordering::Relaxed)),
            interface: interface.unwrap_or(0),
        })
    }

    /// Sends a request. A router discards the request after `hops` routers.
    pub(crate) fn send(
        &self,
        destination: IpAddr,
        sequence: u16,
        hops: Option<u8>,
    ) -> io::Result<()> {
        let hops = u32::from(hops.unwrap_or(USUAL_HOPS));
        match destination {
            IpAddr::V4(_) => self.socket.set_ttl_v4(hops)?,
            IpAddr::V6(_) => self.socket.set_unicast_hops_v6(hops)?,
        }
        let id = EchoId {
            identifier: self.identifier,
            sequence,
        };
        let address = socket_address(destination, 0, self.interface);
        self.socket
            .send_to(&echo_request(destination, id), &address.into())
            .map(drop)
    }

    /// Waits for an answer to a request of this socket.
    pub(crate) fn receive(&self, deadline: Instant) -> io::Result<Option<Answer>> {
        while let Some((source, packet)) = receive(&self.socket, deadline)? {
            let source = source.ip();
            let (id, is_reply) = match parse_answer(source, &packet) {
                Some(EchoAnswer::Reply(id)) => (id, true),
                Some(EchoAnswer::TimeExceeded(id)) => (id, false),
                None => continue,
            };
            if id.identifier == self.identifier {
                return Ok(Some(Answer {
                    source,
                    sequence: id.sequence,
                    is_reply,
                    at: Instant::now(),
                }));
            }
        }
        Ok(None)
    }
}

/// An answer to an echo request.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Answer {
    /// The device that answered.
    pub(crate) source: IpAddr,
    /// The number of the request.
    pub(crate) sequence: u16,
    /// Whether the destination answered, and not a router on the way.
    pub(crate) is_reply: bool,
    /// The time of the answer.
    pub(crate) at: Instant,
}

/// A request for [`measure`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Probe {
    /// The destination.
    pub(crate) address: IpAddr,
    /// The number of routers after which a router must answer. `None` asks the
    /// destination itself.
    pub(crate) hops: Option<u8>,
    /// The interface to use in any case.
    pub(crate) interface: Option<u32>,
}

/// The result of a [`Probe`].
#[derive(Debug)]
pub(crate) struct Measurement {
    /// The device that answered, and the time until its answer.
    pub(crate) answer: Option<(IpAddr, Duration)>,
    /// The reason why macOS did not send the request.
    pub(crate) error: Option<io::Error>,
}

/// Sends all requests at once, and waits until all answers are there or until
/// `timeout` ends. The results have the order of `probes`.
pub(crate) fn measure(
    probes: &[Probe],
    first_sequence: u16,
    timeout: Duration,
) -> Vec<Measurement> {
    let mut results: Vec<Measurement> = probes
        .iter()
        .map(|_| Measurement {
            answer: None,
            error: None,
        })
        .collect();
    // The requests with the same kind of address and the same interface share a
    // socket.
    let mut sockets: Vec<(bool, Option<u32>, EchoSocket)> = Vec::new();
    let mut pending: HashMap<u16, (usize, Instant)> = HashMap::new();
    for (index, probe) in probes.iter().enumerate() {
        let key = (probe.address.is_ipv4(), probe.interface);
        let position = sockets
            .iter()
            .position(|(is_ipv4, interface, _)| (*is_ipv4, *interface) == key);
        let socket = match position {
            Some(position) => &sockets[position].2,
            None => match EchoSocket::open(probe.address, probe.interface) {
                Ok(socket) => {
                    sockets.push((key.0, key.1, socket));
                    &sockets[sockets.len() - 1].2
                }
                Err(error) => {
                    results[index].error = Some(error);
                    continue;
                }
            },
        };
        // A few requests exist at once, so the numbers do not overlap.
        #[allow(clippy::cast_possible_truncation)]
        let sequence = first_sequence.wrapping_add(index as u16);
        let start = Instant::now();
        match socket.send(probe.address, sequence, probe.hops) {
            Ok(()) => {
                pending.insert(sequence, (index, start));
            }
            Err(error) => results[index].error = Some(error),
        }
    }

    let deadline = Instant::now() + timeout;
    std::thread::scope(|scope| {
        // A thread for each socket reads the time of each answer immediately.
        let threads: Vec<_> = sockets
            .iter()
            .map(|(is_ipv4, interface, socket)| {
                let mut pending: HashMap<_, _> = pending
                    .iter()
                    .filter(|(_, (index, _))| {
                        let probe = &probes[*index];
                        (probe.address.is_ipv4(), probe.interface) == (*is_ipv4, *interface)
                    })
                    .map(|(sequence, request)| (*sequence, *request))
                    .collect();
                scope.spawn(move || {
                    let mut answers = Vec::new();
                    while !pending.is_empty()
                        && let Ok(Some(answer)) = socket.receive(deadline)
                    {
                        let Some((index, start)) = pending.remove(&answer.sequence) else {
                            continue;
                        };
                        // A request to the destination needs its own answer.
                        if answer.is_reply || probes[index].hops.is_some() {
                            let time = answer.at.saturating_duration_since(start);
                            answers.push((index, (answer.source, time)));
                        }
                    }
                    answers
                })
            })
            .collect();
        for thread in threads {
            // The thread cannot panic, and lost answers count as lost requests.
            for (index, answer) in thread.join().unwrap_or_default() {
                results[index].answer = Some(answer);
            }
        }
    });
    results
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

    use super::*;
    use crate::testing::answers_itself;

    const V4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const V6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);
    /// The loopback interface has no device at this address.
    const SILENT: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 99));
    const TIMEOUT: Duration = Duration::from_millis(500);

    fn probe(address: IpAddr) -> Probe {
        Probe {
            address,
            hops: None,
            interface: None,
        }
    }

    #[test]
    fn measures_the_time_to_this_mac() {
        let probes = [probe(V4), probe(SILENT), probe(V6), probe(V4)];
        let results = measure(&probes, 0xffff, TIMEOUT);
        let sources: Vec<_> = results
            .iter()
            .map(|result| result.answer.map(|(source, _)| source))
            .collect();
        let expected = if answers_itself() {
            [Some(V4), None, Some(V6), Some(V4)]
        } else {
            [None; 4]
        };
        assert_eq!(sources, expected);
    }

    #[test]
    fn receives_only_the_answers_to_its_own_requests() {
        // The numbers of the messages in RFC 4443.
        const REQUEST: u8 = 128;
        const REPLY: u8 = 129;
        // UDP delivers invented messages, so the firewall does not matter.
        let socket = datagram_socket(Domain::IPV6, Protocol::UDP, None).unwrap();
        let address = SocketAddr::new(V6, 0);
        socket.bind(&address.into()).unwrap();
        let target = socket.local_addr().unwrap().as_socket().unwrap();
        let echo = EchoSocket {
            socket,
            identifier: 0x1234,
            interface: 0,
        };
        let device = UdpSocket::bind(address).unwrap();
        for (kind, identifier, sequence) in
            [(REQUEST, 0x1234, 1), (REPLY, 0x4321, 2), (REPLY, 0x1234, 3)]
        {
            let id = EchoId {
                identifier,
                sequence,
            };
            let mut message = echo_request(V6, id);
            message[0] = kind;
            device.send_to(&message, target).unwrap();
        }
        let answer = echo.receive(Instant::now() + TIMEOUT).unwrap().unwrap();
        assert_eq!((answer.source, answer.sequence), (V6, 3));
        assert!(answer.is_reply);
        assert!(echo.receive(Instant::now() + TIMEOUT).unwrap().is_none());
    }

    #[test]
    fn ends_after_the_last_answer_or_the_timeout() {
        let start = Instant::now();
        measure(&[probe(SILENT)], 1, TIMEOUT);
        assert!((TIMEOUT..TIMEOUT * 4).contains(&start.elapsed()));
        if answers_itself() {
            let start = Instant::now();
            measure(&[probe(V4)], 1, Duration::from_secs(20));
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        assert!(measure(&[], 1, TIMEOUT).is_empty());
    }

    #[test]
    #[ignore = "sends echo requests to the router and to 1.1.1.1"]
    fn measures_the_router_and_the_internet() {
        const INTERNET: IpAddr = IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1));
        let configuration = crate::configuration::configuration().unwrap();
        let local = configuration.local().unwrap();
        let router = IpAddr::V4(local.router.unwrap());
        let probe = |address, hops| Probe {
            address,
            hops,
            interface: Some(local.index),
        };
        let mut probes = vec![
            probe(router, None),
            probe(INTERNET, None),
            probe(INTERNET, Some(1)),
        ];
        probes.extend(local.ipv6_router.map(|router| probe(router.into(), None)));
        let results = measure(&probes, 1, Duration::from_secs(2));
        // The messages must not contain the address of the router.
        for (index, result) in results.iter().enumerate() {
            assert!(result.answer.is_some(), "request {index} has no answer");
        }
        let first_hop = results[2].answer.map(|(source, _)| source);
        assert!(first_hop == Some(router), "the first hop is not the router");
    }
}
