//! The rows of the Wi-Fi networks and their order.

use std::cmp::Ordering;

use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled, TestSupportExt as _,
    component::{ActiveTheme as _, Icon, Sizable as _, h_flex, tag::Tag, tooltip::Tooltip},
    div,
    prelude::FluentBuilder as _,
    px, relative,
};
use vicinity_core::wifi::{Security, SignalQuality, Standard, WifiNetwork};
use vicinity_macos::location::LocationAccess;

use super::WifiPage;
use crate::{
    assets::IconName,
    theme::{BODY, CAPTION, tabular},
    ui::elements::{badge, tab_stop},
};

const ROW_HEIGHT: f32 = 32.;
const HEADER_HEIGHT: f32 = 28.;
/// The narrowest list with all columns.
const WIDE: f32 = 900.;

/// A column, which also decides the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    Bssid,
    Band,
    Channel,
    Width,
    Signal,
    Standard,
    Security,
}

impl Column {
    const ALL: [Self; 8] = [
        Self::Name,
        Self::Bssid,
        Self::Band,
        Self::Channel,
        Self::Width,
        Self::Signal,
        Self::Standard,
        Self::Security,
    ];

    /// Returns the columns that fit into the list.
    fn visible(width: f32) -> impl Iterator<Item = Self> {
        let is_optional = |column| matches!(column, Self::Bssid | Self::Standard);
        Self::ALL
            .into_iter()
            .filter(move |column| width >= WIDE || !is_optional(*column))
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Bssid => "BSSID",
            Self::Band => "Band",
            Self::Channel => "Channel",
            Self::Width => "Width",
            Self::Signal => "Signal",
            Self::Standard => "Standard",
            Self::Security => "Security",
        }
    }

    /// Creates a cell. The name uses the space that the other columns leave.
    fn cell(self) -> Div {
        let width = match self {
            Self::Name => return h_flex().flex_1().min_w_0(),
            Self::Bssid => 136.,
            Self::Band => 60.,
            Self::Channel | Self::Width => 72.,
            Self::Signal => 112.,
            Self::Standard => 68.,
            Self::Security => 112.,
        };
        h_flex()
            .flex_none()
            .w(px(width))
            // The numbers before the signal end at the right edge.
            .when(self == Self::Signal, |this| this.pl_2())
    }

    const fn is_number(self) -> bool {
        matches!(self, Self::Channel | Self::Width)
    }

    fn compare(self, first: &WifiNetwork, second: &WifiNetwork) -> Ordering {
        match self {
            Self::Name => {
                // A network without a name comes last.
                let key = |network: &WifiNetwork| {
                    let name = network.ssid.as_ref().map(|name| name.to_lowercase());
                    (name.is_none(), name)
                };
                key(first).cmp(&key(second))
            }
            Self::Bssid => first.bssid.cmp(&second.bssid),
            Self::Band => first.channel.band.cmp(&second.channel.band),
            Self::Channel => {
                let key = |network: &WifiNetwork| (network.channel.band, network.channel.number);
                key(first).cmp(&key(second))
            }
            Self::Width => first.channel.width.cmp(&second.channel.width),
            Self::Signal => first.rssi.cmp(&second.rssi),
            Self::Standard => first.standard.cmp(&second.standard),
            Self::Security => {
                // The networks that need attention come first.
                let key = |security: Security| (security.weakness().is_none(), security.name());
                key(first.security).cmp(&key(second.security))
            }
        }
    }
}

/// The order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Order {
    column: Column,
    is_descending: bool,
}

impl Default for Order {
    /// The strongest network is the first.
    fn default() -> Self {
        Self::of(Column::Signal)
    }
}

impl Order {
    fn of(column: Column) -> Self {
        let is_descending = matches!(column, Column::Signal | Column::Width | Column::Standard);
        Self {
            column,
            is_descending,
        }
    }

    /// Uses another column, or reverses the order of the current column.
    pub fn select(&mut self, column: Column) {
        if self.column == column {
            self.is_descending = !self.is_descending;
        } else {
            *self = Self::of(column);
        }
    }
}

/// Returns whether a network matches the text of the search field.
fn matches(network: &WifiNetwork, query: &str) -> bool {
    let mut texts = vec![
        network.channel.band.name().to_lowercase(),
        network.security.name().to_lowercase(),
    ];
    texts.extend(network.ssid.as_ref().map(|name| name.to_lowercase()));
    texts.extend(network.bssid.map(|bssid| bssid.to_string().to_lowercase()));
    texts.extend(
        network
            .standard
            .map(|standard| standard.name().to_lowercase()),
    );
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

/// Returns the visible rows.
pub(super) fn arrange(networks: &[WifiNetwork], order: Order, query: &str) -> Vec<WifiNetwork> {
    let mut rows: Vec<_> = networks
        .iter()
        .filter(|network| matches(network, query))
        .cloned()
        .collect();
    rows.sort_by(|first, second| {
        let result = order.column.compare(first, second);
        let result = if order.is_descending {
            result.reverse()
        } else {
            result
        };
        result.then_with(|| second.rssi.cmp(&first.rssi))
    });
    rows
}

/// Returns the name, or the reason for a missing name.
pub(super) fn name(ssid: Option<&str>, access: LocationAccess) -> SharedString {
    match ssid {
        Some(name) => SharedString::from(name.to_owned()),
        None if access == LocationAccess::Allowed => "Hidden network".into(),
        None => "Hidden by macOS".into(),
    }
}

/// Returns the short name, such as `Wi-Fi 6`.
fn short_name(standard: Standard) -> &'static str {
    let name = standard.name();
    name.split_once(" (").map_or(name, |(short, _)| short)
}

/// Shows the strength as a number and as a bar.
fn render_signal(rssi: i32, cx: &App) -> Div {
    /// The limits of the bar in dBm.
    const RANGE: (i32, i32) = (-90, -30);
    let theme = cx.theme();
    let share = (rssi - RANGE.0) as f32 / (RANGE.1 - RANGE.0) as f32;
    h_flex()
        .gap_2()
        .child(
            div()
                .w(px(28.))
                .flex_none()
                .text_right()
                .child(rssi.to_string()),
        )
        .child(
            div()
                .w(px(48.))
                .h(px(4.))
                .rounded_full()
                .bg(theme.border)
                .child(
                    div()
                        .h_full()
                        .w(relative(share.clamp(0., 1.)))
                        .rounded_full()
                        .bg(theme.primary),
                ),
        )
}

/// Shows the protection. An icon marks an outdated one.
pub(super) fn render_security(security: Security, cx: &App) -> Div {
    let is_weak = security.weakness().is_some();
    let warning = cx.theme().yellow;
    h_flex()
        .gap_1()
        .when(is_weak, |this| {
            this.text_color(warning).child(
                Icon::new(IconName::TriangleAlert)
                    .xsmall()
                    .text_color(warning),
            )
        })
        .child(match security {
            Security::Open => "Open",
            security => security.name(),
        })
}

fn render_cell(
    column: Column,
    network: &WifiNetwork,
    access: LocationAccess,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let cell = column.cell().when(column.is_number(), Styled::justify_end);
    match column {
        Column::Name => cell
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(network.ssid.is_none(), |this| {
                        this.text_color(theme.muted_foreground)
                    })
                    .child(name(network.ssid.as_deref(), access)),
            )
            .when(network.is_current, |this| {
                this.child(badge("Connected", Tag::primary()))
            }),
        Column::Bssid => cell
            .text_color(theme.muted_foreground)
            .child(network.bssid.map_or("–".into(), |bssid| bssid.to_string())),
        Column::Band => cell.child(network.channel.band.name()),
        Column::Channel => cell.child(network.channel.number.to_string()),
        Column::Width => cell.child(format!("{} MHz", network.channel.width.mhz())),
        Column::Signal => cell.child(render_signal(network.rssi, cx)),
        Column::Standard => cell.child(network.standard.map_or("–", short_name)),
        Column::Security => cell.child(render_security(network.security, cx)),
    }
}

/// Shows a network.
pub(super) fn render_row(
    network: &WifiNetwork,
    (index, count): (usize, usize),
    is_selected: bool,
    access: LocationAccess,
    width: f32,
    cx: &mut Context<WifiPage>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let label = format!(
        "{}, {}, channel {}, {} dBm, {}, security: {}",
        name(network.ssid.as_deref(), access),
        network.channel.band.name(),
        network.channel.number,
        network.rssi,
        SignalQuality::of(network.rssi).name(),
        network.security.name()
    );
    h_flex()
        .id(("network", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(label)
        .aria_selected(is_selected)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .flex_none()
        .w_full()
        .h(px(ROW_HEIGHT))
        .px_4()
        .gap_3()
        .text_size(BODY)
        .font_features(tabular())
        .cursor_default()
        .when(is_selected, |this| this.bg(theme.list_active))
        .when(!is_selected, |this| {
            this.hover(|this| this.bg(theme.list_hover))
        })
        .children(Column::visible(width).map(|column| render_cell(column, network, access, cx)))
        .when_some(network.security.weakness(), |this, weakness| {
            this.tooltip(move |window, cx| Tooltip::new(weakness).build(window, cx))
        })
        .on_click(cx.listener(move |this, _, window, cx| this.select_row(index, window, cx)))
}

/// Shows the names of the columns. A click changes the order.
pub(super) fn render_header(
    order: Order,
    width: f32,
    cx: &mut Context<WifiPage>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (text, border) = (theme.foreground, theme.border);
    let muted = theme.muted_foreground;
    let cells: Vec<_> = Column::visible(width)
        .map(|column| {
            let is_active = order.column == column;
            let icon = if order.is_descending {
                IconName::ArrowDown
            } else {
                IconName::ArrowUp
            };
            let label = match (is_active, order.is_descending) {
                (true, true) => format!("Sort by {}, now descending", column.label()),
                (true, false) => format!("Sort by {}, now ascending", column.label()),
                _ => format!("Sort by {}", column.label()),
            };
            let button = h_flex()
                .id(column.label())
                .test_support()
                .role(Role::Button)
                .aria_label(label)
                .h_full()
                .gap_1()
                .cursor_pointer()
                .when(is_active, |this| this.text_color(text))
                .hover(move |this| this.text_color(text))
                .child(column.label())
                .when(is_active, |this| this.child(Icon::new(icon).xsmall()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.order.select(column);
                    this.arrange(cx);
                }));
            column
                .cell()
                .h_full()
                .when(column.is_number(), Styled::justify_end)
                .child(tab_stop(button, cx))
        })
        .collect();
    h_flex()
        .flex_none()
        .h(px(HEADER_HEIGHT))
        .px_4()
        .gap_3()
        .border_b_1()
        .border_color(border)
        .text_size(CAPTION)
        .text_color(muted)
        .children(cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    fn names(rows: &[WifiNetwork]) -> Vec<&str> {
        rows.iter()
            .map(|row| row.ssid.as_deref().unwrap_or("–"))
            .collect()
    }

    #[test]
    fn the_strongest_network_is_the_first() {
        let rows = arrange(&demo::networks(true), Order::default(), "");
        assert_eq!(rows.len(), 15);
        assert!(rows.is_sorted_by(|first, second| first.rssi >= second.rssi));
    }

    #[test]
    fn a_second_click_reverses_the_order() {
        let mut order = Order::default();
        order.select(Column::Name);
        let rows = arrange(&demo::networks(true), order, "");
        assert_eq!(names(&rows)[0], "Aozora Office");
        assert_eq!(names(&rows)[14], "–");
        order.select(Column::Name);
        let rows = arrange(&demo::networks(true), order, "");
        assert_eq!(names(&rows)[14], "Aozora Office");
    }

    #[test]
    fn the_order_by_security_starts_with_the_weak_networks() {
        let mut order = Order::default();
        order.select(Column::Security);
        let rows = arrange(&demo::networks(true), order, "");
        assert_eq!(names(&rows)[..2], ["Cafe Sora Guest", "printer-setup"]);
    }

    #[test]
    fn the_search_accepts_every_word() {
        let networks = demo::networks(true);
        let count = |query| arrange(&networks, Order::default(), query).len();
        assert_eq!(count("yuzu"), 2);
        assert_eq!(count("yuzu 6 ghz"), 1);
        assert_eq!(count("802.11be"), 2);
        assert_eq!(count("nothing"), 0);
    }

    #[test]
    fn a_missing_name_has_a_reason() {
        assert_eq!(name(Some("Yuzu"), LocationAccess::Allowed), "Yuzu");
        assert_eq!(name(None, LocationAccess::Allowed), "Hidden network");
        assert_eq!(name(None, LocationAccess::Denied), "Hidden by macOS");
    }
}
