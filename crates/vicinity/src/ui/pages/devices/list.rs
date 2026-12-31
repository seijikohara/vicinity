//! The rows of the devices, their order, and the filters.

use std::{cmp::Ordering, net::IpAddr};

use gpui_kit::{
    App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{ActiveTheme as _, Icon, Sizable as _, h_flex, tag::Tag},
    div,
    prelude::FluentBuilder as _,
    px, relative,
};
use jiff::Timestamp;
use vicinity_core::{classification::DeviceKind, device::DeviceKey};

use super::DevicesPage;
use crate::{
    assets::IconName,
    format,
    model::{DeviceEntry, Presence},
    theme::{BODY, CAPTION, tabular},
    ui::elements::{badge, quiet_icon},
};

pub(super) const ROW_HEIGHT: f32 = 36.;
/// The share of the list for the manufacturer.
const VENDOR_SHARE: f32 = 0.22;
const ADDRESS_WIDTH: f32 = 112.;
const STATE_WIDTH: f32 = 132.;
const DOT: f32 = 7.;

/// The columns that fit into the list.
#[derive(Clone, Copy, Debug)]
pub(super) struct Columns {
    has_vendor: bool,
    has_address: bool,
}

impl Columns {
    /// Selects the columns for the width of the list. The details repeat the
    /// address, so a narrow list keeps the space for the name.
    pub fn for_width(width: f32) -> Self {
        const VENDOR_FROM: f32 = 640.;
        const ADDRESS_FROM: f32 = 480.;
        Self {
            has_vendor: width >= VENDOR_FROM,
            has_address: width >= ADDRESS_FROM,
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

fn address_text(address: Option<IpAddr>) -> SharedString {
    address.map_or("–".into(), |address| address.to_string().into())
}

/// Shows a device.
pub(super) fn render_row(
    entry: &DeviceEntry,
    position: (usize, usize),
    is_selected: bool,
    columns: Columns,
    now: Timestamp,
    cx: &mut Context<DevicesPage>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let is_here = entry.presence == Presence::Here;
    let state = state(entry, now);
    let label = format!("{}, {}, {state}", entry.name, entry.kind.name());
    let key = entry.key;
    let (index, count) = position;
    h_flex()
        .id(("device", index))
        .test_support()
        .role(Role::ListItem)
        .aria_label(label)
        .aria_selected(is_selected)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .w_full()
        .h(px(ROW_HEIGHT))
        .px_4()
        .gap_3()
        .text_size(BODY)
        .cursor_default()
        .when(is_selected, |this| this.bg(theme.list_active))
        .when(!is_selected, |this| {
            this.hover(|this| this.bg(theme.list_hover))
        })
        .child(quiet_icon(kind_icon(entry.kind), cx).flex_none())
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().min_w_0().truncate().child(entry.name.clone()))
                .when(entry.is_new, |this| {
                    this.child(badge("New", Tag::primary()))
                })
                .when(entry.has_conflict, |this| {
                    this.child(badge("Shared address", Tag::warning()))
                }),
        )
        .when(columns.has_vendor, |this| {
            this.child(
                div()
                    .w(relative(VENDOR_SHARE))
                    .flex_none()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .children(entry.vendor.clone()),
            )
        })
        .when(columns.has_address, |this| {
            this.child(
                div()
                    .flex_none()
                    .w(px(ADDRESS_WIDTH))
                    .truncate()
                    .font_features(tabular())
                    .child(address_text(entry.address)),
            )
        })
        .child(
            h_flex()
                .flex_none()
                .w(px(STATE_WIDTH))
                .gap_2()
                .when(!is_here, |this| this.text_color(theme.muted_foreground))
                .child(dot(
                    entry.presence,
                    if is_here {
                        theme.green
                    } else {
                        theme.muted_foreground
                    },
                ))
                .child(div().min_w_0().truncate().child(state)),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.select(Some(key), window, cx)))
}

/// Shows the names of the columns.
pub(super) fn render_header(columns: Columns, cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    h_flex()
        .flex_none()
        .h(px(28.))
        .px_4()
        .gap_3()
        .border_b_1()
        .border_color(theme.border)
        .text_size(CAPTION)
        .text_color(theme.muted_foreground)
        // The icons have no name.
        .child(Icon::empty().small().flex_none())
        .child(div().flex_1().min_w_0().child("Name"))
        .when(columns.has_vendor, |this| {
            this.child(
                div()
                    .w(relative(VENDOR_SHARE))
                    .flex_none()
                    .child("Manufacturer"),
            )
        })
        .when(columns.has_address, |this| {
            this.child(div().flex_none().w(px(ADDRESS_WIDTH)).child("Address"))
        })
        .child(div().flex_none().w(px(STATE_WIDTH)).child("State"))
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
