//! The speed test, its result, and its effect on the other measurements.

use gpui_kit::{
    App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    TestSupportExt as _,
    component::{
        ActiveTheme as _, Icon, Sizable as _, button::Button, h_flex, spinner::Spinner, v_flex,
    },
    div,
};
use jiff::Timestamp;
use vicinity_core::diagnosis::Evidence;
use vicinity_macos::LONGEST_TEST;

use super::{
    DiagnosisPage,
    findings::{paragraph, render_evidence},
};
use crate::{
    assets::IconName,
    format,
    model::{AFTER_EFFECT, SpeedMeter, SpeedResult},
    theme::{BODY, CAPTION},
    ui::elements::{caption, quiet_icon, section},
};

/// The speed, in Mbit/s, of the example for the amount of the data.
const EXAMPLE_SPEED: u64 = 100;

/// Shows the button and the latest result. The text next to the button names the
/// servers and the amount of the data before the user starts a test.
pub(super) fn render(page: &DiagnosisPage, cx: &mut Context<DiagnosisPage>) -> Div {
    let speed = page.speed.read(cx);
    let is_running = speed.is_running();
    let result = speed.record().result.as_ref();
    let has_result = result.is_some();
    let values = result.map(|result| {
        let values = result.speed.values().into_iter();
        let values: Vec<_> = values
            .map(|(label, value)| Evidence {
                label: label.into(),
                value,
            })
            .collect();
        render_evidence(&values, cx)
    });
    let result = result.map(|result| render_result(result, cx));
    let error = speed.error().map(|error| render_error(error, cx));
    let button = if is_running {
        Button::new("speed-test")
            .label("Stop")
            .icon(IconName::CircleStop)
            .on_click(cx.listener(|this, _, _, cx| {
                this.speed
                    .update(cx, |speed, cx| speed.stop(Timestamp::now(), cx));
            }))
    } else {
        let label = if has_result {
            "Measure the speed again"
        } else {
            "Measure the speed"
        };
        Button::new("speed-test")
            .label(label)
            .icon(IconName::Activity)
            .on_click(cx.listener(|this, _, _, cx| {
                this.speed
                    .update(cx, |speed, cx| speed.start(Timestamp::now(), cx));
            }))
    };
    let description = v_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .children(result)
        .children(error)
        .child(
            paragraph(explanation())
                .id("speed-explanation")
                .test_support()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            h_flex()
                .gap_3()
                .child(button.outline().small())
                .children(is_running.then(|| {
                    h_flex()
                        .gap_2()
                        .child(Spinner::new().small())
                        .child(caption("Measuring the speed…", cx))
                })),
        );
    v_flex().gap_2().child(section("Speed")).child(
        h_flex()
            .items_start()
            .gap_6()
            .child(description)
            .children(values),
    )
}

fn explanation() -> String {
    const BITS_PER_BYTE: u64 = 8;
    let seconds = LONGEST_TEST.as_secs();
    format!(
        "The test connects to servers of Apple. It sends and receives as much data as your \
         connection permits for up to {seconds} seconds. At {EXAMPLE_SPEED} Mbit/s, the test uses \
         up to {} MB in each direction. Other devices on your network can be slower during the \
         test.",
        EXAMPLE_SPEED * seconds / BITS_PER_BYTE
    )
}

fn render_result(result: &SpeedResult, cx: &App) -> impl IntoElement + use<> {
    v_flex()
        .id("speed-result")
        .test_support()
        .gap_2()
        .child(paragraph(result.explanation.clone()))
        .child(caption(
            format!("Measured on {}", format::date_time(result.at)),
            cx,
        ))
}

fn render_error(error: &str, cx: &App) -> impl IntoElement + use<> {
    let color = cx.theme().red;
    h_flex()
        .id("speed-error")
        .test_support()
        .items_start()
        .gap_1p5()
        .text_size(BODY)
        .text_color(color)
        .child(Icon::new(IconName::CircleAlert).small().mt_0p5())
        .child(div().flex_1().min_w_0().child(format!("{error}.")))
}

/// Separates the effect of a test from a problem of the connection. `at` is the
/// time of the latest measurement.
pub(super) fn render_effect(
    speed: &SpeedMeter,
    at: Timestamp,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    speed.record().affects(at).then(|| {
        h_flex()
            .id("speed-effect")
            .test_support()
            .items_start()
            .gap_1p5()
            .text_size(CAPTION)
            .child(quiet_icon(IconName::Activity, cx).xsmall().mt_0p5())
            .child(
                caption(
                    format!(
                        "The speed test makes all answers slower. The response times and the \
                         findings describe your usual connection again {} minutes after the test.",
                        AFTER_EFFECT.as_mins()
                    ),
                    cx,
                )
                .flex_1()
                .min_w_0(),
            )
    })
}
