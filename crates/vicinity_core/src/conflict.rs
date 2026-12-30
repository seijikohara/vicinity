//! Detects two devices that use the same address.

use std::{
    collections::HashMap,
    net::IpAddr,
    time::{Duration, Instant},
};

use crate::{MacAddress, device::Neighbor};

/// The number of changes of the owner that proves a conflict. A device that
/// replaces another device changes the owner once.
const CHANGES: usize = 2;
/// The time after which an observation proves nothing any more. The devices of a
/// conflict send often enough to change the owner in this time. After the user
/// solves the conflict, the warning disappears in the same time.
const MEMORY: Duration = Duration::from_mins(5);

/// An address that more than one device uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressConflict {
    /// The address.
    pub address: IpAddr,
    /// The devices that use the address.
    pub owners: Vec<MacAddress>,
    /// Who else suffers from the conflict.
    pub victim: Victim,
}

/// The role of the address in a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Victim {
    /// The address belongs to this Mac.
    ThisMac,
    /// The address belongs to the router.
    Router,
    /// The address belongs to another device.
    Other,
}

/// Watches which hardware address answers for each IP address.
///
/// If two devices use the same address, the answers alternate between them.
#[derive(Clone, Debug, Default)]
pub struct ConflictDetector {
    /// The latest owners of each address, and the times when they appeared.
    owners: HashMap<IpAddr, Vec<(MacAddress, Instant)>>,
    /// The conflicts from macOS, and the time of the latest report of each.
    reported: HashMap<(IpAddr, MacAddress), Instant>,
}

impl ConflictDetector {
    /// Reads the table of neighbors at the time `now`.
    pub fn observe(&mut self, neighbors: &[Neighbor], now: Instant) {
        for neighbor in neighbors {
            let owners = self.owners.entry(neighbor.address).or_default();
            if owners.last().is_none_or(|(mac, _)| *mac != neighbor.mac) {
                owners.push((neighbor.mac, now));
                // The last three owners are enough to see an alternation.
                if owners.len() > CHANGES + 1 {
                    owners.remove(0);
                }
            }
        }
    }

    /// Forgets the owners. Call the function if this Mac uses another access
    /// point. Some repeaters answer with their own hardware address for all
    /// devices behind them, so the owners change without a conflict.
    pub fn forget_owners(&mut self) {
        self.owners.clear();
    }

    /// Adds a conflict that macOS detected at the time `now` for an address of
    /// this Mac.
    pub fn report(&mut self, address: IpAddr, other: MacAddress, now: Instant) {
        self.reported.insert((address, other), now);
    }

    /// Returns the conflicts that exist at the time `now`.
    pub fn conflicts(&self, router: Option<IpAddr>, now: Instant) -> Vec<AddressConflict> {
        let is_recent = |at: Instant| now.duration_since(at) <= MEMORY;
        let alternating = self
            .owners
            .iter()
            .filter(|(_, owners)| match owners[..] {
                [(first, _), (_, change), (last, next_change)] => {
                    first == last
                        && next_change.duration_since(change) <= MEMORY
                        && is_recent(next_change)
                }
                _ => false,
            })
            .map(|(address, owners)| AddressConflict {
                address: *address,
                owners: owners[..CHANGES].iter().map(|(mac, _)| *mac).collect(),
                victim: if router == Some(*address) {
                    Victim::Router
                } else {
                    Victim::Other
                },
            });
        let reported =
            self.reported
                .iter()
                .filter(|(_, at)| is_recent(**at))
                .map(|((address, other), _)| AddressConflict {
                    address: *address,
                    owners: vec![*other],
                    victim: Victim::ThisMac,
                });
        let mut conflicts: Vec<_> = reported.chain(alternating).collect();
        conflicts.sort_by(|a, b| (a.address, &a.owners).cmp(&(b.address, &b.owners)));
        conflicts
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));

    fn mac(number: u8) -> MacAddress {
        MacAddress::new([0, 0, 0, 0, 0, number])
    }

    /// Reads the table once in each `interval`.
    fn observe(detector: &mut ConflictDetector, owners: &[u8], interval: Duration) -> Instant {
        let mut now = Instant::now();
        for owner in owners {
            now += interval;
            let neighbor = Neighbor {
                address: ADDRESS,
                mac: mac(*owner),
            };
            detector.observe(&[neighbor], now);
        }
        now
    }

    fn conflicts_after(owners: &[u8]) -> Vec<AddressConflict> {
        let mut detector = ConflictDetector::default();
        let now = observe(&mut detector, owners, Duration::from_secs(5));
        detector.conflicts(Some(ADDRESS), now)
    }

    #[test]
    fn sees_two_devices_that_alternate() {
        let conflicts = conflicts_after(&[1, 1, 2, 2, 1]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].owners.len(), 2);
        assert_eq!(conflicts[0].victim, Victim::Router);
    }

    #[test]
    fn accepts_a_device_that_replaces_another() {
        assert!(conflicts_after(&[1, 1, 1]).is_empty());
        assert!(conflicts_after(&[1, 2, 2]).is_empty());
        assert!(conflicts_after(&[1, 2, 3]).is_empty());
    }

    #[test]
    fn reports_a_conflict_of_this_mac_once() {
        let mut detector = ConflictDetector::default();
        let start = Instant::now();
        let again = start + MEMORY / 2;
        detector.report(ADDRESS, mac(9), start);
        detector.report(ADDRESS, mac(9), again);
        let conflicts = detector.conflicts(None, again + MEMORY);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].victim, Victim::ThisMac);
        let later = again + MEMORY + Duration::from_secs(1);
        assert!(detector.conflicts(None, later).is_empty());
    }

    #[test]
    fn forgets_a_conflict_that_the_user_solved() {
        let mut detector = ConflictDetector::default();
        let end = observe(&mut detector, &[1, 2, 1], Duration::from_secs(60));
        assert_eq!(detector.conflicts(None, end + MEMORY).len(), 1);
        let later = end + MEMORY + Duration::from_secs(1);
        assert!(detector.conflicts(None, later).is_empty());
    }

    #[test]
    fn accepts_two_replacements_with_a_long_time_between_them() {
        let mut detector = ConflictDetector::default();
        let now = observe(&mut detector, &[1, 2, 1], MEMORY * 2);
        assert!(detector.conflicts(None, now).is_empty());
    }

    #[test]
    fn accepts_the_owners_behind_another_access_point() {
        let mut detector = ConflictDetector::default();
        observe(&mut detector, &[1, 2], Duration::from_secs(5));
        detector.forget_owners();
        let now = observe(&mut detector, &[2, 1], Duration::from_secs(5));
        assert!(detector.conflicts(None, now).is_empty());
    }
}
