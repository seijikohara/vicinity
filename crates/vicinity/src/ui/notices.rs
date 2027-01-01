//! Messages about finished operations.

use gpui_kit::{
    App, IntoElement as _, ParentElement as _, Rems, SharedString, Styled as _, Window,
    component::{
        StyledExt as _, WindowExt as _,
        notification::{Notification, NotificationType},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    rems, text,
};

/// The height of a line, as in the notifications of GPUI Kit.
const LINE_HEIGHT: Rems = rems(1.25);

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

/// Creates a message whose texts VoiceOver reads.
///
/// The title and the message of the `Notification` are strings without a node.
fn notice(
    kind: NotificationType,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
) -> Notification {
    let (title, message) = (title.into(), message.into());
    Notification::new()
        .id::<Notice>()
        .with_type(kind)
        .content(move |_, _, _| {
            let line = || div().text_sm().line_height(LINE_HEIGHT);
            v_flex()
                .child(line().font_semibold().child(text!(title.clone())))
                .when(!message.is_empty(), |this| {
                    this.child(line().child(text!(message.clone())))
                })
                .into_any_element()
        })
}
