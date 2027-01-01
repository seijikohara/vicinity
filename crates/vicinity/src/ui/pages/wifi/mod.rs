//! The page with the Wi-Fi networks nearby.

mod list;
mod spectrum;

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
        alert::Alert,
        button::{Button, ButtonVariants as _},
        description_list::{DescriptionItem, DescriptionList},
        empty::EmptyContent,
        h_flex,
        input::{InputEvent, InputState},
        scroll::Scrollbar,
        tab::{Tab, TabBar},
        table::{TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, text,
};
use vicinity_core::{
    channel::{Band, Channel},
    channel_analysis::BandAnalysis,
    wifi::{SignalQuality, WifiConnection, WifiNetwork},
};
use vicinity_macos::{
    location::{self, LocationAccess},
    wifi::WifiState,
};

use self::list::{Column, NetworkTable, is_same};
use crate::{
    actions::{CopyRow, Refresh, dispatch},
    assets::IconName,
    format,
    model::Wifi,
    settings::Settings,
    theme::{BODY, CAPTION, TITLE, tabular},
    ui::{
        elements::{
            banner, banner_text, caption, copy, empty, notice, optional_text, reading, section,
        },
        sidebar, table,
    },
};

/// The space around the table.
const MARGIN: Pixels = px(16.);
/// The position of the table in the scrolling part.
const TABLE_INDEX: usize = 2;

/// The number of facts about the connection in a line. The longest fact fits into
/// a column of the smallest window.
const FACT_COLUMNS: usize = 4;

/// Shows the connection, the channels, and the networks nearby.
pub struct WifiPage {
    model: Entity<Wifi>,
    search: Entity<InputState>,
    /// The band that the user selected.
    band: Option<Band>,
    /// The visible rows.
    rows: Rc<[WifiNetwork]>,
    table: Entity<TableState<NetworkTable>>,
    selected: Option<WifiNetwork>,
    /// Whether a scan was running at the latest change of the model.
    is_scanning: bool,
    is_chart_pointed_at: bool,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 3],
}

impl Focusable for WifiPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

/// Names one or several 20 MHz channels, such as "channels 36–48".
fn channel_name(channel: Channel) -> String {
    let text = channel.to_string();
    if text.contains('–') {
        format!("channels {text}")
    } else {
        format!("channel {text}")
    }
}

/// Returns the most important sentence about the channels of a band.
fn recommendation(analysis: &BandAnalysis) -> String {
    let band = analysis.band.name();
    let verb = |channel: Channel| {
        if channel.parts().len() > 1 {
            "are"
        } else {
            "is"
        }
    };
    let capitalized = |channel: Channel| channel_name(channel).replacen('c', "C", 1);
    match (&analysis.current, analysis.better_channel()) {
        _ if analysis.candidates.is_empty() => format!("No channel is available at {band}"),
        (Some(current), Some(better)) => format!(
            "{} {} less busy than your {}",
            capitalized(better.channel),
            verb(better.channel),
            channel_name(current.channel)
        ),
        (None, Some(best)) => format!(
            "{} {} the least busy at {band}",
            capitalized(best.channel),
            verb(best.channel)
        ),
        (_, None) => "Your channel is a good choice".to_owned(),
    }
}

impl WifiPage {
    pub fn new(model: Entity<Wifi>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search networks"));
        let table = NetworkTable::state(window, cx);
        let subscriptions = [
            cx.subscribe(&table, |this, _, event, cx| match event {
                TableEvent::SelectRow(index) => this.show_network(*index, cx),
                TableEvent::ClearSelection => {
                    this.selected = None;
                    cx.notify();
                }
                _ => {}
            }),
            cx.observe(&model, |this, _, cx| {
                this.follow_scan(cx);
                this.arrange(cx);
            }),
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.arrange(cx);
                }
            }),
        ];
        Self {
            model,
            search,
            band: None,
            rows: Rc::default(),
            table,
            selected: None,
            is_scanning: false,
            is_chart_pointed_at: false,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    /// Removes the selection of a network without a BSSID after a scan. Nothing
    /// connects such a network with the results of the next scan, even if a result
    /// has the same values.
    fn follow_scan(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let was_scanning = std::mem::replace(&mut self.is_scanning, model.is_scanning());
        // After a failed scan, the list still shows the previous results.
        let has_results = was_scanning && !self.is_scanning && model.error().is_none();
        let is_unknown = |network: &WifiNetwork| network.bssid.is_none();
        if has_results && self.selected.as_ref().is_some_and(is_unknown) {
            self.selected = None;
            self.table.update(cx, TableState::clear_selection);
        }
    }

    /// Computes the rows again.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let (networks, access) = (model.networks(), model.access());
        let had_selection = self.selected.is_some();
        // The signal of the selected network changes with every scan.
        self.selected = self
            .selected
            .take()
            .and_then(|selected| networks.iter().find(|other| is_same(&selected, other)))
            .cloned();
        let query = self.search.read(cx).value();
        let order = self.table.read(cx).delegate().order;
        self.rows = list::arrange(networks, order, &query).into();
        let placeholder = if networks.is_empty() {
            "No Wi-Fi network is nearby."
        } else {
            "No network matches the text in the search field."
        };
        let rows = self.rows.clone();
        table::update(&self.table, cx, |table| {
            table.rows = rows;
            table.access = access;
            table.placeholder = placeholder;
        });
        if had_selection && self.selected.is_none() {
            self.table.update(cx, TableState::clear_selection);
        }
        cx.notify();
    }

    /// Uses another column for the order, or reverses the order.
    fn sort(&mut self, column: Column, cx: &mut Context<Self>) {
        self.table.update(cx, |table, _| {
            table.delegate_mut().order.select(column);
        });
        self.arrange(cx);
    }

    /// Returns the band of the chart. The band of the connection comes first.
    fn band(&self, cx: &App) -> Band {
        let current = self.model.read(cx).current(cx);
        self.band
            .or_else(|| Some(current?.channel?.band))
            .unwrap_or(Band::Ghz5)
    }

    /// Shows the band of the network in a selected row, and scrolls to the row.
    fn show_network(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(network) = self.rows.get(index) else {
            return;
        };
        self.band = Some(network.channel.band);
        self.selected = Some(network.clone());
        self.reveal(index, cx);
        cx.notify();
    }

    /// Scrolls the page until the row is visible. The table only scrolls its own
    /// rows, and a part of the table can be below the window.
    fn reveal(&self, index: usize, cx: &App) {
        let Some(table) = self.scroll.bounds_for_item(TABLE_INDEX) else {
            return;
        };
        let rows = self.table.read(cx).vertical_scroll_handle.0.borrow();
        let rows = &rows.base_handle;
        let row_height = list::ROW_HEIGHT;
        // The table shows the row at its edge if the row was not visible before.
        let top = row_height * index as f32;
        let bottom = top + row_height - rows.bounds().size.height;
        let top = top - (-rows.offset().y).clamp(bottom.min(top), top);
        let top = table.top() + list::BORDER + table::HEADER_HEIGHT + top;
        let page = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        let last = page.bottom() - top - row_height;
        let first = page.top() - top;
        offset.y = offset.y.min(last).max(first);
        self.scroll.set_offset(offset);
    }

    /// Removes the selection of a network that the search hides. The table handles
    /// the key only while the selected row is visible.
    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.take().is_none() {
            cx.propagate();
            return;
        }
        self.table.update(cx, TableState::clear_selection);
        cx.notify();
    }

    fn copy_address(&mut self, _: &CopyRow, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.table.read(cx).selected_row();
        let network = row.and_then(|row| self.rows.get(row));
        if let Some(bssid) = network.and_then(|network| network.bssid) {
            copy(bssid.to_string(), "Copied the BSSID", "", window, cx);
        }
    }

    /// Explains why the page has no networks.
    fn render_placeholder(&self, cx: &App) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let placeholder = match (model.state(), model.error()) {
            (Some(WifiState::Missing), _) => empty(
                IconName::WifiOff,
                "This Mac has no Wi-Fi",
                Some("The other pages work with a cable.".into()),
            ),
            (Some(WifiState::Off), _) => empty(
                IconName::WifiOff,
                "Wi-Fi is off",
                Some("Turn on Wi-Fi in Control Center to see the networks nearby.".into()),
            ),
            _ if model.has_scanned() => return None,
            (_, Some(error)) => empty(
                IconName::CircleAlert,
                "Vicinity cannot find Wi-Fi networks",
                Some(format!("{error}.").into()),
            )
            .content(
                EmptyContent::new().child(
                    Button::new("scan-again")
                        .primary()
                        .label("Scan again")
                        .on_click(dispatch(Refresh)),
                ),
            ),
            _ => return Some(reading("Looking for Wi-Fi networks").into_any_element()),
        };
        Some(placeholder.into_any_element())
    }

    /// Shows what the user should know before the networks.
    fn render_banners(&self, cx: &App) -> Vec<AnyElement> {
        let model = self.model.read(cx);
        let theme = cx.theme();
        let row = |text: Div, button: Button| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(text)
                .child(button.outline().small())
        };
        let mut banners = Vec::new();
        if let Some(explanation) = model.access().explanation() {
            let button = match model.access() {
                LocationAccess::NotDetermined => {
                    let model = self.model.clone();
                    let button = Button::new("allow-location")
                        .label("Allow…")
                        .on_click(move |_, _, cx| model.read(cx).request_location());
                    Some(button)
                }
                LocationAccess::Denied => {
                    let button = Button::new("location-settings")
                        .label("Open System Settings")
                        .on_click(|_, _, cx| cx.open_url(location::SETTINGS_URL));
                    Some(button)
                }
                LocationAccess::Allowed | LocationAccess::Restricted => None,
            };
            banners.push(match button {
                Some(button) => {
                    let content = row(banner_text(explanation), button);
                    banner(IconName::Lock, theme.primary, content, cx).into_any_element()
                }
                None => notice(Alert::info("location", explanation), IconName::Lock),
            });
        }
        if let Some(error) = model.error() {
            let button = Button::new("scan-again")
                .label("Scan again")
                .on_click(dispatch(Refresh));
            let text = format!("{error}. The list shows the previous scan.");
            let content = row(banner_text(text), button);
            let banner = banner(IconName::CircleAlert, theme.red, content, cx);
            banners.push(banner.into_any_element());
        }
        let weakness = model
            .current(cx)
            .and_then(|connection| connection.security.weakness());
        if let Some(weakness) = weakness {
            let text = format!("Your network is not safe. {weakness}");
            banners.push(notice(
                Alert::warning("weakness", text),
                IconName::TriangleAlert,
            ));
        }
        banners
    }

    /// Shows the connection of this Mac.
    fn render_connection(&self, cx: &App) -> Div {
        let model = self.model.read(cx);
        let strip = h_flex()
            .flex_none()
            .items_start()
            .gap_6()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border);
        let Some(connection) = model.current(cx) else {
            return strip
                .text_size(BODY)
                .text_color(cx.theme().muted_foreground)
                .child(text!("This Mac is not connected to a Wi-Fi network."));
        };
        let title = v_flex()
            .max_w_64()
            .child(caption("Connected to", cx))
            .child(
                div()
                    .text_size(TITLE)
                    .font_semibold()
                    .truncate()
                    .child(text!(list::name(
                        connection.ssid.as_deref(),
                        model.access()
                    ))),
            );
        let mut facts = connection_facts(connection, model.country());
        // Empty items keep the columns of the last line below the others.
        facts.resize(
            facts.len().next_multiple_of(FACT_COLUMNS),
            Default::default(),
        );
        let facts = facts.into_iter().enumerate().map(|(index, (name, value))| {
            let name = optional_text(("fact-name", index), name);
            let value = optional_text(("fact", index), value);
            let name = div().text_size(CAPTION).child(name);
            let value = div().text_size(BODY).font_features(tabular()).child(value);
            DescriptionItem::new(name.into_any_element()).value(value.into_any_element())
        });
        let facts = DescriptionList::vertical()
            .bordered(false)
            .columns(FACT_COLUMNS)
            .children(facts);
        strip
            .child(title)
            .child(div().flex_1().min_w_0().child(facts))
    }

    fn render_channels(&self, cx: &mut Context<Self>) -> Div {
        let band = self.band(cx);
        let model = self.model.read(cx);
        let analysis = model.analysis(band);
        let networks = model.networks().to_vec();
        let selected = Band::ALL.iter().position(|other| *other == band);
        let chart = spectrum::render(
            &analysis,
            &networks,
            self.selected.as_ref(),
            self.is_chart_pointed_at,
            cx,
        );
        let has_chart = chart.is_some();
        v_flex()
            .flex_none()
            .gap_3()
            .px_4()
            .pt_4()
            .pb_2()
            .child(
                h_flex().justify_between().child(section("Channels")).child(
                    TabBar::new("band")
                        .segmented()
                        .small()
                        .selected_index(selected.unwrap_or_default())
                        .children(Band::ALL.map(|band| Tab::new().label(band.name())))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            this.band = Some(Band::ALL[*index]);
                            cx.notify();
                        })),
                ),
            )
            .children(chart)
            .when(has_chart, |this| {
                this.child(spectrum::render_legend(cx))
                    .child(render_advice(&analysis, cx))
            })
            .when(!has_chart, |this| {
                this.child(caption(
                    format!(
                        "This Mac or the rules of the country do not permit {}.",
                        band.name()
                    ),
                    cx,
                ))
            })
    }
}

/// Returns the names and the values that describe the connection.
fn connection_facts(
    connection: &WifiConnection,
    country: Option<&str>,
) -> Vec<(&'static str, String)> {
    let quality = SignalQuality::of(connection.rssi).name();
    let mut facts = vec![("Signal", format!("{} dBm, {quality}", connection.rssi))];
    if let Some(noise) = connection.noise {
        facts.push(("Noise", format!("{noise} dBm")));
    }
    if let Some(rate) = connection.rate {
        facts.push(("Transmit rate", format!("{rate:.0} Mbit/s")));
    }
    if let Some(channel) = connection.channel {
        let text = format!(
            "{}, {} MHz wide, {}",
            channel.number,
            channel.width.mhz(),
            channel.band.name()
        );
        facts.push(("Channel", text));
    }
    if let Some(standard) = connection.standard {
        facts.push(("Standard", standard.name().to_owned()));
    }
    facts.push(("Security", connection.security.name().to_owned()));
    if let Some(country) = country {
        facts.push(("Country", country.to_owned()));
    }
    facts
}

/// Shows the best channel with the reason.
fn render_advice(analysis: &BandAnalysis, cx: &App) -> Alert {
    let theme = cx.theme();
    let is_good = analysis.current.is_some() && analysis.better_channel().is_none();
    let (icon, color) = if is_good {
        (IconName::CircleCheck, theme.green)
    } else {
        (IconName::Lightbulb, theme.primary)
    };
    let has_change = analysis.current.is_some() && !is_good;
    let mut advice = analysis.advice.clone();
    if has_change {
        advice.push_str(
            " To change the channel, open the settings of your router. Vicinity does not change \
             the router.",
        );
    }
    Alert::new("advice", advice)
        .icon(Icon::new(icon).text_color(color))
        .title(recommendation(analysis))
        .text_size(BODY)
}

impl Render for WifiPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = v_flex().size_full();
        if let Some(placeholder) = self.render_placeholder(cx) {
            return page.child(
                div()
                    .id("wifi")
                    .size_full()
                    .track_focus(&self.focus_handle(cx))
                    .child(placeholder),
            );
        }
        let sidebar = if Settings::get(cx).hides_sidebar {
            Pixels::ZERO
        } else {
            sidebar::width(window)
        };
        let width = window.viewport_size().width - sidebar;
        let title = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pt_4()
            .pb_2()
            .child(section("Networks nearby"))
            .child(caption(format::count(self.rows.len(), "network"), cx));
        // The page scrolls to the table with few rows. A table with more rows
        // scrolls on its own, because drawing all rows takes too long.
        let table = div()
            .flex_none()
            .h(NetworkTable::height(self.rows.len()) + MARGIN)
            .max_h_full()
            .px(MARGIN)
            .pb(MARGIN)
            .text_size(BODY)
            .font_features(tabular())
            .on_action(cx.listener(Self::copy_address))
            .on_action(cx.listener(Self::cancel))
            .child(NetworkTable::render(&self.table, width - MARGIN * 2., cx));
        // `TABLE_INDEX` is the position of the table.
        let content = v_flex()
            .id("wifi")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.render_channels(cx))
            .child(title)
            .child(table);
        page.children(self.render_banners(cx))
            .child(self.render_connection(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .child(Scrollbar::vertical(&self.scroll)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{Role, ScrollDelta, TestAppContext, point, size, test::TestWindowExt as _};
    use vicinity_core::{
        channel::{ChannelWidth, Regulation},
        channel_analysis::analyze,
    };

    use super::*;
    use crate::{
        demo::{self, DemoEngine},
        ui::{
            Page,
            testing::{TestWindow, drag_column_edge},
        },
    };

    fn page<R>(
        test: &TestWindow,
        cx: &mut TestAppContext,
        read: impl FnOnce(&WifiPage, &App) -> R,
    ) -> R {
        cx.update(|cx| read(test.shell.read(cx).wifi_page().read(cx), cx))
    }

    fn scans(test: &TestWindow) -> usize {
        let calls = test.calls();
        calls.iter().filter(|call| *call == "scan Wi-Fi").count()
    }

    fn analysis(number: u8, width: ChannelWidth) -> BandAnalysis {
        let mut networks = demo::networks(true);
        networks[0].channel = Channel::new(Band::Ghz5, number, width);
        let regulation = Regulation::of(Some("JP"));
        analyze(Band::Ghz5, width, &networks, regulation, &[])
    }

    #[test]
    fn the_recommendation_names_the_channels() {
        assert_eq!(
            recommendation(&analysis(36, ChannelWidth::Mhz80)),
            "Channels 132–144 are less busy than your channels 36–48"
        );
        assert_eq!(
            recommendation(&analysis(44, ChannelWidth::Mhz20)),
            "Channel 124 is less busy than your channel 44"
        );
        assert_eq!(
            recommendation(&analysis(140, ChannelWidth::Mhz20)),
            "Your channel is a good choice"
        );
        let nothing = analyze(
            Band::Ghz6,
            ChannelWidth::Mhz160,
            &[],
            Regulation::of(Some("CN")),
            &[],
        );
        assert_eq!(recommendation(&nothing), "No channel is available at 6 GHz");
    }

    #[gpui_kit::test]
    fn the_page_scans_only_while_it_is_visible(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        assert_eq!(scans(&test), 0);
        test.update(cx, |window, cx| window.press("cmd-3", cx));
        assert_eq!(scans(&test), 1);
        cx.executor().advance_clock(Duration::from_secs(31));
        cx.run_until_parked();
        assert_eq!(scans(&test), 2);
        test.update(cx, |window, cx| window.press("cmd-1", cx));
        cx.executor().advance_clock(Duration::from_secs(90));
        cx.run_until_parked();
        assert_eq!(scans(&test), 2);
    }

    #[gpui_kit::test]
    fn a_selected_network_shows_its_band(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        assert_eq!(page(&test, cx, |page, cx| page.band(cx)), Band::Ghz5);
        test.update(cx, |window, cx| window.click(("network", 0_usize), cx));
        assert_eq!(page(&test, cx, |page, cx| page.band(cx)), Band::Ghz2);
        test.update(cx, |window, cx| {
            window.press("down", cx);
            window.press("cmd-c", cx);
        });
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("24:5a:4c:10:20:31"));
        // The selection survives the next scan.
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        test.update(cx, |window, _| {
            assert_eq!(window.find(("network", 1_usize)).selected(), Some(true));
        });
    }

    #[gpui_kit::test]
    fn a_network_without_an_address_is_selected_until_the_next_scan(cx: &mut TestAppContext) {
        // The networks differ only in their signal.
        let mut neighbors = demo::crowd_of_networks(4);
        for (network, rssi) in neighbors.iter_mut().zip([-80, -70, -60, -50]) {
            (network.ssid, network.bssid, network.rssi) = (None, None, rssi);
        }
        let selected = neighbors[2].clone();
        let engine = DemoEngine {
            neighbors,
            access: LocationAccess::Denied,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Wifi, engine);
        // Returns the network of the table and the network of the chart.
        let selection = |cx: &mut TestAppContext| {
            page(&test, cx, |page, cx| {
                let row = page.table.read(cx).selected_row();
                (row.map(|row| page.rows[row].clone()), page.selected.clone())
            })
        };
        let both = (Some(selected.clone()), Some(selected.clone()));
        let row = page(&test, cx, |page, _| {
            page.rows.iter().position(|row| *row == selected).unwrap()
        });
        test.update(cx, |window, cx| window.click(("network", row), cx));
        assert_eq!(selection(cx), both);
        for column in ["Signal", "Channel", "Name"] {
            test.update(cx, |window, cx| window.click(column, cx));
            assert_eq!(selection(cx), both, "{column}");
        }
        test.update(cx, |window, cx| window.press("cmd-f", cx));
        test.update(cx, |window, cx| window.input("wpa3", cx));
        assert_eq!(selection(cx), both);

        test.update(cx, |window, cx| window.press("cmd-r", cx));
        assert_eq!(scans(&test), 2);
        assert_eq!(selection(cx), (None, None));
    }

    /// Returns the selected row, the position of the rows, and the widths of the
    /// columns.
    fn view(test: &TestWindow, cx: &mut TestAppContext) -> (usize, Pixels, Vec<Pixels>) {
        test.update(cx, |_, _| ());
        page(test, cx, |page, cx| {
            let table = page.table.read(cx);
            let offset = table.vertical_scroll_handle.0.borrow().base_handle.offset();
            let widths = (0..).map_while(|column| table.col_width(column));
            (table.selected_row().unwrap(), offset.y, widths.collect())
        })
    }

    #[gpui_kit::test]
    fn a_scan_keeps_the_view_of_the_list(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            neighbors: demo::crowd_of_networks(200),
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Wifi, engine);
        test.update(cx, |window, cx| window.click("Name", cx));
        test.update(cx, |window, cx| window.click(("network", 3_usize), cx));
        test.update(cx, |window, cx| {
            drag_column_edge(window, 2, px(30.), cx);
        });
        test.update(cx, |window, cx| {
            let delta = ScrollDelta::Pixels(point(px(0.), px(-640.)));
            window.scroll("table-inner", delta, cx);
        });
        let before = view(&test, cx);
        assert_eq!((before.0, before.1, before.2[2]), (3, px(-640.), px(106.)));
        let first = page(&test, cx, |page, _| page.rows[0].ssid.clone());
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        assert_eq!(scans(&test), 2);
        assert_eq!(view(&test, cx), before);
        assert_eq!(page(&test, cx, |page, _| page.rows[0].ssid.clone()), first);

        // Another order moves the selected network, but not the columns.
        let selected = page(&test, cx, |page, _| page.selected.clone().unwrap());
        test.update(cx, |window, cx| window.click("Name", cx));
        let after = view(&test, cx);
        assert_eq!((after.1, &after.2), (before.1, &before.2));
        page(&test, cx, |page, _| {
            assert_eq!(page.rows[after.0], selected)
        });
    }

    #[gpui_kit::test]
    fn the_keyboard_changes_the_order(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        test.update(cx, |window, cx| {
            let header = window.find("Signal");
            assert_eq!(header.label(), Some("Sort by Signal, now descending"));
            assert_eq!(header.role(), Some(Role::Button));
            // The first column follows the table.
            window.press("tab", cx);
            assert_eq!(window.find("Name").focused(), Some(true));
            window.press("enter", cx);
        });
        test.update(cx, |window, cx| {
            let label = |window: &Window| window.find("Name").label().map(str::to_owned);
            assert_eq!(
                label(window).as_deref(),
                Some("Sort by Name, now ascending")
            );
            window.press("space", cx);
            window.render_frame(cx);
            assert_eq!(
                label(window).as_deref(),
                Some("Sort by Name, now descending")
            );
        });
    }

    #[gpui_kit::test]
    fn the_escape_key_removes_the_selection(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        for (key, row) in [("j", 0), ("j", 1), ("k", 0), ("cmd-down", 14), ("home", 0)] {
            test.update(cx, |window, cx| window.press(key, cx));
            assert_eq!(view(&test, cx).0, row, "{key}");
        }
        test.update(cx, |window, cx| window.press("escape", cx));
        assert_eq!(page(&test, cx, |page, _| page.selected.clone()), None);
    }

    #[gpui_kit::test]
    fn the_escape_key_removes_the_selection_of_a_hidden_network(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        test.update(cx, |window, cx| window.click(("network", 0_usize), cx));
        let selected = |cx: &mut TestAppContext| page(&test, cx, |page, _| page.selected.clone());
        let network = selected(cx).unwrap();
        test.update(cx, |window, cx| window.press("cmd-f", cx));
        test.update(cx, |window, cx| window.input("yuzu", cx));
        assert!(!page(&test, cx, |page, _| page.rows.contains(&network)));
        // The key removes nothing while the search field has the focus.
        test.update(cx, |window, cx| window.press("escape", cx));
        assert_eq!(selected(cx), Some(network));

        let focus = page(&test, cx, |page, cx| page.focus_handle(cx));
        test.update(cx, |window, cx| focus.focus(window, cx));
        test.update(cx, |window, cx| window.press("escape", cx));
        assert_eq!(selected(cx), None);
    }

    #[gpui_kit::test]
    fn a_selected_row_is_visible_in_a_small_window(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        cx.simulate_window_resize(test.window, size(px(960.), px(600.)));
        for (key, row) in [("end", 14_usize), ("home", 0)] {
            test.update(cx, |window, cx| window.press(key, cx));
            test.update(cx, |window, _| {
                let row = window.find(("network", row)).bounds();
                assert!(row.top() >= px(0.) && row.bottom() <= px(600.), "{row:?}");
            });
        }
    }

    #[gpui_kit::test]
    fn the_menu_of_a_row_copies_the_bssid(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        test.update(cx, |window, cx| {
            let row = window.find(("network", 1_usize));
            assert_eq!(row.role(), Some(Role::Row));
            let label = row.label().unwrap();
            assert!(label.contains(" dBm, ") && label.contains("security: "));
            window.right_click(("network", 1_usize), cx);
        });
        test.update(cx, |window, cx| {
            window.press("down", cx);
            window.press("enter", cx);
        });
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("24:5a:4c:10:20:31"));
    }

    #[gpui_kit::test]
    fn a_column_changes_the_order(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        test.update(cx, |window, cx| window.click("Name", cx));
        let first = page(&test, cx, |page, _| page.rows[0].ssid.clone());
        assert_eq!(first.as_deref(), Some("Aozora Office"));
    }

    #[gpui_kit::test]
    fn the_user_can_allow_the_names(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            access: LocationAccess::NotDetermined,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Wifi, engine);
        test.update(cx, |window, cx| window.click("allow-location", cx));
        assert!(test.calls().contains(&"location".to_owned()));
    }

    #[gpui_kit::test]
    fn a_denied_permission_leads_to_the_settings(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            access: LocationAccess::Denied,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Wifi, engine);
        test.update(cx, |window, cx| window.click("location-settings", cx));
        assert_eq!(cx.opened_url().as_deref(), Some(location::SETTINGS_URL));
    }

    #[gpui_kit::test]
    fn a_failed_scan_can_start_again(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            fails: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Wifi, engine);
        test.update(cx, |window, cx| window.click("scan-again", cx));
        assert_eq!(scans(&test), 2);
    }

    #[gpui_kit::test]
    fn the_page_explains_a_missing_radio(cx: &mut TestAppContext) {
        for state in [WifiState::Missing, WifiState::Off] {
            let mut engine = DemoEngine::default();
            engine.radio.state = state;
            let test = TestWindow::open(cx, Page::Wifi, engine);
            assert!(page(&test, cx, |page, cx| page
                .render_placeholder(cx)
                .is_some()));
            assert_eq!(page(&test, cx, |page, _| page.rows.len()), 0);
        }
    }
}
