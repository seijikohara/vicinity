//! The pages of the window, and the current network.

use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Rems, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
    px, rems,
};
use vicinity_core::{
    diagnosis::Health,
    network::{InterfaceKind, NetworkConfiguration},
};

use super::{
    Page, Shell,
    elements::{badge, caption, quiet_icon, tab_stop},
};
use crate::{
    assets::IconName,
    format,
    theme::{BODY, CAPTION, health_color, tabular},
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
        let pages = Page::ALL.map(|page| self.render_page_row(page, cx));
        let theme = cx.theme();
        v_flex()
            .flex_none()
            .w(width(window))
            .h_full()
            .justify_between()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(
                v_flex()
                    .id("pages")
                    .role(Role::TabList)
                    .aria_label("Pages")
                    .py_2()
                    .gap_px()
                    .children(pages),
            )
            .child(self.render_network(cx))
    }

    fn render_page_row(&self, page: Page, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_selected = page == self.page();
        let theme = cx.theme();
        tab_stop(h_flex().id(page.label()).test_support(), cx)
            .role(Role::Tab)
            .aria_label(page.label())
            .aria_selected(is_selected)
            .h(px(32.))
            .mx_2()
            .px_2()
            .gap_2()
            .rounded(theme.radius)
            .text_size(BODY)
            .cursor_default()
            .when(is_selected, |this| {
                this.bg(theme.sidebar_accent).font_medium()
            })
            .when(!is_selected, |this| {
                this.hover(|this| this.bg(theme.sidebar_accent.opacity(0.5)))
            })
            .child(Icon::new(page.icon()).small().text_color(if is_selected {
                theme.primary
            } else {
                theme.muted_foreground
            }))
            .child(div().flex_1().child(page.label()))
            .children(self.render_page_state(page, cx))
            .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx)))
    }

    /// Shows what the user should notice before the page opens.
    fn render_page_state(&self, page: Page, cx: &App) -> Option<impl IntoElement + use<>> {
        let theme = cx.theme();
        let state = h_flex().flex_none().gap_1p5();
        match page {
            Page::Diagnosis => {
                let diagnosis = self.connection.read(cx).diagnosis()?;
                let health = diagnosis.stages.iter().map(|part| part.health).max()?;
                let icon = match health {
                    Health::Impaired => IconName::TriangleAlert,
                    Health::Failed => IconName::CircleAlert,
                    _ => return None,
                };
                Some(state.child(Icon::new(icon).small().text_color(health_color(health, cx))))
            }
            Page::Devices => {
                let devices = self.devices.read(cx);
                let count = devices.record()?.devices.len();
                let new = devices.new_count();
                Some(
                    state
                        .when(new > 0, |this| {
                            this.child(badge(format!("{new} new"), theme.primary))
                        })
                        .child(caption(format::digits(count), cx).font_features(tabular())),
                )
            }
            Page::Wifi | Page::Interfaces => None,
        }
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
            .items_start()
            .gap_2()
            .px_4()
            .py_3()
            .child(quiet_icon(icon, cx).mt_0p5())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_size(BODY).font_medium().truncate().child(name))
                    .children(address.map(|address| {
                        div()
                            .text_size(CAPTION)
                            .text_color(cx.theme().muted_foreground)
                            .font_features(tabular())
                            .child(format!("This Mac: {address}"))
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
