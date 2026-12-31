//! Checks which ports of one device accept connections.

use std::{
    collections::VecDeque,
    io,
    net::IpAddr,
    thread,
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use vicinity_core::{
    MacAddress,
    device::Neighbor,
    network::Interface,
    port_pace::{LONGEST_TIMEOUT, PortPace, SILENT_PORTS, TimeLeft},
    ports::{Port, SHOWN_PORTS},
};

use crate::{
    Control, Error,
    configuration::configuration,
    echo::EchoSocket,
    monitor::continuous_time,
    neighbors::neighbors,
    socket::{bind_to_interface, socket_address, wait_until_writable},
};

/// The time for a device to tell its hardware address.
const OWNER_TIMEOUT: Duration = Duration::from_secs(1);
/// The time between two looks at the address table.
const OWNER_INTERVAL: Duration = Duration::from_millis(50);
/// The time after which a long operation compares the device again. The router can
/// give the address to another device during the operation. The time includes the
/// sleep of this Mac, which can wake up in another network.
pub(crate) const COMPARISON_INTERVAL: Duration = Duration::from_mins(1);
/// The longest time until the check notices a cancellation.
const LONGEST_WAIT: Duration = Duration::from_millis(100);
/// The time between two reports of the progress. A check finishes thousands of
/// ports in a second, and the window cannot draw each of them.
const REPORT_INTERVAL: Duration = Duration::from_millis(100);
/// The number of connections, one after the other, that cannot reach a device that
/// answered before. macOS reports the errors at once after the device left the
/// network, so the check would otherwise end early with a wrong result.
const LOST_CONNECTIONS: usize = 12;

/// The device that the user selected.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectedDevice {
    /// The interface that connects this Mac to the device.
    pub interface: Interface,
    /// The address of the device.
    pub address: IpAddr,
    /// The hardware address. `None` for a device without a known one, which the
    /// functions cannot protect against a change of the address.
    pub mac: Option<MacAddress>,
}

/// The progress of [`check_ports`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortEvent {
    /// The device accepts connections on the port.
    Open(Port),
    /// The check of more ports ended.
    Checked {
        /// The number of finished ports, without the ports that no connection
        /// reached.
        done: usize,
        /// The number of all ports.
        total: usize,
        /// The estimated time for the other ports.
        time_left: Option<Duration>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Open,
    Closed,
    Silent,
    Blocked,
}

impl SelectedDevice {
    /// Returns an error unless the device still uses its address.
    ///
    /// The router can give the address of the device to another device. Call the
    /// function before an operation connects to the device.
    pub(crate) fn compare(&self, control: &Control) -> Result<(), Error> {
        if !self.interface.contains(self.address) {
            return Err(Error::NotLocal);
        }
        let Some(mac) = self.mac else {
            return Ok(());
        };
        let owner = if self.interface.is_own_address(self.address) {
            self.interface.mac
        } else {
            find_owner(
                self.address,
                control,
                || neighbors(self.interface.index),
                || {
                    let socket = EchoSocket::open(self.address, Some(self.interface.index))?;
                    socket.send(self.address, 0, None)
                },
            )?
        };
        match owner {
            Some(owner) if owner == mac => Ok(()),
            Some(_) => Err(Error::AddressReused),
            None => Err(Error::Unreachable),
        }
    }

    /// Does the same as [`Self::compare`] during a long operation. This Mac can
    /// also join another network in the meantime.
    pub(crate) fn compare_again(&self, control: &Control) -> Result<(), Error> {
        let configuration = configuration()?;
        let mut interfaces = configuration.interfaces.iter();
        if !interfaces.any(|interface| interface.is_same_network(&self.interface)) {
            return Err(Error::NetworkChanged);
        }
        self.compare(control)
    }
}

/// Tries to connect to each port of one device, and returns the open ports in
/// ascending order.
///
/// Check only a device that the user selected. The function sends no data over
/// the connections. [`PortPace`] limits the number of connections at once.
///
/// If none of the first [`SILENT_PORTS`] ports answers, the check ends with
/// [`Error::NoAnswer`]. To continue, pass their number as `skipped`. The check
/// then omits the first ports, and also asks a silent device for all others.
///
/// The function compares the hardware address of the device before the first
/// connection, and every minute. If the device leaves the network during the check,
/// the check ends with [`Error::StoppedAnswering`].
///
/// # Errors
///
/// Returns an error if the address is not in the network of the interface, if
/// another device uses the address, if the device does not answer, if this Mac
/// joins another network, or if the user cancels the check.
pub fn check_ports(
    device: &SelectedDevice,
    ports: &[u16],
    skipped: usize,
    control: &Control,
    mut on_event: impl FnMut(PortEvent),
) -> Result<Vec<Port>, Error> {
    device.compare(control)?;
    let mut check = Check::new(ports, skipped, &mut on_event);
    let result = check.run(device, COMPARISON_INTERVAL, control, || {
        device.compare_again(control)
    });
    check.report(Instant::now(), true);
    let mut open = check.open;
    result?;
    open.sort_by_key(|port| port.number);
    Ok(open)
}

/// A running check.
struct Check<'a> {
    ports: &'a [u16],
    /// The number of ports whose check started.
    launched: usize,
    done: usize,
    skipped: usize,
    has_answer: bool,
    /// The number of connections since the last result that did not reach the
    /// device, although it answered before.
    lost: usize,
    /// The ports whose request is probably lost.
    again: VecDeque<u16>,
    attempts: Vec<Attempt>,
    pace: PortPace,
    time_left: TimeLeft,
    reported_at: Option<Instant>,
    open: Vec<Port>,
    longest_timeout: Duration,
    connect: Connect,
    /// The clock for the comparison, which also runs while this Mac is asleep.
    clock: fn() -> Duration,
    on_event: &'a mut dyn FnMut(PortEvent),
}

/// Starts a connection. Only a test uses another function than [`Socket::connect`].
type Connect = fn(&Socket, &SockAddr) -> io::Result<()>;

/// A connection that waits for the answer of the device.
struct Attempt {
    port: u16,
    socket: Socket,
    started: Instant,
    timeout: Duration,
    is_second: bool,
    /// The result, if macOS returned the result at once.
    state: Option<State>,
}

impl<'a> Check<'a> {
    fn new(ports: &'a [u16], skipped: usize, on_event: &'a mut dyn FnMut(PortEvent)) -> Self {
        Self {
            ports,
            launched: skipped,
            done: skipped,
            skipped,
            has_answer: false,
            lost: 0,
            again: VecDeque::new(),
            attempts: Vec::new(),
            pace: PortPace::default(),
            time_left: TimeLeft::default(),
            reported_at: None,
            open: Vec::new(),
            longest_timeout: LONGEST_TIMEOUT,
            connect: Socket::connect,
            clock: continuous_time,
            on_event,
        }
    }

    /// Asks all ports. The function calls `compare` after each `interval`.
    fn run(
        &mut self,
        device: &SelectedDevice,
        interval: Duration,
        control: &Control,
        mut compare: impl FnMut() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut compared_at = (self.clock)();
        loop {
            if control.is_canceled() {
                return Err(Error::Canceled);
            }
            let is_lost = self.lost >= LOST_CONNECTIONS;
            // An answer that is on its way proves that the device is still there.
            if is_lost && self.attempts.is_empty() {
                return Err(match compare() {
                    // The address table can contain a device for minutes after the
                    // device left.
                    Ok(()) | Err(Error::Unreachable) => Error::StoppedAnswering,
                    Err(error) => error,
                });
            }
            let is_due = (self.clock)().saturating_sub(compared_at) >= interval;
            // The comparison can take a second, which must not look like the
            // response time of a port. All connections therefore end before it.
            if is_due && self.attempts.is_empty() {
                compare()?;
                compared_at = (self.clock)();
                self.launch(device)?;
            } else if !is_due && !is_lost {
                self.launch(device)?;
            }
            if self.attempts.is_empty() {
                break;
            }
            self.collect()?;
            self.report(Instant::now(), false);
        }
        if self.has_answer || self.ports.is_empty() {
            Ok(())
        } else if self.launched < self.ports.len() {
            Err(Error::NoAnswer(self.launched))
        } else {
            Err(Error::Unreachable)
        }
    }

    /// Opens as many connections as the pace permits.
    fn launch(&mut self, device: &SelectedDevice) -> io::Result<()> {
        while self.attempts.len() < self.pace.connections() {
            let is_silent = !self.has_answer && self.skipped == 0;
            let (port, timeout, is_second) = if let Some(port) = self.again.pop_front() {
                // The device can answer later than the shorter timeout permits.
                (port, LONGEST_TIMEOUT, true)
            } else if is_silent && self.launched >= SILENT_PORTS {
                break;
            } else if let Some(port) = self.ports.get(self.launched) {
                self.launched += 1;
                (*port, self.pace.timeout(), false)
            } else {
                break;
            };
            let timeout = timeout.min(self.longest_timeout);
            let attempt = Attempt::start(device, port, timeout, is_second, self.connect)?;
            self.attempts.push(attempt);
        }
        Ok(())
    }

    /// Waits for the next answer or timeout, and notes all results.
    fn collect(&mut self) -> io::Result<()> {
        let now = Instant::now();
        let wait = self
            .attempts
            .iter()
            .map(|attempt| match attempt.state {
                Some(_) => Duration::ZERO,
                None => (attempt.started + attempt.timeout).saturating_duration_since(now),
            })
            .fold(LONGEST_WAIT, Duration::min);
        let sockets = self.attempts.iter().map(|attempt| &attempt.socket);
        let ready = wait_until_writable(sockets, wait)?;
        let now = Instant::now();
        let attempts = std::mem::take(&mut self.attempts);
        for (attempt, is_ready) in attempts.into_iter().zip(ready) {
            let state = match attempt.state {
                Some(state) => state,
                None if is_ready => attempt.result()?,
                None if now >= attempt.started + attempt.timeout => State::Silent,
                None => {
                    self.attempts.push(attempt);
                    continue;
                }
            };
            self.finish(&attempt, state, now);
        }
        Ok(())
    }

    fn finish(&mut self, attempt: &Attempt, state: State, now: Instant) {
        if state != State::Blocked {
            self.lost = 0;
        }
        match state {
            State::Open | State::Closed => {
                self.has_answer = true;
                self.pace.answered(now.duration_since(attempt.started));
            }
            State::Silent => {
                let is_lost = self.pace.silent(attempt.started, now);
                if is_lost && !attempt.is_second {
                    self.again.push_back(attempt.port);
                    return;
                }
            }
            State::Blocked => {
                self.lost += usize::from(self.has_answer);
                return;
            }
        }
        self.done += 1;
        if state == State::Open {
            let port = Port::of(attempt.port);
            self.open.push(port);
            if self.open.len() > SHOWN_PORTS {
                close_with_reset(&attempt.socket);
            }
            (self.on_event)(PortEvent::Open(port));
        }
    }

    /// Reports the progress if the last report is old, or if the check ends.
    fn report(&mut self, now: Instant, is_last: bool) {
        let is_due = self
            .reported_at
            .is_none_or(|at| now.duration_since(at) >= REPORT_INTERVAL);
        if is_due || is_last {
            self.reported_at = Some(now);
            let (done, total) = (self.done, self.ports.len());
            (self.on_event)(PortEvent::Checked {
                done,
                total,
                time_left: self.time_left.estimate(now, done, total),
            });
        }
    }
}

impl Attempt {
    /// Starts a connection without a wait for the answer.
    fn start(
        device: &SelectedDevice,
        port: u16,
        timeout: Duration,
        is_second: bool,
        connect: Connect,
    ) -> io::Result<Self> {
        let (socket, target) = open_socket(device, port)?;
        socket.set_nonblocking(true)?;
        let started = Instant::now();
        let state = match connect(&socket, &target) {
            Err(error) if error.raw_os_error() == Some(libc::EINPROGRESS) => None,
            Ok(()) => Some(connected_state(&socket)),
            Err(error) => Some(state_of(error)?),
        };
        Ok(Self {
            port,
            socket,
            started,
            timeout,
            is_second,
            state,
        })
    }

    /// Returns the result of a connection that does not wait any more.
    fn result(&self) -> io::Result<State> {
        self.socket
            .take_error()?
            .map_or_else(|| Ok(connected_state(&self.socket)), state_of)
    }
}

/// Makes the end of the connection a reset instead of a normal end.
///
/// This Mac ends the connections first, so macOS reserves the source port of each
/// one for 30 seconds. macOS has 16,384 of the ports for all apps. A firewall that
/// accepts every connection would use all of them in a check of all ports, and no
/// app could then open a connection. A reset frees the port at once.
fn close_with_reset(socket: &Socket) {
    if let Err(error) = socket.set_linger(Some(Duration::ZERO)) {
        // The device can end the connection first, which also frees the port.
        log::info!("the connection ends without a reset: {error}");
    }
}

/// Creates a socket that reaches the device only through its own interface.
pub(crate) fn open_socket(device: &SelectedDevice, port: u16) -> io::Result<(Socket, SockAddr)> {
    let index = device.interface.index;
    let target = socket_address(device.address, port, index);
    let domain = Domain::for_address(target);
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    bind_to_interface(&socket, domain, Some(index))?;
    Ok((socket, target.into()))
}

/// macOS can select the port of the check as the source of the connection. The
/// socket is then connected to itself, although no app listens on the port.
/// Only a check of this Mac meets the case.
fn connected_state(socket: &Socket) -> State {
    let ends = (socket.local_addr(), socket.peer_addr());
    match ends {
        (Ok(local), Ok(peer)) if local.as_socket() == peer.as_socket() => State::Closed,
        _ => State::Open,
    }
}

fn state_of(error: io::Error) -> io::Result<State> {
    match error.kind() {
        io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset => Ok(State::Closed),
        io::ErrorKind::TimedOut => Ok(State::Silent),
        _ if is_unreachable(&error) => Ok(State::Blocked),
        _ => Err(error),
    }
}

fn is_unreachable(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EHOSTUNREACH | libc::EHOSTDOWN | libc::ENETUNREACH)
    )
}

/// Returns the hardware address of the device that uses `address`.
///
/// `table` returns the address table. If the table does not contain the address,
/// `ask` sends one message to the device. macOS then looks for the hardware
/// address.
fn find_owner(
    address: IpAddr,
    control: &Control,
    table: impl Fn() -> io::Result<Vec<Neighbor>>,
    ask: impl Fn() -> io::Result<()>,
) -> Result<Option<MacAddress>, Error> {
    let look = || -> Result<Option<MacAddress>, Error> {
        let table = table()?;
        let mut neighbors = table.iter();
        let owner = neighbors.find(|neighbor| neighbor.address == address);
        Ok(owner.map(|neighbor| neighbor.mac))
    };
    if let Some(owner) = look()? {
        return Ok(Some(owner));
    }
    if let Err(error) = ask() {
        // The device can still tell its address to macOS.
        log::info!("the request to the device failed: {error}");
    }
    let end = Instant::now() + OWNER_TIMEOUT;
    while Instant::now() < end {
        if control.is_canceled() {
            return Err(Error::Canceled);
        }
        if let Some(owner) = look()? {
            return Ok(Some(owner));
        }
        thread::sleep(OWNER_INTERVAL);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        io::{Read as _, Write as _},
        net::{Ipv4Addr, TcpListener, TcpStream},
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::*;
    use crate::testing::loopback;

    /// An address of the loopback network that no computer uses.
    const NOBODY: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 99));
    /// A timeout that keeps the tests short.
    const SHORT: Duration = Duration::from_millis(5);

    fn device(address: IpAddr) -> SelectedDevice {
        SelectedDevice {
            interface: loopback(),
            address,
            mac: None,
        }
    }

    fn this_mac() -> SelectedDevice {
        device(Ipv4Addr::LOCALHOST.into())
    }

    fn port_of(listener: &TcpListener) -> u16 {
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn finds_the_open_ports_of_this_mac() {
        let listeners: Vec<_> = (0..3)
            .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
            .collect();
        let mut numbers: Vec<_> = listeners.iter().map(port_of).collect();
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut ports = vec![port_of(&closed)];
        drop(closed);
        ports.extend(numbers.iter().rev());

        let mut events = Vec::new();
        let control = Control::default();
        let open = check_ports(&this_mac(), &ports, 0, &control, |event| events.push(event));
        numbers.sort_unstable();
        let open: Vec<_> = open.unwrap().iter().map(|port| port.number).collect();
        assert_eq!(open, numbers);
        let is_open = |event: &&PortEvent| matches!(event, PortEvent::Open(_));
        assert_eq!(events.iter().filter(is_open).count(), 3);
        let expected = PortEvent::Checked {
            done: 4,
            total: 4,
            time_left: None,
        };
        assert_eq!(events.last(), Some(&expected));
    }

    #[test]
    fn asks_a_device_only_if_the_table_does_not_contain_it() {
        const ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7));
        let neighbor = |last: u8, mac: u8| Neighbor {
            address: Ipv4Addr::new(192, 0, 2, last).into(),
            mac: MacAddress::new([0, 0, 0, 0, 0, mac]),
        };
        // The table contains the device after `looks` looks.
        let find = |looks: usize| {
            let (seen, asked) = (Cell::new(0), Cell::new(0));
            let table = || {
                seen.set(seen.get() + 1);
                let mut table = vec![neighbor(8, 1)];
                if seen.get() > looks {
                    table.push(neighbor(7, 2));
                }
                Ok(table)
            };
            let ask = || {
                asked.set(asked.get() + 1);
                Err(io::Error::from_raw_os_error(libc::EHOSTUNREACH))
            };
            let owner = find_owner(ADDRESS, &Control::default(), table, ask).unwrap();
            (owner, asked.get())
        };
        assert_eq!(find(0), (Some(neighbor(7, 2).mac), 0));
        assert_eq!(find(2), (Some(neighbor(7, 2).mac), 1));
        assert_eq!(find(usize::MAX), (None, 1));

        let control = Control::default();
        control.cancel();
        let result = find_owner(ADDRESS, &control, || Ok(Vec::new()), || Ok(()));
        assert!(matches!(result, Err(Error::Canceled)));
    }

    #[test]
    fn refuses_a_device_that_took_the_address() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ports = [port_of(&listener)];
        let mut device = this_mac();
        let mac = MacAddress::new([0, 0, 0, 0, 0, 1]);
        device.interface.mac = Some(mac);
        device.mac = Some(MacAddress::new([0, 0, 0, 0, 0, 2]));
        let check =
            |device: &SelectedDevice| check_ports(device, &ports, 0, &Control::default(), |_| {});
        assert!(matches!(check(&device), Err(Error::AddressReused)));
        // No connection arrived.
        listener.set_nonblocking(true).unwrap();
        let error = listener.accept().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        device.mac = Some(mac);
        assert_eq!(check(&device).unwrap().len(), 1);
    }

    #[test]
    fn compares_the_device_again_during_a_long_check() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        // The pace permits 12 connections at once.
        let ports = [port_of(&listener); 100];
        let mut comparisons = 0;
        let mut ignore = |_| {};
        let mut check = Check::new(&ports, 0, &mut ignore);
        let result = check.run(&this_mac(), Duration::ZERO, &Control::default(), || {
            comparisons += 1;
            if comparisons == 3 {
                Err(Error::AddressReused)
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(Error::AddressReused)), "{result:?}");
        // The check opened no connection after the third comparison.
        assert!((13..100).contains(&check.launched), "{}", check.launched);
        assert_eq!(check.done, check.launched);
    }

    /// Connects only to the ports above the well-known ones. The device leaves the
    /// network before the check of the others.
    fn connect_until_the_device_leaves(socket: &Socket, target: &SockAddr) -> io::Result<()> {
        match target.as_socket() {
            Some(address) if address.port() < 1_024 => {
                Err(io::Error::from_raw_os_error(libc::EHOSTDOWN))
            }
            _ => socket.connect(target),
        }
    }

    #[test]
    fn a_device_that_leaves_ends_the_check() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let run = |lost: u16, comparison: fn() -> Result<(), Error>| {
            let mut ports = vec![port_of(&listener); 20];
            ports.extend(1..=lost);
            let mut events = Vec::new();
            let mut on_event = |event| events.push(event);
            let mut check = Check::new(&ports, 0, &mut on_event);
            check.connect = connect_until_the_device_leaves;
            let result = check.run(
                &this_mac(),
                COMPARISON_INTERVAL,
                &Control::default(),
                comparison,
            );
            (result, check.done, check.open.len())
        };
        // The address table can still contain the device.
        for comparison in [|| Ok(()), || Err(Error::Unreachable)] {
            let (result, done, open) = run(1_000, comparison);
            assert!(matches!(result, Err(Error::StoppedAnswering)), "{result:?}");
            assert_eq!((done, open), (20, 20));
        }
        let (result, ..) = run(1_000, || Err(Error::AddressReused));
        assert!(matches!(result, Err(Error::AddressReused)), "{result:?}");
        // A short failure does not end the check, but the check counts no port that
        // the connection did not reach.
        let (result, done, open) = run(11, || Err(Error::AddressReused));
        assert!(result.is_ok(), "{result:?}");
        assert_eq!((done, open), (20, 20));
    }

    #[test]
    fn many_open_ports_leave_no_reserved_source_ports() {
        const RESETS: usize = 40;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ports = vec![port_of(&listener); SHOWN_PORTS + RESETS];
        let address = listener.local_addr().unwrap();
        // Returns the number of connections with a normal end. macOS can remove a
        // connection with a reset from the queue, so a last one with data follows.
        let server = thread::spawn(move || {
            let ends = listener.incoming().map(|stream| stream?.read(&mut [0]));
            let ends = ends.take_while(|end| !matches!(end, Ok(1)));
            ends.filter(|end| matches!(end, Ok(0))).count()
        });
        let open = check_ports(&this_mac(), &ports, 0, &Control::default(), |_| {});
        assert_eq!(open.unwrap().len(), SHOWN_PORTS + RESETS);
        let mut last = TcpStream::connect(address).unwrap();
        last.write_all(b"x").unwrap();
        // The other connections ended with a reset.
        assert_eq!(server.join().unwrap(), SHOWN_PORTS);
    }

    /// Returns a time after some more hours of sleep.
    fn time_after_sleep() -> Duration {
        static HOURS: AtomicU64 = AtomicU64::new(0);
        Duration::from_hours(HOURS.fetch_add(1, Ordering::Relaxed))
    }

    #[test]
    fn compares_the_device_again_after_a_sleep() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ports = [port_of(&listener); 100];
        let mut ignore = |_| {};
        let mut check = Check::new(&ports, 0, &mut ignore);
        check.clock = time_after_sleep;
        let result = check.run(
            &this_mac(),
            COMPARISON_INTERVAL,
            &Control::default(),
            || Err(Error::NetworkChanged),
        );
        assert!(matches!(result, Err(Error::NetworkChanged)), "{result:?}");
        assert_eq!(check.launched, 0);
    }

    #[test]
    fn refuses_addresses_outside_the_network() {
        let outside = device(Ipv4Addr::new(192, 0, 2, 1).into());
        let result = check_ports(&outside, &[80], 0, &Control::default(), |_| {
            panic!("the function must not send anything")
        });
        assert!(matches!(result, Err(Error::NotLocal)));
    }

    #[test]
    fn a_stop_ends_the_check_at_once_and_keeps_the_open_ports() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut ports = vec![port_of(&listener)];
        // The open port is the first of the silent ones.
        let control = Control::default();
        let mut open = Vec::new();
        let start = Instant::now();
        let result = check_ports(&this_mac(), &ports, 0, &control, |event| {
            if let PortEvent::Open(port) = event {
                open.push(port.number);
                control.cancel();
            }
        });
        // The check of one port ends in the same round.
        assert!(matches!(result, Err(Error::Canceled)), "{result:?}");
        assert_eq!(open, ports);

        ports = (1..=100).collect();
        let control = Control::default();
        let result = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(LONGEST_WAIT);
                control.cancel();
            });
            check_ports(&device(NOBODY), &ports, 0, &control, |_| {})
        });
        assert!(matches!(result, Err(Error::Canceled)), "{result:?}");
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn reports_a_device_that_does_not_answer() {
        let control = Control::default();
        let result = check_ports(&device(NOBODY), &[80], 0, &control, |_| {});
        assert!(matches!(result, Err(Error::Unreachable)));
    }

    #[test]
    fn pauses_after_the_first_ports_of_a_silent_device() {
        let ports: Vec<u16> = (1..=300).collect();
        let run = |skipped| {
            let mut ignore = |_| {};
            let mut check = Check::new(&ports, skipped, &mut ignore);
            check.longest_timeout = SHORT;
            let result = check.run(
                &device(NOBODY),
                COMPARISON_INTERVAL,
                &Control::default(),
                || Ok(()),
            );
            (result, check.done)
        };
        let (result, done) = run(0);
        assert!(matches!(result, Err(Error::NoAnswer(200))), "{result:?}");
        assert_eq!(done, 200);
        // The user wants to continue.
        let (result, done) = run(200);
        assert!(matches!(result, Err(Error::Unreachable)), "{result:?}");
        assert_eq!(done, 300);
    }
}
