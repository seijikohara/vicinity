//! Checks that the repeated calls of the monitor do not fill the memory.
//!
//! The file contains one test, so no other test uses the memory of the process.

use std::{hint::black_box, mem::MaybeUninit, thread};

use vicinity_macos::{
    configuration::configuration,
    interfaces,
    wifi::{country, state, supported_channels},
};

/// The memory of the process in bytes that Activity Monitor shows.
fn footprint() -> u64 {
    let mut usage = MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: The buffer has the layout of the requested version.
    let result = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V2,
            usage.as_mut_ptr().cast(),
        )
    };
    assert_eq!(result, 0);
    // SAFETY: All fields are numbers, and the call succeeded.
    unsafe { usage.assume_init() }.ri_phys_footprint
}

/// The monitor calls the functions on a thread that lives as long as the app.
/// macOS frees its objects only if the functions drain an autorelease pool.
#[test]
fn a_thread_that_lives_long_keeps_no_objects_of_macos() {
    const CALLS: usize = 300;
    /// One call of `state` without a pool keeps about 29 KB.
    const LARGEST_GROWTH: u64 = 3_000_000;

    let read = || {
        black_box((state(), country(), supported_channels()));
        black_box(configuration()).unwrap();
        black_box(interfaces()).unwrap();
    };
    let growth = thread::spawn(move || {
        // The first calls load the frameworks and fill their caches.
        (0..20).for_each(|_| read());
        let before = footprint();
        (0..CALLS).for_each(|_| read());
        footprint().saturating_sub(before)
    });
    let growth = growth.join().unwrap();
    assert!(growth < LARGEST_GROWTH, "{growth} bytes");
}
