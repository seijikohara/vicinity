//! The window with the title bar, the sidebar, and a page.

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _, Subscription, Window,
    base::actions::Confirm,
    component::{ActiveTheme as _, WindowExt as _, h_flex, input::InputState, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use jiff::Timestamp;

use super::{
    commands, dialogs,
    elements::copy,
    notices,
    pages::{DevicesPage, DiagnosisPage, InterfacesPage, WifiPage},
    repeats::ignore_foreign_repeats,
};
use crate::{
    actions::{
        About, CloseWindow, CopyReport, ExportDevices, Find, LargerText, MENU_BUTTON_CONTEXT,
        MarkAllKnown, Minimize, Quit, Refresh, ResetTextSize, SelectRange, ShowCommands,
        ShowDevices, ShowDiagnosis, ShowInterfaces, ShowSettings, ShowWifi, SmallerText, StopScan,
        TogglePause, ToggleSidebar, WINDOW_CONTEXT, Zoom,
    },
    engine::Engine,
    model::{Connection, Devices, DevicesEvent, Interfaces, SpeedMeter, Storage, Wifi, report},
    settings::{Settings, Values},
    theme,
};

/// The suggested name of the exported file.
const EXPORT_NAME: &str = "Devices.csv";

/// The time after which a closed dialog has returned the focus. GPUI Kit needs
/// 250 milliseconds.
const DIALOG_EXIT: Duration = Duration::from_millis(300);

/// A page of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Diagnosis,
    Devices,
    Wifi,
    Interfaces,
}

/// The content of the window.
pub struct Shell {
    focus: FocusHandle,
    page: Page,
    /// The number of the pages that the window showed.
    visits: usize,
    pub(super) connection: Entity<Connection>,
    pub(super) devices: Entity<Devices>,
    pub(super) wifi: Entity<Wifi>,
    interfaces: Entity<Interfaces>,
    speed: Entity<SpeedMeter>,
    diagnosis_page: Entity<DiagnosisPage>,
    devices_page: Entity<DevicesPage>,
    wifi_page: Entity<WifiPage>,
    interfaces_page: Entity<InterfacesPage>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Shell {
    /// Creates the content of the window, and starts the measurements.
    pub fn new(
        engine: Arc<dyn Engine>,
        storage: Storage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connection = cx.new(|cx| Connection::new(engine.clone(), cx));
        let devices = cx.new(|cx| Devices::new(engine.clone(), storage, connection.clone(), cx));
        let speed = cx.new(|cx| SpeedMeter::new(engine.clone(), connection.clone(), cx));
        let interfaces = cx.new(|_| Interfaces::new(engine.clone()));
        let wifi = cx.new(|cx| Wifi::new(engine, connection.clone(), cx));
        connection.update(cx, Connection::start);
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::apply(window.appearance(), cx);
            }),
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.on_focus_lost(window, Self::keep_focus),
            cx.observe(&connection, |_, _, cx| cx.notify()),
            cx.observe(&devices, |_, _, cx| cx.notify()),
            cx.observe(&wifi, |_, _, cx| cx.notify()),
            cx.observe_window_visibility(window, |this, _, window, cx| {
                this.update_interfaces(window, cx);
            }),
            cx.subscribe_in(&devices, window, |_, _, event, window, cx| match event {
                DevicesEvent::Done { title, message } => {
                    notices::done(title.clone(), message.clone(), window, cx);
                }
                DevicesEvent::Failed { title, message } => {
                    notices::failed(title.clone(), message.clone(), window, cx);
                }
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            focus,
            page: Page::default(),
            visits: 0,
            diagnosis_page: cx.new(|cx| DiagnosisPage::new(connection.clone(), speed.clone(), cx)),
            devices_page: cx.new(|cx| DevicesPage::new(devices.clone(), window, cx)),
            wifi_page: cx.new(|cx| WifiPage::new(wifi.clone(), window, cx)),
            interfaces_page: cx.new(|cx| InterfacesPage::new(interfaces.clone(), cx)),
            connection,
            devices,
            wifi,
            interfaces,
            speed,
            _subscriptions: subscriptions,
        }
    }

    /// Returns the measurements, so a picture can add results.
    pub fn connection(&self) -> &Entity<Connection> {
        &self.connection
    }

    pub fn devices(&self) -> &Entity<Devices> {
        &self.devices
    }

    pub fn speed(&self) -> &Entity<SpeedMeter> {
        &self.speed
    }

    pub fn wifi(&self) -> &Entity<Wifi> {
        &self.wifi
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// Returns a number that changes with each visit of a page.
    pub(super) fn visits(&self) -> usize {
        self.visits
    }

    /// Shows a page.
    pub fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.visits += 1;
        self.wifi
            .update(cx, |wifi, cx| wifi.set_visible(page == Page::Wifi, cx));
        self.update_interfaces(window, cx);
        if page == Page::Devices {
            self.devices.update(cx, Devices::visit);
        }
        self.page_focus(cx).focus(window, cx);
        cx.notify();
    }

    /// Reads the interfaces only while the user sees their page. A minimized or
    /// covered window needs no values.
    fn update_interfaces(&self, window: &Window, cx: &mut Context<Self>) {
        let is_visible = self.page == Page::Interfaces && window.is_visible();
        self.interfaces
            .update(cx, |interfaces, cx| interfaces.set_visible(is_visible, cx));
    }

    #[cfg(test)]
    pub(super) fn devices_page(&self) -> &Entity<DevicesPage> {
        &self.devices_page
    }

    #[cfg(test)]
    pub(super) fn interfaces(&self) -> &Entity<Interfaces> {
        &self.interfaces
    }

    #[cfg(test)]
    pub(super) fn wifi_page(&self) -> &Entity<WifiPage> {
        &self.wifi_page
    }

    /// Moves the focus to the page after the focused element disappeared. The keys
    /// of the app work only while an element of the window has the focus.
    fn keep_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_some() {
            self.page_focus(cx).focus(window, cx);
            return;
        }
        // A dialog that closes returns the focus itself. The element that opened the
        // dialog can be gone, as the button that forgets a device is after its use.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DIALOG_EXIT).await;
            // The window can be closed.
            let _ = this.update_in(cx, |this, window, cx| {
                let focused = window.focused(cx);
                if !focused.is_some_and(|focused| focused.is_rendered(window)) {
                    this.page_focus(cx).focus(window, cx);
                }
            });
        })
        .detach();
    }

    fn page_focus(&self, cx: &App) -> FocusHandle {
        match self.page {
            Page::Diagnosis => self.diagnosis_page.focus_handle(cx),
            Page::Devices => self.devices_page.focus_handle(cx),
            Page::Wifi => self.wifi_page.focus_handle(cx),
            Page::Interfaces => self.interfaces_page.focus_handle(cx),
        }
    }

    fn view(&self) -> AnyView {
        match self.page {
            Page::Diagnosis => self.diagnosis_page.clone().into(),
            Page::Devices => self.devices_page.clone().into(),
            Page::Wifi => self.wifi_page.clone().into(),
            Page::Interfaces => self.interfaces_page.clone().into(),
        }
    }

    /// Returns the search field of the page.
    pub(super) fn search<'a>(&'a self, cx: &'a App) -> Option<&'a Entity<InputState>> {
        match self.page {
            Page::Diagnosis | Page::Interfaces => None,
            Page::Devices => Some(self.devices_page.read(cx).search()),
            Page::Wifi => Some(self.wifi_page.read(cx).search()),
        }
    }

    /// Reads the content of the page again.
    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        match self.page {
            Page::Diagnosis => self.connection.update(cx, Connection::start),
            Page::Devices => self.devices.update(cx, Devices::start_scan),
            Page::Wifi => self.wifi.update(cx, Wifi::start_scan),
            Page::Interfaces => self.interfaces.update(cx, Interfaces::read),
        }
    }

    fn toggle_pause(&mut self, _: &TogglePause, _: &mut Window, cx: &mut Context<Self>) {
        self.connection.update(cx, |connection, cx| {
            if connection.is_paused() {
                connection.resume(cx);
            } else {
                connection.pause(cx);
            }
        });
    }

    fn copy_report(&mut self, _: &CopyReport, window: &mut Window, cx: &mut Context<Self>) {
        let connection = self.connection.read(cx);
        let Some(snapshot) = connection.snapshot() else {
            return;
        };
        let now = Timestamp::now();
        let at = connection.latest().unwrap_or(now);
        let text = report(snapshot, self.speed.read(cx).record(), (at, now));
        copy(
            text,
            "Copied the report",
            "The report does not contain the name of your Wi-Fi network or your addresses.",
            window,
            cx,
        );
    }

    /// Asks for a file, and writes the devices to it.
    fn export(&mut self, _: &ExportDevices, window: &mut Window, cx: &mut Context<Self>) {
        if self.devices.read(cx).record().is_none() {
            notices::failed(
                "There are no devices to export",
                "Scan the network first.",
                window,
                cx,
            );
            return;
        }
        let folder = std::env::home_dir().unwrap_or_default().join("Downloads");
        let selection = cx.prompt_for_new_path(&folder, Some(EXPORT_NAME));
        let devices = self.devices.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(path))) = selection.await {
                devices.update(cx, |devices, cx| devices.export(path, cx));
            }
        })
        .detach();
    }

    /// Adds the commands of the app and of the window.
    fn add_app_commands<E: InteractiveElement>(element: E, cx: &mut Context<Self>) -> E {
        element
            // The app closes with its window, which also ends the measurements.
            .on_action(|_: &Quit, window, _| window.remove_window())
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            .on_action(|_: &About, window, cx| dialogs::about(window, cx))
            .on_action(cx.listener(|this, _: &ShowSettings, window, cx| {
                dialogs::settings(&this.devices, window, cx);
            }))
            .on_action(|_: &ShowCommands, window, cx| commands::show_all(window, cx))
            .on_action(|_: &LargerText, _, cx| {
                Settings::update(cx, |values| values.change_text_size(true));
            })
            .on_action(|_: &SmallerText, _, cx| {
                Settings::update(cx, |values| values.change_text_size(false));
            })
            .on_action(|_: &ResetTextSize, _, cx| {
                Settings::update(cx, Values::reset_text_size);
            })
            .on_action(|_: &ToggleSidebar, _, cx| {
                Settings::update(cx, |values| values.hides_sidebar = !values.hides_sidebar);
            })
    }

    /// Adds the commands of the pages.
    fn add_page_commands<E: InteractiveElement>(element: E, cx: &mut Context<Self>) -> E {
        element
            .on_action(cx.listener(|this, _: &ShowDiagnosis, window, cx| {
                this.show(Page::Diagnosis, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowDevices, window, cx| {
                this.show(Page::Devices, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowWifi, window, cx| {
                this.show(Page::Wifi, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowInterfaces, window, cx| {
                this.show(Page::Interfaces, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                if let Some(search) = this.search(cx).cloned() {
                    search.update(cx, |search, cx| search.focus(window, cx));
                }
            }))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::toggle_pause))
            .on_action(cx.listener(Self::copy_report))
            .on_action(cx.listener(Self::export))
            .on_action(cx.listener(|this, _: &StopScan, _, cx| {
                this.devices.update(cx, Devices::cancel_scan);
            }))
            .on_action(cx.listener(|this, _: &SelectRange, window, cx| {
                commands::select_range(&this.devices, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MarkAllKnown, _, cx| {
                this.devices.update(cx, Devices::mark_all_known);
            }))
    }
}

/// Ignores the repetitions of a key that clicks a button.
///
/// A key can close a menu before the user releases the key. The repetitions must
/// not click the button that then receives the focus.
fn ignore_held_click(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let is_click = matches!(event.keystroke.key.as_str(), "enter" | "space");
    // The keys repeat their character in a text field.
    if event.is_held && is_click && !window.has_focused_input(cx) {
        window.prevent_default();
    }
}

/// Opens the menu of the button with the keyboard focus.
fn open_menu(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let is_click = matches!(event.keystroke.key.as_str(), "enter" | "space");
    let contexts = window.context_stack();
    let is_menu_button = contexts
        .last()
        .is_some_and(|context| context.contains(MENU_BUTTON_CONTEXT));
    let is_first = !event.is_held && !event.keystroke.modifiers.modified();
    if is_click && is_first && is_menu_button {
        window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let content = v_flex()
            .id("window")
            .key_context(WINDOW_CONTEXT)
            .track_focus(&self.focus)
            .capture_key_down(ignore_held_click)
            .on_key_down(open_menu)
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground);
        let content = ignore_foreign_repeats(content);
        let content = Self::add_app_commands(content, cx);
        let content = Self::add_page_commands(content, cx);
        let shows_sidebar = !Settings::get(cx).hides_sidebar;
        content.child(self.render_title_bar(cx)).child(
            h_flex()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .when(shows_sidebar, |this| {
                    this.child(self.render_sidebar(window, cx))
                })
                .child(div().flex_1().min_w_0().h_full().child(self.view())),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        TestAppContext,
        test::{TestQueryExt as _, TestWindowExt as _},
    };

    use super::*;
    use crate::{actions::WEBSITE, demo::DemoEngine, ui::testing::TestWindow};

    fn page(test: &TestWindow, cx: &mut TestAppContext) -> Page {
        cx.update(|cx| test.shell.read(cx).page)
    }

    #[gpui_kit::test]
    fn the_palette_performs_a_command(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        test.update(cx, |window, cx| window.press("cmd-k", cx));
        test.update(cx, |window, cx| window.input("show dev", cx));
        test.update(cx, |window, cx| window.press("enter", cx));
        assert!(page(&test, cx) == Page::Devices);
        // The palette is closed, so the keys reach the page again.
        test.update(cx, |window, cx| window.press("cmd-3", cx));
        assert!(page(&test, cx) == Page::Wifi);
    }

    #[gpui_kit::test]
    fn a_key_hides_the_sidebar(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        test.update(cx, |window, cx| {
            window.dispatch_action(Box::new(ToggleSidebar), cx);
        });
        assert!(cx.update(|cx| Settings::get(cx).hides_sidebar));
    }

    #[gpui_kit::test]
    fn the_search_field_filters_the_page(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
        test.update(cx, |window, cx| window.press("cmd-f", cx));
        test.update(cx, |window, cx| window.input("yuzu", cx));
        test.update(cx, |window, _| {
            assert!(window.try_find(("network", 1_usize)).is_some());
            assert!(window.try_find(("network", 2_usize)).is_none());
        });
    }

    #[gpui_kit::test]
    fn a_held_key_chooses_only_one_command(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
        let devices = cx.update(|cx| test.shell.read(cx).devices().clone());
        let range = cx.update(|cx| devices.read(cx).range());
        for (search, key) in [("select range", "enter"), ("about", "enter")] {
            test.update(cx, |window, cx| window.press("cmd-k", cx));
            test.update(cx, |window, cx| window.input(search, cx));
            test.hold(cx, key);
            // The command opened a dialog. The key did not close it.
            assert!(
                test.update(cx, |window, cx| window.has_active_dialog(cx)),
                "{search}"
            );
            assert_eq!(cx.update(|cx| devices.read(cx).range()), range);
            test.update(cx, |window, cx| window.press("escape", cx));
            assert!(!test.update(cx, |window, cx| window.has_active_dialog(cx)));
        }
    }

    #[gpui_kit::test]
    fn a_held_key_types_nothing_into_the_next_field(cx: &mut TestAppContext) {
        for (key, repeated) in [
            ("cmd-f", "cmd-f"),
            ("cmd-f", "f"),
            ("cmd-k", "cmd-k"),
            ("cmd-k", "k"),
            ("cmd-,", "cmd-,"),
            ("cmd-,", ","),
        ] {
            let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
            test.hold_with(cx, key, repeated);
            let text = test.update(cx, |window, cx| {
                window.focused_input(cx).map(|input| input.value(cx))
            });
            assert_eq!(text.as_deref(), Some(""), "{key}, {repeated}");
            // A key that the user presses in the field still repeats.
            test.hold(cx, "f");
            let text = test.update(cx, |window, cx| {
                window.focused_input(cx).map(|input| input.value(cx))
            });
            assert_eq!(text.as_deref(), Some("fff"), "{key}, {repeated}");
            // One dialog is open at most.
            test.update(cx, |window, cx| window.press("cmd-a", cx));
            test.update(cx, |window, cx| window.press("backspace", cx));
            test.update(cx, |window, cx| window.press("escape", cx));
            assert!(
                !test.update(cx, |window, cx| window.has_active_dialog(cx)),
                "{key}, {repeated}"
            );
        }
    }

    #[gpui_kit::test]
    fn a_held_key_does_not_open_a_menu_again(cx: &mut TestAppContext) {
        for key in ["enter", "space"] {
            let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
            let items = |cx: &mut TestAppContext| {
                test.update(cx, |window, _| {
                    window.find_all_by_role(gpui_kit::Role::MenuItem).len()
                })
            };
            test.focus(cx, "sort");
            assert_eq!(items(cx), 0);
            test.update(cx, |window, cx| window.press(key, cx));
            assert!(items(cx) > 0);
            test.update(cx, |window, cx| window.press("down", cx));
            test.hold(cx, key);
            assert_eq!(items(cx), 0, "{key}");
        }
    }

    #[gpui_kit::test]
    fn the_keys_work_after_a_button_disappears(cx: &mut TestAppContext) {
        for id in ["mark-known", "show-new", "check-ports", "close-details"] {
            let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
            test.update(cx, |window, cx| window.press("down", cx));
            test.focus(cx, id);
            test.update(cx, |window, cx| window.press("enter", cx));
            test.update(cx, |window, cx| window.press("cmd-1", cx));
            assert_eq!(page(&test, cx), Page::Diagnosis, "{id}");
        }
    }

    #[gpui_kit::test]
    fn the_keys_work_after_the_user_forgets_a_device(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
        test.update(cx, |window, cx| window.press("down", cx));
        test.focus(cx, "forget");
        test.update(cx, |window, cx| window.press("enter", cx));
        // The Tab key moves the focus from “Cancel” to “Forget”.
        test.update(cx, |window, cx| window.press("tab", cx));
        test.update(cx, |window, cx| window.press("enter", cx));
        cx.executor().advance_clock(2 * DIALOG_EXIT);
        cx.run_until_parked();
        test.update(cx, |window, _| assert!(window.try_find("forget").is_none()));
        test.update(cx, |window, cx| window.press("cmd-1", cx));
        assert_eq!(page(&test, cx), Page::Diagnosis);
    }

    #[gpui_kit::test]
    fn the_information_leads_to_the_website(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        test.update(cx, |window, cx| {
            window.dispatch_action(Box::new(About), cx);
        });
        test.update(cx, |window, cx| window.click("website", cx));
        assert_eq!(cx.opened_url().as_deref(), Some(WEBSITE));
    }
}
