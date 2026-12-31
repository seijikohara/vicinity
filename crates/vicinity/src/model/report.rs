//! The state of the connection as text for the support of a provider.

use std::fmt::Write as _;

use jiff::Timestamp;
use vicinity_core::{
    diagnosis::{Health, diagnose_without_addresses, milliseconds, percent},
    network::InterfaceKind,
};
use vicinity_macos::monitor::Snapshot;

use super::SpeedRecord;
use crate::{BUILD, VERSION, format};

/// Describes the connection. The text contains neither the name of the Wi-Fi
/// network nor an address, so the user can publish it. The times are the time of
/// the snapshot and the current time.
pub fn report(
    snapshot: &Snapshot,
    speed: &SpeedRecord,
    (at, now): (Timestamp, Timestamp),
) -> String {
    let diagnosis = diagnose_without_addresses(&snapshot.measurements);
    let configuration = &snapshot.configuration;
    let connection = match configuration.local().map(|interface| interface.kind) {
        Some(InterfaceKind::WiFi) => "Wi-Fi",
        Some(_) => "Ethernet",
        None => "None",
    };
    let vpn = if configuration.vpn().is_some() {
        "on"
    } else {
        "off"
    };
    let mut lines = vec![
        diagnosis.headline,
        String::new(),
        format!("Time: {}", format::date_time(now)),
        format!("Connection: {connection}, VPN {vpn}"),
        String::new(),
        "Measurements of the latest minutes".to_owned(),
    ];
    for part in &diagnosis.stages {
        if part.health == Health::NotApplicable {
            continue;
        }
        let summary = if part.summary.is_empty() {
            "no result"
        } else {
            &part.summary
        };
        let mut line = format!("- {}: {summary}", part.stage.name());
        if let Some(statistics) = snapshot.measurements.statistics(part.stage) {
            if let Some(jitter) = statistics.jitter {
                // Writing to a text cannot fail.
                let _ = write!(line, ", jitter {}", milliseconds(jitter));
            }
            let _ = write!(
                line,
                ", {} lost ({} of {})",
                percent(statistics.loss()),
                statistics.lost,
                statistics.sent
            );
        }
        lines.push(line);
    }
    if speed.affects(at) {
        lines.push("- A speed test made the answers slower during the measurements".to_owned());
    }
    if let Some(result) = &speed.result {
        lines.push(String::new());
        lines.push(format!("Speed test of {}", format::date_time(result.at)));
        let values = result.speed.values().into_iter();
        lines.extend(values.map(|(name, value)| format!("- {name}: {value}")));
    }
    lines.push(String::new());
    lines.push("Findings".to_owned());
    if diagnosis.findings.is_empty() {
        lines.push("- No problem found".to_owned());
    }
    for finding in diagnosis.findings {
        lines.push(format!("- {}", finding.title));
        lines.push(format!("  {}", finding.explanation));
        for evidence in finding.evidence {
            lines.push(format!("  {}: {}", evidence.label, evidence.value));
        }
    }
    lines.push(String::new());
    let build = BUILD.map(|build| format!(" ({build})")).unwrap_or_default();
    lines.push(format!("Vicinity {VERSION}{build}"));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use vicinity_core::{
        MacAddress,
        conflict::{AddressConflict, Victim},
        diagnosis::{Measurements, Portal, diagnose},
        statistics::Samples,
    };

    use super::*;
    use crate::demo;

    #[test]
    fn a_report_has_the_numbers_but_no_names() {
        let snapshot = demo::problem_snapshot();
        let text = report(
            &snapshot,
            &SpeedRecord::default(),
            (demo::now(), demo::now()),
        );
        assert!(text.starts_with(&snapshot.diagnosis.headline));
        assert!(text.contains("- Router: "));
        assert!(text.contains(" lost ("));
        assert!(text.contains(&snapshot.diagnosis.findings[0].title));
        let ssid = snapshot.wifi.unwrap().ssid.unwrap();
        assert!(!text.contains(&ssid));
        let interface = snapshot.configuration.local().unwrap().clone();
        assert!(!text.contains(&interface.ipv4[0].address.to_string()));
        assert!(!text.contains(&interface.ipv6[0].address.to_string()));
    }

    #[test]
    fn no_finding_adds_an_address_to_a_report() {
        const SECRETS: [&str; 4] = ["192.0.2.", "3c:22:fb", "192.168.", "portal.example"];
        let conflict = AddressConflict {
            address: Ipv4Addr::new(192, 0, 2, 7).into(),
            owners: vec![MacAddress::new([0x3C, 0x22, 0xFB, 1, 2, 3])],
            victim: Victim::ThisMac,
        };
        let mut silent = Samples::new(60);
        for _ in 0..60 {
            silent.push(None);
        }
        type Change<'a> = &'a dyn Fn(&mut Measurements);
        let changes: [(&str, Change); 3] = [
            ("the address of this Mac", &|measurements| {
                measurements.conflicts = vec![conflict.clone()];
            }),
            ("waits for you to sign in", &|measurements| {
                measurements.portal = Portal::Captive {
                    page: Some("https://portal.example/?mac=3c22fb010203".into()),
                };
            }),
            ("Server 1", &|measurements| {
                for server in &mut measurements.name_servers {
                    server.statistics = silent.statistics();
                }
            }),
        ];
        for (text, change) in changes {
            let mut snapshot = demo::snapshot();
            change(&mut snapshot.measurements);
            snapshot.diagnosis = diagnose(&snapshot.measurements);
            let report = report(
                &snapshot,
                &SpeedRecord::default(),
                (demo::now(), demo::now()),
            )
            .to_lowercase();
            assert!(report.contains(&text.to_lowercase()), "{report}");
            for secret in SECRETS {
                assert!(!report.contains(secret), "{report}");
            }
        }
    }

    #[test]
    fn a_report_names_the_version_of_the_app() {
        let text = report(
            &demo::snapshot(),
            &SpeedRecord::default(),
            (demo::now(), demo::now()),
        );
        let version = text.lines().last().unwrap();
        assert!(version.starts_with(&format!("Vicinity {VERSION}")));
        assert_eq!(version.contains('('), BUILD.is_some());
    }

    #[test]
    fn a_report_of_a_good_connection_is_short() {
        let text = report(
            &demo::snapshot(),
            &SpeedRecord::default(),
            (demo::now(), demo::now()),
        );
        assert!(text.contains("- No problem found"));
    }
}
