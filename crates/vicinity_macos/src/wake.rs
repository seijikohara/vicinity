//! Wakes a sleeping device.

use std::net::{IpAddr, SocketAddr};

use socket2::{Domain, Protocol};
use vicinity_core::{
    MacAddress,
    network::Interface,
    protocol::wake::{PORT, magic_packet},
};

use crate::{Error, local_network::explain_send_error, socket::datagram_socket};

/// The number of messages. A sleeping network card can miss a message.
const REPETITIONS: usize = 3;

/// Sends the message that wakes the device with the given hardware address to
/// all devices of the network. The device does not confirm the message.
///
/// The user must permit the function in the settings of the device.
///
/// # Errors
///
/// Returns an error if the interface has no IPv4 network, or if macOS does not
/// send the message.
pub fn wake(interface: &Interface, device: MacAddress) -> Result<(), Error> {
    let network = interface
        .ipv4
        .first()
        .ok_or_else(|| Error::NotConnected(interface.display_name.clone()))?;
    let target = SocketAddr::new(IpAddr::V4(network.broadcast()), PORT);
    send(target, Some(interface.index), device)
}

fn send(target: SocketAddr, interface: Option<u32>, device: MacAddress) -> Result<(), Error> {
    let socket = datagram_socket(Domain::IPV4, Protocol::UDP, interface)?;
    socket.set_broadcast(true)?;
    for _ in 0..REPETITIONS {
        socket
            .send_to(&magic_packet(device), &target.into())
            .map_err(explain_send_error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{net::UdpSocket, time::Duration};

    use super::*;
    use crate::testing::loopback;

    #[test]
    fn sends_the_message_several_times() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let device = MacAddress::new([0, 1, 2, 3, 4, 5]);
        send(receiver.local_addr().unwrap(), None, device).unwrap();
        for _ in 0..REPETITIONS {
            let mut buffer = [0; 200];
            let length = receiver.recv(&mut buffer).unwrap();
            assert_eq!(buffer[..length], magic_packet(device));
        }
    }

    #[test]
    fn needs_an_ipv4_network() {
        let mut interface = loopback();
        interface.ipv4.clear();
        let result = wake(&interface, MacAddress::new([0, 1, 2, 3, 4, 5]));
        assert!(matches!(result, Err(Error::NotConnected(_))));
    }
}
