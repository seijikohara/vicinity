//! The page with the Wi-Fi networks nearby.

mod list;
mod spectrum;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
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
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    relative,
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

use self::list::Order;
use crate::{
    actions::{
        CopyRow, LIST_CONTEXT, Refresh, SelectFirst, SelectLast, SelectNext, SelectPrevious,
        dispatch,
    },
    assets::IconName,
    format,
    model::Wifi,
    settings::Settings,
    theme::{BODY, CAPTION, TITLE, tabular},
    ui::{
        elements::{banner, caption, copy, empty, notice, reading, section},
        sidebar,
    },
};

/// The number of elements above the first row in the scrolling part.
const ELEMENTS_ABOVE_ROWS: usize = 3;

/// The number of facts about the connection in a line. The longest fact fits into
/// a column of the smallest window.
const FACT_COLUMNS: usize = 4;

/// Shows the connection, the channels, and the networks nearby.
pub struct WifiPage {
    focus: FocusHandle,
    model: Entity<Wifi>,
    search: Entity<InputState>,
    /// The band that the user selected.
    band: Option<Band>,
    order: Order,
    /// The visible rows.
    rows: Vec<WifiNetwork>,
    selected: Option<WifiNetwork>,
    is_chart_pointed_at: bool,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl Focusable for WifiPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Returns whether both values describe the same network in different scans.
fn is_same(first: &WifiNetwork, second: &WifiNetwork) -> bool {
    first.bssid == second.bssid && first.ssid == second.ssid && first.channel == second.channel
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
        let subscriptions = [
            cx.observe(&model, |this, _, cx| this.arrange(cx)),
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.arrange(cx);
                }
            }),
        ];
        Self {
            focus: cx.focus_handle(),
            model,
            search,
            band: None,
            order: Order::default(),
            rows: Vec::new(),
            selected: None,
            is_chart_pointed_at: false,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    /// Computes the rows again.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let networks = self.model.read(cx).networks();
        // The signal of the selected network changes with every scan.
        self.selected = self
            .selected
            .take()
            .and_then(|selected| networks.iter().find(|other| is_same(&selected, other)))
            .cloned();
        let query = self.search.read(cx).value();
        self.rows = list::arrange(networks, self.order, &query);
        cx.notify();
    }

    /// Returns the band of the chart. The band of the connection comes first.
    fn band(&self, cx: &App) -> Band {
        let current = self.model.read(cx).current(cx);
        self.band
            .or_else(|| Some(current?.channel?.band))
            .unwrap_or(Band::Ghz5)
    }

    /// Selects a network, and shows its band.
    fn select_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(network) = self.rows.get(index) else {
            return;
        };
        self.band = Some(network.channel.band);
        self.selected = Some(network.clone());
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn step(&mut self, distance: isize, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.rows.len().saturating_sub(1);
        let current = self
            .rows
            .iter()
            .position(|network| Some(network) == self.selected.as_ref());
        let index = match current {
            Some(index) => index.saturating_add_signed(distance).min(last),
            None if distance < 0 => last,
            None => 0,
        };
        self.reveal(index, window, cx);
    }

    /// Selects a row, and scrolls to it.
    fn reveal(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(ELEMENTS_ABOVE_ROWS + index);
        self.select_row(index, window, cx);
    }

    fn copy_address(&mut self, _: &CopyRow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bssid) = self.selected.as_ref().and_then(|network| network.bssid) {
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
            _ => return Some(reading("Looking for Wi-Fi networks", cx).into_any_element()),
        };
        Some(placeholder.into_any_element())
    }

    /// Shows what the user should know before the networks.
    fn render_banners(&self, cx: &App) -> Vec<AnyElement> {
        let model = self.model.read(cx);
        let theme = cx.theme();
        let row = |text: SharedString, button: Button| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(div().flex_1().min_w_0().child(text))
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
                    let content = row(explanation.into(), button);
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
            let content = row(text.into(), button);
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
                .child("This Mac is not connected to a Wi-Fi network.");
        };
        let title = v_flex()
            .max_w_64()
            .child(caption("Connected to", cx))
            .child(
                div()
                    .text_size(TITLE)
                    .font_semibold()
                    .truncate()
                    .child(list::name(connection.ssid.as_deref(), model.access())),
            );
        let mut facts = connection_facts(connection, model.country());
        // Empty items keep the columns of the last line below the others.
        facts.resize(
            facts.len().next_multiple_of(FACT_COLUMNS),
            Default::default(),
        );
        let facts = facts.into_iter().map(|(name, value)| {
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

    fn render_networks(&self, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.rows.len();
        if count == 0 {
            let text = if self.model.read(cx).networks().is_empty() {
                "No Wi-Fi network is nearby."
            } else {
                "No network matches the text in the search field."
            };
            return vec![caption(text, cx).p_4().into_any_element()];
        }
        let access = self.model.read(cx).access();
        let rows = self.rows.iter().enumerate();
        rows.map(|(index, network)| {
            let is_selected = self.selected.as_ref() == Some(network);
            list::render_row(network, (index, count), is_selected, access, width, cx)
                .into_any_element()
        })
        .collect()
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
fn render_advice(analysis: &BandAnalysis, cx: &App) -> Div {
    let theme = cx.theme();
    let is_good = analysis.current.is_some() && analysis.better_channel().is_none();
    let (icon, color) = if is_good {
        (IconName::CircleCheck, theme.green)
    } else {
        (IconName::Lightbulb, theme.primary)
    };
    let has_change = analysis.current.is_some() && !is_good;
    h_flex()
        .items_start()
        .gap_3()
        .p_3()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .text_size(BODY)
        .line_height(relative(1.5))
        .child(Icon::new(icon).small().mt_0p5().text_color(color))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_semibold().child(recommendation(analysis)))
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(analysis.advice.clone()),
                )
                .when(has_change, |this| {
                    this.child(
                        "To change the channel, open the settings of your router. Vicinity does \
                         not change the router.",
                    )
                }),
        )
}

impl Render for WifiPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = v_flex().size_full();
        if let Some(placeholder) = self.render_placeholder(cx) {
            return page.child(
                div()
                    .id("wifi")
                    .size_full()
                    .track_focus(&self.focus)
                    .child(placeholder),
            );
        }
        let sidebar = if Settings::get(cx).hides_sidebar {
            0.
        } else {
            f32::from(sidebar::width(window))
        };
        let width = f32::from(window.viewport_size().width) - sidebar;
        let title = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pt_4()
            .pb_1()
            .child(section("Networks nearby"))
            .child(caption(format::count(self.rows.len(), "network"), cx));
        // The children of the scrolling part must match `ELEMENTS_ABOVE_ROWS`.
        let content = v_flex()
            .id("wifi")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .key_context(LIST_CONTEXT)
            .track_focus(&self.focus)
            .role(Role::List)
            .aria_label("Networks nearby")
            .on_action(cx.listener(|this, _: &SelectNext, window, cx| this.step(1, window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPrevious, window, cx| this.step(-1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectFirst, window, cx| this.reveal(0, window, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, window, cx| {
                this.reveal(this.rows.len().saturating_sub(1), window, cx);
            }))
            .on_action(cx.listener(Self::copy_address))
            .child(self.render_channels(cx))
            .child(title)
            .child(list::render_header(self.order, width, cx))
            .children(self.render_networks(width, cx));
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

    use gpui_kit::{TestAppContext, test::TestWindowExt as _};
    use vicinity_core::{
        channel::{ChannelWidth, Regulation},
        channel_analysis::analyze,
    };

    use super::*;
    use crate::{
        demo::{self, DemoEngine},
        ui::{Page, testing::TestWindow},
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
