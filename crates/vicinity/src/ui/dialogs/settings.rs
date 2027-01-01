//! The dialog with the settings.

use std::net::IpAddr;

use gpui_kit::{
    App, AppContext as _, Axis, Context, Div, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Rems, Render, SharedString, Styled as _, Subscription,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        dialog::{DialogEntrance, DialogFooter},
        form::Field,
        h_flex,
        input::{Input, InputEvent, InputState},
        label::Label,
        radio::{Radio, RadioGroup},
        setting::{
            self, RenderOptions, SettingField, SettingGroup, SettingItem, SettingPage,
            SettingsState,
        },
        switch::Switch,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, rems, text,
};

use crate::{
    assets::IconName,
    model::Devices,
    settings::{Pace, Settings, Values, parse_targets},
    theme::{BODY, tabular},
    ui::{elements::field, repeats::ignore_foreign_repeats},
};

/// The size that shows a page of the settings without a scroll bar.
const WIDTH: f32 = 760.;
const HEIGHT: f32 = 560.;
/// The width that shows the names of the pages. The rest of the width is
/// sufficient for a control next to its explanation.
const PAGES_WIDTH: Rems = rems(12.5);
/// The space around the dialog, and around its content, in a small window.
const MARGIN: f32 = 32.;
const FRAME_HEIGHT: f32 = 160.;
/// The space between the texts and the control of a setting, as in GPUI Kit.
const CONTROL_GAP: Rems = rems(0.75);
/// The row with the servers. The dialog shows the row if the text is not valid.
const TARGETS_ROW: &str = "targets-row";

/// Shows the settings.
pub fn open(devices: &Entity<Devices>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| SettingsView::new(devices.clone(), window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        let content = view.clone();
        let done = view.clone();
        let confirmed = view.clone();
        let space = window.viewport_size();
        dialog
            .title("Settings")
            .w(px(WIDTH).min(space.width - px(2. * MARGIN)))
            .entrance(DialogEntrance::FadeSlide)
            .child(
                div()
                    .h(px(HEIGHT).min(space.height - px(2. * MARGIN + FRAME_HEIGHT)))
                    .child(content),
            )
            // The Enter key confirms the dialog.
            .on_ok(move |_, window, cx| confirmed.update(cx, |view, cx| view.confirm(window, cx)))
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
    state: Entity<SettingsState>,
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
                    this.read_targets(cx);
                }
                InputEvent::PressEnter { .. } | InputEvent::Focus => {}
            }),
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe(&devices, |_, _, cx| cx.notify()),
        ];
        Self {
            devices,
            state: cx.new(|cx| SettingsState::new(window, cx)),
            targets,
            problem: None,
            _subscriptions: subscriptions,
        }
    }

    /// Handles the Enter key. Returns `false` if the dialog stays open.
    fn confirm(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        // The search field is no value that the key can confirm.
        let is_search = self.state.focus_handle(cx).is_focused(window);
        !is_search && self.apply_targets(cx)
    }

    /// Saves the servers. Shows their row and returns `false` if the text is
    /// not valid.
    fn apply_targets(&mut self, cx: &mut Context<Self>) -> bool {
        let is_valid = self.read_targets(cx);
        if !is_valid {
            self.state
                .update(cx, |state, cx| state.reveal_item(TARGETS_ROW, cx));
        }
        is_valid
    }

    /// Saves the servers. Returns `false` if the text is not valid.
    fn read_targets(&mut self, cx: &mut Context<Self>) -> bool {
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

    /// Whether the field shows other servers than a new installation.
    fn has_own_targets(&self, cx: &App) -> bool {
        self.problem.is_some() || Settings::get(cx).targets != Values::default().targets
    }

    /// Enters the servers of a new installation again.
    fn reset_targets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = text_of(&Values::default().targets);
        self.targets
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.read_targets(cx);
    }

    fn render_targets(&self, cx: &mut Context<Self>) -> Field {
        let reset = Button::new("reset-targets")
            .outline()
            .label("Use the defaults")
            .on_click(cx.listener(|this, _, window, cx| this.reset_targets(window, cx)));
        field(self.problem.as_deref()).child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .id("targets")
                        .test_support()
                        .flex_1()
                        .child(Input::new(&self.targets).aria_label("Servers on the Internet")),
                )
                .when(self.has_own_targets(cx), |this| this.child(reset)),
        )
    }

    fn general(&self) -> SettingPage {
        let devices = self.devices.clone();
        let records = move |_: &RenderOptions, cx: &App| {
            let devices = devices.clone();
            // A button on its own fills the width of a small window.
            h_flex().child(
                Button::new("clear-records")
                    .outline()
                    .small()
                    .label("Delete all records…")
                    .disabled(!devices.read(cx).has_records())
                    .on_click(move |_, window, cx| confirm_clear(&devices, window, cx)),
            )
        };
        SettingPage::new("General")
            .icon(IconName::Settings)
            .group(
                SettingGroup::new().title("Appearance").item(
                    setting(
                        "Text size",
                        "The size applies to the entire window.",
                        |_, cx| text_size(cx),
                    )
                    .on_reset(
                        |cx| Settings::get(cx).text_size != Values::default().text_size,
                        |_, cx| Settings::update(cx, Values::reset_text_size),
                    ),
                ),
            )
            .group(SettingGroup::new().title("Records").item(setting(
                "Records of devices",
                "Vicinity keeps the names, the notes, and the history of your devices only on \
                 this Mac.",
                records,
            )))
    }

    fn measurement(cx: &Context<Self>) -> SettingPage {
        let view = cx.entity();
        let (state, reset) = (view.clone(), view.clone());
        let explanation = "Vicinity measures the time to these servers. Separate the addresses \
                           with commas.";
        // The description of a setting has no node, so the field contains the text. The
        // negative margin moves the text to the place of a description. VoiceOver reads
        // the title of a `SettingItem::new` if the dialog shows the row.
        let targets = SettingField::<SharedString>::render(move |_, _, cx| {
            v_flex()
                .mt(-CONTROL_GAP)
                .gap(CONTROL_GAP)
                .child(explain(explanation, cx))
                .child(view.update(cx, |view, cx| view.render_targets(cx)))
        })
        .on_reset(
            move |cx| state.read(cx).has_own_targets(cx),
            move |window, cx| reset.update(cx, |view, cx| view.reset_targets(window, cx)),
        );
        let portal = switch(
            "Look for a sign-in page",
            "Vicinity connects to captive.apple.com, as macOS does. A hotel or a cafe answers \
             with its own page.",
            |values| values.checks_portal,
            |values, is_on| values.checks_portal = is_on,
        );
        let automatic = switch(
            "Scan known networks automatically",
            "The page with the devices starts a scan if you scanned the network before.",
            |values| values.scans_automatically,
            |values, is_on| values.scans_automatically = is_on,
        );
        let pace = setting(
            "Speed of a scan",
            "A gentle scan takes longer. Use it if a scan disturbs your network.",
            |_, cx| pace(cx),
        )
        .on_reset(
            |cx| Settings::get(cx).pace != Pace::default(),
            |_, cx| Settings::update(cx, |values| values.pace = Pace::default()),
        );
        SettingPage::new("Measurement")
            .icon(IconName::Activity)
            .group(
                SettingGroup::new()
                    .title("Diagnosis")
                    .item(
                        SettingItem::new("Servers on the Internet", targets)
                            .id(TARGETS_ROW)
                            .layout(Axis::Vertical)
                            .keywords([explanation]),
                    )
                    .item(portal.id("checks-portal")),
            )
            .group(
                SettingGroup::new()
                    .title("Scan")
                    .item(pace)
                    .item(automatic.id("scans-automatically")),
            )
    }
}

/// Shows the explanation of a setting, in the style of a description in GPUI Kit.
fn explain(explanation: &'static str, cx: &App) -> Div {
    div()
        .w_full()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text!(explanation))
}

/// Returns a setting with a control on the right, or below the texts in a narrow
/// dialog.
///
/// VoiceOver does not read the description of [`SettingItem::new`]. The function
/// shows the same layout with a node for each text.
fn setting<E: IntoElement>(
    title: &'static str,
    explanation: &'static str,
    control: impl Fn(&RenderOptions, &App) -> E + 'static,
) -> SettingItem {
    SettingItem::render(move |options, _, cx| {
        let is_narrow = options.layout() == Axis::Vertical;
        let texts = v_flex()
            .map(|this| {
                if is_narrow {
                    this.w_full()
                } else {
                    this.flex_1().max_w_3_5()
                }
            })
            .child(Label::new(title).text_sm())
            .child(explain(explanation, cx));
        div()
            .w_full()
            .map(|this| {
                if is_narrow {
                    this.v_flex()
                } else {
                    this.h_flex().justify_between()
                }
            })
            .gap(CONTROL_GAP)
            .child(texts)
            .child(div().id("field").child(control(options, cx)))
    })
    // The search of the settings compares the words.
    .keywords([title, explanation])
}

/// Returns a setting that is on or off.
fn switch(
    title: &'static str,
    explanation: &'static str,
    read: fn(&Values) -> bool,
    change: fn(&mut Values, bool),
) -> SettingItem {
    setting(title, explanation, move |options, cx| {
        Switch::new("check")
            .accessibility_label(title)
            .checked(read(Settings::get(cx)))
            .with_size(options.size())
            .on_click(move |is_on, _, cx| Settings::update(cx, |values| change(values, *is_on)))
    })
    .on_reset(
        move |cx| read(Settings::get(cx)) != read(&Values::default()),
        move |_, cx| {
            Settings::update(cx, |values| change(values, read(&Values::default())));
        },
    )
}

fn pace(cx: &App) -> impl IntoElement + use<> {
    const PACES: [(Pace, &str); 2] = [(Pace::Normal, "Normal"), (Pace::Gentle, "Gentle")];
    let selected = Settings::get(cx).pace;
    RadioGroup::horizontal("pace")
        .selected_index(PACES.iter().position(|(pace, _)| *pace == selected))
        .children(PACES.map(|(_, label)| Radio::new(label).label(label)))
        .on_change(|index, _, cx| {
            let pace = PACES[*index].0;
            Settings::update(cx, |values| values.pace = pace);
        })
}

fn text_size(cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .gap_1()
        .child(
            Button::new("smaller-text")
                .outline()
                .small()
                .icon(IconName::Minus)
                .accessibility_label("Smaller text")
                .on_click(|_, _, cx| {
                    Settings::update(cx, |values| values.change_text_size(false));
                }),
        )
        .child(
            div()
                .w_8()
                .text_center()
                .text_size(BODY)
                .font_features(tabular())
                .child(text!(Settings::get(cx).text_size.to_string())),
        )
        .child(
            Button::new("larger-text")
                .outline()
                .small()
                .icon(IconName::Plus)
                .accessibility_label("Larger text")
                .on_click(|_, _, cx| {
                    Settings::update(cx, |values| values.change_text_size(true));
                }),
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = setting::Settings::new("settings")
            .state(&self.state)
            .sidebar_width(PAGES_WIDTH.to_pixels(window.rem_size()))
            .page(self.general().default_open(true))
            .page(Self::measurement(cx).default_open(true));
        ignore_foreign_repeats(div()).size_full().child(settings)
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

    /// Shows the page with the servers and the scan.
    fn show_measurement(test: &TestWindow, cx: &mut TestAppContext) {
        test.update(cx, |window, cx| {
            window.within("0-1-0").click("sidebar-item", cx);
        });
    }

    fn is_open(test: &TestWindow, cx: &mut TestAppContext) -> bool {
        test.update(cx, |window, _| window.try_find("done").is_some())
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
        test.update(cx, |window, cx| window.click("larger-text", cx));
        assert_eq!(values(cx).text_size, 17);
        show_measurement(&test, cx);
        assert!(values(cx).checks_portal);
        test.update(cx, |window, cx| {
            window.within("checks-portal").click("check", cx);
        });
        assert!(!values(cx).checks_portal);
        test.update(cx, |window, cx| {
            window.within("0-1-1").click("sidebar-item", cx);
        });
        test.update(cx, |window, cx| {
            window.within("scans-automatically").click("check", cx);
        });
        assert!(values(cx).scans_automatically);
        test.update(cx, |window, cx| {
            window.within("pace").click("Gentle", cx);
        });
        assert_eq!(values(cx).pace, Pace::Gentle);
    }

    #[gpui_kit::test]
    fn the_diagnosis_uses_the_new_servers(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        show_measurement(&test, cx);
        test.update(cx, |window, cx| window.click("targets", cx));
        enter_targets(&test, "9.9.9.9", cx);
        assert_eq!(values(cx).targets, [IpAddr::from([9, 9, 9, 9])]);
        assert_eq!(
            test.calls().last().map(String::as_str),
            Some("measure 9.9.9.9")
        );
        assert!(!is_open(&test, cx));
    }

    #[gpui_kit::test]
    fn a_wrong_server_keeps_the_dialog_open(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        show_measurement(&test, cx);
        test.update(cx, |window, cx| window.click("targets", cx));
        enter_targets(&test, "example.com", cx);
        assert_eq!(values(cx).targets, Values::default().targets);
        test.update(cx, |window, cx| window.click("reset-targets", cx));
        test.update(cx, |window, cx| window.click("done", cx));
        assert!(!is_open(&test, cx));
    }

    #[gpui_kit::test]
    fn a_wrong_server_is_visible_from_the_other_page(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        show_measurement(&test, cx);
        test.update(cx, |window, cx| window.click("targets", cx));
        test.update(cx, |window, cx| {
            window.press("cmd-a", cx);
            window.input("example.com", cx);
            window.within("0-0-0").click("sidebar-item", cx);
        });
        test.update(cx, |window, _| {
            assert!(window.try_find("targets").is_none())
        });
        test.update(cx, |window, cx| window.click("done", cx));
        test.update(cx, |window, _| {
            assert!(window.try_find("targets").is_some())
        });
    }

    #[gpui_kit::test]
    fn the_reset_of_a_page_changes_the_visible_values(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        // A field loses the focus only in an active window.
        test.update(cx, |window, _| window.activate_window());
        test.update(cx, |window, cx| window.click("larger-text", cx));
        test.update(cx, |window, cx| window.click("reset", cx));
        assert_eq!(values(cx), Values::default());
        show_measurement(&test, cx);
        test.update(cx, |window, cx| {
            window.within("checks-portal").click("check", cx);
            window.click("targets", cx);
        });
        test.update(cx, |window, cx| {
            window.press("cmd-a", cx);
            window.input("9.9.9.9", cx);
        });
        test.update(cx, |window, cx| window.press("tab", cx));
        // The field loses the focus in the next frame.
        test.update(cx, |_, _| ());
        assert_eq!(values(cx).targets.len(), 1);
        test.update(cx, |window, cx| window.click("reset", cx));
        assert_eq!(values(cx), Values::default());
        test.update(cx, |window, _| {
            assert!(window.try_find("reset-targets").is_none());
            let switch = window.within("checks-portal").find("check");
            assert_eq!(switch.checked(), Some(true));
        });
    }

    #[gpui_kit::test]
    fn the_keyboard_reaches_the_servers(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        // The search field, the pages with their groups, and the first field.
        for key in ["tab", "down", "down", "down", "enter", "tab", "cmd-a"] {
            test.update(cx, |window, cx| window.press(key, cx));
        }
        test.update(cx, |window, cx| window.input("9.9.9.9", cx));
        test.update(cx, |window, cx| window.press("enter", cx));
        assert!(!is_open(&test, cx));
        assert_eq!(values(cx).targets, [IpAddr::from([9, 9, 9, 9])]);
    }

    #[gpui_kit::test]
    fn escape_closes_the_settings(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        assert!(is_open(&test, cx));
        test.update(cx, |window, cx| window.press("escape", cx));
        assert!(!is_open(&test, cx));
        // The keys reach the page again.
        test.update(cx, |window, cx| window.press("cmd-,", cx));
        assert!(is_open(&test, cx));
    }

    #[gpui_kit::test]
    fn the_search_finds_a_setting_of_another_page(cx: &mut TestAppContext) {
        let test = open_settings(cx);
        test.update(cx, |window, cx| window.input("sign-in", cx));
        test.update(cx, |window, cx| {
            window.within("checks-portal").find("check");
            assert!(window.try_find("targets").is_none());
            window.press("enter", cx);
        });
        assert!(is_open(&test, cx));
        test.update(cx, |window, cx| window.press("escape", cx));
        test.update(cx, |window, cx| window.press("escape", cx));
        assert!(!is_open(&test, cx));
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
