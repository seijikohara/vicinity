//! The pages of the window, and the current network.

use gpui_kit::{
    App, Context, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Rems, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    component::{
        Icon, Sizable as _, StyledExt as _, h_flex,
        sidebar::{Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem},
        tag::Tag,
        v_flex,
    },
    div, px, rems, text,
};
use vicinity_core::{
    diagnosis::Health,
    network::{InterfaceKind, NetworkConfiguration},
};

use super::{
    Page, Shell,
    elements::{badge, button_caption, caption, quiet_icon},
    pages::{health_icon, problem_text},
};
use crate::{
    assets::IconName,
    format,
    model::{Connection, Devices},
    theme::{BODY, health_color, tabular},
};

/// The width that shows the name of the network in most cases.
const WIDTH: Pixels = px(220.);
/// The width that shows the number of the devices next to a badge. A large text
/// needs more space.
const ROW_WIDTH: Rems = rems(11.5);

/// Returns the width of the sidebar.
pub fn width(window: &Window) -> Pixels {
    WIDTH.max(ROW_WIDTH.to_pixels(window.rem_size()))
}

impl Page {
    /// The pages in the order of the sidebar.
    pub const ALL: [Self; 4] = [Self::Diagnosis, Self::Devices, Self::Wifi, Self::Interfaces];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Diagnosis => "Diagnosis",
            Self::Devices => "Devices",
            Self::Wifi => "Wi-Fi",
            Self::Interfaces => "Interfaces",
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Self::Diagnosis => IconName::Activity,
            Self::Devices => IconName::MonitorSmartphone,
            Self::Wifi => IconName::Wifi,
            Self::Interfaces => IconName::Network,
        }
    }
}

impl Shell {
    pub(super) fn render_sidebar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let pages = Page::ALL.map(|page| self.page_item(page, cx));
        // GPUI Kit remembers the row with the latest keyboard focus. After a command
        // key, the Enter key would show the page of the row. A new name removes the
        // memory.
        div()
            .id(("pages", self.visits()))
            .role(Role::Navigation)
            .aria_label("Pages")
            .flex_none()
            .h_full()
            .child(
                Sidebar::new("sidebar")
                    .collapsible(SidebarCollapsible::None)
                    .w(width(window))
                    .child(SidebarMenu::new().gap_1().children(pages))
                    .footer(self.render_network(cx)),
            )
    }

    fn page_item(&self, page: Page, cx: &mut Context<Self>) -> SidebarMenuItem {
        let connection = self.connection.clone();
        let devices = self.devices.clone();
        // The marks on the right have no node of their own.
        let counts = (page == Page::Devices)
            .then(|| DeviceCounts::of(&devices, cx))
            .flatten();
        let (all, new) = counts.map_or((None, None), |counts| (Some(counts.all), counts.new));
        let problem = (page == Page::Diagnosis)
            .then(|| problem_text(problem(&self.connection, cx)?))
            .flatten();
        let texts = [
            Some(page.label().to_owned()),
            all,
            new,
            problem.map(Into::into),
        ];
        let name = texts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        SidebarMenuItem::new(page.label())
            .id(page.label())
            .accessibility_label(name)
            .icon(Icon::new(page.icon()).small())
            .active(page == self.page())
            .text_size(BODY)
            .suffix(move |_, cx| {
                match page {
                    Page::Diagnosis => problem_mark(&connection, cx),
                    Page::Devices => device_count(&devices, cx),
                    Page::Wifi | Page::Interfaces => None,
                }
                .unwrap_or_else(div)
            })
            .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx)))
    }

    fn render_network(&self, cx: &App) -> impl IntoElement + use<> {
        let snapshot = self.connection.read(cx).snapshot();
        let ssid = snapshot.and_then(|snapshot| snapshot.wifi.as_ref()?.ssid.clone());
        let interface = self.devices.read(cx).interface();
        let (icon, name) = match interface.map(|interface| interface.kind) {
            Some(InterfaceKind::WiFi) => (
                IconName::Wifi,
                ssid.map_or(SharedString::from("Wi-Fi"), Into::into),
            ),
            Some(_) => (IconName::Cable, "Ethernet".into()),
            None => (IconName::WifiOff, "Not connected".into()),
        };
        let address = interface
            .and_then(|interface| interface.ipv4.first())
            .map(|network| network.address.to_string());
        let vpn = snapshot
            .map(|snapshot| &snapshot.configuration)
            .and_then(NetworkConfiguration::vpn);
        h_flex()
            .id("network")
            .role(Role::Group)
            .aria_label("Current network")
            .flex_1()
            .min_w_0()
            .items_start()
            .gap_2()
            .px_2()
            .child(quiet_icon(icon, cx).mt_0p5())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(BODY)
                            .font_medium()
                            .truncate()
                            .child(text!(name)),
                    )
                    .children(address.map(|address| {
                        caption(format!("This Mac: {address}"), cx).font_features(tabular())
                    }))
                    .children(vpn.map(|vpn| {
                        let text = if vpn.carries_all_traffic {
                            "VPN carries all traffic"
                        } else {
                            "VPN is on"
                        };
                        h_flex()
                            .gap_1()
                            .child(quiet_icon(IconName::Lock, cx).xsmall())
                            .child(caption(text, cx))
                    })),
            )
    }
}

/// Returns the worst state of the connection, if the connection has a problem.
fn problem(connection: &Entity<Connection>, cx: &App) -> Option<Health> {
    let diagnosis = connection.read(cx).diagnosis()?;
    let health = diagnosis.stages.iter().map(|part| part.health).max()?;
    (health >= Health::Impaired).then_some(health)
}

/// Shows that the connection has a problem.
fn problem_mark(connection: &Entity<Connection>, cx: &App) -> Option<Div> {
    let health = problem(connection, cx)?;
    let icon = Icon::new(health_icon(health));
    Some(div().child(icon.small().text_color(health_color(health, cx))))
}

/// The texts with the number of the devices.
struct DeviceCounts {
    all: String,
    new: Option<String>,
}

impl DeviceCounts {
    fn of(devices: &Entity<Devices>, cx: &App) -> Option<Self> {
        let devices = devices.read(cx);
        let new = devices.new_count();
        Some(Self {
            all: format::digits(devices.record()?.devices.len()),
            new: (new > 0).then(|| format!("{new} new")),
        })
    }
}

/// Shows the number of the devices, and of the new devices.
fn device_count(devices: &Entity<Devices>, cx: &App) -> Option<Div> {
    let counts = DeviceCounts::of(devices, cx)?;
    Some(
        h_flex()
            .flex_none()
            .gap_1p5()
            .children(counts.new.map(|new| badge(new, Tag::primary())))
            .child(button_caption(counts.all, cx).font_features(tabular())),
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ElementId, TestAppContext, test::TestWindowExt as _};

    use super::*;
    use crate::{demo::DemoEngine, ui::testing::TestWindow};

    /// The row of a page, inside the first menu of the sidebar.
    fn row(page: Page) -> ElementId {
        ElementId::NamedChild(ElementId::from(page.label()).into(), "0".into())
    }

    /// Returns the page of the window, and the selected row of the sidebar.
    fn selection(test: &TestWindow, cx: &mut TestAppContext) -> (Page, Vec<Page>) {
        let page = cx.update(|cx| test.shell.read(cx).page());
        let rows = test.update(cx, |window, _| {
            Page::ALL
                .into_iter()
                .filter(|page| {
                    let item = window.within(row(*page)).find("sidebar-item");
                    // The name of the devices ends with their number.
                    assert!(item.label().unwrap().starts_with(page.label()));
                    item.selected() == Some(true)
                })
                .collect()
        });
        (page, rows)
    }

    #[gpui_kit::test]
    fn a_click_shows_a_page(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        test.update(cx, |window, cx| {
            window.within(row(Page::Devices)).click("sidebar-item", cx);
        });
        assert_eq!(selection(&test, cx), (Page::Devices, vec![Page::Devices]));
        // The keys reach the list of the page without another click.
        test.update(cx, |window, cx| window.press("down", cx));
        test.update(cx, |window, _| {
            assert_eq!(window.find(("device", 0_usize)).selected(), Some(true));
        });
    }

    #[gpui_kit::test]
    fn a_click_on_the_current_page_returns_the_focus(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
        test.update(cx, |window, cx| window.press("cmd-f", cx));
        test.update(cx, |window, cx| {
            window.within(row(Page::Devices)).click("sidebar-item", cx);
        });
        test.update(cx, |window, cx| window.press("down", cx));
        test.update(cx, |window, _| {
            assert_eq!(window.find(("device", 0_usize)).selected(), Some(true));
        });
    }

    #[gpui_kit::test]
    fn the_command_keys_show_the_pages(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
        for (key, page) in ["cmd-1", "cmd-2", "cmd-3", "cmd-4"]
            .into_iter()
            .zip(Page::ALL)
        {
            test.update(cx, |window, cx| window.press(key, cx));
            assert_eq!(selection(&test, cx), (page, vec![page]));
        }
    }

    /// Moves the keyboard focus to the pages, which are one stop of the Tab key.
    fn focus_pages(test: &TestWindow, cx: &mut TestAppContext) {
        const STOPS: usize = 60;
        for _ in 0..STOPS {
            test.update(cx, |window, cx| window.press("tab", cx));
            let is_focused = test.update(cx, |window, _| window.find(0_usize).focused());
            if is_focused == Some(true) {
                return;
            }
        }
        panic!("the Tab key does not reach the pages");
    }

    #[gpui_kit::test]
    fn the_arrow_keys_and_enter_show_a_page(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        focus_pages(&test, cx);
        test.update(cx, |window, cx| window.press("down", cx));
        test.update(cx, |window, cx| window.press("down", cx));
        assert_eq!(selection(&test, cx).0, Page::Diagnosis);
        test.update(cx, |window, cx| window.press("enter", cx));
        assert_eq!(selection(&test, cx), (Page::Wifi, vec![Page::Wifi]));
    }

    #[gpui_kit::test]
    fn the_enter_key_keeps_the_page_of_a_command_key(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        focus_pages(&test, cx);
        test.update(cx, |window, cx| window.press("down", cx));
        test.update(cx, |window, cx| window.press("enter", cx));
        assert_eq!(selection(&test, cx).0, Page::Devices);
        test.update(cx, |window, cx| window.press("cmd-4", cx));
        focus_pages(&test, cx);
        test.update(cx, |window, cx| window.press("enter", cx));
        assert_eq!(selection(&test, cx).0, Page::Interfaces);
    }
}
