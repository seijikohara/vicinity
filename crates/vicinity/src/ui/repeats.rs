//! The repetitions of a key that the user holds.

use gpui_kit::{
    App, FocusHandle, Global, InteractiveElement, KeyDownEvent, KeyUpEvent, Window,
    component::WindowExt as _,
};

/// The latest key that the user pressed for the element with the keyboard focus.
/// The value is absent for a key that performed a command.
#[derive(Default)]
struct Press(Option<(String, Option<FocusHandle>)>);

impl Global for Press {}

/// Keeps the text of the fields in `element` while a key from another place
/// repeats.
///
/// A command such as ⌘F moves the focus into a field. If the user releases the
/// Command key first, macOS repeats the letter without the Command key.
pub fn ignore_foreign_repeats<E: InteractiveElement>(element: E) -> E {
    element
        .capture_key_down(on_key_down)
        .capture_key_up(on_key_up)
}

fn on_key_down(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let press = Some((event.keystroke.key.clone(), window.focused(cx)));
    if !event.is_held {
        cx.set_global(Press(press));
    } else if cx.default_global::<Press>().0 != press && window.has_focused_input(cx) {
        window.prevent_default();
        cx.stop_propagation();
    }
}

fn on_key_up(event: &KeyUpEvent, _: &mut Window, cx: &mut App) {
    let press = cx.default_global::<Press>();
    // The user can press the next key before the release of the previous key.
    if (press.0.as_ref()).is_some_and(|(key, _)| *key == event.keystroke.key) {
        press.0 = None;
    }
}
