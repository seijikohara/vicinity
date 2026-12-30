//! Checks which services one device offers.

use std::{
    io,
    net::IpAddr,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket, Type};
use vicinity_core::{MacAddress, device::Neighbor, network::Interface, ports::Port};

use crate::{
    Control, Error,
    echo::EchoSocket,
    neighbors::neighbors,
    socket::{bind_to_interface, socket_address},
};

/// The time for a device to accept a connection.
const TIMEOUT: Duration = Duration::from_secs(1);
/// The number of connections at once. Small devices stop to answer if they
/// receive many connections.
const CONNECTIONS: usize = 12;
/// The time for a device to tell its hardware address.
const OWNER_TIMEOUT: Duration = Duration::from_secs(1);
/// The time between two looks at the address table.
const OWNER_INTERVAL: Duration = Duration::from_millis(50);

/// The progress of [`check_ports`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortEvent {
    /// The device accepts connections on the port.
    Open(Port),
    /// The check of a port ended.
    Checked {
        /// The number of finished ports.
        done: usize,
        /// The number of all ports.
        total: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Open,
    Closed,
    Silent,
    Blocked,
}

/// Tries to connect to each port of one device, and returns the open ports in
/// ascending order. The check takes up to 10 seconds for 100 ports.
///
/// Check only a device that the user selected. The function sends no data over
/// the connections.
///
/// The router can give the address of the device to another device. The function
/// therefore connects only if the device with the hardware address `mac` still
/// uses `address`. Pass `None` for a device without a known hardware address.
///
/// # Errors
///
/// Returns an error if `address` is not in the network of `interface`, if
/// another device uses the address, if the device does not answer, or if the user
/// cancels the check.
pub fn check_ports(
    interface: &Interface,
    address: IpAddr,
    mac: Option<MacAddress>,
    ports: &[Port],
    control: &Control,
    mut on_event: impl FnMut(PortEvent),
) -> Result<Vec<Port>, Error> {
    if !interface.contains(address) {
        return Err(Error::NotLocal);
    }
    if let Some(mac) = mac {
        let owner = if interface.is_own_address(address) {
            interface.mac
        } else {
            find_owner(
                address,
                control,
                || neighbors(interface.index),
                || {
                    let socket = EchoSocket::open(address, Some(interface.index))?;
                    socket.send(address, 0, None)
                },
            )?
        };
        if owner != Some(mac) {
            return Err(if owner.is_some() {
                Error::AddressReused
            } else {
                Error::Unreachable
            });
        }
    }
    let next = AtomicUsize::new(0);
    let mut open = Vec::new();
    let mut states = Vec::new();
    let failure = Mutex::new(None);
    let (sender, receiver) = mpsc::channel();
    thread::scope(|scope| {
        for _ in 0..CONNECTIONS.min(ports.len()) {
            let sender = sender.clone();
            scope.spawn(|| {
                let sender = sender;
                while !control.is_canceled()
                    && let Some(port) = ports.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    match connect(interface, address, port.number) {
                        Ok(state) => {
                            // The receiver lives until all threads end.
                            _ = sender.send((*port, state));
                        }
                        Err(error) => {
                            *failure.lock().unwrap_or_else(|error| error.into_inner()) =
                                Some(error);
                            break;
                        }
                    }
                }
            });
        }
        drop(sender);
        for (port, state) in receiver {
            if state == State::Open {
                open.push(port);
                on_event(PortEvent::Open(port));
            }
            states.push(state);
            on_event(PortEvent::Checked {
                done: states.len(),
                total: ports.len(),
            });
        }
    });
    if control.is_canceled() {
        return Err(Error::Canceled);
    }
    if let Some(error) = failure
        .into_inner()
        .unwrap_or_else(|error| error.into_inner())
    {
        return Err(error.into());
    }
    let answers = |state: &State| matches!(state, State::Open | State::Closed);
    if !states.is_empty() && !states.iter().any(answers) {
        return Err(Error::Unreachable);
    }
    open.sort_by_key(|port| port.number);
    Ok(open)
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

fn connect(interface: &Interface, address: IpAddr, port: u16) -> io::Result<State> {
    let target = socket_address(address, port, interface.index);
    let domain = Domain::for_address(target);
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    bind_to_interface(&socket, domain, Some(interface.index))?;
    match socket.connect_timeout(&target.into(), TIMEOUT) {
        Ok(()) => Ok(State::Open),
        Err(error) => match error.kind() {
            io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset => Ok(State::Closed),
            io::ErrorKind::TimedOut => Ok(State::Silent),
            _ if is_unreachable(&error) => Ok(State::Blocked),
            _ => Err(error),
        },
    }
}

fn is_unreachable(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EHOSTUNREACH | libc::EHOSTDOWN | libc::ENETUNREACH)
    )
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        net::{Ipv4Addr, TcpListener},
    };

    use super::*;
    use crate::testing::loopback;

    fn port(number: u16) -> Port {
        Port {
            number,
            service: "Test",
            open_with: None,
        }
    }

    #[test]
    fn finds_the_open_ports_of_this_mac() {
        let listeners: Vec<_> = (0..3)
            .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
            .collect();
        let mut numbers: Vec<_> = listeners
            .iter()
            .map(|listener| listener.local_addr().unwrap().port())
            .collect();
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut ports = vec![port(closed.local_addr().unwrap().port())];
        drop(closed);
        ports.extend(numbers.iter().rev().map(|number| port(*number)));

        let mut events = Vec::new();
        let open = check_ports(
            &loopback(),
            Ipv4Addr::LOCALHOST.into(),
            None,
            &ports,
            &Control::default(),
            |event| events.push(event),
        )
        .unwrap();
        numbers.sort_unstable();
        let open: Vec<_> = open.iter().map(|port| port.number).collect();
        assert_eq!(open, numbers);
        assert_eq!(events.len(), 7);
        assert_eq!(events[6], PortEvent::Checked { done: 4, total: 4 });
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
        let open = port(listener.local_addr().unwrap().port());
        let mut interface = loopback();
        interface.mac = Some(MacAddress::new([0, 0, 0, 0, 0, 1]));
        let check = |mac| {
            let address = Ipv4Addr::LOCALHOST.into();
            check_ports(
                &interface,
                address,
                Some(mac),
                &[open],
                &Control::default(),
                |_| {},
            )
        };
        let other = MacAddress::new([0, 0, 0, 0, 0, 2]);
        assert!(matches!(check(other), Err(Error::AddressReused)));
        // No connection arrived.
        listener.set_nonblocking(true).unwrap();
        let error = listener.accept().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(check(interface.mac.unwrap()).unwrap().len(), 1);
    }

    #[test]
    fn refuses_addresses_outside_the_network() {
        let result = check_ports(
            &loopback(),
            Ipv4Addr::new(192, 0, 2, 1).into(),
            None,
            &[port(80)],
            &Control::default(),
            |_| panic!("the function must not send anything"),
        );
        assert!(matches!(result, Err(Error::NotLocal)));
    }

    #[test]
    fn ends_after_a_cancellation() {
        let control = Control::default();
        control.cancel();
        let result = check_ports(
            &loopback(),
            Ipv4Addr::LOCALHOST.into(),
            None,
            &[port(1)],
            &control,
            |_| {},
        );
        assert!(matches!(result, Err(Error::Canceled)));
    }

    #[test]
    fn reports_a_device_that_does_not_answer() {
        let result = check_ports(
            &loopback(),
            Ipv4Addr::new(127, 0, 0, 99).into(),
            None,
            &[port(80)],
            &Control::default(),
            |_| {},
        );
        assert!(matches!(result, Err(Error::Unreachable)));
    }
}
