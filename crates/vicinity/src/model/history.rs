//! The measurements of the latest minutes for the chart.

use std::collections::{HashMap, VecDeque};

use jiff::{SignedDuration, Timestamp};
use vicinity_core::{diagnosis::Stage, network::NetworkConfiguration};
use vicinity_macos::monitor::{Path, Snapshot};

/// The time that the chart covers. The monitor itself keeps only one minute.
pub const SPAN: SignedDuration = SignedDuration::from_mins(5);

/// The results of one part of the connection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    points: VecDeque<Point>,
}

/// One result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub at: Timestamp,
    /// The value in the unit of the part: milliseconds, dBm, or Mbit/s. `None`
    /// means that no answer came.
    pub value: Option<f32>,
}

impl Series {
    pub fn points(&self) -> impl DoubleEndedIterator<Item = Point> + ExactSizeIterator {
        self.points.iter().copied()
    }

    fn push(&mut self, point: Point) {
        self.points.push_back(point);
        while self
            .points
            .front()
            .is_some_and(|first| point.at.duration_since(first.at) > SPAN)
        {
            self.points.pop_front();
        }
    }
}

/// The results of all parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    series: HashMap<Stage, Series>,
    /// The network of the results.
    configuration: NetworkConfiguration,
    /// The number of results that each destination had in the last snapshot.
    totals: Vec<(Stage, std::net::IpAddr, u64)>,
}

impl History {
    pub fn series(&self, stage: Stage) -> Option<&Series> {
        self.series.get(&stage)
    }

    /// Adds the new results of a snapshot.
    pub fn record(&mut self, snapshot: &Snapshot, at: Timestamp) {
        let totals: Vec<_> = snapshot
            .paths
            .iter()
            .map(|path| (path.stage, path.address, path.samples.total()))
            .collect();
        let restarted = self.totals.iter().any(|(stage, address, before)| {
            totals
                .iter()
                .any(|(s, a, total)| (s, a) == (stage, address) && total < before)
        });
        if restarted {
            // The monitor counts from the beginning after a pause, after the
            // sleep of this Mac, and after a change of the network.
            self.totals.clear();
        }
        if !self.configuration.is_same_network(&snapshot.configuration) {
            self.series.clear();
            self.configuration = snapshot.configuration.clone();
        }
        for stage in Stage::ALL {
            if let Some(value) = self.latest(stage, snapshot) {
                let series = self.series.entry(stage).or_default();
                series.push(Point { at, value });
            }
        }
        self.totals = totals;
    }

    /// Returns the new result of a part, or `None` without a new result.
    ///
    /// The server behind the numbers of the diagnosis represents the part. The
    /// chart and the diagnosis therefore show the same losses.
    fn latest(&self, stage: Stage, snapshot: &Snapshot) -> Option<Option<f32>> {
        let wifi = snapshot.wifi.as_ref();
        match stage {
            #[allow(clippy::cast_precision_loss, reason = "a signal has three digits")]
            Stage::Signal => return Some(Some(wifi?.rssi as f32)),
            #[allow(
                clippy::cast_possible_truncation,
                reason = "the chart needs few digits"
            )]
            Stage::AccessPoint => return Some(Some(wifi?.rate? as f32)),
            _ => {}
        }
        let is_new = |path: &&Path| {
            let before = self
                .totals
                .iter()
                .find(|(s, address, _)| (*s, *address) == (stage, path.address));
            path.stage == stage && before.is_none_or(|(.., total)| path.samples.total() > *total)
        };
        let representative = snapshot.measurements.statistics(stage)?;
        let result = snapshot
            .paths
            .iter()
            .filter(is_new)
            .find(|path| path.samples.statistics() == *representative)?
            .samples
            .latest()?;
        Some(result.map(|time| time.as_secs_f32() * 1_000.))
    }
}

#[cfg(test)]
mod tests {
    use std::{net::IpAddr, time::Duration};

    use vicinity_core::{
        diagnosis::{Measurements, Target},
        statistics::Samples,
    };

    use super::*;
    use crate::demo;

    fn snapshot(paths: &[(u8, &Samples)]) -> Snapshot {
        let internet = paths.iter().map(|(last, samples)| Target {
            address: IpAddr::from([192, 0, 2, *last]),
            is_local: false,
            statistics: samples.statistics(),
        });
        Snapshot {
            wifi: None,
            measurements: Measurements {
                internet: internet.collect(),
                ..Measurements::default()
            },
            paths: paths
                .iter()
                .map(|(last, samples)| Path {
                    stage: Stage::Internet,
                    address: IpAddr::from([192, 0, 2, *last]),
                    samples: (*samples).clone(),
                })
                .collect(),
            ..demo::snapshot()
        }
    }

    fn values(history: &History) -> Vec<Option<f32>> {
        let series = history.series(Stage::Internet);
        series
            .into_iter()
            .flat_map(Series::points)
            .map(|point| point.value)
            .collect()
    }

    #[test]
    fn each_result_counts_once() {
        let mut history = History::default();
        let (mut first, mut second) = (Samples::new(2), Samples::new(2));
        let at = |second| Timestamp::from_second(second).unwrap();
        first.push(Some(Duration::from_millis(20)));
        second.push(Some(Duration::from_millis(9)));
        history.record(&snapshot(&[(1, &first), (2, &second)]), at(1));
        // The same results arrive again.
        history.record(&snapshot(&[(1, &first), (2, &second)]), at(2));
        assert_eq!(values(&history), [Some(9.)]);
        // The first server loses fewer requests, so it represents the part.
        first.push(Some(Duration::from_millis(21)));
        second.push(None);
        history.record(&snapshot(&[(1, &first), (2, &second)]), at(3));
        first.push(None);
        second.push(None);
        history.record(&snapshot(&[(1, &first), (2, &second)]), at(4));
        assert_eq!(values(&history), [Some(9.), Some(21.), None]);
        assert_eq!(history.series(Stage::Signal), None);
    }

    #[test]
    fn only_a_new_network_starts_a_new_history() {
        let mut history = History::default();
        let at = |second| Timestamp::from_second(second).unwrap();
        let mut samples = Samples::new(60);
        for second in 1..=3 {
            samples.push(None);
            history.record(&snapshot(&[(1, &samples)]), at(second));
        }
        assert_eq!(values(&history).len(), 3);

        // The monitor counts from the beginning after a pause.
        let mut samples = Samples::new(60);
        samples.push(Some(Duration::from_millis(5)));
        history.record(&snapshot(&[(1, &samples)]), at(4));
        assert_eq!(values(&history), [None, None, None, Some(5.)]);

        samples.push(Some(Duration::from_millis(6)));
        let mut other = snapshot(&[(1, &samples)]);
        other.configuration.interfaces[0].router = None;
        history.record(&other, at(5));
        assert_eq!(values(&history), [Some(6.)]);
    }

    #[test]
    fn old_results_disappear() {
        let mut series = Series::default();
        for second in [0, 1, 299, 300, 301] {
            series.push(Point {
                at: Timestamp::from_second(second).unwrap(),
                value: None,
            });
        }
        assert_eq!(series.points().len(), 4);
    }
}
