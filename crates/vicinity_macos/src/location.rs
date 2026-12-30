//! The permission to use the location, which macOS requires for the names and
//! the addresses of Wi-Fi networks.

use std::fmt;

use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_location::{CLAuthorizationStatus, CLLocationManager, CLLocationManagerDelegate};

/// Opens the page of System Settings for the permission.
pub const SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices";

/// Whether macOS lets the app use the location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationAccess {
    /// The user did not decide yet. [`LocationPermission::request`] asks.
    NotDetermined,
    /// The user permitted the access.
    Allowed,
    /// The user denied the access, or turned off Location Services.
    Denied,
    /// The administrator of this Mac does not permit the access.
    Restricted,
}

impl LocationAccess {
    /// Returns what the user misses and how to change it.
    pub const fn explanation(self) -> Option<&'static str> {
        match self {
            Self::Allowed => None,
            Self::NotDetermined => Some(
                "macOS shows the names of Wi-Fi networks only to apps that can use your location. \
                 Vicinity does not read or store your location. Channels and signals are visible \
                 without the permission.",
            ),
            Self::Denied => Some(
                "macOS hides the names of Wi-Fi networks, because Vicinity cannot use your \
                 location. Turn on Location Services and Vicinity in System Settings > \
                 Privacy & Security > Location Services.",
            ),
            Self::Restricted => Some(
                "The administrator of this Mac does not permit the use of your location, so macOS \
                 hides the names of Wi-Fi networks.",
            ),
        }
    }

    const fn from_status(status: CLAuthorizationStatus) -> Self {
        match status {
            CLAuthorizationStatus::NotDetermined => Self::NotDetermined,
            CLAuthorizationStatus::Restricted => Self::Restricted,
            CLAuthorizationStatus::Denied => Self::Denied,
            _ => Self::Allowed,
        }
    }
}

type OnChange = Box<dyn Fn(LocationAccess)>;

define_class!(
    // SAFETY: `NSObject` has no requirements for subclasses, and the class does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VicinityLocationDelegate"]
    #[ivars = OnChange]
    struct Delegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The method has the signature of the protocol.
    unsafe impl CLLocationManagerDelegate for Delegate {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn did_change(&self, manager: &CLLocationManager) {
            (self.ivars())(access(manager));
        }
    }
);

fn access(manager: &CLLocationManager) -> LocationAccess {
    // SAFETY: The method has no requirements.
    LocationAccess::from_status(unsafe { manager.authorizationStatus() })
}

/// Reads and requests the permission. Use it on the main thread, and keep it as
/// long as the app shows Wi-Fi networks.
pub struct LocationPermission {
    manager: Retained<CLLocationManager>,
    /// The manager does not keep its delegate alive.
    _delegate: Retained<Delegate>,
}

impl fmt::Debug for LocationPermission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LocationPermission")
            .field("access", &self.access())
            .finish_non_exhaustive()
    }
}

impl LocationPermission {
    /// Starts to watch the permission. macOS calls `on_change` on the main
    /// thread, first with the current state and then after each change.
    ///
    /// Returns `None` outside the main thread.
    pub fn new(on_change: impl Fn(LocationAccess) + 'static) -> Option<Self> {
        let main_thread = MainThreadMarker::new()?;
        let delegate = Delegate::alloc(main_thread).set_ivars(Box::new(on_change) as OnChange);
        // SAFETY: `init` of `NSObject` has this signature.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        // SAFETY: The main thread has a run loop, which the manager needs. The
        // manager refers to the delegate only as long as the delegate exists.
        let manager = unsafe {
            let manager = CLLocationManager::new();
            manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            manager
        };
        Some(Self {
            manager,
            _delegate: delegate,
        })
    }

    /// Returns the current state.
    pub fn access(&self) -> LocationAccess {
        access(&self.manager)
    }

    /// Makes macOS ask the user. macOS asks only once, so the call has no effect
    /// after the decision.
    ///
    /// `Info.plist` must contain `NSLocationWhenInUseUsageDescription`.
    pub fn request(&self) {
        // SAFETY: The method has no requirements.
        unsafe { self.manager.requestWhenInUseAuthorization() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_each_state_without_access() {
        for (status, expected) in [
            (
                CLAuthorizationStatus::NotDetermined,
                LocationAccess::NotDetermined,
            ),
            (
                CLAuthorizationStatus::Restricted,
                LocationAccess::Restricted,
            ),
            (CLAuthorizationStatus::Denied, LocationAccess::Denied),
            (
                CLAuthorizationStatus::AuthorizedAlways,
                LocationAccess::Allowed,
            ),
        ] {
            let access = LocationAccess::from_status(status);
            assert_eq!(access, expected);
            let is_allowed = access == LocationAccess::Allowed;
            assert_eq!(access.explanation().is_none(), is_allowed);
        }
    }

    #[test]
    fn exists_only_on_the_main_thread() {
        // The test runner uses another thread.
        assert!(LocationPermission::new(|_| {}).is_none());
    }
}
