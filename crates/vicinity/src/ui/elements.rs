//! Small elements that several parts of the window share.

use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Rems, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _, StyledExt as _,
        accordion::Accordion,
        alert::Alert,
        description_list::{DescriptionItem, DescriptionList},
        empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
        form::Field,
        h_flex,
        spinner::Spinner,
        tag::Tag,
    },
    div,
    prelude::FluentBuilder as _,
    px, rems,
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

/// Shows secondary information.
///
/// The `Label` of GPUI Kit needs a name of its own for each use in a loop. It
/// accepts no other elements next to its text.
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

/// Shows a short state, such as "New", in the color of `tag`.
pub fn badge(text: impl Into<SharedString>, tag: Tag) -> Tag {
    tag.outline()
        .small()
        .flex_none()
        .max_w_64()
        .text_size(CAPTION)
        .child(div().truncate().child(text.into()))
}

/// Shows an explanation in the middle of a page without content.
pub fn empty(
    icon: IconName,
    title: impl Into<SharedString>,
    explanation: Option<SharedString>,
) -> Empty {
    let media = EmptyMedia::new()
        .with_variant(EmptyMediaVariant::Icon)
        .child(Icon::new(icon));
    Empty::new().size_full().header(
        EmptyHeader::new()
            .max_w(px(EXPLANATION_WIDTH))
            .media(media)
            .title(EmptyTitle::new().text_size(TITLE).child(title.into()))
            .when_some(explanation, |this, text| {
                this.description(EmptyDescription::new().text_size(BODY).child(text))
            }),
    )
}

/// Shows that a page reads its content.
pub fn reading(text: impl Into<SharedString>) -> Empty {
    Empty::new().size_full().header(
        EmptyHeader::new()
            .media(EmptyMedia::new().child(Spinner::new()))
            .description(EmptyDescription::new().text_size(BODY).child(text.into())),
    )
}

/// Shows why an operation failed, next to its button. `reason` has no full stop.
pub fn failure(id: &'static str, reason: &str) -> impl IntoElement + use<> {
    let alert = Alert::error("failure", format!("{reason}."))
        .small()
        .icon(IconName::CircleAlert)
        .text_size(BODY);
    div().id(id).test_support().child(alert)
}

/// Shows an input with the reason why its text is not valid. `problem` has no
/// full stop.
pub fn field(problem: Option<&str>) -> Field {
    Field::new()
        .label_indent(false)
        .flex_none()
        .when_some(problem, |this, problem| this.error(format!("{problem}.")))
}

/// Shows an important state above the content of a page.
pub fn notice(alert: Alert, icon: IconName) -> AnyElement {
    alert
        .banner()
        .small()
        .icon(icon)
        .text_size(BODY)
        .into_any_element()
}

/// Shows an important state with buttons above the content of a page.
///
/// The `Alert` of GPUI Kit accepts only a text and a button that closes it. The
/// buttons here solve the problem, so the alert cannot replace the element.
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
///
/// GPUI Kit has no component for a heading.
pub fn section(title: impl Into<SharedString>) -> impl IntoElement {
    let title = title.into();
    div()
        .id(title.clone())
        .role(Role::Heading)
        .text_size(BODY)
        .font_semibold()
        .child(title)
}

/// Shows values with their names in two columns.
pub fn facts<N: Into<SharedString>, V: IntoElement>(
    rows: impl IntoIterator<Item = (N, V)>,
) -> DescriptionList {
    DescriptionList::new()
        .bordered(false)
        .columns(1)
        .small()
        .label_width(FACT_NAME_WIDTH)
        .children(rows.into_iter().map(|(name, value)| {
            let name = div().text_size(BODY).child(name.into());
            let value = div()
                .text_size(BODY)
                .font_features(tabular())
                .child(value.into_any_element());
            DescriptionItem::new(name.into_any_element()).value(value.into_any_element())
        }))
}

/// Shows a part of a page that the user opens and closes. A screen reader reads
/// `label` instead of `title`.
pub fn disclosure(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    title: impl IntoElement,
    content: impl IntoElement,
    is_open: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Accordion {
    Accordion::new(id)
        .h_auto()
        .flex_none()
        .item(|item| {
            item.text_size(BODY)
                .accessibility_label(label)
                .title(title)
                .open(is_open)
                .child(content)
        })
        .on_toggle_click(move |open, window, cx| on_change(!open.is_empty(), window, cx))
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
