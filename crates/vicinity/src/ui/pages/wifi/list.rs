//! The rows of the Wi-Fi networks and their order.

use std::{cmp::Ordering, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    WeakEntity, Window,
    base::SelectionKey,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::PopupMenu,
        table::{DataTable, TableDelegate, TableState},
        tag::Tag,
        tooltip::Tooltip,
    },
    div,
    prelude::FluentBuilder as _,
    px, relative,
};
use vicinity_core::{
    MacAddress,
    channel::Channel,
    wifi::{Security, SignalQuality, Standard, WifiNetwork},
};
use vicinity_macos::location::LocationAccess;

use super::WifiPage;
use crate::{
    assets::IconName,
    ui::{
        elements::{badge, caption},
        table::{self, Columns, Widths},
    },
};

pub(super) const ROW_HEIGHT: Pixels = px(32.);
pub(super) const BORDER: Pixels = px(1.);
const NAME_MIN_WIDTH: f32 = 140.;
const MIN_WIDTH: f32 = 64.;
/// The badge of the network of this Mac.
const CONNECTED: &str = "Connected";
/// The narrowest table with all columns.
const WIDE: f32 = 868.;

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

    /// Returns the columns that fit into the table.
    fn for_width(width: Pixels) -> Vec<Self> {
        let is_optional = |column| matches!(column, Self::Bssid | Self::Standard);
        let columns = Self::ALL.into_iter();
        columns
            .filter(|column| width >= px(WIDE) || !is_optional(*column))
            .collect()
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

    const fn width(self) -> f32 {
        match self {
            Self::Name => NAME_MIN_WIDTH,
            Self::Bssid => 152.,
            Self::Band => 76.,
            Self::Channel | Self::Width => 88.,
            Self::Signal => 128.,
            Self::Standard => 92.,
            Self::Security => 128.,
        }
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

/// Shows the strength as a number and as a bar. The `Progress` of GPUI Kit
/// describes a running task to a screen reader, so it cannot show a strength.
fn render_signal(rssi: i32, text: SharedString, cx: &App) -> Div {
    /// The limits of the bar in dBm.
    const RANGE: (i32, i32) = (-90, -30);
    let theme = cx.theme();
    let share = (rssi - RANGE.0) as f32 / (RANGE.1 - RANGE.0) as f32;
    h_flex()
        .gap_2()
        .child(div().w(px(28.)).flex_none().text_right().child(text))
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

/// Returns the protection, or a word that describes a network without protection.
const fn security_text(security: Security) -> &'static str {
    match security {
        Security::Open => "Open",
        security => security.name(),
    }
}

/// Shows the protection. An icon marks an outdated one.
fn render_security(security: Security, cx: &App) -> Div {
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
        .child(security_text(security))
}

/// What identifies a network in the list.
#[derive(Debug, PartialEq)]
enum Identity<'a> {
    /// A network that the app recognizes in the next scan.
    AccessPoint(MacAddress, Option<&'a str>, Channel),
    /// A network without a BSSID. All values together identify the network, but
    /// only in the results of one scan.
    Reading(&'a WifiNetwork),
}

impl<'a> Identity<'a> {
    fn of(network: &'a WifiNetwork) -> Self {
        network.bssid.map_or(Self::Reading(network), |bssid| {
            Self::AccessPoint(bssid, network.ssid.as_deref(), network.channel)
        })
    }
}

/// Returns whether both values describe the same network.
pub(super) fn is_same(first: &WifiNetwork, second: &WifiNetwork) -> bool {
    Identity::of(first) == Identity::of(second)
}

/// The content of the table.
pub(super) struct NetworkTable {
    page: WeakEntity<WifiPage>,
    pub rows: Rc<[WifiNetwork]>,
    pub order: Order,
    pub access: LocationAccess,
    /// The text of a table without rows.
    pub placeholder: &'static str,
    columns: Vec<Column>,
    widths: Widths<Column>,
}

impl Columns for NetworkTable {
    type Key = Column;

    fn keys(&self) -> &[Column] {
        &self.columns
    }

    fn widths(&mut self) -> &mut Widths<Column> {
        &mut self.widths
    }
}

impl NetworkTable {
    pub fn state(window: &mut Window, cx: &mut Context<WifiPage>) -> Entity<TableState<Self>> {
        let table = Self {
            page: cx.weak_entity(),
            rows: Rc::default(),
            order: Order::default(),
            access: LocationAccess::Allowed,
            placeholder: "",
            columns: Column::ALL.to_vec(),
            widths: Widths::default(),
        };
        cx.new(|cx| table::state(TableState::new(table, window, cx)))
    }

    /// Shows the table with the columns that fit into a width.
    pub fn render(
        state: &Entity<TableState<Self>>,
        width: Pixels,
        cx: &mut App,
    ) -> DataTable<Self> {
        let columns = Column::for_width(width);
        if state.read(cx).delegate().columns != columns {
            table::update(state, cx, |table| table.columns = columns);
        }
        table::table(state, "Networks nearby", ROW_HEIGHT)
    }

    /// Returns the text of a cell without the badge.
    fn text(&self, network: &WifiNetwork, column: Column) -> SharedString {
        let channel = network.channel;
        match column {
            Column::Name => name(network.ssid.as_deref(), self.access),
            Column::Bssid => network.bssid.map_or("–".into(), |id| id.to_string().into()),
            Column::Band => channel.band.name().into(),
            Column::Channel => channel.number.to_string().into(),
            Column::Width => format!("{} MHz", channel.width.mhz()).into(),
            Column::Signal => network.rssi.to_string().into(),
            Column::Standard => network.standard.map_or("–", short_name).into(),
            Column::Security => security_text(network.security).into(),
        }
    }

    /// Returns the text that VoiceOver reads for a cell. The text also describes a
    /// value that needs the name of its column.
    fn describe(&self, network: &WifiNetwork, column: Column) -> SharedString {
        let text = self.text(network, column);
        match column {
            Column::Name if network.is_current => format!("{text}, {CONNECTED}").into(),
            Column::Channel => format!("channel {text}").into(),
            Column::Signal => {
                let quality = SignalQuality::of(network.rssi).name();
                format!("{text} dBm, {quality}").into()
            }
            Column::Security => format!("security: {text}").into(),
            _ => text,
        }
    }

    /// Returns the height that shows all rows.
    pub fn height(rows: usize) -> Pixels {
        // A table without rows has space for the explanation.
        table::HEADER_HEIGHT + ROW_HEIGHT * rows.max(2) as f32 + BORDER * 2.
    }
}

impl TableDelegate for NetworkTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, index: usize, _: &App) -> table::Column {
        let column = self.columns[index];
        let width = self.widths.get(&column, column.width());
        if column == Column::Name {
            // The name uses the width that the other columns leave.
            return table::column(column.label(), width, NAME_MIN_WIDTH).resizable(false);
        }
        table::column(column.label(), width, MIN_WIDTH)
            .when(column.is_number(), table::Column::text_right)
    }

    fn fill_column(&self, index: usize, _: &App) -> bool {
        self.columns[index] == Column::Name
    }

    /// Shows a button that changes the order. The Tab key does not reach the sort
    /// icon of the table.
    fn render_th(
        &mut self,
        index: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let column = self.columns[index];
        let (icon, state) = if self.order.is_descending {
            (IconName::ArrowDown, ", now descending")
        } else {
            (IconName::ArrowUp, ", now ascending")
        };
        let is_active = self.order.column == column;
        let state = if is_active { state } else { "" };
        let page = self.page.clone();
        h_flex()
            .w_full()
            .when(column.is_number(), Styled::justify_end)
            .child(
                Button::new(column.label())
                    .text()
                    .xsmall()
                    .accessibility_label(format!("Sort by {}{state}", column.label()))
                    .child(column.label())
                    .when(is_active, |this| this.child(Icon::new(icon).xsmall()))
                    .on_click(move |_, _, cx| {
                        page.update(cx, |page, cx| page.sort(column, cx)).ok();
                    }),
            )
    }

    fn row_key(&self, index: usize, _: &App) -> Option<SelectionKey> {
        let key = format!("{:?}", Identity::of(self.rows.get(index)?));
        Some(SharedString::from(key).into())
    }

    fn cell_label(&self, row: usize, column: usize, _: &App) -> Option<SharedString> {
        let network = self.rows.get(row)?;
        Some(self.describe(network, self.columns[column]))
    }

    /// Returns the visible values. The long BSSID comes last.
    fn row_label(&self, index: usize, _: &App) -> Option<SharedString> {
        let network = self.rows.get(index)?;
        let columns = self.columns.iter().copied();
        let (last, first): (Vec<_>, Vec<_>) = columns.partition(|column| *column == Column::Bssid);
        let texts: Vec<_> = first
            .into_iter()
            .chain(last)
            .map(|column| self.describe(network, column))
            .filter(|text| text.contains(char::is_alphanumeric))
            .collect();
        Some(texts.join(", ").into())
    }

    fn render_tr(
        &mut self,
        index: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        div().id(("network", index)).cursor_default().when_some(
            self.rows[index].security.weakness(),
            |this, weakness| {
                this.aria_description(weakness)
                    .tooltip(move |window, cx| Tooltip::new(weakness).build(window, cx))
            },
        )
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let network = &self.rows[row];
        let muted = cx.theme().muted_foreground;
        let column = self.columns[column];
        let text = self.text(network, column);
        match column {
            Column::Name => h_flex()
                .size_full()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(text)
                        .when(network.ssid.is_none(), |this| this.text_color(muted)),
                )
                .when(network.is_current, |this| {
                    this.child(badge(CONNECTED, Tag::primary()))
                }),
            Column::Bssid => table::text(text).text_color(muted),
            Column::Band | Column::Channel | Column::Width | Column::Standard => table::text(text),
            Column::Signal => render_signal(network.rssi, text, cx).size_full(),
            Column::Security => render_security(network.security, cx).size_full(),
        }
    }

    fn context_menu(
        &mut self,
        index: usize,
        menu: PopupMenu,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        let bssid = self.rows.get(index).and_then(|network| network.bssid);
        let bssid = bssid.map(|bssid| bssid.to_string());
        table::copy_item(menu, "Copy the BSSID", "Copied the BSSID", bssid)
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        caption(self.placeholder, cx).p_4()
    }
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
    fn only_a_bssid_identifies_a_network_with_another_signal() {
        let first = demo::networks(true).remove(0);
        let mut second = first.clone();
        second.rssi -= 10;
        assert!(is_same(&first, &second));
        let hide = |network: &WifiNetwork| WifiNetwork {
            bssid: None,
            ..network.clone()
        };
        assert!(!is_same(&hide(&first), &hide(&second)));
        assert!(!is_same(&first, &hide(&first)));
        assert!(is_same(&hide(&first), &hide(&first)));
    }

    #[test]
    fn a_missing_name_has_a_reason() {
        assert_eq!(name(Some("Yuzu"), LocationAccess::Allowed), "Yuzu");
        assert_eq!(name(None, LocationAccess::Allowed), "Hidden network");
        assert_eq!(name(None, LocationAccess::Denied), "Hidden by macOS");
    }
}
