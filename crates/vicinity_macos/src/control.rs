//! Cancels operations from another thread.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Cancels an operation. All clones control the same operation.
#[derive(Clone, Debug, Default)]
pub struct Control {
    is_canceled: Arc<AtomicBool>,
}

impl Control {
    /// Asks the operation to end. The operation ends within about a second.
    pub fn cancel(&self) {
        self.is_canceled.store(true, Ordering::Relaxed);
    }

    /// Returns whether [`Control::cancel`] was called.
    pub fn is_canceled(&self) -> bool {
        self.is_canceled.load(Ordering::Relaxed)
    }
}
