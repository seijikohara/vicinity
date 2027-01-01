//! The measurements of one part in the latest minutes.
//!
//! The charts of GPUI Kit place the values at equal distances. They cannot show
//! lost requests, the usual range, or the time of a speed test.

use gpui_kit::{
    App, Bounds, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Point as Position, Role, StatefulInteractiveElement as _, Styled as _,
    Window, canvas,
    component::{ActiveTheme as _, h_flex, v_flex},
    div, fill, point,
    prelude::FluentBuilder as _,
    px, size,
};
use jiff::Timestamp;
use vicinity_core::diagnosis::Stage;

use super::DiagnosisPage;
use crate::{
    format,
    model::{Point, SPAN, Series},
    theme::{CAPTION, tabular},
    ui::{
        drawing::{paint_label, paint_text, shape},
        elements::{caption, section},
    },
};

const HEIGHT: f32 = 168.;
/// The space for the numbers of the axis.
const AXIS_WIDTH: f32 = 64.;
/// The space above the highest line, which half of a number needs.
const TOP: f32 = 8.;
/// The height of the area for the lost requests.
const LOSS_HEIGHT: f32 = 14.;
const LOSS_MARK: f32 = 10.;
const LINE_WIDTH: f32 = 1.5;
const DOT: f32 = 3.;
const POINTER_DOT: f32 = 8.;
/// The number of results on each side of a result that define its usual range.
const NEIGHBORS: usize = 10;
/// The share of the results that are below and above the usual range.
const OUTSIDE: f32 = 0.1;
/// The opacity of the area that marks a speed test.
const TEST_OPACITY: f32 = 0.18;
/// The latest result can be this many pixels away from the pointer.
const REACH: f32 = 24.;

/// The unit and the limits of an axis.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    lowest: f32,
    highest: f32,
    unit: &'static str,
}

impl Scale {
    fn new(stage: Stage, points: &[Point]) -> Self {
        /// The usual limits of a radio signal.
        const SIGNAL: (f32, f32) = (-90., -30.);
        /// A smaller scale would show unimportant changes as large ones.
        const SMALLEST: f32 = 4.;
        let unit = unit(stage);
        if stage == Stage::Signal {
            return Self {
                lowest: SIGNAL.0,
                highest: SIGNAL.1,
                unit,
            };
        }
        let values = points.iter().filter_map(|point| point.value);
        Self {
            lowest: 0.,
            highest: round_up(values.fold(SMALLEST, f32::max)),
            unit,
        }
    }

    /// Returns the position of a value between 0 at the bottom and 1.
    fn position(self, value: f32) -> f32 {
        ((value - self.lowest) / (self.highest - self.lowest)).clamp(0., 1.)
    }

    /// Returns the values of the three lines.
    fn ticks(self) -> [f32; 3] {
        [
            self.lowest,
            f32::midpoint(self.lowest, self.highest),
            self.highest,
        ]
    }
}

/// Returns the next number whose half is also short, such as 40 for 31.
fn round_up(value: f32) -> f32 {
    let magnitude = 10_f32.powf(value.log10().floor());
    [1., 2., 4., 6., 8., 10.]
        .into_iter()
        .map(|step| step * magnitude)
        .find(|limit| *limit >= value)
        .unwrap_or(value)
}

const fn unit(stage: Stage) -> &'static str {
    match stage {
        Stage::Signal => "dBm",
        Stage::AccessPoint => "Mbit/s",
        _ => "ms",
    }
}

/// Writes a value with its unit.
fn value(number: f32, unit: &str) -> String {
    if unit == "ms" && number > 0. && number < 10. {
        format!("{number:.1} {unit}")
    } else {
        format!("{number:.0} {unit}")
    }
}

const fn title(stage: Stage) -> &'static str {
    match stage {
        Stage::Signal => "Signal strength",
        Stage::AccessPoint => "Transmit rate to the access point",
        Stage::Router => "Response time of the router",
        Stage::NameResolution => "Response time of the name servers",
        Stage::Provider => "Response time of the provider",
        Stage::Internet => "Response time of the Internet",
    }
}

/// Returns the range that contains the most results around each result.
fn usual_ranges(points: &[Point]) -> Vec<Option<(f32, f32)>> {
    (0..points.len())
        .map(|index| {
            points[index].value?;
            let start = index.saturating_sub(NEIGHBORS);
            let end = (index + NEIGHBORS + 1).min(points.len());
            let mut values: Vec<f32> = points[start..end]
                .iter()
                .filter_map(|point| point.value)
                .collect();
            values.sort_by(f32::total_cmp);
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the number of neighbors is small"
            )]
            let outside = (values.len() as f32 * OUTSIDE) as usize;
            Some((values[outside], values[values.len() - 1 - outside]))
        })
        .collect()
}

/// Shows the results of a part. `tests` contains the start and the end of each
/// speed test, and `now` is the time at the right edge.
pub(super) fn render(
    stage: Stage,
    series: Option<&Series>,
    tests: &[(Timestamp, Timestamp)],
    now: Timestamp,
    is_pointed_at: bool,
    cx: &mut Context<DiagnosisPage>,
) -> impl IntoElement + use<> {
    let points: Vec<Point> = series.into_iter().flat_map(Series::points).collect();
    let lost = points.iter().filter(|point| point.value.is_none()).count();
    let summary = points
        .last()
        .map_or("No results".to_owned(), |latest| match latest.value {
            Some(latest) => format!("Latest: {}", value(latest, unit(stage))),
            None => "Latest: no answer".to_owned(),
        });
    let tests: Vec<_> = tests
        .iter()
        .copied()
        .filter(|(start, end)| *start <= now && now.duration_since(*end) < SPAN)
        .collect();
    let has_tests = !tests.is_empty();
    let scale = Scale::new(stage, &points);
    let label = format!(
        "{}. {summary}. {} without an answer. The axis ends at {}.{}",
        title(stage),
        format::count(lost, "request"),
        value(scale.highest, scale.unit),
        if has_tests {
            " A speed test affects a part of the results."
        } else {
            ""
        }
    );
    let theme = cx.theme();
    let drawing = Drawing {
        scale,
        ranges: usual_ranges(&points),
        points,
        tests,
        now,
        is_pointed_at,
        colors: Colors {
            line: theme.primary,
            grid: theme.border,
            text: theme.muted_foreground,
            loss: theme.red,
            pointer: theme.foreground,
            surface: theme.background,
        },
    };
    v_flex()
        .gap_2()
        .child(
            h_flex()
                .justify_between()
                .child(section(title(stage)))
                .child(caption(summary, cx).font_features(tabular())),
        )
        .child(
            div()
                .id("chart")
                .role(Role::Image)
                .aria_label(label)
                .h(px(HEIGHT))
                .text_size(CAPTION)
                .on_hover(cx.listener(|this, is_hovered, _, cx| {
                    this.is_chart_pointed_at = *is_hovered;
                    cx.notify();
                }))
                .on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), window, cx| drawing.paint(bounds, window, cx),
                    )
                    .size_full(),
                ),
        )
        .child(
            h_flex()
                .pl(px(AXIS_WIDTH))
                .justify_between()
                .child(caption("5 min ago", cx))
                .when(lost > 0, |this| {
                    this.child(
                        h_flex()
                            .gap_1p5()
                            .child(div().w(px(2.)).h(px(LOSS_MARK)).bg(cx.theme().red))
                            .child(caption(
                                format!("{} without an answer", format::count(lost, "request")),
                                cx,
                            )),
                    )
                })
                .when(has_tests, |this| {
                    let area = cx.theme().muted_foreground.opacity(TEST_OPACITY);
                    this.child(
                        h_flex()
                            .gap_1p5()
                            .child(div().size(px(LOSS_MARK)).bg(area))
                            .child(caption("Speed test", cx)),
                    )
                })
                .child(caption("Now", cx)),
        )
}

struct Colors {
    line: Hsla,
    grid: Hsla,
    text: Hsla,
    loss: Hsla,
    pointer: Hsla,
    surface: Hsla,
}

/// Everything that the chart needs for its drawing.
struct Drawing {
    scale: Scale,
    points: Vec<Point>,
    ranges: Vec<Option<(f32, f32)>>,
    tests: Vec<(Timestamp, Timestamp)>,
    now: Timestamp,
    is_pointed_at: bool,
    colors: Colors,
}

impl Drawing {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let plot = Bounds::from_corners(
            bounds.origin + point(px(AXIS_WIDTH), px(TOP)),
            bounds.bottom_right() - point(px(0.), px(LOSS_HEIGHT)),
        );
        self.paint_tests(plot, window);
        self.paint_axis(plot, window, cx);
        self.paint_usual_range(plot, window);
        self.paint_results(plot, window);
        let mouse = window.mouse_position();
        if self.is_pointed_at && plot.left() <= mouse.x && mouse.x <= plot.right() {
            self.paint_pointer(plot, mouse.x, window, cx);
        }
    }

    fn x(&self, plot: Bounds<Pixels>, at: Timestamp) -> Pixels {
        let age = self.now.duration_since(at).as_secs_f32() / SPAN.as_secs_f32();
        plot.right() - plot.size.width * age.clamp(0., 1.)
    }

    fn y(&self, plot: Bounds<Pixels>, value: f32) -> Pixels {
        plot.bottom() - plot.size.height * self.scale.position(value)
    }

    /// Marks the time of each speed test behind the results.
    fn paint_tests(&self, plot: Bounds<Pixels>, window: &mut Window) {
        for (start, end) in &self.tests {
            let area = Bounds::from_corners(
                point(self.x(plot, *start), plot.top()),
                point(self.x(plot, *end), plot.bottom()),
            );
            window.paint_quad(fill(area, self.colors.text.opacity(TEST_OPACITY)));
        }
    }

    fn paint_axis(&self, plot: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        for tick in self.scale.ticks() {
            let y = self.y(plot, tick);
            let line = Bounds::new(point(plot.left(), y), size(plot.size.width, px(1.)));
            window.paint_quad(fill(line, self.colors.grid));
            // The largest number explains the unit for the others.
            let text = if tick == self.scale.highest {
                value(tick, self.scale.unit)
            } else {
                format!("{tick:.0}")
            };
            let text = shape(text, self.colors.text, window);
            let height = window.line_height();
            let left = plot.left() - px(8.) - text.width;
            paint_text(&text, point(left, y - height / 2.), window, cx);
        }
    }

    /// Fills the area that contains the most results.
    fn paint_usual_range(&self, plot: Bounds<Pixels>, window: &mut Window) {
        let columns: Vec<_> = self
            .points
            .iter()
            .zip(&self.ranges)
            .filter_map(|(result, range)| range.map(|range| (self.x(plot, result.at), range)))
            .collect();
        if columns.len() < 2 {
            return;
        }
        let upper = columns
            .iter()
            .map(|(x, range)| point(*x, self.y(plot, range.1)));
        let lower = columns
            .iter()
            .rev()
            .map(|(x, range)| point(*x, self.y(plot, range.0)));
        let outline: Vec<_> = upper.chain(lower).collect();
        let mut area = PathBuilder::fill();
        area.add_polygon(&outline, true);
        if let Ok(path) = area.build() {
            window.paint_path(path, self.colors.line.opacity(0.14));
        }
    }

    /// Draws a line that ends at each lost request, and the lost requests.
    fn paint_results(&self, plot: Bounds<Pixels>, window: &mut Window) {
        let mut line = PathBuilder::stroke(px(LINE_WIDTH));
        let mut has_line = false;
        let mut previous: Option<Position<Pixels>> = None;
        for result in &self.points {
            let x = self.x(plot, result.at);
            let Some(value) = result.value else {
                let mark = Bounds::new(
                    point(x - px(0.5), plot.bottom() + px(LOSS_HEIGHT - LOSS_MARK)),
                    size(px(1.5), px(LOSS_MARK)),
                );
                window.paint_quad(fill(mark, self.colors.loss));
                previous = None;
                continue;
            };
            let position = point(x, self.y(plot, value));
            if let Some(previous) = previous {
                line.move_to(previous);
                line.line_to(position);
                has_line = true;
            }
            paint_dot(position, DOT, self.colors.line, window);
            previous = Some(position);
        }
        if has_line && let Ok(path) = line.build() {
            window.paint_path(path, self.colors.line.opacity(0.6));
        }
    }

    /// Returns the result that is closest to a position on the time axis.
    fn result_at(&self, plot: Bounds<Pixels>, x: Pixels) -> Option<Point> {
        let distance = |result: &Point| f32::from((self.x(plot, result.at) - x).abs());
        self.points
            .iter()
            .copied()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .filter(|result| distance(result) <= REACH)
    }

    fn paint_pointer(&self, plot: Bounds<Pixels>, x: Pixels, window: &mut Window, cx: &mut App) {
        let Some(result) = self.result_at(plot, x) else {
            return;
        };
        let x = self.x(plot, result.at);
        let height = plot.size.height + px(LOSS_HEIGHT);
        let line = Bounds::new(point(x, plot.top()), size(px(1.), height));
        window.paint_quad(fill(line, self.colors.pointer.opacity(0.4)));
        if let Some(value) = result.value {
            let position = point(x, self.y(plot, value));
            paint_dot(position, POINTER_DOT, self.colors.surface, window);
            paint_dot(position, POINTER_DOT - 2., self.colors.line, window);
        }
        let reading = result.value.map_or("No answer".to_owned(), |number| {
            value(number, self.scale.unit)
        });
        let text = format!("{}   {reading}", format::clock(result.at));
        paint_label(
            text,
            x,
            plot,
            (self.colors.surface, self.colors.pointer),
            window,
            cx,
        );
    }
}

fn paint_dot(center: Position<Pixels>, diameter: f32, color: Hsla, window: &mut Window) {
    let radius = px(diameter / 2.);
    let bounds = Bounds::new(
        center - point(radius, radius),
        size(px(diameter), px(diameter)),
    );
    window.paint_quad(fill(bounds, color).corner_radii(radius));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(values: &[Option<f32>]) -> Vec<Point> {
        (0..)
            .zip(values)
            .map(|(second, value)| Point {
                at: Timestamp::from_second(second).unwrap(),
                value: *value,
            })
            .collect()
    }

    #[test]
    fn the_scale_has_short_numbers() {
        let highest = |value| Scale::new(Stage::Internet, &points(&[Some(value), None])).highest;
        assert_eq!(highest(0.4), 4.);
        assert_eq!(highest(12.4), 20.);
        assert_eq!(highest(31.), 40.);
        assert_eq!(highest(100.), 100.);
        assert_eq!(highest(870.), 1_000.);
        let signal = Scale::new(Stage::Signal, &points(&[Some(-54.)]));
        assert_eq!(signal.ticks(), [-90., -60., -30.]);
        assert_eq!(signal.position(-60.), 0.5);
        assert_eq!(signal.position(-120.), 0.);
    }

    #[test]
    fn a_value_has_its_unit() {
        assert_eq!(value(4.24, "ms"), "4.2 ms");
        assert_eq!(value(31.4, "ms"), "31 ms");
        assert_eq!(value(-54., "dBm"), "-54 dBm");
    }

    #[test]
    fn the_usual_range_ignores_single_results() {
        let mut values = vec![Some(10.); 21];
        values[10] = Some(500.);
        values[3] = None;
        let ranges = usual_ranges(&points(&values));
        assert_eq!(ranges[10], Some((10., 10.)));
        assert_eq!(ranges[3], None);
        assert_eq!(usual_ranges(&[]), []);
    }
}
