//! Raises the number of files that the app can open at once.
//!
//! macOS starts an app with a limit of 256 files, and each connection is a file.
//! The checks of four devices alone can use 256 connections. The app could then
//! neither continue the checks nor save its files.

use std::{io, mem::size_of, ptr};

/// The number of files after the start. The system function `select` supports no
/// larger number.
const FILES: libc::rlim_t = 1_024;

/// Raises the number of files that this process can open at once.
///
/// Call the function at the start of the app. The app also works with the earlier
/// limit, so the function only logs a failure.
pub fn raise_file_limit() {
    if let Err(error) = raise() {
        log::warn!("the limit for open files stays the same: {error}");
    }
}

fn raise() -> io::Result<()> {
    let mut limit = limit()?;
    if let Some(files) = higher_limit(limit, most_files()?) {
        limit.rlim_cur = files;
        // SAFETY: `limit` is valid for the read during the call.
        let result = unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Returns the new limit, or `None` if the current one is high enough. `most` is
/// the largest number that macOS permits for a process.
fn higher_limit(current: libc::rlimit, most: libc::rlim_t) -> Option<libc::rlim_t> {
    let files = FILES.min(current.rlim_max).min(most);
    (files > current.rlim_cur).then_some(files)
}

fn limit() -> io::Result<libc::rlimit> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is valid for the write. The function writes nothing else.
    let result = unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) };
    if result == 0 {
        Ok(limit)
    } else {
        Err(io::Error::last_os_error())
    }
}

fn most_files() -> io::Result<libc::rlim_t> {
    let mut files: libc::c_int = 0;
    let mut length = size_of::<libc::c_int>();
    // SAFETY: The name ends with a zero. `files` is valid for a write of `length`
    // bytes, and the call sets no new value.
    let result = unsafe {
        libc::sysctlbyname(
            c"kern.maxfilesperproc".as_ptr(),
            (&raw mut files).cast(),
            &raw mut length,
            ptr::null_mut(),
            0,
        )
    };
    if result == 0 {
        libc::rlim_t::try_from(files).map_err(io::Error::other)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn never_exceeds_the_limits_of_the_system() {
        let higher = |current, hard, most| {
            let limit = libc::rlimit {
                rlim_cur: current,
                rlim_max: hard,
            };
            higher_limit(limit, most)
        };
        assert_eq!(higher(256, libc::RLIM_INFINITY, 10_000), Some(1_024));
        assert_eq!(higher(256, 512, 10_000), Some(512));
        assert_eq!(higher(256, libc::RLIM_INFINITY, 300), Some(300));
        assert_eq!(higher(1_024, libc::RLIM_INFINITY, 10_000), None);
        assert_eq!(higher(4_096, libc::RLIM_INFINITY, 10_000), None);
    }

    #[test]
    fn raises_the_limit_of_an_app() {
        const LIMIT_OF_AN_APP: libc::rlim_t = 256;
        if limit().unwrap().rlim_cur > LIMIT_OF_AN_APP {
            // The other tests need the limit of this process, so another process
            // runs the test with the limit of an app.
            let result = Command::new("/bin/sh")
                .args(["-c", "ulimit -Sn 256 && exec \"$0\" --exact \"$1\""])
                .arg(std::env::current_exe().unwrap())
                .arg("file_limit::tests::raises_the_limit_of_an_app")
                .stdout(Stdio::null())
                .status();
            assert!(result.unwrap().success());
            return;
        }
        raise_file_limit();
        assert_eq!(limit().unwrap().rlim_cur, FILES);
    }
}
