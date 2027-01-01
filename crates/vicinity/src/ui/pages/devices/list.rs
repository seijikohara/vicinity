//! The rows of the devices, their order, and the filters.

use std::{cmp::Ordering, iter, net::IpAddr, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Context, Div, Edges, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, Stateful, Styled as _, Window,
    base::SelectionKey,
    component::{
        ActiveTheme as _, h_flex,
        menu::PopupMenu,
        table::{DataTable, TableDelegate, TableState},
        tag::Tag,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use jiff::Timestamp;
use vicinity_core::{classification::DeviceKind, device::DeviceKey};

use crate::{
    assets::IconName,
    format,
    model::{DeviceEntry, Presence},
    theme::tabular,
    ui::{
        elements::{badge, quiet_icon},
        table::{self, Columns, Widths},
    },
};

const ROW_HEIGHT: Pixels = px(36.);
const NAME_MIN_WIDTH: f32 = 140.;
const MIN_WIDTH: f32 = 72.;
/// The space at the edge of the page, which the table covers.
const EDGE: Pixels = px(16.);
const DOT: f32 = 7.;

/// A column of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    Vendor,
    Address,
    State,
}

impl Column {
    /// Selects the columns for the width of the table. The details repeat the
    /// address, so a narrow table keeps the space for the name.
    fn for_width(width: f32) -> &'static [Self] {
        const VENDOR_FROM: f32 = 640.;
        const ADDRESS_FROM: f32 = 480.;
        if width >= VENDOR_FROM {
            &[Self::Name, Self::Vendor, Self::Address, Self::State]
        } else if width >= ADDRESS_FROM {
            &[Self::Name, Self::Address, Self::State]
        } else {
            &[Self::Name, Self::State]
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Vendor => "Manufacturer",
            Self::Address => "Address",
            Self::State => "State",
        }
    }

    const fn width(self) -> f32 {
        match self {
            Self::Name => NAME_MIN_WIDTH,
            Self::Vendor => 180.,
            Self::Address => 128.,
            Self::State => 148.,
        }
    }
}

/// Selects the devices of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    New,
    Here,
    Gone,
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::All, Self::New, Self::Here, Self::Gone];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::New => "New",
            Self::Here => "Here now",
            Self::Gone => "Gone",
        }
    }

    pub fn accepts(self, entry: &DeviceEntry) -> bool {
        match self {
            Self::All => true,
            Self::New => entry.is_new,
            Self::Here => entry.presence == Presence::Here,
            Self::Gone => entry.presence == Presence::Gone,
        }
    }
}

/// The value that decides the order of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Order {
    Name,
    #[default]
    Address,
    Kind,
    LastSeen,
}

impl Order {
    pub const ALL: [Self; 4] = [Self::Name, Self::Address, Self::Kind, Self::LastSeen];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Address => "Address",
            Self::Kind => "Kind",
            Self::LastSeen => "Last seen",
        }
    }

    fn compare(self, first: &DeviceEntry, second: &DeviceEntry) -> Ordering {
        fn rank(kind: DeviceKind) -> Option<usize> {
            DeviceKind::ALL.iter().position(|other| *other == kind)
        }
        let by_name = || first.name.to_lowercase().cmp(&second.name.to_lowercase());
        let by_address = || {
            // A device without an address comes last.
            let key = |entry: &DeviceEntry| (entry.address.is_none(), entry.address);
            key(first).cmp(&key(second))
        };
        match self {
            Self::Name => by_name(),
            Self::Address => by_address(),
            Self::Kind => rank(first.kind).cmp(&rank(second.kind)).then_with(by_name),
            Self::LastSeen => {
                // `None` marks a device that the running scan found.
                let key = |entry: &DeviceEntry| (entry.last_seen.is_none(), entry.last_seen);
                key(second).cmp(&key(first)).then_with(by_address)
            }
        }
    }
}

/// Returns whether a device matches the text of the search field.
fn matches(entry: &DeviceEntry, query: &str) -> bool {
    let mut texts = vec![entry.name.to_lowercase(), entry.kind.name().to_lowercase()];
    texts.extend(entry.vendor.as_ref().map(|vendor| vendor.to_lowercase()));
    texts.extend(entry.address.map(|address| address.to_string()));
    if let DeviceKey::Mac(mac) = entry.key {
        texts.push(mac.to_string().to_lowercase());
    }
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

/// Returns the visible rows.
pub(super) fn arrange(
    entries: Vec<DeviceEntry>,
    filter: Filter,
    order: Order,
    query: &str,
) -> Vec<DeviceEntry> {
    let mut rows: Vec<_> = entries
        .into_iter()
        .filter(|entry| filter.accepts(entry) && matches(entry, query))
        .collect();
    rows.sort_by(|first, second| order.compare(first, second));
    rows
}

pub(super) const fn kind_icon(kind: DeviceKind) -> IconName {
    match kind {
        DeviceKind::Router => IconName::Router,
        DeviceKind::Computer => IconName::Laptop,
        DeviceKind::Phone => IconName::Smartphone,
        DeviceKind::Tablet => IconName::Tablet,
        DeviceKind::Printer => IconName::Printer,
        DeviceKind::Tv => IconName::Tv,
        DeviceKind::Speaker => IconName::Speaker,
        DeviceKind::Camera => IconName::Camera,
        DeviceKind::Nas => IconName::HardDrive,
        DeviceKind::GameConsole => IconName::Gamepad2,
        DeviceKind::Iot => IconName::Lightbulb,
        DeviceKind::Unknown => IconName::CircleQuestionMark,
    }
}

/// Describes whether a device is in the network.
pub(super) fn state(entry: &DeviceEntry, now: Timestamp) -> String {
    match (entry.presence, entry.last_seen) {
        _ if entry.is_this_mac => "This Mac".to_owned(),
        (Presence::Here, _) => "Here now".to_owned(),
        (Presence::Silent, _) => "No answer".to_owned(),
        (Presence::Waiting, _) | (_, None) => "No answer yet".to_owned(),
        (_, Some(time)) => format::seen(time, now),
    }
}

/// Shows a filled dot for a device that answers, and a ring for the others.
fn dot(presence: Presence, color: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(DOT))
        .rounded_full()
        .border_1()
        .border_color(color)
        .when(presence == Presence::Here, |this| this.bg(color))
}

/// Returns the texts after the name, with their colors.
fn badges(entry: &DeviceEntry) -> impl Iterator<Item = (&'static str, Tag)> {
    let new = entry.is_new.then(|| ("New", Tag::primary()));
    let shared = (entry.has_conflict).then(|| ("Shared address", Tag::warning()));
    new.into_iter().chain(shared)
}

fn address_text(address: Option<IpAddr>) -> SharedString {
    address.map_or("–".into(), |address| address.to_string().into())
}

/// The content of the table.
pub(super) struct DeviceTable {
    pub rows: Rc<[DeviceEntry]>,
    columns: &'static [Column],
    widths: Widths<Column>,
    /// The time that the texts such as "Seen 5 min ago" use.
    pub now: Timestamp,
}

impl Columns for DeviceTable {
    type Key = Column;

    fn keys(&self) -> &[Column] {
        self.columns
    }

    fn widths(&mut self) -> &mut Widths<Column> {
        &mut self.widths
    }
}

impl DeviceTable {
    pub fn state(window: &mut Window, cx: &mut App) -> Entity<TableState<Self>> {
        let table = Self {
            rows: Rc::default(),
            columns: Column::for_width(f32::MAX),
            widths: Widths::default(),
            now: Timestamp::now(),
        };
        cx.new(|cx| table::state(TableState::new(table, window, cx)))
    }

    /// Shows the table with the columns that fit into a width.
    pub fn render(state: &Entity<TableState<Self>>, width: f32, cx: &mut App) -> DataTable<Self> {
        let columns = Column::for_width(width);
        if state.read(cx).delegate().columns != columns {
            table::update(state, cx, |table| table.columns = columns);
        }
        table::table(state, "Devices", ROW_HEIGHT).bordered(false)
    }

    fn render_name(entry: &DeviceEntry, cx: &App) -> Div {
        h_flex()
            .size_full()
            .gap_3()
            .child(quiet_icon(kind_icon(entry.kind), cx).flex_none())
            .child(div().min_w_0().truncate().child(entry.name.clone()))
            .children(badges(entry).map(|(text, tag)| badge(text, tag)))
    }

    /// Returns the text of a cell without the badges.
    fn text(&self, entry: &DeviceEntry, column: Column) -> SharedString {
        match column {
            Column::Name => entry.name.clone().into(),
            Column::Vendor => entry.vendor.clone().unwrap_or_default().into(),
            Column::Address => address_text(entry.address),
            Column::State => state(entry, self.now).into(),
        }
    }

    fn render_state(&self, entry: &DeviceEntry, cx: &App) -> Div {
        let theme = cx.theme();
        let is_here = entry.presence == Presence::Here;
        let color = if is_here {
            theme.green
        } else {
            theme.muted_foreground
        };
        h_flex()
            .size_full()
            .gap_2()
            .when(!is_here, |this| this.text_color(color))
            .child(dot(entry.presence, color))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(self.text(entry, Column::State)),
            )
    }
}

impl TableDelegate for DeviceTable {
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
            let mut column = table::column(column.label(), width, NAME_MIN_WIDTH).resizable(false);
            column.paddings = column.paddings.map(|paddings| Edges {
                left: EDGE,
                ..paddings
            });
            return column;
        }
        table::column(column.label(), width, MIN_WIDTH)
    }

    fn fill_column(&self, index: usize, _: &App) -> bool {
        self.columns[index] == Column::Name
    }

    fn row_key(&self, index: usize, _: &App) -> Option<SelectionKey> {
        let key = SharedString::from(format!("{:?}", self.rows.get(index)?.key));
        Some(key.into())
    }

    fn cell_label(&self, row: usize, column: usize, _: &App) -> Option<SharedString> {
        let (entry, column) = (self.rows.get(row)?, self.columns[column]);
        let text = self.text(entry, column);
        if column != Column::Name {
            return Some(text).filter(|text| !text.is_empty());
        }
        let badges = badges(entry).map(|(badge, _)| badge);
        let texts: Vec<_> = iter::once(&*text).chain(badges).collect();
        Some(texts.join(", ").into())
    }

    /// Returns the kind, which the row shows as an icon, and the visible values.
    fn row_label(&self, index: usize, _: &App) -> Option<SharedString> {
        let entry = self.rows.get(index)?;
        let badges = badges(entry).map(|(badge, _)| badge.into());
        let values = self.columns.iter();
        let values = values
            .filter(|column| **column != Column::Name)
            .map(|column| self.text(entry, *column))
            .filter(|text| text.contains(char::is_alphanumeric));
        let texts: Vec<_> = [entry.name.clone().into(), entry.kind.name().into()]
            .into_iter()
            .chain(badges)
            .chain(values)
            .collect();
        Some(texts.join(", ").into())
    }

    fn render_tr(
        &mut self,
        index: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        div().id(("device", index)).cursor_default()
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let entry = &self.rows[row];
        let column = self.columns[column];
        let text = || table::text(self.text(entry, column));
        match column {
            Column::Name => Self::render_name(entry, cx),
            Column::Vendor => text().text_color(cx.theme().muted_foreground),
            Column::Address => text().font_features(tabular()),
            Column::State => self.render_state(entry, cx),
        }
    }

    fn context_menu(
        &mut self,
        index: usize,
        menu: PopupMenu,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        let address = self.rows.get(index).and_then(|entry| entry.address);
        let address = address.map(|address| address.to_string());
        table::copy_item(menu, "Copy the address", "Copied the address", address)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vicinity_core::MacAddress;

    fn entry(last: u8, name: &str, kind: DeviceKind) -> DeviceEntry {
        DeviceEntry {
            key: DeviceKey::Mac(MacAddress::new([0, 0x11, 0x32, 0, 0, last])),
            name: name.to_owned(),
            kind,
            vendor: Some("Synology".to_owned()),
            address: Some([192, 168, 4, last].into()),
            presence: Presence::Here,
            is_new: false,
            last_seen: Timestamp::from_second(i64::from(last)).ok(),
            is_this_mac: false,
            has_conflict: false,
        }
    }

    fn names(order: Order, query: &str) -> Vec<String> {
        let entries = vec![
            entry(100, "archive", DeviceKind::Nas),
            entry(20, "Printer", DeviceKind::Printer),
            entry(3, "Desk", DeviceKind::Computer),
        ];
        arrange(entries, Filter::All, order, query)
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    #[test]
    fn the_order_follows_the_column() {
        assert_eq!(names(Order::Name, ""), ["archive", "Desk", "Printer"]);
        // The numbers decide, not the characters.
        assert_eq!(names(Order::Address, ""), ["Desk", "Printer", "archive"]);
        assert_eq!(names(Order::Kind, ""), ["Desk", "Printer", "archive"]);
        assert_eq!(names(Order::LastSeen, ""), ["archive", "Printer", "Desk"]);
    }

    #[test]
    fn the_search_reads_all_columns() {
        assert_eq!(names(Order::Name, "desk"), ["Desk"]);
        assert_eq!(names(Order::Name, "4.100"), ["archive"]);
        assert_eq!(names(Order::Name, "synology file"), ["archive"]);
        assert_eq!(names(Order::Name, "00:11:32").len(), 3);
        assert!(names(Order::Name, "camera").is_empty());
    }

    #[test]
    fn a_filter_selects_a_state() {
        let mut gone = entry(1, "Old", DeviceKind::Unknown);
        gone.presence = Presence::Gone;
        let mut new = entry(2, "Lamp", DeviceKind::Iot);
        new.is_new = true;
        let mut silent = entry(3, "Phone", DeviceKind::Phone);
        silent.presence = Presence::Silent;
        let accepts = |filter: Filter| [&gone, &new, &silent].map(|entry| filter.accepts(entry));
        assert_eq!(accepts(Filter::All), [true, true, true]);
        assert_eq!(accepts(Filter::New), [false, true, false]);
        assert_eq!(accepts(Filter::Here), [false, true, false]);
        assert_eq!(accepts(Filter::Gone), [true, false, false]);
    }

    #[test]
    fn an_old_device_shows_its_last_time() {
        let now = Timestamp::from_second(7_200).unwrap();
        let mut entry = entry(0, "Old", DeviceKind::Unknown);
        assert_eq!(state(&entry, now), "Here now");
        entry.presence = Presence::Unknown;
        assert_eq!(state(&entry, now), "Seen 2 h ago");
        entry.presence = Presence::Silent;
        assert_eq!(state(&entry, now), "No answer");
        // No scan asked the device so far. A running scan has no time yet.
        entry.presence = Presence::Waiting;
        assert_eq!(state(&entry, now), "No answer yet");
        entry.last_seen = None;
        assert_eq!(state(&entry, now), "No answer yet");
        entry.is_this_mac = true;
        assert_eq!(state(&entry, now), "This Mac");
    }
}
