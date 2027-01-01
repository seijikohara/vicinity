//! The dialogs of the window.

mod settings;

use gpui_kit::{
    App, Entity, ParentElement as _, Styled as _, Window,
    component::{
        Sizable as _, WindowExt as _,
        button::{Button, ButtonVariant},
        dialog::{DialogEntrance, DialogFooter},
        v_flex,
    },
    px, text,
};
use vicinity_core::device::DeviceKey;

use super::elements::caption;
use crate::{BUILD, VERSION, actions::WEBSITE, model::Devices, theme::BODY};

pub use settings::open as settings;

/// The page with the license.
const LICENSE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");

/// The width of the information about the app.
const ABOUT_WIDTH: f32 = 400.;

/// Shows the version and the license of the app.
pub fn about(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let content = v_flex()
            .gap_2()
            .text_size(BODY)
            .child(text!(format!("Version {VERSION}")))
            .children(BUILD.map(|build| caption(build, cx)))
            .child(text!(
                "Shows the devices of your network, and finds out why a connection is slow."
            ))
            .child(caption(
                "Free software with the MIT license. All measurements and records stay on this \
                 Mac.",
                cx,
            ));
        dialog
            .title("About Vicinity")
            .w(px(ABOUT_WIDTH))
            .entrance(DialogEntrance::FadeSlide)
            .child(content)
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("license")
                            .outline()
                            .small()
                            .label("License")
                            .on_click(|_, _, cx| cx.open_url(LICENSE)),
                    )
                    .child(
                        Button::new("website")
                            .outline()
                            .small()
                            .label("Vicinity on GitHub")
                            .on_click(|_, _, cx| cx.open_url(WEBSITE)),
                    ),
            )
    });
}

/// Asks whether the app removes a device from the list.
pub fn forget(
    devices: &Entity<Devices>,
    key: DeviceKey,
    name: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let devices = devices.clone();
    let title = format!("Forget {name}?");
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let devices = devices.clone();
        dialog
            .title(title.clone())
            .description(
                "Vicinity removes the name, the notes, and the history. \
                 If the next scan finds the device again, the device is new.",
            )
            .confirm()
            .ok_text("Forget")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, _, cx| {
                devices.update(cx, |devices, cx| devices.forget(&key, cx));
                true
            })
    });
}
