//! The title bar with the name and the commands of the page.

use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, TitleBar,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::Input,
    },
    div, px,
};

use super::{Page, Shell, elements::quiet_icon};
use crate::{
    actions::{
        CopyReport, Refresh, StopScan, TogglePause, ToggleSidebar, WINDOW_CONTEXT, dispatch,
    },
    assets::IconName,
    settings::Settings,
    theme::{BODY, TITLE_BAR_HEIGHT},
};

const SEARCH_WIDTH: f32 = 220.;

impl Shell {
    pub(super) fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        TitleBar::new()
            .h(TITLE_BAR_HEIGHT)
            .bg(theme.sidebar)
            .border_color(theme.border)
            .child(
                h_flex()
                    .id("title-bar")
                    .size_full()
                    .min_w_0()
                    .gap_2()
                    .pr_3()
                    .child(sidebar_button(cx))
                    .child(
                        div()
                            .id("page-title")
                            .role(Role::Heading)
                            .aria_label(self.page().label())
                            .text_size(BODY)
                            .font_semibold()
                            .child(self.page().label()),
                    )
                    .child(div().flex_1())
                    .children(self.page_commands(cx)),
            )
    }

    fn page_commands(&self, cx: &App) -> Vec<AnyElement> {
        match self.page() {
            Page::Diagnosis => {
                let connection = self.connection.read(cx);
                let is_paused = connection.is_paused();
                let (icon, label, explanation) = if is_paused {
                    (IconName::Play, "Resume", "Continue the measurements")
                } else {
                    (IconName::Pause, "Pause", "Stop sending measurements")
                };
                vec![
                    Button::new("copy-report")
                        .outline()
                        .small()
                        .icon(IconName::Copy)
                        .label("Copy report")
                        .disabled(connection.snapshot().is_none())
                        .tooltip_with_action(
                            "Copy the results as text for your provider",
                            &CopyReport,
                            Some(WINDOW_CONTEXT),
                        )
                        .on_click(dispatch(CopyReport))
                        .into_any_element(),
                    Button::new("pause")
                        .outline()
                        .small()
                        .icon(icon)
                        .label(label)
                        .tooltip_with_action(explanation, &TogglePause, Some(WINDOW_CONTEXT))
                        .on_click(dispatch(TogglePause))
                        .into_any_element(),
                ]
            }
            Page::Devices => {
                let is_scanning = self.devices.read(cx).scan().is_some();
                let button = if is_scanning {
                    Button::new("stop")
                        .outline()
                        .small()
                        .icon(IconName::CircleStop)
                        .label("Stop")
                        .tooltip_with_action(
                            "End the scan, and keep the devices so far",
                            &StopScan,
                            Some(WINDOW_CONTEXT),
                        )
                        .on_click(dispatch(StopScan))
                } else {
                    scan_button("Find the devices of your network")
                };
                vec![self.search_field(cx), button.into_any_element()]
            }
            Page::Wifi => {
                let is_scanning = self.wifi.read(cx).is_scanning();
                let button = scan_button("Find the Wi-Fi networks nearby").loading(is_scanning);
                vec![self.search_field(cx), button.into_any_element()]
            }
            // The page reads the interfaces without a command.
            Page::Interfaces => Vec::new(),
        }
    }

    fn search_field(&self, cx: &App) -> AnyElement {
        let Some(search) = self.search(cx) else {
            return div().into_any_element();
        };
        div()
            .w(px(SEARCH_WIDTH))
            .child(
                Input::new(search)
                    .small()
                    .cleanable(true)
                    .prefix(quiet_icon(IconName::Search, cx).xsmall()),
            )
            .into_any_element()
    }
}

fn scan_button(explanation: &'static str) -> Button {
    Button::new("scan")
        .primary()
        .small()
        .icon(Icon::new(IconName::Radar))
        .label("Scan")
        .tooltip_with_action(explanation, &Refresh, Some(WINDOW_CONTEXT))
        .on_click(dispatch(Refresh))
}

fn sidebar_button(cx: &App) -> impl IntoElement + use<> {
    let label = if Settings::get(cx).hides_sidebar {
        "Show the sidebar"
    } else {
        "Hide the sidebar"
    };
    Button::new("sidebar")
        .ghost()
        .small()
        .icon(IconName::PanelLeft)
        .accessibility_label(label)
        .tooltip_with_action(label, &ToggleSidebar, Some(WINDOW_CONTEXT))
        .on_click(dispatch(ToggleSidebar))
}
