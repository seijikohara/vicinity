//! Prints the diagnosis of the connection for 20 seconds. The output contains no
//! names and no addresses.
//!
//! The argument `--echo-only` limits the measurements to the router, the name
//! servers, 1.1.1.1, and 8.8.8.8.

use vicinity_macos::monitor::{Monitor, MonitorOptions};

const SNAPSHOTS: usize = 20;

fn main() -> Result<(), vicinity_macos::Error> {
    let mut options = MonitorOptions::default();
    if std::env::args().any(|argument| argument == "--echo-only") {
        options.ipv6_targets.clear();
        options.checks_portal = false;
    }
    let (_monitor, snapshots) = Monitor::start(options)?;
    for snapshot in futures_executor::block_on_stream(snapshots).take(SNAPSHOTS) {
        println!("{}", snapshot.diagnosis.headline);
        for report in &snapshot.diagnosis.stages {
            let name = report.stage.name();
            println!("  {name:<13} {:?} {}", report.health, report.summary);
        }
        for finding in &snapshot.diagnosis.findings {
            println!("  {:?}: {}", finding.severity, finding.title);
        }
    }
    Ok(())
}
