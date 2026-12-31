//! The speed of the connection, from the output of the macOS tool
//! `networkQuality`.

use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use crate::{
    Error,
    diagnosis::{Measurements, Severity, diagnose_without_addresses, milliseconds},
};

pub(crate) const MEGABIT: f64 = 1_000_000.;
const GIGABIT: f64 = 1_000. * MEGABIT;
const MILLISECONDS_PER_MINUTE: f64 = 60_000.;
/// The download speed, in bits per second, that a video in HD needs.
const HD_VIDEO: f64 = 5. * MEGABIT;
/// The download speed, in bits per second, that a video in 4K needs. Streaming
/// services recommend 15 to 25 Mbit/s.
const VIDEO_4K: f64 = 25. * MEGABIT;
/// The upload speed, in bits per second, that a video call in HD needs.
const HD_CALL: f64 = 4. * MEGABIT;
/// The responsiveness that a call needs. An answer then takes 300 ms, the limit
/// of ITU-T G.114 for both directions.
const LOW_RESPONSIVENESS: f64 = 200.;
/// The responsiveness at which an answer takes 60 ms. A user of a game does not
/// notice the time.
const HIGH_RESPONSIVENESS: f64 = 1_000.;
/// The share of the transmit rate that Wi-Fi can use for data. The rest carries
/// confirmations and pauses.
const WIFI_SHARE: f64 = 0.5;

/// The result of a speed test.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speed {
    /// The download speed in bits per second.
    pub download: Option<f64>,
    /// The upload speed in bits per second.
    pub upload: Option<f64>,
    /// The number of answers in a minute, one after the other, during a
    /// transfer.
    pub responsiveness: Option<f64>,
    /// The time until an answer without a transfer.
    pub idle_latency: Option<Duration>,
}

/// The fields of the output that the app needs. The manual of `networkQuality`
/// describes all fields.
#[derive(Deserialize)]
struct Output {
    dl_throughput: Option<f64>,
    ul_throughput: Option<f64>,
    responsiveness: Option<f64>,
    base_rtt: Option<f64>,
    error_domain: Option<Value>,
    error_code: Option<Value>,
}

impl Speed {
    /// Reads the output of `networkQuality -c`.
    ///
    /// # Errors
    ///
    /// Returns an error if the test failed or measured no speed.
    pub fn parse(output: &[u8]) -> Result<Self, Error> {
        let output: Output = serde_json::from_slice(output).map_err(|_| Error::NoSpeed)?;
        if output.error_domain.is_some() || output.error_code.is_some() {
            let text = |value: Option<Value>| match value {
                Some(Value::String(text)) => text,
                Some(value) => value.to_string(),
                None => "unknown".into(),
            };
            return Err(Error::SpeedTest {
                domain: text(output.error_domain),
                code: text(output.error_code),
            });
        }
        // An interrupted test reports the value 0.
        let measured = |value: Option<f64>| value.filter(|value| *value > 0.);
        let speed = Self {
            download: measured(output.dl_throughput),
            upload: measured(output.ul_throughput),
            responsiveness: measured(output.responsiveness),
            idle_latency: measured(output.base_rtt)
                .and_then(|time| Duration::try_from_secs_f64(time / 1_000.).ok()),
        };
        if speed.download.is_none() && speed.upload.is_none() {
            return Err(Error::NoSpeed);
        }
        Ok(speed)
    }

    /// Returns the time until an answer during a transfer.
    pub fn loaded_latency(&self) -> Option<Duration> {
        let time = MILLISECONDS_PER_MINUTE / self.responsiveness? / 1_000.;
        Duration::try_from_secs_f64(time).ok()
    }

    /// Returns the values with their names for the user.
    pub fn values(&self) -> Vec<(&'static str, String)> {
        [
            ("Download", self.download.map(bit_rate)),
            ("Upload", self.upload.map(bit_rate)),
            ("Responsiveness", self.responsiveness.map(responsiveness)),
            ("Idle latency", self.idle_latency.map(milliseconds)),
            ("Under load", self.loaded_latency().map(milliseconds)),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
    }

    /// Explains the result. `before` contains the measurements from the time
    /// before the test, because the test itself makes the answers slower.
    pub fn explain(&self, before: &Measurements) -> String {
        let sentences = [
            self.download.map(explain_download).map(String::from),
            self.upload
                .filter(|upload| *upload < HD_CALL)
                .map(|_| "The upload speed is too low for a video call in HD.".into()),
            self.explain_cause(before),
        ];
        sentences
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Names the first cause that limits the connection.
    fn explain_cause(&self, before: &Measurements) -> Option<String> {
        // The user can publish the explanation with the report.
        let diagnosis = diagnose_without_addresses(before);
        let problem = diagnosis
            .findings
            .iter()
            .find(|finding| finding.severity > Severity::Notice);
        if let Some(problem) = problem {
            return Some(format!(
                "The connection had a problem before the test: “{}”. Solve the problem, and \
                 measure the speed again.",
                problem.title
            ));
        }
        if let Some(latency) = self.loaded_latency()
            && self.responsiveness < Some(LOW_RESPONSIVENESS)
        {
            return Some(format!(
                "During a large transfer, an answer needs {}, so calls and games stop at times. \
                 Pause large transfers during a call. If your router has a setting for smart \
                 queues (SQM), turn it on.",
                milliseconds(latency)
            ));
        }
        let rate = before.signal.and_then(|signal| signal.rate);
        let highest = self
            .download
            .into_iter()
            .chain(self.upload)
            .reduce(f64::max)?;
        if let Some(rate) = rate.filter(|rate| highest >= rate * MEGABIT * WIFI_SHARE) {
            return Some(format!(
                "The speed reaches the limit of your Wi-Fi connection, which has a transmit rate \
                 of {rate:.0} Mbit/s. Move closer to the access point, or use a cable."
            ));
        }
        self.responsiveness
            .map(|_| "Calls and games also work during a large transfer.".into())
    }
}

const fn explain_download(download: f64) -> &'static str {
    if download < HD_VIDEO {
        "The download speed is too low for a video in HD."
    } else if download < VIDEO_4K {
        "The download speed is sufficient for a video in HD, but not in 4K."
    } else {
        "The download speed is sufficient for a video in 4K."
    }
}

/// Writes a speed, such as `8.4 Mbit/s`, `93 Mbit/s`, or `1.2 Gbit/s`.
pub(crate) fn bit_rate(bits_per_second: f64) -> String {
    let megabits = bits_per_second / MEGABIT;
    if bits_per_second >= GIGABIT {
        format!("{:.1} Gbit/s", bits_per_second / GIGABIT)
    } else if megabits < 10. {
        format!("{megabits:.1} Mbit/s")
    } else {
        format!("{megabits:.0} Mbit/s")
    }
}

/// Writes the responsiveness with the words that Apple uses.
fn responsiveness(answers: f64) -> String {
    let level = if answers < LOW_RESPONSIVENESS {
        "Low"
    } else if answers < HIGH_RESPONSIVENESS {
        "Medium"
    } else {
        "High"
    };
    format!("{level}, {answers:.0} RPM")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        diagnosis::{Portal, Signal},
        statistics::Samples,
    };

    /// The output has more fields, and the test needs only a part of them.
    const OUTPUT: &str = r#"{
        "base_rtt" : 12.5,
        "dl_bytes_transferred" : 150000000,
        "dl_flows" : 12,
        "dl_throughput" : 93400000,
        "end_date" : "1/2/26, 3:04:05 AM",
        "il_h2_req_resp" : [ 12.1, 13.4 ],
        "interface_name" : "en0",
        "other" : { "protocols_seen" : { "h2" : 12 } },
        "responsiveness" : 480.25,
        "ul_throughput" : 8440000
    }"#;

    fn speed(download: f64, upload: f64, responsiveness: f64) -> Speed {
        Speed {
            download: Some(download * MEGABIT),
            upload: Some(upload * MEGABIT),
            responsiveness: Some(responsiveness),
            idle_latency: Some(Duration::from_millis(12)),
        }
    }

    /// Returns the measurements of a connection without a problem.
    fn good() -> Measurements {
        let mut samples = Samples::new(20);
        for _ in 0..20 {
            samples.push(Some(Duration::from_millis(12)));
        }
        Measurements {
            is_connected: true,
            router: Some(samples.statistics()),
            name_servers: vec![target(&samples)],
            internet: vec![target(&samples)],
            portal: Portal::Open,
            ..Measurements::default()
        }
    }

    fn target(samples: &Samples) -> crate::diagnosis::Target {
        crate::diagnosis::Target {
            address: [192, 0, 2, 1].into(),
            is_local: false,
            statistics: samples.statistics(),
        }
    }

    fn signal(rssi: i32, rate: f64) -> Option<Signal> {
        Some(Signal {
            rssi,
            noise: None,
            rate: Some(rate),
        })
    }

    #[test]
    fn reads_the_output_of_the_tool() {
        let speed = Speed::parse(OUTPUT.as_bytes()).unwrap();
        assert_eq!(speed.download, Some(93_400_000.));
        assert_eq!(speed.loaded_latency().unwrap().as_millis(), 124);
        let values = speed.values();
        let expected = [
            ("Download", "93 Mbit/s"),
            ("Upload", "8.4 Mbit/s"),
            ("Responsiveness", "Medium, 480 RPM"),
            ("Idle latency", "12 ms"),
            ("Under load", "125 ms"),
        ];
        assert_eq!(values, expected.map(|(name, value)| (name, value.into())));
    }

    #[test]
    fn explains_a_failed_test() {
        let failed = br#"{ "error_code" : -1009, "error_domain" : "NSURLErrorDomain" }"#;
        assert_eq!(
            Speed::parse(failed),
            Err(Error::SpeedTest {
                domain: "NSURLErrorDomain".into(),
                code: "-1009".into(),
            })
        );
        for output in ["", "{", "{}", r#"{ "dl_throughput" : 0 }"#] {
            assert_eq!(Speed::parse(output.as_bytes()), Err(Error::NoSpeed));
        }
    }

    #[test]
    fn a_partial_result_shows_the_measured_values() {
        let speed = Speed::parse(br#"{ "dl_throughput" : 1240000000, "base_rtt" : -1 }"#);
        let values = speed.unwrap().values();
        assert_eq!(values, [("Download", "1.2 Gbit/s".to_owned())]);
    }

    #[test]
    fn the_explanation_names_the_use_of_the_speed() {
        for (download, text) in [(3., "too low"), (12., "not in 4K"), (90., "a video in 4K")] {
            let text_of_speed = speed(download, 20., 1_200.).explain(&good());
            assert!(text_of_speed.contains(text), "{text_of_speed}");
        }
        let text = speed(90., 2., 1_200.).explain(&good());
        assert!(text.contains("video call"), "{text}");
    }

    #[test]
    fn the_explanation_names_the_first_cause() {
        let slow = speed(200., 20., 90.);
        let mut before = good();
        before.signal = signal(-50, 300.);
        assert!(slow.explain(&before).contains("needs 667 ms"));

        let quick = speed(200., 20., 900.);
        assert!(quick.explain(&before).contains("limit of your Wi-Fi"));
        before.signal = signal(-50, 1_200.);
        assert!(quick.explain(&before).ends_with("a large transfer."));

        // The weak signal is the reason for the other values.
        before.signal = signal(-84, 30.);
        let text = slow.explain(&before);
        assert!(text.contains("“The Wi-Fi signal is weak”"), "{text}");
        assert!(!text.contains("667 ms"), "{text}");
    }
}
