//! Decides how many connections a port check opens at once, and how long it
//! waits for an answer.
//!
//! A small device, such as a lamp or an old router, has memory for few
//! connections. Too many connections make the device stop to answer, also for its
//! normal users. The pace therefore starts low, rises only as long as the device
//! answers without delay, and drops if the device loses requests.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// The number of ports that a check asks before it regards a device without any
/// answer as silent.
pub const SILENT_PORTS: usize = 200;

/// The connections at the start. Small devices handle the number.
const FIRST_CONNECTIONS: f64 = 12.;
/// The most connections at once. A larger number saves no time with the usual
/// delay of a local network.
const MOST_CONNECTIONS: f64 = 64.;
/// The fewest connections at once, for a device that loses requests.
const FEWEST_CONNECTIONS: f64 = 2.;
/// The factor after a lost request.
const REDUCTION: f64 = 0.5;

/// The limits of the time for an answer. A device behind Wi-Fi can need more than
/// 100 ms for one answer, although its usual time is short.
const SHORTEST_TIMEOUT: Duration = Duration::from_millis(150);
/// The longest time for an answer, which also applies before the first answer.
pub const LONGEST_TIMEOUT: Duration = Duration::from_secs(1);
/// The ratio of the timeout to the usual time of an answer.
const TIMEOUT_FACTOR: u32 = 4;
/// The share of one answer in the usual time of an answer.
const SMOOTHING: u32 = 8;

/// An answer without delay takes at most the fastest time multiplied by the
/// factor. A longer time shows that the device has a queue of requests.
const DELAY_FACTOR: u32 = 3;
/// A shorter answer is never a delay, because the clocks of the system vary.
const SHORT_ANSWER: Duration = Duration::from_millis(10);

/// The number of results that show whether a device usually answers.
const RECENT: u32 = u64::BITS;
/// The number of answers before the first reduction. Answers arrive before the end
/// of a timeout, so the first results of a device with a firewall and few open
/// ports look like losses.
const FEWEST_ANSWERS: u32 = 16;
/// The number of ports without an answer, one after the other, that proves a
/// firewall. The pace then returns to the first number of connections.
const FIREWALL_PORTS: u32 = 16;

/// The pace of one check.
#[derive(Clone, Debug)]
pub struct PortPace {
    connections: f64,
    /// The usual time of an answer. A slow answer raises the value at once.
    usual: Option<Duration>,
    fastest: Duration,
    /// The latest results. A set bit stands for an answer.
    recent: u64,
    results: u32,
    answers: u32,
    /// The number of ports since the last answer that the device ignored.
    ignored: u32,
    reduced_at: Option<Instant>,
}

impl Default for PortPace {
    fn default() -> Self {
        Self {
            connections: FIRST_CONNECTIONS,
            usual: None,
            fastest: Duration::MAX,
            recent: 0,
            results: 0,
            answers: 0,
            ignored: 0,
            reduced_at: None,
        }
    }
}

impl PortPace {
    /// Returns the number of connections that the check can open at once.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the number is from 2 to 64"
    )]
    pub fn connections(&self) -> usize {
        self.connections as usize
    }

    /// Returns the time to wait for an answer.
    pub fn timeout(&self) -> Duration {
        self.usual.map_or(LONGEST_TIMEOUT, |usual| {
            usual
                .saturating_mul(TIMEOUT_FACTOR)
                .clamp(SHORTEST_TIMEOUT, LONGEST_TIMEOUT)
        })
    }

    /// Notes that the device accepted or refused a connection after `time`.
    pub fn answered(&mut self, time: Duration) {
        self.note(true);
        self.answers = self.answers.saturating_add(1);
        self.ignored = 0;
        self.fastest = self.fastest.min(time);
        self.usual = Some(self.usual.map_or(time, |usual| {
            (usual - usual / SMOOTHING + time / SMOOTHING).max(time)
        }));
        let is_prompt = time <= (self.fastest * DELAY_FACTOR).max(SHORT_ANSWER);
        if is_prompt {
            // One more connection after each round of answers.
            self.connections = (self.connections + 1. / self.connections).min(MOST_CONNECTIONS);
        }
    }

    /// Notes that no answer came to a connection that started at `started`.
    /// Returns whether the request is probably lost, so that the check must ask
    /// the port again.
    ///
    /// A device with a firewall ignores most ports. Silence is then normal, and a
    /// lower pace or a second request would only prolong the check. The first
    /// answers are too few for a judgment of the pace, so the check then only asks
    /// again.
    pub fn silent(&mut self, started: Instant, now: Instant) -> bool {
        let is_loss = self.usually_answers();
        self.note(false);
        if !is_loss {
            self.ignored = self.ignored.saturating_add(1);
            self.connections = if self.ignored >= FIREWALL_PORTS {
                FIRST_CONNECTIONS
            } else {
                self.connections.min(FIRST_CONNECTIONS)
            };
            return false;
        }
        if self.answers < FEWEST_ANSWERS {
            return true;
        }
        // Connections from before the reduction say nothing about its effect.
        if self
            .reduced_at
            .is_none_or(|reduced_at| started >= reduced_at)
        {
            self.connections = (self.connections * REDUCTION).max(FEWEST_CONNECTIONS);
            self.reduced_at = Some(now);
        }
        true
    }

    /// Returns whether at least half of the latest results are answers.
    fn usually_answers(&self) -> bool {
        self.results > 0 && self.recent.count_ones() * 2 >= self.results.min(RECENT)
    }

    fn note(&mut self, is_answer: bool) {
        self.recent = self.recent << 1 | u64::from(is_answer);
        self.results = self.results.saturating_add(1);
    }
}

/// Estimates when a check ends.
#[derive(Clone, Debug, Default)]
pub struct TimeLeft {
    /// The number of finished ports at some times, from old to new.
    samples: VecDeque<(Instant, usize)>,
}

/// The time between two samples.
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
/// The number of samples. The pace changes, so old samples mislead.
const SAMPLES: usize = 15;
/// The shortest time that permits an estimate.
const SHORTEST_SPAN: Duration = Duration::from_secs(2);

impl TimeLeft {
    /// Notes the number of finished ports, and returns the time for the others.
    /// Returns `None` before an estimate is possible.
    pub fn estimate(&mut self, now: Instant, done: usize, total: usize) -> Option<Duration> {
        let is_due = self
            .samples
            .back()
            .is_none_or(|(at, _)| now.duration_since(*at) >= SAMPLE_INTERVAL);
        if is_due {
            self.samples.push_back((now, done));
            if self.samples.len() > SAMPLES {
                self.samples.pop_front();
            }
        }
        let (start, done_before) = *self.samples.front()?;
        let span = now.duration_since(start);
        let progress = u32::try_from(done.saturating_sub(done_before)).ok()?;
        if span < SHORTEST_SPAN || progress == 0 {
            return None;
        }
        let rest = u32::try_from(total.saturating_sub(done)).ok()?;
        Some(span.mul_f64(f64::from(rest) / f64::from(progress)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: Duration = Duration::from_millis(3);

    fn answer(pace: &mut PortPace, count: usize, time: Duration) {
        for _ in 0..count {
            pace.answered(time);
        }
    }

    #[test]
    fn rises_only_while_the_device_answers_without_delay() {
        let mut pace = PortPace::default();
        assert_eq!(pace.connections(), 12);
        answer(&mut pace, 100, FAST);
        assert!((13..30).contains(&pace.connections()), "{pace:?}");
        answer(&mut pace, 10_000, FAST);
        assert_eq!(pace.connections(), 64);

        let mut pace = PortPace::default();
        pace.answered(FAST);
        let before = pace.connections();
        answer(&mut pace, 1_000, Duration::from_millis(40));
        assert_eq!(pace.connections(), before);
    }

    #[test]
    fn halves_once_for_the_losses_of_one_round() {
        let mut pace = PortPace::default();
        answer(&mut pace, 10_000, FAST);
        let start = Instant::now();
        let later = start + SHORTEST_TIMEOUT;
        assert!(pace.silent(start, later));
        assert!(pace.silent(start, later));
        assert_eq!(pace.connections(), 32);
        for _ in 0..8 {
            assert!(pace.silent(later, later));
        }
        assert_eq!(pace.connections(), 2);
    }

    #[test]
    fn silence_of_a_firewall_is_no_loss() {
        let mut pace = PortPace::default();
        let now = Instant::now();
        assert!(!pace.silent(now, now));
        answer(&mut pace, 1, FAST);
        for _ in 0..200 {
            pace.silent(now, now + LONGEST_TIMEOUT);
        }
        assert!(!pace.silent(now, now));
        // The next answers of other ports do not change the judgment.
        answer(&mut pace, 3, FAST);
        assert!(!pace.silent(now, now));
        assert!(pace.connections() >= 2);
    }

    #[test]
    fn asks_again_but_keeps_the_pace_after_few_answers() {
        let mut pace = PortPace::default();
        let now = Instant::now();
        answer(&mut pace, 15, FAST);
        let connections = pace.connections();
        assert!(pace.silent(now, now));
        assert_eq!(pace.connections(), connections);
        pace.answered(FAST);
        assert!(pace.silent(now, now));
        assert!(pace.connections() < connections);
    }

    /// The result of a check of a simulated device.
    #[derive(Debug)]
    struct Simulation {
        time: Duration,
        /// The ports without an answer.
        silent: Vec<usize>,
        pace: PortPace,
    }

    /// Checks all ports in the same way as `check_ports`, but without a wait.
    ///
    /// `device` gets the number of a port, and the number of the connections that
    /// it handles at the same time. It returns the time of its answer.
    fn check(device: impl Fn(usize, usize) -> Option<Duration>) -> Simulation {
        const PORTS: usize = 65_535;
        struct Attempt {
            port: usize,
            started: Instant,
            ends: Instant,
            has_answer: bool,
            is_second: bool,
        }
        let start = Instant::now();
        let mut now = start;
        let mut pace = PortPace::default();
        let (mut attempts, mut again) = (Vec::<Attempt>::new(), VecDeque::new());
        let (mut next, mut silent) = (1, Vec::new());
        loop {
            while attempts.len() < pace.connections() {
                let (port, timeout, is_second) = if let Some(port) = again.pop_front() {
                    (port, LONGEST_TIMEOUT, true)
                } else if next <= PORTS {
                    next += 1;
                    (next - 1, pace.timeout(), false)
                } else {
                    break;
                };
                let busy = attempts.iter().filter(|attempt| attempt.has_answer);
                let answer = device(port, busy.count()).filter(|time| *time < timeout);
                attempts.push(Attempt {
                    port,
                    started: now,
                    ends: now + answer.unwrap_or(timeout),
                    has_answer: answer.is_some(),
                    is_second,
                });
            }
            let Some(end) = attempts.iter().map(|attempt| attempt.ends).min() else {
                break;
            };
            now = end;
            for attempt in attempts.extract_if(.., |attempt| attempt.ends <= now) {
                if attempt.has_answer {
                    pace.answered(now - attempt.started);
                } else if pace.silent(attempt.started, now) && !attempt.is_second {
                    again.push_back(attempt.port);
                } else {
                    silent.push(attempt.port);
                }
            }
        }
        Simulation {
            time: now - start,
            silent,
            pace,
        }
    }

    const MINUTE: Duration = Duration::from_mins(1);

    #[test]
    fn a_firewall_behind_open_ports_does_not_slow_the_check() {
        let result = check(|port, _| [3, 8].contains(&port).then_some(FAST));
        assert_eq!(result.silent.len(), 65_533);
        assert_eq!(result.pace.connections(), 12);
        assert!(result.time < 15 * MINUTE, "{:?}", result.time);
    }

    #[test]
    fn a_firewall_behind_closed_ports_does_not_slow_the_check() {
        let result = check(|port, _| (port <= 100).then_some(FAST));
        assert_eq!(result.silent.len(), 65_435);
        assert_eq!(result.pace.connections(), 12);
        assert!(result.time < 15 * MINUTE, "{:?}", result.time);
    }

    #[test]
    fn a_device_that_loses_requests_gets_fewer_connections() {
        const MOST: usize = 4;
        let result = check(|_, busy| (busy < MOST).then_some(Duration::from_millis(20)));
        assert!(result.pace.connections() < 12, "{:?}", result.pace);
        // The second request can also be lost before the pace is low enough.
        assert!(result.silent.len() < 12, "{:?}", result.silent);
    }

    #[test]
    fn the_timeout_follows_the_answers() {
        let mut pace = PortPace::default();
        assert_eq!(pace.timeout(), Duration::from_secs(1));
        pace.answered(FAST);
        assert_eq!(pace.timeout(), Duration::from_millis(150));
        // One slow answer is enough for a longer timeout.
        pace.answered(Duration::from_millis(100));
        assert_eq!(pace.timeout(), Duration::from_millis(400));
        pace.answered(Duration::from_millis(900));
        assert_eq!(pace.timeout(), Duration::from_secs(1));
        answer(&mut pace, 100, FAST);
        assert_eq!(pace.timeout(), Duration::from_millis(150));
    }

    #[test]
    fn estimates_the_time_from_the_latest_progress() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut left = TimeLeft::default();
        assert_eq!(left.estimate(at(0), 0, 1_000), None);
        assert_eq!(left.estimate(at(1), 10, 1_000), None);
        let estimate = left.estimate(at(2), 20, 1_000);
        assert_eq!(estimate, Some(Duration::from_secs(98)));
        // The pace rises to 100 ports in each second.
        let mut estimate = None;
        for second in 3..40 {
            estimate = left.estimate(at(second), 20 + (second as usize - 2) * 100, 10_000);
        }
        let expected = Duration::from_millis(62_800);
        assert_eq!(estimate, Some(expected));
        assert_eq!(left.estimate(at(60), 10_000, 10_000), Some(Duration::ZERO));
    }
}
