//! Messages about finished operations.

use gpui_kit::{
    App, SharedString, Window,
    component::{
        WindowExt as _,
        notification::{Notification, NotificationType},
    },
};

/// The identity of the messages. A new message replaces the previous one.
struct Notice;

/// Informs the user that an operation ended.
pub fn done(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    window.push_notification(notice(NotificationType::Success, title, message), cx);
}

/// Informs the user about an error. The message stays until the user closes it.
pub fn failed(
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let notice = notice(NotificationType::Error, title, message);
    window.push_notification(notice.autohide(false), cx);
}

fn notice(
    kind: NotificationType,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
) -> Notification {
    let message = message.into();
    let notice = Notification::new()
        .id::<Notice>()
        .with_type(kind)
        .title(title);
    if message.is_empty() {
        notice
    } else {
        notice.message(message)
    }
}
