//! Small elements that several parts of the window share.

use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, Hsla, InteractiveElement, IntoElement, ParentElement as _,
    Rems, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, spinner::Spinner, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, relative, rems, transparent_black,
};

use super::notices;
use crate::{
    assets::IconName,
    theme::{BODY, CAPTION, TITLE, tabular},
};

/// The widest line of an explanation.
const EXPLANATION_WIDTH: f32 = 440.;
/// The width of the names in a list of facts.
const FACT_NAME_WIDTH: Rems = rems(6.);

/// Lets the Tab key reach an element, and shows a border around the element with
/// the keyboard focus.
pub fn tab_stop<E: InteractiveElement + Styled>(element: E, cx: &App) -> E {
    let ring = cx.theme().ring;
    element
        .tab_index(0)
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |this| this.border_color(ring))
}

/// Shows secondary information.
pub fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(CAPTION)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Shows an icon in the color of secondary information.
pub fn quiet_icon(icon: IconName, cx: &App) -> Icon {
    Icon::new(icon)
        .small()
        .text_color(cx.theme().muted_foreground)
}

/// Shows a short state, such as "New".
pub fn badge(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_none()
        .max_w_64()
        .truncate()
        .px_1p5()
        .rounded_sm()
        .border_1()
        .border_color(color.opacity(0.4))
        .bg(color.opacity(0.08))
        .text_size(CAPTION)
        .text_color(color)
        .child(text.into())
}

/// Shows an explanation in the middle of a page without content.
pub struct Placeholder {
    icon: IconName,
    title: SharedString,
    explanation: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl Placeholder {
    pub fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self {
            icon,
            title: title.into(),
            explanation: None,
            actions: Vec::new(),
        }
    }

    /// Explains why the page is empty, or what the user can do.
    pub fn explanation(mut self, text: impl Into<SharedString>) -> Self {
        self.explanation = Some(text.into());
        self
    }

    /// Adds a button.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }

    pub fn render(self, cx: &App) -> Div {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .p_6()
            .child(
                Icon::new(self.icon)
                    .size_8()
                    .text_color(cx.theme().muted_foreground.opacity(0.6)),
            )
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_size(TITLE)
                            .font_semibold()
                            .text_center()
                            .child(self.title),
                    )
                    .children(self.explanation.map(|text| {
                        div()
                            .max_w(px(EXPLANATION_WIDTH))
                            .text_size(BODY)
                            .line_height(relative(1.5))
                            .text_center()
                            .text_color(cx.theme().muted_foreground)
                            .child(text)
                    })),
            )
            .when(!self.actions.is_empty(), |this| {
                this.child(h_flex().gap_2().pt_1().children(self.actions))
            })
    }
}

/// Shows that a page reads its content.
pub fn reading(text: impl Into<SharedString>, cx: &App) -> Div {
    h_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .text_size(BODY)
        .text_color(cx.theme().muted_foreground)
        .child(Spinner::new().small())
        .child(text.into())
}

/// Shows an important state above the content of a page.
pub fn banner(icon: IconName, color: Hsla, content: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .flex_none()
        .min_h_10()
        .gap_2()
        .px_4()
        .py_1p5()
        .border_b_1()
        .border_color(cx.theme().border)
        .bg(color.opacity(0.08))
        .text_size(BODY)
        .child(Icon::new(icon).small().text_color(color))
        .child(content)
}

/// Shows the name of a part of a page.
pub fn section(title: impl Into<SharedString>) -> impl IntoElement {
    let title = title.into();
    div()
        .id(title.clone())
        .role(Role::Heading)
        .text_size(BODY)
        .font_semibold()
        .child(title)
}

/// Shows a value with its name in two columns.
pub fn fact(name: impl Into<SharedString>, value: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .items_start()
        .gap_3()
        .text_size(BODY)
        .child(
            div()
                .flex_none()
                .w(FACT_NAME_WIDTH)
                .text_color(cx.theme().muted_foreground)
                .child(name.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_features(tabular())
                .child(value.into_any_element()),
        )
}

/// Copies a text, and confirms the copy.
pub fn copy(
    text: impl Into<String>,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
    notices::done(title, message, window, cx);
}
