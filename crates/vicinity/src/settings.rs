//! The settings of the app.
//!
//! macOS keeps the settings in the user defaults. The app reads them at the
//! start, and writes them after every change.

use std::net::IpAddr;

use gpui_kit::{App, Global, Pixels, component::Theme, px};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vicinity_core::ports::PortScope;
use vicinity_macos::{ScanPace, monitor::MonitorOptions};

/// The key in the user defaults.
const KEY: &str = "settings";
/// The text sizes in pixels, from the smallest to the largest.
pub const TEXT_SIZES: [u8; 9] = [12, 13, 14, 15, 16, 17, 18, 20, 22];
const DEFAULT_TEXT_SIZE: u8 = 16;

/// The values that a user can change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Values {
    /// The servers on the Internet that the diagnosis contacts.
    pub targets: Vec<IpAddr>,
    /// Whether the diagnosis looks for a sign-in page.
    pub checks_portal: bool,
    /// How fast a scan sends its messages.
    pub pace: Pace,
    /// Whether the app scans a network again that the user already scanned.
    pub scans_automatically: bool,
    /// Which ports a check asks.
    pub port_scope: PortScope,
    /// The ports of [`PortScope::Own`] as the user entered them.
    pub own_ports: String,
    /// The size of the text in pixels.
    pub text_size: u8,
    /// Whether the window shows only the current page.
    pub hides_sidebar: bool,
}

/// How fast a scan sends its messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pace {
    #[default]
    Normal,
    Gentle,
}

/// The current settings.
#[derive(Debug)]
pub struct Settings {
    values: Values,
    is_saved: bool,
}

impl Global for Settings {}

impl Default for Values {
    fn default() -> Self {
        let options = MonitorOptions::default();
        let ipv4 = options.ipv4_targets.into_iter().map(IpAddr::from);
        let ipv6 = options.ipv6_targets.into_iter().map(IpAddr::from);
        Self {
            targets: ipv4.chain(ipv6).collect(),
            checks_portal: options.checks_portal,
            pace: Pace::default(),
            scans_automatically: false,
            port_scope: PortScope::default(),
            own_ports: String::new(),
            text_size: DEFAULT_TEXT_SIZE,
            hides_sidebar: false,
        }
    }
}

impl From<Pace> for ScanPace {
    fn from(pace: Pace) -> Self {
        match pace {
            Pace::Normal => Self::Normal,
            Pace::Gentle => Self::Gentle,
        }
    }
}

impl Values {
    /// Reads every value on its own. A value that another version of the app
    /// wrote must not reset all other values.
    fn read(text: &str) -> Self {
        let saved: Map<String, Value> = serde_json::from_str(text)
            .inspect_err(|error| log::warn!("the settings are not valid: {error}"))
            .unwrap_or_default();
        let mut values = Self::default();
        for (name, value) in saved {
            let Ok(Value::Object(mut fields)) = serde_json::to_value(&values) else {
                break;
            };
            fields.insert(name.clone(), value);
            match serde_json::from_value(Value::Object(fields)) {
                Ok(changed) => values = changed,
                Err(error) => log::warn!("the setting {name} is not valid: {error}"),
            }
        }
        values
    }

    /// Selects the next larger or smaller text.
    pub fn change_text_size(&mut self, is_larger: bool) {
        let larger = TEXT_SIZES.iter().find(|size| **size > self.text_size);
        let smaller = TEXT_SIZES.iter().rfind(|size| **size < self.text_size);
        if let Some(size) = if is_larger { larger } else { smaller } {
            self.text_size = *size;
        }
    }

    /// Selects the text size of a new installation.
    pub fn reset_text_size(&mut self) {
        self.text_size = DEFAULT_TEXT_SIZE;
    }

    fn text_size(&self) -> Pixels {
        // A damaged file must not make the window unusable.
        let limits = (TEXT_SIZES[0], TEXT_SIZES[TEXT_SIZES.len() - 1]);
        px(f32::from(self.text_size.clamp(limits.0, limits.1)))
    }

    /// Returns what the diagnosis measures.
    pub fn monitor_options(&self) -> MonitorOptions {
        let targets = self.targets.iter();
        MonitorOptions {
            ipv4_targets: targets
                .clone()
                .filter_map(|target| match target {
                    IpAddr::V4(address) => Some(*address),
                    IpAddr::V6(_) => None,
                })
                .collect(),
            ipv6_targets: targets
                .filter_map(|target| match target {
                    IpAddr::V6(address) => Some(*address),
                    IpAddr::V4(_) => None,
                })
                .collect(),
            checks_portal: self.checks_portal,
        }
    }
}

/// Reads addresses that commas or spaces separate.
///
/// # Errors
///
/// Returns an explanation if a part is no address, or if no IPv4 address is
/// left. The diagnosis finds the provider only with IPv4.
pub fn parse_targets(text: &str) -> Result<Vec<IpAddr>, String> {
    let mut targets = Vec::new();
    for part in text.split([',', ' ']).filter(|part| !part.is_empty()) {
        let address: IpAddr = part
            .parse()
            .map_err(|_| format!("“{part}” is not an IP address"))?;
        if !targets.contains(&address) {
            targets.push(address);
        }
    }
    if !targets.iter().any(IpAddr::is_ipv4) {
        return Err("Enter at least one IPv4 address, such as 1.1.1.1".to_owned());
    }
    Ok(targets)
}

impl Settings {
    /// Reads the settings, and makes them available.
    pub fn load(cx: &mut App) {
        let values = vicinity_macos::read_text(KEY).map(|text| Values::read(&text));
        Self::install(values.unwrap_or_default(), true, cx);
    }

    /// Makes settings available that the app never saves.
    pub fn temporary(values: Values, cx: &mut App) {
        Self::install(values, false, cx);
    }

    fn install(values: Values, is_saved: bool, cx: &mut App) {
        apply_text_size(&values, cx);
        cx.set_global(Self { values, is_saved });
    }

    /// Returns the current values.
    pub fn get(cx: &App) -> &Values {
        &cx.global::<Self>().values
    }

    /// Changes the values, and saves them.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut Values)) {
        let mut values = Self::get(cx).clone();
        change(&mut values);
        if values == *Self::get(cx) {
            return;
        }
        let is_saved = cx.global::<Self>().is_saved;
        if is_saved {
            match serde_json::to_string(&values) {
                Ok(text) => vicinity_macos::write_text(KEY, &text),
                Err(error) => log::error!("the settings are not saved: {error}"),
            }
        }
        apply_text_size(&values, cx);
        // The assignment informs the observers of the global.
        cx.set_global(Self { values, is_saved });
    }
}

fn apply_text_size(values: &Values, cx: &mut App) {
    let size = values.text_size();
    if cx.has_global::<Theme>() && Theme::global(cx).font_size != size {
        Theme::update(cx, |theme| theme.font_size = size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_size_has_limits() {
        let mut values = Values::default();
        for _ in 0..20 {
            values.change_text_size(true);
        }
        assert_eq!(values.text_size, 22);
        for _ in 0..20 {
            values.change_text_size(false);
        }
        assert_eq!(values.text_size, 12);
        values.reset_text_size();
        assert_eq!(values.text_size, DEFAULT_TEXT_SIZE);
        values.text_size = 200;
        assert_eq!(values.text_size(), px(22.));
    }

    #[test]
    fn missing_and_unknown_values_are_no_problem() {
        let expected = Values {
            scans_automatically: true,
            ..Values::default()
        };
        let read = Values::read(r#"{"scans_automatically":true,"unknown":1}"#);
        assert_eq!(read, expected);
        // A later version can add a pace.
        let read = Values::read(r#"{"pace":"Wild","scans_automatically":true,"text_size":"big"}"#);
        assert_eq!(read, expected);
        assert_eq!(Values::read("{"), Values::default());
        let text = serde_json::to_string(&expected).unwrap();
        assert_eq!(Values::read(&text), expected);
    }

    #[test]
    fn the_default_targets_are_those_of_the_monitor() {
        assert_eq!(
            Values::default().monitor_options(),
            MonitorOptions::default()
        );
    }

    #[test]
    fn targets_are_addresses() {
        let parse = |text: &str| parse_targets(text).map(|targets| targets.len());
        assert_eq!(parse("1.1.1.1, 8.8.8.8 1.1.1.1"), Ok(2));
        assert_eq!(parse("1.1.1.1,2606:4700:4700::1111"), Ok(2));
        for text in ["", "example.com", "1.1.1", "::1"] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
