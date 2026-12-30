//! Finds the first device of the Internet provider on the way to the Internet.

use std::net::IpAddr;

/// Returns the number of the first hop that belongs to the provider. The first
/// element of `hops` is the first hop, and `None` stands for a silent device.
///
/// A device with a private address belongs to the user, because some homes have
/// two routers. Providers use the shared addresses in 100.64.0.0/10.
pub fn provider_hop(hops: &[Option<IpAddr>], router: Option<IpAddr>) -> Option<u8> {
    let index = hops.iter().position(|hop| {
        hop.is_some_and(|address| Some(address) != router && !is_private(address))
    })?;
    // The first hop is the router even if the router has a public address.
    let index = if index == 0 && router.is_none() {
        1 + hops[1..].iter().position(Option::is_some)?
    } else {
        index
    };
    u8::try_from(index + 1).ok()
}

fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_private() || address.is_link_local(),
        IpAddr::V6(address) => address.is_unique_local() || address.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hop(hops: &[&str], router: Option<&str>) -> Option<u8> {
        let hops: Vec<Option<IpAddr>> = hops.iter().map(|hop| hop.parse().ok()).collect();
        provider_hop(&hops, router.map(|router| router.parse().unwrap()))
    }

    #[test]
    fn finds_the_first_device_behind_the_router() {
        let router = Some("192.168.1.1");
        assert_eq!(hop(&["192.168.1.1", "203.0.113.1"], router), Some(2));
        assert_eq!(hop(&["192.168.1.1", "100.64.0.1"], router), Some(2));
        // The second router belongs to the user.
        let path = ["192.168.1.1", "192.168.0.1", "", "203.0.113.1"];
        assert_eq!(hop(&path, router), Some(4));
    }

    #[test]
    fn finds_nothing_if_the_provider_is_silent() {
        let router = Some("192.168.1.1");
        assert_eq!(hop(&["192.168.1.1", "", ""], router), None);
        assert_eq!(hop(&[], router), None);
    }

    #[test]
    fn accepts_a_router_with_a_public_address() {
        let path = ["203.0.113.1", "203.0.113.254"];
        assert_eq!(hop(&path, Some("203.0.113.1")), Some(2));
        assert_eq!(hop(&path, None), Some(2));
        assert_eq!(hop(&path[..1], None), None);
    }
}
