//! The network interfaces of this Mac.

use std::{sync::Arc, time::Duration};

use gpui_kit::{AppContext as _, Context, Task};
use jiff::Timestamp;
use vicinity_core::interfaces::{
    InterfaceDetails, InterfaceReading, Lease, TrafficMeter, TrafficRate, rate_text,
};
use vicinity_macos::Error;

use crate::{engine::Engine, format};

/// The time between two readings while the page is visible.
const INTERVAL: Duration = Duration::from_secs(2);

/// Reads the interfaces while the page is visible.
pub struct Interfaces {
    engine: Arc<dyn Engine>,
    reading: Option<InterfaceReading>,
    meter: TrafficMeter,
    error: Option<String>,
    /// The reading in progress. A hidden page drops the task with its result.
    read: Option<Task<()>>,
    /// Repeats the reading. The task exists only while the page is visible.
    repetition: Option<Task<()>>,
}

impl Interfaces {
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        Self {
            engine,
            reading: None,
            meter: TrafficMeter::default(),
            error: None,
            read: None,
            repetition: None,
        }
    }

    /// Reads now and then again while the user sees the page.
    pub fn set_visible(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        if is_visible == self.repetition.is_some() {
            return;
        }
        if !is_visible {
            self.repetition = None;
            self.read = None;
            // The next speed must not include the time without readings.
            self.meter = TrafficMeter::default();
            return;
        }
        self.read(cx);
        self.repetition = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(INTERVAL).await;
                if this.update(cx, Self::read).is_err() {
                    break;
                }
            }
        }));
    }

    pub fn read(&mut self, cx: &mut Context<Self>) {
        if self.read.is_some() {
            return;
        }
        let engine = self.engine.clone();
        let work = cx.background_spawn(async move { engine.interfaces() });
        self.read = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            // The window can be closed.
            let _ = this.update(cx, |this, cx| this.finish(result, cx));
        }));
    }

    fn finish(&mut self, result: Result<InterfaceReading, Error>, cx: &mut Context<Self>) {
        self.read = None;
        match result {
            Ok(reading) => {
                self.meter.observe(&reading);
                self.reading = Some(reading);
                self.error = None;
            }
            Err(error) => {
                log::warn!("the interfaces are not available: {error}");
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    pub fn reading(&self) -> Option<&InterfaceReading> {
        self.reading.as_ref()
    }

    /// Returns why the latest reading failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Returns the interface with the name of the system, such as `en0`.
    pub fn interface(&self, name: &str) -> Option<&InterfaceDetails> {
        let interfaces = &self.reading.as_ref()?.interfaces;
        interfaces
            .iter()
            .find(|details| details.interface.name == name)
    }

    pub fn is_default(&self, details: &InterfaceDetails) -> bool {
        let reading = self.reading.as_ref();
        reading.is_some_and(|reading| reading.is_default(details))
    }

    /// Explains the problems of an interface, one sentence for each.
    pub fn problems(&self, details: &InterfaceDetails) -> Vec<String> {
        let reading = self.reading.as_ref();
        reading.map_or_else(Vec::new, |reading| self.meter.problems(details, reading))
    }

    /// Returns the values of an interface.
    pub fn facts(&self, details: &InterfaceDetails) -> InterfaceFacts {
        InterfaceFacts::of(details, self.meter.rate(&details.interface))
    }

    /// Writes all values of an interface as text. The text contains addresses.
    pub fn text(&self, details: &InterfaceDetails) -> String {
        let route = if self.is_default(details) {
            ", main connection"
        } else {
            ""
        };
        let mut lines = vec![
            details.title(),
            format!("State: {}{route}", details.state.name()),
        ];
        let facts = self.facts(details);
        lines.extend(facts.network.iter().chain(&facts.link).map(Fact::line));
        let problems = self.problems(details).into_iter();
        lines.extend(problems.map(|problem| format!("Problem: {problem}")));
        lines.join("\n")
    }
}

/// A value of an interface with its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub name: &'static str,
    pub value: String,
    /// Explains the value, or shows a second one.
    pub note: Option<String>,
    /// The text that a click on the value copies.
    pub copied: String,
}

impl Fact {
    fn new(name: &'static str, value: impl Into<String>) -> Self {
        let value = value.into();
        Self {
            name,
            copied: value.clone(),
            value,
            note: None,
        }
    }

    fn note(mut self, note: Option<impl Into<String>>) -> Self {
        self.note = note.map(Into::into);
        self
    }

    /// Creates the fact of an address. The copied text has no prefix, because
    /// most fields for an address do not accept it.
    fn address(name: &'static str, address: impl ToString, prefix: u8, kind: &str) -> Self {
        let address = address.to_string();
        Self {
            name,
            value: format!("{address}/{prefix}"),
            note: Some(kind.to_owned()),
            copied: address,
        }
    }

    fn line(&self) -> String {
        let Self { name, value, .. } = self;
        match &self.note {
            Some(note) => format!("{name}: {value}, {note}"),
            None => format!("{name}: {value}"),
        }
    }
}

/// The values of an interface in two groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterfaceFacts {
    /// The addresses, and what the network announced.
    pub network: Vec<Fact>,
    /// The hardware, and the transferred data.
    pub link: Vec<Fact>,
}

impl InterfaceFacts {
    fn of(details: &InterfaceDetails, rate: Option<TrafficRate>) -> Self {
        let interface = &details.interface;
        let mut network = Vec::new();
        for own in &interface.ipv4 {
            let kind = details.address_kind(own.address.into());
            network.push(Fact::address("IPv4", own.address, own.prefix, kind));
        }
        for own in &interface.ipv6 {
            let kind = details.address_kind(own.address.into());
            network.push(Fact::address("IPv6", own.address, own.prefix, kind));
        }
        let routers = [
            interface.router.map(|router| router.to_string()),
            interface.ipv6_router.map(|router| router.to_string()),
        ];
        network.extend(
            routers
                .into_iter()
                .flatten()
                .map(|it| Fact::new("Router", it)),
        );
        let servers = interface.dns_servers.iter().map(ToString::to_string);
        network.extend(servers.map(|server| Fact::new("Name server", server)));
        let domains = details.search_domains.iter();
        network.extend(domains.map(|domain| Fact::new("Search domain", domain)));
        network.extend(
            details
                .lease
                .and_then(lease_text)
                .map(|text| Fact::new("DHCP lease", text)),
        );

        let mut link = Vec::new();
        link.extend(interface.mac.map(|mac| Fact::new("MAC", mac.to_string())));
        link.extend(details.link_speed.map(|speed| {
            // The conversion loses no digit that the text shows.
            Fact::new("Link speed", rate_text(speed as f64))
        }));
        link.extend(details.mtu.map(|mtu| {
            let text = format::count(mtu as usize, "byte");
            Fact::new("MTU", text)
        }));
        if let Some(traffic) = details.traffic {
            let received = Fact::new("Received", format::bytes(traffic.received));
            link.push(received.note(rate.map(|rate| rate_text(rate.received))));
            let sent = Fact::new("Sent", format::bytes(traffic.sent));
            link.push(sent.note(rate.map(|rate| rate_text(rate.sent))));
            let errors = match (traffic.receive_errors, traffic.send_errors) {
                (0, 0) => "None".to_owned(),
                (received, sent) => format!(
                    "{} received, {} sent",
                    format::digits(received as usize),
                    format::digits(sent as usize)
                ),
            };
            link.push(Fact::new("Errors", errors));
        }
        Self { network, link }
    }
}

fn lease_text(lease: Lease) -> Option<String> {
    match lease {
        Lease::Until(end) => {
            let end = Timestamp::try_from(end).ok()?;
            Some(format!("Until {}", format::date_time(end)))
        }
        Lease::Unlimited => Some("Without an end".to_owned()),
    }
}
