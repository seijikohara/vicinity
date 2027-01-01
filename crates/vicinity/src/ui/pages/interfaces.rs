//! The page with the network interfaces of this Mac.

use std::collections::HashMap;

use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Rems, Render, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        alert::Alert,
        button::{Button, ButtonVariants as _},
        empty::EmptyContent,
        h_flex,
        scroll::Scrollbar,
        tag::Tag,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    rems,
};
use vicinity_core::{
    interfaces::{InterfaceDetails, InterfaceState},
    network::InterfaceKind,
};

use crate::{
    actions::{Refresh, dispatch},
    assets::IconName,
    format,
    model::{Fact, Interfaces},
    theme::{BODY, CAPTION, tabular},
    ui::elements::{
        badge, caption, copy, disclosure, empty, facts, notice, quiet_icon, reading, section,
    },
};

/// The narrowest column that shows a complete IPv6 address with its kind. The
/// width follows the size of the text, and is 432 pixels with the default size.
const COLUMN_WIDTH: Rems = rems(27.);
/// The badge of the interface that carries the traffic to the Internet.
const MAIN_CONNECTION: &str = "Main connection";
const COPY_DETAILS: &str = "Copy details";

/// Shows the state and the values of each interface.
pub struct InterfacesPage {
    focus: FocusHandle,
    model: Entity<Interfaces>,
    /// The interfaces that the user opened or closed. The others are open while
    /// they are in use.
    open: HashMap<String, bool>,
    scroll: ScrollHandle,
    _model_changes: Subscription,
}

impl Focusable for InterfacesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

const fn kind_icon(kind: InterfaceKind) -> IconName {
    match kind {
        InterfaceKind::WiFi => IconName::Wifi,
        InterfaceKind::Ethernet => IconName::Cable,
        InterfaceKind::Vpn => IconName::Lock,
        InterfaceKind::Loopback => IconName::Laptop,
        InterfaceKind::Other => IconName::Network,
    }
}

/// Names the private content of the copied text.
fn privacy_notice(details: &InterfaceDetails) -> Option<String> {
    let interface = &details.interface;
    let has_address = !interface.ipv4.is_empty() || !interface.ipv6.is_empty();
    let has_router = interface.router.is_some() || interface.ipv6_router.is_some();
    let servers = match (has_router, !interface.dns_servers.is_empty()) {
        (true, true) => Some("the addresses of your router and name servers"),
        (true, false) => Some("the address of your router"),
        (false, true) => Some("the addresses of your name servers"),
        (false, false) => None,
    };
    let content: Vec<_> = [
        has_address.then_some("your IP addresses"),
        interface.mac.map(|_| "your hardware address (MAC)"),
        servers,
        // A search domain often contains the name of a company.
        (!details.search_domains.is_empty()).then_some("your search domains"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let content = match &content[..] {
        [] => return None,
        [only] => (*only).to_owned(),
        [first, second] => format!("{first} and {second}"),
        [others @ .., last] => format!("{}, and {last}", others.join(", ")),
    };
    Some(format!(
        "The text contains {content}. Remove the private values before you publish the text."
    ))
}

impl InterfacesPage {
    pub fn new(model: Entity<Interfaces>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            _model_changes: cx.observe(&model, |_, _, cx| cx.notify()),
            model,
            open: HashMap::new(),
            scroll: ScrollHandle::new(),
        }
    }

    fn is_open(&self, details: &InterfaceDetails) -> bool {
        let choice = self.open.get(&details.interface.name);
        choice.copied().unwrap_or_else(|| details.is_in_use())
    }

    fn copy_details(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // The interface can disappear before the click.
        let Some(details) = model.interface(name) else {
            return;
        };
        let (text, title) = (model.text(details), details.title());
        copy(text, "Copied the details", title, window, cx);
    }

    fn render_group(
        &self,
        title: &'static str,
        group: &[&InterfaceDetails],
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if group.is_empty() {
            return None;
        }
        let rows: Vec<_> = group
            .iter()
            .map(|details| self.render_interface(details, cx))
            .collect();
        Some(
            v_flex()
                .id(title)
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(section(title))
                        .child(caption(format::digits(group.len()), cx).font_features(tabular())),
                )
                .children(rows),
        )
    }

    fn render_interface(
        &self,
        details: &InterfaceDetails,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let is_default = model.is_default(details);
        let problems = model.problems(details);
        let is_open = self.is_open(details);
        let theme = cx.theme();
        let name = details.interface.name.clone();
        let title = details.title();
        let state = details.state.name();
        let color = if details.state == InterfaceState::Connected {
            theme.green
        } else {
            theme.muted_foreground
        };
        let label: Vec<_> = [
            Some(&*title),
            is_default.then_some(MAIN_CONNECTION),
            Some(state),
            (!problems.is_empty()).then_some("with a problem"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let label = label.join(", ");
        let header = h_flex()
            .w_full()
            .gap_2()
            .child(quiet_icon(kind_icon(details.interface.kind), cx))
            .child(div().min_w_0().truncate().child(title))
            .when(is_default, |this| {
                this.child(badge(MAIN_CONNECTION, Tag::primary()))
            })
            .when(!problems.is_empty(), |this| {
                this.child(
                    Icon::new(IconName::TriangleAlert)
                        .small()
                        .text_color(theme.yellow),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .text_size(CAPTION)
                    .text_color(color)
                    .child(state),
            );
        let id = SharedString::from(format!("interface-{name}"));
        let page = cx.entity();
        let content = self.render_details(details, &problems, cx);
        disclosure(
            id,
            label,
            header,
            content,
            is_open,
            move |is_open, _, cx| {
                page.update(cx, |page, cx| {
                    page.open.insert(name.clone(), is_open);
                    cx.notify();
                });
            },
        )
    }

    fn render_details(
        &self,
        details: &InterfaceDetails,
        problems: &[String],
        cx: &mut Context<Self>,
    ) -> Div {
        let facts = self.model.read(cx).facts(details);
        let name = details.interface.name.clone();
        let problems = problems.iter().enumerate().map(|(index, problem)| {
            Alert::warning(("problem", index), problem.clone())
                .small()
                .icon(IconName::TriangleAlert)
                .text_size(BODY)
        });
        let columns = [("network", &facts.network), ("link", &facts.link)]
            .into_iter()
            .filter(|(_, facts)| !facts.is_empty())
            .map(|(group, facts)| {
                let id = format!("{name}-{group}");
                v_flex()
                    .id(group)
                    .flex_1()
                    .min_w(COLUMN_WIDTH)
                    .child(render_facts(&id, facts, cx))
            });
        let button = Button::new(SharedString::from(format!("copy-{name}")))
            .outline()
            .small()
            .icon(IconName::Copy)
            .label(COPY_DETAILS)
            .accessibility_label(format!("{COPY_DETAILS}: {}", details.title()))
            .on_click({
                let name = name.clone();
                cx.listener(move |this, _, window, cx| this.copy_details(&name, window, cx))
            });
        v_flex()
            .gap_3()
            .children(problems)
            .child(
                h_flex()
                    .items_start()
                    .flex_wrap()
                    .gap_x_6()
                    .gap_y_0p5()
                    .children(columns),
            )
            .child(
                h_flex().gap_3().child(button.flex_none()).children(
                    privacy_notice(details).map(|text| caption(text, cx).flex_1().min_w_0()),
                ),
            )
    }

    /// Shows the reason if macOS did not return the interfaces.
    fn render_error(&self, cx: &App) -> Option<AnyElement> {
        let error = self.model.read(cx).error()?;
        let text = format!("{error}. The page shows the previous values.");
        Some(notice(
            Alert::error("interfaces-error", text),
            IconName::CircleAlert,
        ))
    }
}

/// Shows the values of a group. A click on a value copies the value.
fn render_facts(group: &str, values: &[Fact], cx: &App) -> Stateful<Div> {
    let mut previous = "";
    let mut rows = Vec::with_capacity(values.len());
    for (index, item) in values.iter().enumerate() {
        // The name appears only once for several values.
        let name = if item.name == previous { "" } else { item.name };
        previous = item.name;
        let id = SharedString::from(format!("{group}-{index}"));
        rows.push((name, render_value(id, item, cx)));
    }
    facts(rows)
}

fn render_value(id: SharedString, fact: &Fact, cx: &App) -> impl IntoElement + use<> {
    let copied = fact.copied.clone();
    let value = Button::new(id)
        .ghost()
        .xsmall()
        .flex_shrink_1()
        .min_w_0()
        .accessibility_label(format!("Copy {} {}", fact.name, fact.value))
        .tooltip(format!("Copy {}", fact.value))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(BODY)
                .child(fact.value.clone()),
        )
        .on_click(move |_, window, cx| {
            copy(
                copied.clone(),
                "Copied the value",
                copied.clone(),
                window,
                cx,
            );
        });
    h_flex()
        .min_w_0()
        .gap_1()
        .child(value)
        .children(fact.note.clone().map(|note| caption(note, cx).flex_none()))
}

impl Render for InterfacesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = v_flex()
            .id("interfaces")
            .size_full()
            .track_focus(&self.focus);
        let model = self.model.read(cx);
        let Some(interfaces) = model.reading().map(|reading| reading.interfaces.clone()) else {
            return page.child(match model.error() {
                Some(error) => empty(
                    IconName::CircleAlert,
                    "Vicinity cannot read the interfaces",
                    Some(format!("{error}.").into()),
                )
                .content(
                    EmptyContent::new().child(
                        Button::new("read-again")
                            .primary()
                            .label("Try again")
                            .on_click(dispatch(Refresh)),
                    ),
                )
                .into_any_element(),
                None => reading("Reading the interfaces").into_any_element(),
            });
        };
        let (used, unused): (Vec<_>, Vec<_>) =
            interfaces.iter().partition(|details| details.is_in_use());
        let content = v_flex()
            .id("interfaces-content")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap_5()
            .p_4()
            .children(self.render_group("In use", &used, cx))
            .children(self.render_group("Not in use", &unused, cx));
        page.children(self.render_error(cx)).child(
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
    use std::time::{Duration, Instant};

    use gpui_kit::{TestAppContext, WindowVisibility, px, size, test::TestWindowExt as _};
    use vicinity_core::interfaces::InterfaceReading;

    use super::*;
    use crate::{
        demo::{self, DemoEngine},
        settings::{Settings, TEXT_SIZES},
        ui::{
            Page,
            testing::{DISCLOSURE, TestWindow},
        },
    };

    fn readings(test: &TestWindow) -> usize {
        let calls = test.calls();
        let is_reading = |call: &&String| *call == "read the interfaces";
        calls.iter().filter(is_reading).count()
    }

    fn wait(cx: &mut TestAppContext, seconds: u64) {
        cx.executor().advance_clock(Duration::from_secs(seconds));
        cx.run_until_parked();
    }

    fn clipboard(cx: &mut TestAppContext) -> String {
        let item = cx.read_from_clipboard();
        item.and_then(|item| item.text()).unwrap()
    }

    /// Returns the value of a fact with its note, such as the speed.
    fn fact(test: &TestWindow, cx: &mut TestAppContext, interface: &str, name: &str) -> Fact {
        cx.update(|cx| {
            let model = test.shell.read(cx).interfaces().read(cx);
            let facts = model.facts(model.interface(interface).unwrap());
            let mut facts = facts.network.into_iter().chain(facts.link);
            facts.find(|fact| fact.name == name).unwrap()
        })
    }

    #[gpui_kit::test]
    fn the_page_reads_only_while_it_is_visible(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        assert_eq!(readings(&test), 0);
        test.update(cx, |window, cx| window.press("cmd-4", cx));
        assert_eq!(readings(&test), 1);
        wait(cx, 2);
        assert_eq!(readings(&test), 2);
        test.update(cx, |window, cx| window.press("cmd-1", cx));
        wait(cx, 20);
        assert_eq!(readings(&test), 2);
    }

    #[gpui_kit::test]
    fn the_page_does_not_read_in_a_hidden_window(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        wait(cx, 2);
        assert_eq!(readings(&test), 2);
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Hidden);
        wait(cx, 60);
        assert_eq!(readings(&test), 2);
        // The first reading follows immediately.
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Visible);
        cx.run_until_parked();
        assert_eq!(readings(&test), 3);
        wait(cx, 2);
        assert_eq!(readings(&test), 4);
    }

    #[gpui_kit::test]
    fn a_visible_window_does_not_read_for_another_page(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Hidden);
        test.update(cx, |window, cx| window.press("cmd-1", cx));
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Visible);
        wait(cx, 20);
        assert_eq!(readings(&test), 1);
        // The page can also change while nobody sees the window.
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Hidden);
        test.update(cx, |window, cx| window.press("cmd-4", cx));
        wait(cx, 20);
        assert_eq!(readings(&test), 1);
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Visible);
        cx.run_until_parked();
        assert_eq!(readings(&test), 2);
    }

    #[gpui_kit::test]
    fn the_speed_does_not_include_the_time_in_a_hidden_window(cx: &mut TestAppContext) {
        /// Moves 1 GB between the second and the third reading, while the window
        /// is hidden for one hour.
        fn with_pause(start: Instant, round: u32) -> InterfaceReading {
            let mut reading = demo::interface_reading(start, round);
            if round > 1 {
                reading.at += Duration::from_hours(1);
                for details in &mut reading.interfaces {
                    if let Some(traffic) = &mut details.traffic {
                        traffic.received += 1_000_000_000;
                    }
                }
            }
            reading
        }
        let engine = DemoEngine {
            interfaces: with_pause,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Interfaces, engine);
        wait(cx, 2);
        let speed = Some("9.2 Mbit/s");
        assert_eq!(fact(&test, cx, "en0", "Received").note.as_deref(), speed);
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Hidden);
        cx.simulate_window_visibility_change(test.window, WindowVisibility::Visible);
        cx.run_until_parked();
        assert_eq!(readings(&test), 3);
        assert_eq!(fact(&test, cx, "en0", "Received").note, None);
        wait(cx, 2);
        assert_eq!(fact(&test, cx, "en0", "Received").note.as_deref(), speed);
    }

    #[gpui_kit::test]
    fn the_speed_needs_two_readings_after_each_visit(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        assert_eq!(fact(&test, cx, "en0", "Received").note, None);
        wait(cx, 2);
        let received = fact(&test, cx, "en0", "Received");
        assert_eq!(received.value, "48.2 GB");
        assert_eq!(received.note.as_deref(), Some("9.2 Mbit/s"));
        test.update(cx, |window, cx| window.press("cmd-1", cx));
        test.update(cx, |window, cx| window.press("cmd-4", cx));
        assert_eq!(fact(&test, cx, "en0", "Received").note, None);
    }

    #[gpui_kit::test]
    fn another_interface_with_the_same_name_has_no_speed(cx: &mut TestAppContext) {
        /// Replaces the adapter `en7` by another one with larger counters.
        fn replaced(start: Instant, round: u32) -> InterfaceReading {
            let mut reading = demo::interface_reading(start, round);
            for details in &mut reading.interfaces {
                if details.interface.name == "en7" && round > 0 {
                    details.interface.index += 1;
                    if let Some(traffic) = &mut details.traffic {
                        traffic.received = 1 << 40;
                    }
                }
            }
            reading
        }
        let engine = DemoEngine {
            interfaces: replaced,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Interfaces, engine);
        wait(cx, 2);
        assert_eq!(fact(&test, cx, "en7", "Received").note, None);
        assert!(fact(&test, cx, "en0", "Received").note.is_some());
        wait(cx, 2);
        let speed = fact(&test, cx, "en7", "Received").note;
        assert_eq!(speed.as_deref(), Some("0 kbit/s"));
    }

    #[gpui_kit::test]
    fn an_interface_without_a_connection_is_closed(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        test.update(cx, |window, _| {
            assert!(window.try_find("copy-en0").is_some());
            assert!(window.try_find("copy-en1").is_none());
        });
        test.update(cx, |window, cx| {
            window.within("interface-en1").click(DISCLOSURE, cx);
        });
        test.update(cx, |window, cx| {
            window.within("interface-en0").click(DISCLOSURE, cx);
        });
        // The choice stays after the next reading.
        wait(cx, 2);
        test.update(cx, |window, _| {
            assert!(window.try_find("copy-en0").is_none());
            assert!(window.try_find("copy-en1").is_some());
        });
    }

    #[gpui_kit::test]
    fn a_click_copies_a_value(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        test.update(cx, |window, cx| window.click("en0-network-0", cx));
        assert_eq!(clipboard(cx), "192.168.4.23");
        test.update(cx, |window, cx| window.click("en0-link-0", cx));
        assert_eq!(clipboard(cx), "3c:22:fb:01:02:03");
    }

    #[gpui_kit::test]
    fn an_address_is_complete_with_every_text_size(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        let values: Vec<_> = cx.update(|cx| {
            let model = test.shell.read(cx).interfaces().read(cx);
            let facts = model.facts(model.interface("en0").unwrap()).network;
            facts.into_iter().map(|fact| fact.value).collect()
        });
        assert!(values.contains(&"2001:db8:4:0:5c1d:7e02:93ab:41f6/64".to_owned()));
        for text_size in TEXT_SIZES {
            cx.update(|cx| Settings::update(cx, |settings| settings.text_size = text_size));
            let mut widths = |window_size| {
                cx.simulate_window_resize(test.window, window_size);
                test.update(cx, |_, _| ());
                test.update(cx, |window, _| {
                    let widths = values.iter().enumerate().map(|(index, value)| {
                        let id = SharedString::from(format!("en0-network-{index}"));
                        (value.clone(), window.find(id).bounds().size.width)
                    });
                    widths.collect::<Vec<_>>()
                })
            };
            // The widest window has space for every value.
            let complete = widths(size(px(4_000.), px(2_000.)));
            let visible = widths(size(px(1_280.), px(800.)));
            assert_eq!(visible, complete, "text size {text_size}");
        }
    }

    #[gpui_kit::test]
    fn the_tooltip_shows_the_complete_value(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        let address = fact(&test, cx, "en0", "IPv6").value;
        test.update(cx, |window, _| {
            // GPUI Kit reads the tooltip to a screen reader as the description.
            let button = window.find("en0-network-1");
            assert_eq!(button.description(), Some(&*format!("Copy {address}")));
        });
    }

    #[gpui_kit::test]
    fn a_button_copies_all_values_of_an_interface(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        wait(cx, 2);
        test.update(cx, |window, cx| window.click("copy-en0", cx));
        let text = clipboard(cx);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[0], "Wi-Fi (en0)");
        for line in [
            "State: Connected, main connection",
            "IPv4: 192.168.4.23/24, Private",
            "IPv6: 2001:db8:4:0:5c1d:7e02:93ab:41f6/64, Temporary",
            "Router: 192.168.4.1",
            "Name server: 2001:db8:4::1",
            "Search domain: home.example",
            "MAC: 3c:22:fb:01:02:03",
            "Link speed: 864 Mbit/s",
            "MTU: 1,500 bytes",
            "Received: 48.2 GB, 9.2 Mbit/s",
            "Errors: None",
        ] {
            assert!(lines.contains(&line), "{line} is not in {text}");
        }
        assert!(text.contains("DHCP lease: Until "), "{text}");
    }

    #[gpui_kit::test]
    fn a_problem_has_an_explanation(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            interfaces: demo::problem_reading,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Interfaces, engine);
        (0..3).for_each(|_| wait(cx, 2));
        test.update(cx, |window, cx| window.click("copy-en7", cx));
        let text = clipboard(cx);
        assert!(
            text.contains("Problem: The number of errors keeps rising"),
            "{text}"
        );
        assert!(text.contains("has the same range 192.168.4.0/24"), "{text}");
        assert!(text.contains("Errors: 1,225 received, 3 sent"), "{text}");
    }

    #[gpui_kit::test]
    fn a_failed_reading_can_start_again(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            fails: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Interfaces, engine);
        test.update(cx, |window, cx| window.click("read-again", cx));
        assert_eq!(readings(&test), 2);
    }

    #[test]
    fn the_notice_names_the_private_content() {
        let reading = demo::interface_reading(Instant::now(), 0);
        let notice = |name: &str| {
            let mut interfaces = reading.interfaces.iter();
            let details = interfaces.find(|details| details.interface.name == name);
            privacy_notice(details.unwrap()).unwrap_or_default()
        };
        assert_eq!(
            notice("en0"),
            "The text contains your IP addresses, your hardware address (MAC), the addresses of \
             your router and name servers, and your search domains. Remove the private values \
             before you publish the text."
        );
        assert_eq!(
            notice("en1"),
            "The text contains your hardware address (MAC). Remove the private values before you \
             publish the text."
        );
        assert!(notice("utun4").starts_with("The text contains your IP addresses. "));

        let mut details = reading.interfaces[0].clone();
        details.interface.router = None;
        details.interface.ipv6_router = None;
        details.search_domains.clear();
        let text = privacy_notice(&details).unwrap();
        assert!(
            text.contains(" (MAC), and the addresses of your name servers."),
            "{text}"
        );
        details.interface.mac = None;
        let text = privacy_notice(&details).unwrap();
        assert!(
            text.contains(" your IP addresses and the addresses of your name servers."),
            "{text}"
        );
        details.interface.ipv4.clear();
        details.interface.ipv6.clear();
        details.interface.dns_servers.clear();
        assert_eq!(privacy_notice(&details), None);
    }
}
