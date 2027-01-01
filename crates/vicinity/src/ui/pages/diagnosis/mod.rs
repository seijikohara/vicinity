//! The page with the state of the connection.

mod chart;
mod findings;
mod route;
mod speed;

use std::collections::HashMap;

use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        empty::EmptyContent,
        h_flex,
        scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    relative,
};
use jiff::Timestamp;
use vicinity_core::diagnosis::{Diagnosis, Health, Stage};
use vicinity_macos::{local_network, monitor::Snapshot};

use self::route::Station;
pub use self::route::{health_icon, problem_text};
use crate::{
    actions::{Refresh, dispatch},
    assets::IconName,
    format,
    model::{Connection, SpeedMeter},
    theme::{HEADLINE, health_color},
    ui::elements::{banner, banner_text, caption, empty, reading},
};

/// Shows the state of the connection and the causes of problems.
pub struct DiagnosisPage {
    focus: FocusHandle,
    model: Entity<Connection>,
    speed: Entity<SpeedMeter>,
    /// The part in the chart.
    selected: Stage,
    is_chart_pointed_at: bool,
    /// The conclusions that the user opened or closed, by their titles.
    open_findings: HashMap<String, bool>,
    shows_servers: bool,
    _subscriptions: [Subscription; 2],
}

impl Focusable for DiagnosisPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiagnosisPage {
    pub fn new(
        model: Entity<Connection>,
        speed: Entity<SpeedMeter>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle(),
            _subscriptions: [
                cx.observe(&model, |_, _, cx| cx.notify()),
                cx.observe(&speed, |_, _, cx| cx.notify()),
            ],
            model,
            speed,
            selected: Stage::Internet,
            is_chart_pointed_at: false,
            open_findings: HashMap::new(),
            shows_servers: false,
        }
    }

    /// Shows a part in the chart.
    fn select(&mut self, stage: Stage, cx: &mut Context<Self>) {
        self.selected = stage;
        cx.notify();
    }

    /// Explains why there are no results yet.
    fn render_empty(&self, cx: &App) -> AnyElement {
        let model = self.model.read(cx);
        let retry = |label| {
            Button::new("start")
                .primary()
                .label(label)
                .on_click(dispatch(Refresh))
        };
        if let Some(error) = model.error() {
            empty(
                IconName::CircleAlert,
                "The measurements did not start",
                Some(error.to_owned().into()),
            )
            .content(EmptyContent::new().child(retry("Try again")))
            .into_any_element()
        } else if model.is_paused() {
            empty(IconName::Pause, "The measurements are paused", None)
                .content(EmptyContent::new().child(retry("Start")))
                .into_any_element()
        } else {
            reading("Measuring your connection…").into_any_element()
        }
    }

    fn render_headline(&self, diagnosis: &Diagnosis, cx: &App) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let health = diagnosis
            .stages
            .iter()
            .map(|part| part.health)
            .max()
            .unwrap_or(Health::Unknown);
        let age = model
            .since()
            .map(|since| format::age(since, Timestamp::now()))
            .map(|age| match age.as_str() {
                "now" => "Since a moment ago".to_owned(),
                _ => format!("For {age}"),
            });
        let paused = model
            .is_paused()
            .then(|| model.latest())
            .flatten()
            .map(|time| format!("Paused at {}", format::clock(time)));
        h_flex()
            .items_start()
            .gap_3()
            .child(
                Icon::new(health_icon(health))
                    .size(HEADLINE)
                    .mt_1()
                    .text_color(health_color(health, cx)),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .id("headline")
                            .test_support()
                            .role(Role::Heading)
                            .aria_label(diagnosis.headline.clone())
                            .text_size(HEADLINE)
                            .line_height(relative(1.3))
                            .font_semibold()
                            .child(diagnosis.headline.clone()),
                    )
                    .children(paused.or(age).map(|text| caption(text, cx))),
            )
    }

    fn render_results(
        &self,
        snapshot: &Snapshot,
        stations: &[Station],
        cx: &mut Context<Self>,
    ) -> Div {
        // The selected part can disappear with a change of the network.
        let selected = stations
            .iter()
            .map(|station| station.stage)
            .find(|stage| *stage == self.selected)
            .unwrap_or(Stage::Internet);
        let is_connected = snapshot.measurements.is_connected;
        let (chart, now) = {
            let model = self.model.read(cx);
            let series = model.history().series(selected).cloned();
            (series, model.latest().unwrap_or_else(Timestamp::now))
        };
        let periods = self.speed.read(cx).record().periods(now);
        v_flex()
            .gap_6()
            .p_6()
            .child(
                v_flex()
                    .gap_2()
                    .child(self.render_headline(&snapshot.diagnosis, cx))
                    .children(speed::render_effect(self.speed.read(cx), now)),
            )
            .when(is_connected, |this| {
                this.child(route::render(stations, selected, cx))
                    .child(chart::render(
                        selected,
                        chart.as_ref(),
                        &periods,
                        now,
                        self.is_chart_pointed_at,
                        cx,
                    ))
            })
            .child(findings::render(self, &snapshot.diagnosis, cx))
            .children(is_connected.then(|| speed::render(self, cx)))
            .children(findings::render_servers(self, &snapshot.measurements, cx))
    }
}

/// Explains the missing permission for the local network.
fn render_permission(snapshot: &Snapshot, cx: &App) -> Option<Div> {
    let explanation = snapshot.measurements.local_network.explanation()?;
    let content = h_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(banner_text(explanation))
        .child(
            Button::new("local-network-settings")
                .outline()
                .small()
                .label("Open System Settings")
                .on_click(|_, _, cx| cx.open_url(local_network::SETTINGS_URL)),
        );
    Some(banner(
        IconName::TriangleAlert,
        cx.theme().yellow,
        content,
        cx,
    ))
}

impl Render for DiagnosisPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = v_flex()
            .id("diagnosis")
            .track_focus(&self.focus)
            .size_full();
        let Some(snapshot) = self.model.read(cx).snapshot().cloned() else {
            let empty = self.render_empty(cx);
            if !self.speed.read(cx).is_running() {
                return page.child(empty);
            }
            // The user must be able to stop the test at any time.
            return page
                .child(div().flex_1().min_h_0().child(empty))
                .child(speed::render(self, cx).flex_none().p_6());
        };
        let stations = route::stations(&snapshot.diagnosis, &snapshot.measurements);
        page.children(render_permission(&snapshot, cx)).child(
            div()
                .id("diagnosis-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(self.render_results(&snapshot, &stations, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    use gpui_kit::{TestAppContext, test::TestWindowExt as _};
    use vicinity_core::network::NetworkConfiguration;

    use super::*;
    use crate::{
        demo::{self, DemoEngine, Story},
        ui::{
            Page,
            testing::{DISCLOSURE, TestWindow},
        },
    };

    fn open(cx: &mut TestAppContext, story: Story) -> TestWindow {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        test.measure(cx, story);
        test
    }

    #[gpui_kit::test]
    fn a_click_or_a_key_selects_a_part(cx: &mut TestAppContext) {
        let test = open(cx, Story::Good);
        test.update(cx, |window, cx| {
            assert_eq!(window.find("Internet").role(), Some(Role::Tab));
            window.click("Router", cx);
            assert_eq!(window.find("Router").selected(), Some(true));
            assert_eq!(window.find("Internet").selected(), Some(false));
            window.press("tab", cx);
            window.press("enter", cx);
            assert_eq!(window.find("Name lookup").selected(), Some(true));
        });
    }

    #[gpui_kit::test]
    fn only_the_first_finding_is_open(cx: &mut TestAppContext) {
        let test = open(cx, Story::ProviderLoss);
        let title = test.update(cx, |_, cx| {
            let connection = test.shell.read(cx).connection().read(cx);
            connection.diagnosis().unwrap().findings[0].title.clone()
        });
        test.update(cx, |window, cx| {
            let title = gpui_kit::SharedString::from(title);
            let is_open = |window: &mut Window, id: &gpui_kit::SharedString| {
                window.within(id.clone()).find(DISCLOSURE).expanded()
            };
            assert_eq!(is_open(window, &title), Some(true));
            window.within(title.clone()).click(DISCLOSURE, cx);
            assert_eq!(is_open(window, &title), Some(false));
            // The keyboard also opens and closes the part.
            for (key, expected) in [("enter", true), ("space", false)] {
                window.press(key, cx);
                assert_eq!(is_open(window, &title), Some(expected), "{key}");
            }
            window.within("servers").click(DISCLOSURE, cx);
            assert_eq!(is_open(window, &"servers".into()), Some(true));
        });
    }

    #[gpui_kit::test]
    fn the_report_goes_to_the_clipboard(cx: &mut TestAppContext) {
        let test = open(cx, Story::ProviderLoss);
        test.update(cx, |window, cx| window.click("copy-report", cx));
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(text.contains("- Provider: "));
        assert!(!text.contains("Hinoki"));
    }

    fn speed<R>(
        test: &TestWindow,
        cx: &mut TestAppContext,
        read: impl FnOnce(&SpeedMeter) -> R,
    ) -> R {
        cx.update(|cx| read(test.shell.read(cx).speed().read(cx)))
    }

    fn count(test: &TestWindow, call: &str) -> usize {
        test.calls().iter().filter(|other| *other == call).count()
    }

    type Network = Arc<Mutex<NetworkConfiguration>>;

    /// Moves this Mac to another network. The measurements do not tell it.
    fn change(network: &Network) {
        *network.lock().unwrap() = demo::configuration_of(demo::office_interface());
    }

    /// Returns the reason that the page shows after a change of the network.
    fn shown_error(test: &TestWindow, cx: &mut TestAppContext) -> String {
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-error").is_some());
        });
        speed(test, cx, |speed| speed.error().unwrap().to_owned())
    }

    const START: &str = "test the speed";
    const END: &str = "end of the speed test";

    /// Opens the page with a test that does not end by itself.
    fn open_with_long_test(cx: &mut TestAppContext) -> TestWindow {
        open_with_network(cx, &DemoEngine::default().configuration)
    }

    /// Works like [`open_with_long_test`] in a network that the test can change.
    fn open_with_network(cx: &mut TestAppContext, network: &Network) -> TestWindow {
        let engine = DemoEngine {
            speed: None,
            configuration: network.clone(),
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Diagnosis, engine);
        test.measure(cx, Story::Good);
        assert_eq!(count(&test, START), 0);
        test.update(cx, |window, cx| window.click("speed-test", cx));
        assert_eq!((count(&test, START), count(&test, END)), (1, 0));
        test
    }

    #[gpui_kit::test]
    fn a_speed_test_runs_only_after_a_click(cx: &mut TestAppContext) {
        let test = open(cx, Story::Good);
        assert_eq!(count(&test, START), 0);
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-explanation").is_some());
            assert!(window.try_find("speed-effect").is_none());
        });
        test.update(cx, |window, cx| window.click("speed-test", cx));
        assert_eq!((count(&test, START), count(&test, END)), (1, 1));
        let explanation = speed(&test, cx, |speed| {
            speed.record().result.clone().unwrap().explanation
        });
        assert!(explanation.contains("4K"), "{explanation}");
        test.measure(cx, Story::Good);
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-result").is_some());
            // The latest results contain the test.
            assert!(window.try_find("speed-effect").is_some());
        });
        test.update(cx, |window, cx| window.click("copy-report", cx));
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(text.contains("- Download: 287 Mbit/s"), "{text}");
    }

    #[gpui_kit::test]
    fn the_user_stops_a_speed_test(cx: &mut TestAppContext) {
        let test = open_with_long_test(cx);
        assert!(speed(&test, cx, SpeedMeter::is_running));
        test.measure(cx, Story::Good);
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-effect").is_some());
        });
        test.update(cx, |window, cx| window.click("speed-test", cx));
        assert_eq!((count(&test, START), count(&test, END)), (1, 1));
        assert!(speed(&test, cx, |speed| {
            !speed.is_running() && speed.record().result.is_none() && speed.error().is_none()
        }));
    }

    #[gpui_kit::test]
    fn a_closed_window_ends_the_speed_test(cx: &mut TestAppContext) {
        let test = open_with_long_test(cx);
        let calls = test.calls.clone();
        test.update(cx, |window, cx| window.press("cmd-w", cx));
        drop(test);
        cx.update(|_| {});
        assert_eq!(calls.lock().unwrap().last().unwrap(), END);
    }

    #[gpui_kit::test]
    fn the_end_of_the_app_ends_the_speed_test(cx: &mut TestAppContext) {
        let test = open_with_long_test(cx);
        cx.quit();
        assert_eq!(count(&test, END), 1);
    }

    #[gpui_kit::test]
    fn another_network_ends_the_speed_test(cx: &mut TestAppContext) {
        let test = open_with_long_test(cx);
        test.measure(cx, Story::Office);
        assert_eq!(count(&test, END), 1);
        assert!(speed(&test, cx, |speed| speed
            .error()
            .unwrap()
            .contains("changed")));
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-effect").is_none());
        });
    }

    #[gpui_kit::test]
    fn a_speed_test_does_not_start_in_another_network(cx: &mut TestAppContext) {
        let engine = DemoEngine::default();
        let network = engine.configuration.clone();
        let test = TestWindow::open(cx, Page::Diagnosis, engine);
        test.measure(cx, Story::Good);
        test.update(cx, |window, cx| window.press("shift-cmd-p", cx));
        change(&network);
        test.update(cx, |window, cx| window.click("speed-test", cx));
        assert_eq!(count(&test, START), 0);
        assert!(!speed(&test, cx, SpeedMeter::is_running));
        let error = shown_error(&test, cx);
        assert!(error.contains("Resume the measurements"), "{error}");

        // The results of the current network permit a test.
        test.update(cx, |window, cx| window.press("shift-cmd-p", cx));
        test.measure(cx, Story::Office);
        *network.lock().unwrap() = demo::snapshots(Story::Office)
            .pop()
            .unwrap()
            .1
            .configuration;
        test.update(cx, |window, cx| window.click("speed-test", cx));
        assert_eq!(count(&test, START), 1);
        assert!(speed(&test, cx, |speed| speed.error().is_none()));
    }

    #[gpui_kit::test]
    fn another_network_ends_the_speed_test_during_a_pause(cx: &mut TestAppContext) {
        let network = DemoEngine::default().configuration;
        let test = open_with_network(cx, &network);
        test.update(cx, |window, cx| window.press("shift-cmd-p", cx));
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert!(speed(&test, cx, SpeedMeter::is_running));
        change(&network);
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert_eq!(count(&test, END), 1);
        assert!(!speed(&test, cx, SpeedMeter::is_running));
        let error = shown_error(&test, cx);
        assert!(error.contains("changed during the speed test"), "{error}");
        assert!(error.contains("Resume the measurements"), "{error}");
    }

    #[gpui_kit::test]
    fn the_user_stops_a_speed_test_before_the_first_result(cx: &mut TestAppContext) {
        let test = open_with_long_test(cx);
        // The measurements start from the beginning.
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        cx.update(|cx| {
            let connection = test.shell.read(cx).connection().read(cx);
            assert!(connection.snapshot().is_none());
        });
        assert!(speed(&test, cx, SpeedMeter::is_running));
        test.update(cx, |window, cx| window.click("speed-test", cx));
        assert_eq!((count(&test, START), count(&test, END)), (1, 1));
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-test").is_none());
        });
    }

    #[gpui_kit::test]
    fn a_failed_speed_test_shows_the_reason(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            fails: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Diagnosis, engine);
        test.measure(cx, Story::Good);
        test.update(cx, |window, cx| window.click("speed-test", cx));
        test.update(cx, |window, _| {
            assert!(window.try_find("speed-error").is_some());
            assert!(window.try_find("speed-result").is_none());
        });
    }

    #[gpui_kit::test]
    fn the_measurements_pause_and_continue(cx: &mut TestAppContext) {
        let test = open(cx, Story::Good);
        let is_paused = |cx: &mut TestAppContext| {
            cx.update(|cx| test.shell.read(cx).connection().read(cx).is_paused())
        };
        test.update(cx, |window, cx| window.press("shift-cmd-p", cx));
        assert!(is_paused(cx));
        test.update(cx, |window, cx| window.click("pause", cx));
        assert!(!is_paused(cx));
        assert_eq!(test.calls().len(), 2);
    }

    #[gpui_kit::test]
    fn a_failed_start_has_a_second_try(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            fails: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Diagnosis, engine);
        test.update(cx, |window, cx| window.click("start", cx));
        assert_eq!(test.calls().len(), 2);
    }

    #[gpui_kit::test]
    fn a_missing_permission_has_a_link_to_the_settings(cx: &mut TestAppContext) {
        let test = open(cx, Story::Denied);
        test.update(cx, |window, cx| window.click("local-network-settings", cx));
        assert_eq!(
            cx.opened_url().as_deref(),
            Some(local_network::SETTINGS_URL)
        );
    }

    #[gpui_kit::test]
    fn no_state_breaks_the_page(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        for story in [Story::Offline, Story::Office, Story::RouterDown] {
            test.measure(cx, story);
            test.update(cx, |window, cx| {
                window.render_frame(cx);
                assert!(window.try_find("headline").is_some());
            });
        }
    }
}
