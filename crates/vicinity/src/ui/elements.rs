//! Small elements that several parts of the window share.

use std::panic::Location;

use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Rems, Role, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Text, Window,
    component::{
        ActiveTheme as _, Icon, IconName as KitIcon, Sizable as _, StyledExt as _,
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
    px, rems, text,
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

/// Creates a text that VoiceOver reads. GPUI creates no accessibility node for a
/// plain string.
///
/// The place of the call identifies the text. A call that runs several times needs
/// a parent with a different ID each time.
#[track_caller]
pub fn readable(text: impl Into<SharedString>) -> Text {
    Text::new(ElementId::CodeLocation(*Location::caller()), text.into())
}

/// Creates a text that VoiceOver reads, unless the text is empty.
pub fn optional_text(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Text {
    let text = text.into();
    if text.is_empty() {
        Text::new_inaccessible(text)
    } else {
        Text::new(id.into(), text)
    }
}

/// Shows secondary information. The place of the call identifies the text, as in
/// [`readable`].
///
/// The `Label` of GPUI Kit needs a name of its own for each use in a loop. It
/// accepts no other elements next to its text.
#[track_caller]
pub fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    caption_style(cx).child(readable(text))
}

/// Shows a [`caption`] inside an element with a name, such as a button or a row.
///
/// VoiceOver reads only the name and the description of such an element. The caller
/// adds the text to one of them.
pub fn button_caption(text: impl Into<SharedString>, cx: &App) -> Div {
    caption_style(cx).child(text.into())
}

fn caption_style(cx: &App) -> Div {
    div()
        .text_size(CAPTION)
        .text_color(cx.theme().muted_foreground)
}

/// Shows an icon in the color of secondary information.
pub fn quiet_icon(icon: IconName, cx: &App) -> Icon {
    Icon::new(icon)
        .small()
        .text_color(cx.theme().muted_foreground)
}

/// Shows a short state, such as "New", in the color of `tag`.
///
/// All badges are inside an element with a name. The caller adds the text to the
/// name for VoiceOver.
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
            .title(EmptyTitle::new().text_size(TITLE).child(text!(title)))
            .when_some(explanation, |this, text| {
                this.description(EmptyDescription::new().text_size(BODY).child(text!(text)))
            }),
    )
}

/// Shows that a page reads its content.
pub fn reading(text: impl Into<SharedString>) -> Empty {
    Empty::new().size_full().header(
        EmptyHeader::new()
            .media(EmptyMedia::new().child(Spinner::new()))
            .description(EmptyDescription::new().text_size(BODY).child(text!(text))),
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
///
/// VoiceOver does not read the `error` of the field. The description shows the same
/// icon and the same text.
pub fn field(problem: Option<&str>) -> Field {
    Field::new()
        .label_indent(false)
        .flex_none()
        .when_some(problem, |this, problem| {
            let problem = SharedString::from(format!("{problem}."));
            this.description_fn(move |_, cx| {
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .text_color(cx.theme().danger)
                    .child(Icon::new(KitIcon::CircleX).xsmall())
                    .child(div().min_w_0().child(text!(problem.clone())))
            })
        })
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

/// Shows the text of a [`banner`]. The place of the call identifies the text, as in
/// [`readable`].
#[track_caller]
pub fn banner_text(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().child(readable(text))
}

/// Shows the name of a part of a page.
///
/// GPUI Kit has no component for a heading.
pub fn section(title: impl Into<SharedString>) -> impl IntoElement {
    let title = title.into();
    div()
        .id(title.clone())
        .role(Role::Heading)
        .aria_label(title.clone())
        .text_size(BODY)
        .font_semibold()
        .child(title)
}

/// Shows values with their names in two columns. The place of the call identifies
/// the texts, as in [`readable`]. Each value has a parent with an ID of its own.
#[track_caller]
pub fn facts<N: Into<SharedString>, V: IntoElement>(
    rows: impl IntoIterator<Item = (N, V)>,
) -> Stateful<Div> {
    let id = ElementId::CodeLocation(*Location::caller());
    let list = DescriptionList::new()
        .bordered(false)
        .columns(1)
        .small()
        .label_width(FACT_NAME_WIDTH)
        .children(rows.into_iter().enumerate().map(|(index, (name, value))| {
            let name = optional_text(("name", index), name);
            let name = div().text_size(BODY).child(name);
            let value = div()
                .id(("value", index))
                .text_size(BODY)
                .font_features(tabular())
                .child(value.into_any_element());
            DescriptionItem::new(name.into_any_element()).value(value.into_any_element())
        }));
    div().id(id).child(list)
}

/// Shows a part of a page that the user opens and closes. VoiceOver reads `label` and the
/// state instead of `title`, so `label` contains all texts of `title`.
pub fn disclosure(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    title: impl IntoElement,
    content: impl IntoElement,
    is_open: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Accordion {
    // macOS does not get the state of an accordion, and its item has no description.
    let state = if is_open { "Expanded" } else { "Collapsed" };
    let label = format!("{}, {state}", label.into());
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
