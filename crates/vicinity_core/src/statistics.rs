//! Statistics of repeated measurements.

use std::{collections::VecDeque, time::Duration};

/// The latest results of a measurement that repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Samples {
    capacity: usize,
    results: VecDeque<Option<Duration>>,
    total: u64,
}

impl Samples {
    /// Creates an empty series that keeps the latest `capacity` results.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            results: VecDeque::new(),
            total: 0,
        }
    }

    /// Adds the time until the answer, or `None` if no answer came.
    pub fn push(&mut self, result: Option<Duration>) {
        if self.results.len() == self.capacity {
            self.results.pop_front();
        }
        self.results.push_back(result);
        self.total += 1;
    }

    /// Returns the number of all results since the start, including the results
    /// that the series no longer contains.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Returns the latest result. The inner value is `None` for a lost request.
    pub fn latest(&self) -> Option<Option<Duration>> {
        self.results.back().copied()
    }

    /// Removes all results.
    pub fn clear(&mut self) {
        self.results.clear();
    }

    /// Returns the results from the oldest to the latest. `None` is a lost
    /// request.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<Duration>> {
        self.results.iter().copied()
    }

    /// Summarizes the results.
    pub fn statistics(&self) -> Statistics {
        let answers: Vec<Duration> = self.results.iter().flatten().copied().collect();
        let changes: Duration = answers
            .windows(2)
            .map(|pair| pair[1].abs_diff(pair[0]))
            .sum();
        let mut ascending = answers.clone();
        ascending.sort_unstable();
        Statistics {
            sent: self.results.len(),
            lost: self.results.len() - answers.len(),
            lost_in_a_row: self
                .results
                .iter()
                .rev()
                .take_while(|result| result.is_none())
                .count(),
            latest: self.results.back().copied().flatten(),
            median: ascending.get(ascending.len() / 2).copied(),
            highest: ascending.last().copied(),
            jitter: u32::try_from(answers.len())
                .ok()
                .and_then(|count| changes.checked_div(count.checked_sub(1)?)),
        }
    }
}

/// The summary of a series of requests to one destination.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    /// The number of requests.
    pub sent: usize,
    /// The number of requests without an answer.
    pub lost: usize,
    /// The number of requests without an answer since the latest answer.
    pub lost_in_a_row: usize,
    /// The time until the latest answer. `None` if the latest request is lost.
    pub latest: Option<Duration>,
    /// The time that half of the answers needed at most.
    pub median: Option<Duration>,
    /// The time until the slowest answer.
    pub highest: Option<Duration>,
    /// The mean change between two answers in a row.
    pub jitter: Option<Duration>,
}

impl Statistics {
    /// The number of lost requests in a row that counts as an outage. One or two
    /// lost requests are usual on Wi-Fi.
    pub const OUTAGE: usize = 3;

    /// Returns the share of lost requests, from 0 to 1.
    pub fn loss(&self) -> f64 {
        if self.sent == 0 {
            return 0.;
        }
        // A window contains far fewer results than f64 can count exactly.
        #[allow(clippy::cast_precision_loss)]
        let loss = self.lost as f64 / self.sent as f64;
        loss
    }

    /// Returns whether the destination does not answer now.
    pub fn is_down(&self) -> bool {
        self.lost_in_a_row >= Self::OUTAGE
    }

    /// Returns whether the destination answers now.
    pub fn is_up(&self) -> bool {
        self.sent > 0 && !self.is_down() && self.lost < self.sent
    }

    /// Returns whether the destination answered at least once.
    pub fn has_answered(&self) -> bool {
        self.lost < self.sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(milliseconds: &[Option<u64>]) -> Samples {
        let mut samples = Samples::new(60);
        for result in milliseconds {
            samples.push(result.map(Duration::from_millis));
        }
        samples
    }

    #[test]
    fn summarizes_answers_and_losses() {
        let statistics = samples(&[Some(10), None, Some(30), Some(20), None]).statistics();
        assert_eq!(statistics.sent, 5);
        assert_eq!(statistics.lost, 2);
        assert_eq!(statistics.lost_in_a_row, 1);
        assert!((statistics.loss() - 0.4).abs() < f64::EPSILON);
        assert_eq!(statistics.latest, None);
        assert_eq!(statistics.median, Some(Duration::from_millis(20)));
        assert_eq!(statistics.highest, Some(Duration::from_millis(30)));
        // The changes are 20 ms and 10 ms.
        assert_eq!(statistics.jitter, Some(Duration::from_millis(15)));
        assert!(statistics.is_up());
    }

    #[test]
    fn has_no_times_without_answers() {
        let statistics = samples(&[]).statistics();
        assert_eq!(statistics, Statistics::default());
        assert!(!statistics.is_up() && !statistics.is_down());

        let statistics = samples(&[None, None]).statistics();
        assert_eq!(statistics.median, None);
        assert!(!statistics.is_up() && !statistics.is_down());
        assert!(samples(&[Some(1), None, None, None]).statistics().is_down());
        assert_eq!(samples(&[Some(1)]).statistics().jitter, None);
    }

    #[test]
    fn keeps_only_the_latest_results() {
        let mut samples = Samples::new(2);
        for milliseconds in 1..=3 {
            samples.push(Some(Duration::from_millis(milliseconds)));
        }
        let results: Vec<_> = samples.iter().flatten().collect();
        assert_eq!(results, [2, 3].map(Duration::from_millis));
        assert_eq!(samples.total(), 3);
        assert_eq!(samples.latest(), Some(Some(Duration::from_millis(3))));
        samples.push(None);
        assert_eq!(samples.latest(), Some(None));
        assert_eq!(Samples::new(2).latest(), None);
    }
}
