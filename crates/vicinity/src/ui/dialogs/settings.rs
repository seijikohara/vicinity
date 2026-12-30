//! The dialog with the settings.

use std::net::IpAddr;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, TestSupportExt as _,
    Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        dialog::{DialogEntrance, DialogFooter},
        h_flex,
        input::{Input, InputEvent, InputState},
        switch::Switch,
        tab::{Tab, TabBar},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};

use crate::{
    assets::IconName,
    model::Devices,
    settings::{Pace, Settings, Values, parse_targets},
    theme::{BODY, CAPTION, tabular},
    ui::elements::caption,
};

const WIDTH: f32 = 560.;

/// Shows the settings.
pub fn open(devices: &Entity<Devices>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| SettingsView::new(devices.clone(), window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        let content = view.clone();
        let done = view.clone();
        let confirmed = view.clone();
        dialog
            .title("Settings")
            .w(px(WIDTH))
            .entrance(DialogEntrance::FadeSlide)
            .child(content)
            // The Enter key confirms the dialog.
            .on_ok(move |_, _, cx| confirmed.update(cx, SettingsView::apply_targets))
            .footer(
                DialogFooter::new().child(
                    Button::new("done")
                        .primary()
                        .small()
                        .label("Done")
                        .on_click(move |_, window, cx| {
                            if done.update(cx, SettingsView::apply_targets) {
                                window.close_dialog(cx);
                            }
                        }),
                ),
            )
    });
}

/// Every change has an immediate effect, except for the text of the servers.
/// The text can be incomplete while the user types.
struct SettingsView {
    devices: Entity<Devices>,
    targets: Entity<InputState>,
    /// Why the text of the servers is not valid.
    problem: Option<String>,
    _subscriptions: [Subscription; 3],
}

/// Returns the text for the field with the servers.
fn text_of(targets: &[IpAddr]) -> String {
    let targets: Vec<_> = targets.iter().map(ToString::to_string).collect();
    targets.join(", ")
}

impl SettingsView {
    fn new(devices: Entity<Devices>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = text_of(&Settings::get(cx).targets);
        let targets = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1.1.1.1, 8.8.8.8")
                .default_value(text)
        });
        let subscriptions = [
            cx.subscribe(&targets, |this, _, event, cx| match event {
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                InputEvent::Blur => {
                    this.apply_targets(cx);
                }
                InputEvent::PressEnter { .. } | InputEvent::Focus => {}
            }),
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe(&devices, |_, _, cx| cx.notify()),
        ];
        Self {
            devices,
            targets,
            problem: None,
            _subscriptions: subscriptions,
        }
    }

    /// Saves the servers. Returns `false` if the text is not valid.
    fn apply_targets(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.targets.read(cx).value();
        match parse_targets(&text) {
            Ok(targets) => {
                self.problem = None;
                Settings::update(cx, |values| values.targets = targets);
            }
            Err(problem) => self.problem = Some(problem),
        }
        cx.notify();
        self.problem.is_none()
    }

    /// Enters the servers of a new installation again.
    fn reset_targets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = text_of(&Values::default().targets);
        self.targets
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.apply_targets(cx);
    }

    fn render_targets(&self, cx: &mut Context<Self>) -> Div {
        let is_default = Settings::get(cx).targets == Values::default().targets;
        let problem = self.problem.clone();
        let reset = Button::new("reset-targets")
            .outline()
            .label("Use the defaults")
            .on_click(cx.listener(|this, _, window, cx| this.reset_targets(window, cx)));
        v_flex()
            .gap_2()
            .child(explain(
                "Servers on the Internet",
                "Vicinity measures the time to these servers. Separate the addresses with commas.",
                cx,
            ))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .id("targets")
                            .test_support()
                            .flex_1()
                            .child(Input::new(&self.targets).aria_label("Servers on the Internet")),
                    )
                    .when(!is_default || problem.is_some(), |this| this.child(reset)),
            )
            .children(problem.map(|problem| {
                div()
                    .text_size(CAPTION)
                    .text_color(cx.theme().red)
                    .child(format!("{problem}."))
            }))
    }

    fn render_records(&self, cx: &mut Context<Self>) -> Div {
        let devices = self.devices.clone();
        let button = Button::new("clear-records")
            .outline()
            .small()
            .label("Delete all records…")
            .disabled(!devices.read(cx).has_records())
            .on_click(move |_, window, cx| confirm_clear(&devices, window, cx));
        row(
            "Records of devices",
            "Vicinity keeps the names, the notes, and the history of your devices only on this \
             Mac.",
            button.into_any_element(),
            cx,
        )
    }
}

/// Shows the name and the explanation of a setting.
fn explain(name: &'static str, explanation: impl Into<SharedString>, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .child(div().text_size(BODY).child(name))
        .child(caption(explanation, cx))
}

/// Shows a setting with its control at the right edge.
fn row(
    name: &'static str,
    explanation: impl Into<SharedString>,
    control: AnyElement,
    cx: &App,
) -> Div {
    h_flex()
        .gap_6()
        .child(explain(name, explanation, cx))
        .child(div().flex_none().child(control))
}

/// Shows a setting that is on or off.
fn switch(
    id: &'static str,
    name: &'static str,
    explanation: &'static str,
    is_on: bool,
    change: fn(&mut Values, bool),
    cx: &App,
) -> Div {
    let control = Switch::new(id)
        .accessibility_label(name)
        .checked(is_on)
        .on_change(move |is_on, _, cx| {
            let is_on = *is_on;
            Settings::update(cx, |values| change(values, is_on));
        });
    row(name, explanation, control.into_any_element(), cx)
}

fn pace(selected: Pace, cx: &App) -> Div {
    const PACES: [(Pace, &str); 2] = [(Pace::Normal, "Normal"), (Pace::Gentle, "Gentle")];
    let index = PACES.iter().position(|(pace, _)| *pace == selected);
    let control = TabBar::new("pace")
        .segmented()
        .small()
        .selected_index(index.unwrap_or_default())
        .children(PACES.map(|(_, label)| Tab::new().label(label)))
        .on_click(|index: &usize, _, cx| {
            let pace = PACES[*index].0;
            Settings::update(cx, |values| values.pace = pace);
        });
    row(
        "Speed of a scan",
        "A gentle scan takes longer. Use it if a scan disturbs your network.",
        control.into_any_element(),
        cx,
    )
}

fn text_size(size: u8, cx: &App) -> Div {
    let control = h_flex()
        .gap_1()
        .child(
            Button::new("smaller-text")
                .outline()
                .small()
                .icon(IconName::Minus)
                .accessibility_label("Smaller text")
                .on_click(|_, _, cx| Settings::update(cx, |values| values.change_text_size(false))),
        )
        .child(
            div()
                .w_8()
                .text_center()
                .text_size(BODY)
                .font_features(tabular())
                .child(size.to_string()),
        )
        .child(
            Button::new("larger-text")
                .outline()
                .small()
                .icon(IconName::Plus)
                .accessibility_label("Larger text")
                .on_click(|_, _, cx| Settings::update(cx, |values| values.change_text_size(true))),
        )
        .child(
            Button::new("reset-text")
                .ghost()
                .small()
                .label("Reset")
                .on_click(|_, _, cx| Settings::update(cx, Values::reset_text_size)),
        );
    row(
        "Text size",
        "The size applies to the entire window.",
        control.into_any_element(),
        cx,
    )
}

/// Asks whether the app removes the devices of all networks.
fn confirm_clear(devices: &Entity<Devices>, window: &mut Window, cx: &mut App) {
    let devices = devices.clone();
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let devices = devices.clone();
        dialog
            .title("Delete all records?")
            .description(
                "Vicinity removes the names, the notes, and the history of the devices in all \
                 networks. You cannot undo this step.",
            )
            .confirm()
            .ok_text("Delete")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, _, cx| {
                devices.update(cx, Devices::clear);
                true
            })
    });
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let values = Settings::get(cx).clone();
        v_flex()
            .gap_5()
            .child(self.render_targets(cx))
            .child(switch(
                "checks-portal",
                "Look for a sign-in page",
                "Vicinity connects to captive.apple.com, as macOS does. A hotel or a cafe answers \
                 with its own page.",
                values.checks_portal,
                |values, is_on| values.checks_portal = is_on,
                cx,
            ))
            .child(pace(values.pace, cx))
            .child(switch(
                "scans-automatically",
                "Scan known networks automatically",
                "The page with the devices starts a scan if you scanned the network before.",
                values.scans_automatically,
                |values, is_on| values.scans_automatically = is_on,
                cx,
            ))
            .child(text_size(values.text_size, cx))
            .child(self.render_records(cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, test::TestWindowExt as _};

    use super::*;
    use crate::{
        demo::DemoEngine,
        ui::{Page, testing::TestWindow},
    };

    fn open_settings(cx: &mut TestAppContext) -> TestWindow {
        let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
        test.update(cx, |window, cx| window.press("cmd-,", cx));
        test
    }

    fn values(cx: &mut TestAppContext) -> Values {
        cx.update(|cx| Settings::get(cx).clone())
    }

    fn enter_targets(test: &TestWindow, text: &str, cx: &mut TestAppContext) {
        test.update(cx, |window, cx| {
            window.press("cmd-a", cx);
            window.input(text, cx);
        });
        test.update(cx, |window, cx| window.click("done", cx));
    }

    #[gpui_kit::test]
    fn a_switch_changes_a_setting(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        assert!(values(cx).checks_portal);
        test.update(cx, |window, cx| window.click("checks-portal", cx));
        assert!(!values(cx).checks_portal);
        test.update(cx, |window, cx| window.click("scans-automatically", cx));
        assert!(values(cx).scans_automatically);
        test.update(cx, |window, cx| window.click("larger-text", cx));
        assert_eq!(values(cx).text_size, 17);
    }

    #[gpui_kit::test]
    fn the_diagnosis_uses_the_new_servers(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        test.update(cx, |window, cx| {
            window.click("targets", cx);
        });
        enter_targets(&test, "9.9.9.9", cx);
        assert_eq!(values(cx).targets, [IpAddr::from([9, 9, 9, 9])]);
        assert_eq!(
            test.calls().last().map(String::as_str),
            Some("measure 9.9.9.9")
        );
        test.update(cx, |window, _| assert!(window.try_find("done").is_none()));
    }

    #[gpui_kit::test]
    fn a_wrong_server_keeps_the_dialog_open(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        test.update(cx, |window, cx| {
            window.click("targets", cx);
        });
        enter_targets(&test, "example.com", cx);
        assert_eq!(values(cx).targets, Values::default().targets);
        test.update(cx, |window, cx| window.click("reset-targets", cx));
        test.update(cx, |window, cx| window.click("done", cx));
        test.update(cx, |window, _| assert!(window.try_find("done").is_none()));
    }

    #[gpui_kit::test]
    fn the_records_disappear_after_a_confirmation(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        let devices = cx.update(|cx| test.shell.read(cx).devices().clone());
        test.update(cx, |window, cx| window.click("clear-records", cx));
        assert!(devices.read_with(cx, |devices, _| devices.has_records()));
        test.update(cx, |window, cx| {
            window.render_frame(cx);
            window.click("ok", cx);
        });
        assert!(!devices.read_with(cx, |devices, _| devices.has_records()));
    }

    #[gpui_kit::test]
    fn the_return_key_on_cancel_keeps_the_records(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        let devices = cx.update(|cx| test.shell.read(cx).devices().clone());
        for (keys, has_records) in [
            (&["tab", "shift-tab", "enter"][..], true),
            (&["tab", "enter"], false),
        ] {
            test.update(cx, |window, cx| window.click("clear-records", cx));
            for key in keys {
                test.update(cx, |window, cx| window.press(key, cx));
            }
            assert_eq!(
                devices.read_with(cx, |devices, _| devices.has_records()),
                has_records,
                "{keys:?}"
            );
        }
    }
}
