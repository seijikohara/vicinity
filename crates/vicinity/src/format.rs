//! Texts for numbers and times.

use std::time::Duration;

use jiff::{Timestamp, tz::TimeZone};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Older events show their date instead of their age.
const DATE_AFTER: i64 = 7 * DAY;

/// Describes a time by its distance from now, such as "5 min" or "12 Mar 2025".
pub fn age(time: Timestamp, now: Timestamp) -> String {
    age_in(time.as_second(), now.as_second(), &TimeZone::system())
}

/// Describes when the app saw a device for the last time.
pub fn seen(time: Timestamp, now: Timestamp) -> String {
    let age = age(time, now);
    if age == "now" {
        "Seen a moment ago".to_owned()
    } else if now.as_second() - time.as_second() < DATE_AFTER {
        format!("Seen {age} ago")
    } else {
        format!("Seen on {age}")
    }
}

fn age_in(time: i64, now: i64, zone: &TimeZone) -> String {
    let distance = now - time;
    match distance {
        // The clocks of two computers can differ.
        i64::MIN..MINUTE if distance > -DAY => "now".to_owned(),
        MINUTE..HOUR => format!("{} min", distance / MINUTE),
        HOUR..DAY => format!("{} h", distance / HOUR),
        DAY..DATE_AFTER => count((distance / DAY) as usize, "day"),
        _ => {
            let year = |time| date_with("%Y", time, zone);
            let format = if year(time) == year(now) {
                "%-d %b"
            } else {
                "%-d %b %Y"
            };
            date_with(format, time, zone)
        }
    }
}

/// Returns the complete date and time, such as "12 March 2026, 14:05".
pub fn date_time(time: Timestamp) -> String {
    date_with("%-d %B %Y, %H:%M", time.as_second(), &TimeZone::system())
}

/// Returns the complete date, such as "12 March 2026".
pub fn date(time: Timestamp) -> String {
    date_with("%-d %B %Y", time.as_second(), &TimeZone::system())
}

/// Returns the time of the day, such as "14:05:09".
pub fn clock(time: Timestamp) -> String {
    date_with("%H:%M:%S", time.as_second(), &TimeZone::system())
}

fn date_with(format: &str, time: i64, zone: &TimeZone) -> String {
    Timestamp::from_second(time)
        .map(|time| {
            time.to_zoned_datetime(zone.clone())
                .strftime(format)
                .to_string()
        })
        .unwrap_or_default()
}

/// Describes how long an operation still takes, such as "about 3 min left".
pub fn time_left(time: Duration) -> String {
    /// The largest number of seconds before the text changes to minutes.
    const MOST_SECONDS: u64 = 90;
    // A rounded estimate changes less often.
    const STEP: u64 = 5;
    let seconds = time.as_secs().max(1);
    if seconds <= MOST_SECONDS {
        format!("about {} s left", seconds.next_multiple_of(STEP))
    } else {
        let minutes = seconds.div_ceil(MINUTE.unsigned_abs());
        format!("about {minutes} min left")
    }
}

/// Returns a number with its noun, such as "1 device" or "2 devices".
pub fn count(number: usize, noun: &str) -> String {
    let digits = digits(number);
    match (number, noun.strip_suffix('y')) {
        (1, _) => format!("{digits} {noun}"),
        // A vowel before the last letter keeps the letter, as in "days".
        (_, Some(stem)) if !stem.ends_with(['a', 'e', 'o', 'u']) => format!("{digits} {stem}ies"),
        _ if noun.ends_with(['h', 's', 'x']) => format!("{digits} {noun}es"),
        _ => format!("{digits} {noun}s"),
    }
}

/// Returns a number with a separator between the thousands.
pub fn digits(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Returns an amount of data with the decimal units of macOS, such as "4.3 GB".
pub fn bytes(number: u64) -> String {
    const UNITS: [&str; 5] = ["kB", "MB", "GB", "TB", "PB"];
    const STEP: f64 = 1_000.;
    /// One decimal place shows each larger number as 1,000.0.
    const ALMOST_STEP: f64 = 999.95;
    if number < 1_000 {
        return count(number as usize, "byte");
    }
    let mut value = number as f64 / STEP;
    let mut units = UNITS.into_iter();
    let mut unit = units.next().unwrap_or_default();
    while value >= ALMOST_STEP
        && let Some(larger) = units.next()
    {
        value /= STEP;
        unit = larger;
    }
    format!("{value:.1} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 31 December 2026, 12:00 UTC.
    const NOW: i64 = 1_798_718_400;

    fn age_utc(distance: i64) -> String {
        age_in(NOW - distance, NOW, &TimeZone::UTC)
    }

    #[test]
    fn recent_times_are_distances() {
        assert_eq!(age_utc(0), "now");
        assert_eq!(age_utc(59), "now");
        assert_eq!(age_utc(-30), "now");
        assert_eq!(age_utc(MINUTE), "1 min");
        assert_eq!(age_utc(HOUR - 1), "59 min");
        assert_eq!(age_utc(DAY - 1), "23 h");
        assert_eq!(age_utc(DAY), "1 day");
        assert_eq!(age_utc(6 * DAY), "6 days");
    }

    #[test]
    fn earlier_times_are_dates() {
        assert_eq!(age_utc(DATE_AFTER), "24 Dec");
        assert_eq!(age_utc(400 * DAY), "26 Nov 2025");
        assert_eq!(age_utc(-2 * DAY), "2 Jan 2027");
    }

    #[test]
    fn a_device_has_a_time() {
        let seen = |distance: i64| {
            let time = |second| Timestamp::from_second(second).unwrap();
            seen(time(NOW - distance), time(NOW))
        };
        assert_eq!(seen(10), "Seen a moment ago");
        assert_eq!(seen(3 * HOUR), "Seen 3 h ago");
        assert_eq!(seen(2 * DAY), "Seen 2 days ago");
        assert!(seen(30 * DAY).starts_with("Seen on "));
    }

    #[test]
    fn a_long_operation_has_an_estimate() {
        let left = |seconds| time_left(Duration::from_secs(seconds));
        assert_eq!(left(0), "about 5 s left");
        assert_eq!(left(42), "about 45 s left");
        assert_eq!(left(90), "about 90 s left");
        assert_eq!(left(91), "about 2 min left");
        assert_eq!(left(600), "about 10 min left");
    }

    #[test]
    fn numbers_have_a_noun() {
        assert_eq!(count(0, "device"), "0 devices");
        assert_eq!(count(1, "device"), "1 device");
        assert_eq!(count(12_345, "address"), "12,345 addresses");
        assert_eq!(count(3, "day"), "3 days");
        assert_eq!(count(2, "reply"), "2 replies");
    }

    #[test]
    fn data_has_a_suitable_unit() {
        assert_eq!(bytes(0), "0 bytes");
        assert_eq!(bytes(1), "1 byte");
        assert_eq!(bytes(999), "999 bytes");
        assert_eq!(bytes(1_500), "1.5 kB");
        assert_eq!(bytes(999_949), "999.9 kB");
        assert_eq!(bytes(999_960), "1.0 MB");
        assert_eq!(bytes(7 << 32), "30.1 GB");
        assert_eq!(bytes(u64::MAX), "18446.7 PB");
    }

    #[test]
    fn digits_have_separators() {
        assert_eq!(digits(999), "999");
        assert_eq!(digits(1_000), "1,000");
        assert_eq!(digits(1_234_567), "1,234,567");
    }
}
