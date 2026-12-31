//! The speed test of the connection.

use std::{any::Any, collections::VecDeque, sync::Arc};

use gpui_kit::{Context, Entity, Subscription, Task};
use jiff::{SignedDuration, Timestamp};
use vicinity_core::{diagnosis::Measurements, network::NetworkConfiguration, speed::Speed};
use vicinity_macos::{
    Error,
    monitor::{LONGEST_WINDOW, Snapshot},
};

use super::{Connection, SPAN};
use crate::engine::{Engine, SpeedTesting};

/// The time in which a finished test still affects the measurements. The monitor
/// keeps the results of the test for the same time.
pub const AFTER_EFFECT: SignedDuration =
    SignedDuration::from_secs(LONGEST_WINDOW.as_secs().cast_signed());

/// Measures the speed after a request of the user.
pub struct SpeedMeter {
    engine: Arc<dyn Engine>,
    connection: Entity<Connection>,
    running: Option<Running>,
    record: SpeedRecord,
    /// The network of the record.
    configuration: Option<NetworkConfiguration>,
    /// The measurements that no test affects.
    before: Measurements,
    /// Why the latest test failed.
    error: Option<String>,
    _subscriptions: [Subscription; 2],
}

/// A running test.
struct Running {
    /// The test ends when the value is dropped.
    _test: Box<dyn Any + Send>,
    _task: Task<()>,
}

/// The finished tests, and the times in which a test ran.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpeedRecord {
    pub result: Option<SpeedResult>,
    /// The start and the end of each test in the chart. A running test has no
    /// end.
    periods: VecDeque<(Timestamp, Option<Timestamp>)>,
}

/// The result of a test.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeedResult {
    pub speed: Speed,
    /// The end of the test.
    pub at: Timestamp,
    pub explanation: String,
}

impl SpeedRecord {
    fn begin(&mut self, now: Timestamp) {
        self.periods.push_back((now, None));
        while let Some((_, Some(end))) = self.periods.front()
            && now.duration_since(*end) > SPAN
        {
            self.periods.pop_front();
        }
    }

    fn end(&mut self, now: Timestamp) {
        if let Some((_, end @ None)) = self.periods.back_mut() {
            *end = Some(now);
        }
    }

    /// Returns the start and the end of each test. A running test ends `now`.
    pub fn periods(&self, now: Timestamp) -> Vec<(Timestamp, Timestamp)> {
        let periods = self.periods.iter();
        periods
            .map(|(start, end)| (*start, end.unwrap_or(now)))
            .collect()
    }

    /// Returns whether a test affects the findings at the time `at`. The data of
    /// the test makes the answers of all servers slower.
    pub fn affects(&self, at: Timestamp) -> bool {
        self.periods.iter().any(|(start, end)| {
            *start <= at && end.is_none_or(|end| at.duration_since(end) < AFTER_EFFECT)
        })
    }
}

impl SpeedMeter {
    pub fn new(
        engine: Arc<dyn Engine>,
        connection: Entity<Connection>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(&connection, |this, connection, cx| {
                let snapshot = connection.read(cx).snapshot();
                if let Some(configuration) = snapshot.map(|other| other.configuration.clone()) {
                    this.follow(&configuration, cx);
                }
            }),
            cx.on_app_quit(|this, _| {
                // The tool of macOS would continue without the app.
                this.running = None;
                async {}
            }),
        ];
        Self {
            engine,
            connection,
            running: None,
            record: SpeedRecord::default(),
            configuration: None,
            before: Measurements::default(),
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// Removes the results of another network.
    fn follow(&mut self, configuration: &NetworkConfiguration, cx: &mut Context<Self>) {
        let is_other = self
            .configuration
            .as_ref()
            .is_some_and(|before| !before.is_same_network(configuration));
        if is_other {
            let was_running = self.running.take().is_some();
            self.configuration = None;
            self.record = SpeedRecord::default();
            self.error = was_running.then(|| {
                "The connection of this Mac changed during the speed test. Measure the speed again"
                    .to_owned()
            });
            cx.notify();
        }
    }

    /// Starts a test. The function does nothing without a connection or during
    /// a test.
    pub fn start(&mut self, now: Timestamp, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        let connection = self.connection.read(cx);
        let latest = connection.latest();
        let Some(Snapshot {
            configuration,
            measurements,
            ..
        }) = connection
            .snapshot()
            .filter(|snapshot| snapshot.measurements.is_connected)
        else {
            return;
        };
        // The effects of the previous test do not describe the connection.
        if !latest.is_some_and(|latest| self.record.affects(latest)) {
            self.before = measurements.clone();
        }
        self.configuration = Some(configuration.clone());
        self.error = None;
        match self.engine.test_speed() {
            Ok(SpeedTesting { result, test }) => {
                self.record.begin(now);
                let task = cx.spawn(async move |this, cx| {
                    let result = result.await.unwrap_or_else(|_| {
                        let reason = "the test ended without a result";
                        Err(Error::SpeedTest(reason.to_owned()))
                    });
                    // The window can be closed.
                    let _ = this.update(cx, |this, cx| {
                        this.finish(result, Timestamp::now(), cx);
                    });
                });
                self.running = Some(Running {
                    _test: test,
                    _task: task,
                });
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn finish(&mut self, result: Result<Speed, Error>, now: Timestamp, cx: &mut Context<Self>) {
        self.running = None;
        self.record.end(now);
        match result {
            Ok(speed) => {
                self.record.result = Some(SpeedResult {
                    explanation: speed.explain(&self.before),
                    speed,
                    at: now,
                });
            }
            Err(error) => {
                log::warn!("the speed test failed: {error}");
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// Ends the test without a result. The earlier result stays.
    pub fn stop(&mut self, now: Timestamp, cx: &mut Context<Self>) {
        if self.running.take().is_some() {
            self.record.end(now);
            cx.notify();
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn record(&self) -> &SpeedRecord {
        &self.record
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    #[test]
    fn a_test_affects_the_results_until_they_leave_the_monitor() {
        let mut record = SpeedRecord::default();
        assert!(!record.affects(time(0)));
        record.begin(time(10));
        assert!(!record.affects(time(9)));
        assert!(record.affects(time(500)));
        record.end(time(30));
        // The monitor keeps 60 results of a name server, one for every 2 seconds.
        assert!(record.affects(time(149)));
        assert!(!record.affects(time(150)));
        assert_eq!(record.periods(time(155)), [(time(10), time(30))]);
    }

    #[test]
    fn a_new_test_removes_the_old_ones_of_the_chart() {
        let mut record = SpeedRecord::default();
        for (start, end) in [(0, 20), (100, 120)] {
            record.begin(time(start));
            record.end(time(end));
        }
        record.begin(time(400));
        let expected = [(time(100), time(120)), (time(400), time(405))];
        assert_eq!(record.periods(time(405)), expected);
    }
}
