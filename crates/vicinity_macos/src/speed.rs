//! Measures the speed of the connection with a tool of macOS.

use std::{
    io::{self, Read as _},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};

use futures_channel::oneshot;
use vicinity_core::speed::Speed;

use crate::Error;

const TOOL: &str = "/usr/bin/networkQuality";
/// The time after which the tool ends its measurements. A stable result ends the
/// test earlier.
pub const LONGEST_TEST: Duration = Duration::from_secs(30);
/// The time that the tool needs besides the measurements, such as for the
/// connection to the server.
const SPARE_TIME: Duration = Duration::from_secs(15);
/// The largest output in bytes. The tool writes fewer than 100 KB.
const LARGEST_OUTPUT: u64 = 1024 * 1024;

/// A running speed test. The test ends when the value is dropped.
///
/// The test connects to servers of Apple and transfers as much data as the
/// connection permits, so run it only after a request of the user.
#[derive(Debug)]
pub struct SpeedTest {
    child: Arc<Mutex<Child>>,
}

impl SpeedTest {
    /// Starts a test on other threads. The receiver gets the result. The function
    /// does not block.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not start the tool.
    pub fn start() -> Result<(Self, oneshot::Receiver<Result<Speed, Error>>), Error> {
        let mut command = Command::new(TOOL);
        command.args(["-c", "-M", &LONGEST_TEST.as_secs().to_string()]);
        Self::run(command, LONGEST_TEST + SPARE_TIME)
    }

    fn run(
        mut command: Command,
        limit: Duration,
    ) -> Result<(Self, oneshot::Receiver<Result<Speed, Error>>), Error> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let output = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        // An early return drops the value, which ends the tool.
        let test = Self {
            child: Arc::clone(&child),
        };
        let output = output.ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))?;
        let (sender, receiver) = oneshot::channel();
        thread::Builder::new().name("speed".into()).spawn(move || {
            let result = wait_for_output(output, limit);
            // The output is complete, or the tool needs too much time.
            end(&child);
            // The receiver is gone after a cancellation.
            _ = sender.send(result.and_then(|output| {
                Speed::parse(&output).map_err(|error| Error::SpeedTest(error.to_string()))
            }));
        })?;
        Ok((test, receiver))
    }
}

impl Drop for SpeedTest {
    fn drop(&mut self) {
        end(&self.child);
    }
}

fn wait_for_output(output: ChildStdout, limit: Duration) -> Result<Vec<u8>, Error> {
    let (sender, receiver) = mpsc::channel();
    // The thread ends together with the tool.
    thread::Builder::new()
        .name("speed output".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = output.take(LARGEST_OUTPUT).read_to_end(&mut bytes);
            // The receiver is gone after the limit.
            _ = sender.send(result.map(|_| bytes));
        })?;
    match receiver.recv_timeout(limit) {
        Ok(result) => Ok(result?),
        Err(_) => Err(Error::SpeedTest("the test needs too much time".into())),
    }
}

/// Ends the tool, and removes it from the list of the processes. A second call
/// does nothing.
fn end(child: &Mutex<Child>) {
    let mut child: MutexGuard<'_, Child> = child.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(error) = child.kill().and_then(|()| child.wait()) {
        log::warn!("the speed test does not end: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use futures_executor::block_on;

    use super::*;

    /// A limit that no test reaches.
    const LONG: Duration = Duration::from_secs(60);

    /// Replaces the tool, so the test sends nothing to a network.
    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    fn is_running(process: u32) -> bool {
        let process = libc::pid_t::try_from(process).unwrap();
        // SAFETY: The signal 0 only checks whether the process exists.
        unsafe { libc::kill(process, 0) == 0 }
    }

    #[test]
    fn returns_the_values_of_the_tool() {
        let script = r#"printf '{ "dl_throughput" : 93400000, "responsiveness" : 480 }'"#;
        let (_test, result) = SpeedTest::run(shell(script), LONG).unwrap();
        let speed = block_on(result).unwrap().unwrap();
        assert_eq!(speed.download, Some(93_400_000.));
        assert_eq!(speed.responsiveness, Some(480.));
    }

    #[test]
    fn a_dropped_test_ends_the_tool_at_once() {
        // The shell becomes the program, like the tool without a child process.
        let (test, result) = SpeedTest::run(shell("exec /bin/sleep 60"), LONG).unwrap();
        let process = test.child.lock().unwrap().id();
        assert!(is_running(process));
        let start = Instant::now();
        drop(test);
        assert!(!is_running(process));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(block_on(result).unwrap().is_err());
    }

    #[test]
    fn the_limit_ends_the_tool() {
        let limit = Duration::from_millis(200);
        let (test, result) = SpeedTest::run(shell("exec /bin/sleep 60"), limit).unwrap();
        let process = test.child.lock().unwrap().id();
        let error = block_on(result).unwrap().unwrap_err();
        assert!(error.to_string().contains("too much time"), "{error}");
        assert!(!is_running(process));
    }

    #[test]
    fn a_failure_tells_the_next_step() {
        let script = r#"printf '{ "error_code" : -1009, "error_domain" : "NSURLErrorDomain" }'"#;
        for (script, text) in [(script, "NSURLErrorDomain -1009"), ("exit 1", "no speed")] {
            let (_test, result) = SpeedTest::run(shell(script), LONG).unwrap();
            let error = block_on(result).unwrap().unwrap_err().to_string();
            assert!(
                error.contains(text) && error.contains("try again"),
                "{error}"
            );
        }
        let missing = SpeedTest::run(Command::new("/nonexistent"), LONG);
        assert!(matches!(missing, Err(Error::Io(_))));
    }
}
