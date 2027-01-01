//! The way from this Mac to the Internet, as the stations of a railway line.
//!
//! The `Stepper` of GPUI Kit shows the progress of a task. It cannot show the
//! state of each station and the lost requests on the line.

use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, PathBuilder, Pixels, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, canvas,
    component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex},
    div, point,
    prelude::FluentBuilder as _,
    px, text, transparent_black,
};
use vicinity_core::{
    diagnosis::{Diagnosis, Health, Measurements, Stage, StageReport, percent},
    statistics::Statistics,
};

use super::DiagnosisPage;
use crate::{
    assets::IconName,
    theme::{BODY, CAPTION, health_color, mark_colors, tabular},
};

/// The height of the area with the line. The largest station fits into it.
const LINE_HEIGHT: f32 = 64.;
const STATION: f32 = 32.;
/// The size of a station with a problem.
const MARKED_STATION: f32 = 56.;
/// The space between the line and a station.
const STATION_GAP: f32 = 6.;
const LINE_WIDTH: f32 = 3.;
/// The line of a part with a problem.
const MARKED_LINE_WIDTH: f32 = 5.;
/// The opacity of the line of a part without a problem.
const QUIET_LINE: f32 = 0.45;
/// The length of a dash and the gap after it.
const DASH_PERIOD: f32 = 16.;
/// The shortest dash and the shortest gap that stay visible.
const DASH_LIMIT: f32 = 4.;
/// The gap for a part without an answer.
const SILENT_GAP: f32 = 0.7;
/// The loss at which an earlier problem visibly affects a later part.
const AFFECTED_LOSS: f64 = 0.05;

/// A part of the connection, and the line that leads to it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Station {
    pub stage: Stage,
    pub health: Health,
    /// The most important number, such as `4 ms`.
    summary: String,
    /// The share of the lost requests.
    loss: f64,
    /// Whether the part answers now. Otherwise the summary explains the state.
    is_up: bool,
    /// Whether a problem in an earlier part causes the loss of this part.
    is_affected: bool,
}

impl Station {
    fn new(report: &StageReport, measurements: &Measurements) -> Self {
        let statistics = measurements.statistics(report.stage);
        Self {
            stage: report.stage,
            health: report.health,
            summary: report.summary.clone(),
            loss: statistics.map_or(0., Statistics::loss),
            is_up: statistics.is_some_and(Statistics::is_up),
            is_affected: false,
        }
    }

    fn has_problem(&self) -> bool {
        self.health >= Health::Impaired
    }

    /// Describes the state in one or two words.
    fn state(&self) -> &'static str {
        problem_text(self.health).unwrap_or(match self.health {
            Health::Good if self.is_affected => "Affected",
            Health::Good => "Good",
            _ => "No result",
        })
    }

    fn size(&self) -> f32 {
        if self.has_problem() {
            MARKED_STATION
        } else {
            STATION
        }
    }

    fn icon(&self) -> IconName {
        if self.is_affected {
            IconName::TriangleAlert
        } else {
            health_icon(self.health)
        }
    }

    /// Returns the color of the state. Only a cause has a strong color.
    fn color(&self, cx: &App) -> Hsla {
        if self.is_affected {
            cx.theme().muted_foreground
        } else {
            health_color(self.health, cx)
        }
    }

    /// Returns the share of the line that is missing.
    fn gap(&self) -> f32 {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a drawing needs few digits"
        )]
        let loss = self.loss as f32;
        match self.health {
            Health::NotApplicable | Health::Unknown => SILENT_GAP,
            _ => loss,
        }
    }
}

/// Returns the parts that exist in the current network.
pub(super) fn stations(diagnosis: &Diagnosis, measurements: &Measurements) -> Vec<Station> {
    let mut has_problem = false;
    let stages = diagnosis.stages.iter();
    stages
        .filter(|report| report.health != Health::NotApplicable)
        .map(|report| {
            let mut station = Station::new(report, measurements);
            station.is_affected =
                has_problem && station.health == Health::Good && station.loss >= AFFECTED_LOSS;
            has_problem |= station.has_problem();
            station
        })
        .collect()
}

pub(super) const fn icon(stage: Stage) -> IconName {
    match stage {
        Stage::Signal => IconName::Wifi,
        Stage::AccessPoint => IconName::RadioTower,
        Stage::Router => IconName::Router,
        Stage::NameResolution => IconName::Signpost,
        Stage::Provider => IconName::Building2,
        Stage::Internet => IconName::Globe,
    }
}

/// Describes a problem in one or two words.
pub const fn problem_text(health: Health) -> Option<&'static str> {
    match health {
        Health::Impaired => Some("Needs attention"),
        Health::Failed => Some("Problem"),
        Health::Good | Health::NotApplicable | Health::Unknown => None,
    }
}

/// Returns the symbol that repeats the meaning of a color.
pub const fn health_icon(health: Health) -> IconName {
    match health {
        Health::Good => IconName::CircleCheck,
        Health::Impaired => IconName::TriangleAlert,
        Health::Failed => IconName::CircleAlert,
        Health::NotApplicable | Health::Unknown => IconName::CircleQuestionMark,
    }
}

/// Returns the lengths of a dash and of the gap after it, or `None` for a line
/// without gaps.
fn dashes(gap: f32) -> Option<[f32; 2]> {
    (gap > 0.).then(|| {
        let gap = (gap * DASH_PERIOD).clamp(DASH_LIMIT, DASH_PERIOD - DASH_LIMIT);
        [DASH_PERIOD - gap, gap]
    })
}

/// Shows all parts. A click selects the part for the chart.
pub(super) fn render(
    stations: &[Station],
    selected: Stage,
    cx: &mut Context<DiagnosisPage>,
) -> impl IntoElement + use<> {
    let columns = stations
        .iter()
        .map(|station| render_station(station, station.stage == selected, cx))
        .collect::<Vec<_>>();
    div()
        .id("route")
        .role(Role::TabList)
        .aria_label("The way from this Mac to the Internet")
        .relative()
        .w_full()
        .child(render_line(stations, cx))
        .child(
            h_flex()
                .items_stretch()
                .child(render_mac(cx))
                .children(columns),
        )
}

fn column() -> Div {
    v_flex().flex_1().min_w_0().items_center().pb_2()
}

fn circle(icon: IconName, size: f32, area: Hsla, border: Hsla, color: Hsla) -> Div {
    h_flex().h(px(LINE_HEIGHT)).justify_center().child(
        h_flex()
            .size(px(size))
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(border)
            .bg(area)
            .child(Icon::new(icon).size(px(size / 2.)).text_color(color)),
    )
}

fn name(text: impl IntoElement) -> Div {
    div().max_w_full().truncate().text_size(BODY).child(text)
}

/// The start of the line. The Mac has no measurements of its own.
fn render_mac(cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    column()
        .border_1()
        .border_color(transparent_black())
        .child(circle(
            IconName::Laptop,
            STATION,
            theme.background,
            theme.border,
            theme.muted_foreground,
        ))
        .child(name(text!("This Mac")))
}

fn render_station(
    station: &Station,
    is_selected: bool,
    cx: &mut Context<DiagnosisPage>,
) -> AnyElement {
    let theme = cx.theme();
    let color = station.color(cx);
    let has_problem = station.has_problem();
    let (area, border, icon_color) = if has_problem {
        let (area, icon) = mark_colors(station.health, cx);
        (area, area, icon)
    } else {
        (theme.background, theme.border, theme.muted_foreground)
    };
    let state_color = if has_problem {
        color
    } else {
        theme.muted_foreground
    };
    let stage = station.stage;
    let state = station.state();
    let lost =
        (station.loss > 0. && station.is_up).then(|| format!("{} lost", percent(station.loss)));
    let label = [stage.name(), state, &station.summary]
        .into_iter()
        .chain(lost.as_deref())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let ring = theme.ring;
    column()
        .id(stage.name())
        .test_support()
        .tab_index(0)
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |this| this.border_color(ring))
        .role(Role::Tab)
        .aria_label(label)
        .aria_selected(is_selected)
        .rounded(theme.radius_lg)
        .cursor_default()
        .when(is_selected, |this| this.bg(theme.list_active))
        .when(!is_selected, |this| {
            this.hover(|this| this.bg(theme.list_active.opacity(0.5)))
                .active(|this| this.bg(theme.list_active))
        })
        .child(circle(
            icon(stage),
            station.size(),
            area,
            border,
            icon_color,
        ))
        .child(name(stage.name()).when(has_problem, |this| this.font_semibold()))
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(BODY)
                .font_features(tabular())
                .text_color(theme.muted_foreground)
                // The space keeps the height of a part without a number.
                .child(if station.summary.is_empty() {
                    " ".to_owned()
                } else {
                    station.summary.clone()
                }),
        )
        .child(
            h_flex()
                .pt_1()
                .gap_1()
                .text_size(CAPTION)
                .text_color(state_color)
                .child(Icon::new(station.icon()).xsmall().text_color(color))
                .child(state),
        )
        .children(lost.map(|lost| {
            div()
                .text_size(CAPTION)
                .font_features(tabular())
                .text_color(state_color)
                .child(lost)
        }))
        .on_click(cx.listener(move |this, _, _, cx| this.select(stage, cx)))
        .into_any_element()
}

/// A piece of the line between two stations.
struct Track {
    color: Hsla,
    width: f32,
    dashes: Option<[f32; 2]>,
    /// The sizes of the stations at both ends.
    ends: (f32, f32),
}

fn render_line(stations: &[Station], cx: &App) -> impl IntoElement + use<> {
    let sizes = std::iter::once(STATION).chain(stations.iter().map(Station::size));
    let tracks: Vec<Track> = sizes
        .zip(stations)
        .map(|(before, station)| {
            let color = match station.health {
                Health::Impaired | Health::Failed => mark_colors(station.health, cx).0,
                _ => station.color(cx).opacity(QUIET_LINE),
            };
            Track {
                color,
                width: if station.has_problem() {
                    MARKED_LINE_WIDTH
                } else {
                    LINE_WIDTH
                },
                dashes: dashes(station.gap()),
                ends: (before, station.size()),
            }
        })
        .collect();
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint_line(bounds, &tracks, window),
    )
    .absolute()
    .top_0()
    .left_0()
    .w_full()
    .h(px(LINE_HEIGHT))
}

fn paint_line(bounds: Bounds<Pixels>, tracks: &[Track], window: &mut Window) {
    #[allow(clippy::cast_precision_loss, reason = "the line has few stations")]
    let column = bounds.size.width / (tracks.len() + 1) as f32;
    let y = bounds.center().y;
    let mut center = bounds.left() + column / 2.;
    for track in tracks {
        let start = center + px(track.ends.0 / 2. + STATION_GAP);
        center += column;
        let end = center - px(track.ends.1 / 2. + STATION_GAP);
        let mut line = PathBuilder::stroke(px(track.width));
        if let Some(dashes) = track.dashes {
            line = line.dash_array(&dashes.map(px));
        }
        line.move_to(point(start, y));
        line.line_to(point(end, y));
        if let Ok(path) = line.build() {
            window.paint_path(path, track.color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::{self, Story};

    fn stations_of(story: Story) -> Vec<Station> {
        let (_, snapshot) = demo::snapshots(story).pop().unwrap();
        stations(&snapshot.diagnosis, &snapshot.measurements)
    }

    #[test]
    fn a_cable_has_no_radio_stations() {
        assert_eq!(stations_of(Story::Good).len(), 6);
        let stages: Vec<_> = stations_of(Story::Office)
            .into_iter()
            .map(|station| station.stage)
            .collect();
        assert_eq!(stages[0], Stage::Router);
        assert_eq!(stages.len(), 4);
    }

    #[test]
    fn only_the_part_with_the_problem_is_large() {
        let large: Vec<_> = stations_of(Story::ProviderLoss)
            .into_iter()
            .filter(Station::has_problem)
            .collect();
        assert_eq!(large.len(), 1);
        assert_eq!(large[0].stage, Stage::Provider);
        assert_eq!(large[0].size(), MARKED_STATION);
        assert!(large[0].gap() > 0.1);
        let internet = stations_of(Story::ProviderLoss).pop().unwrap();
        assert_eq!(internet.state(), "Affected");
    }

    #[test]
    fn a_loss_is_a_visible_gap() {
        assert_eq!(dashes(0.), None);
        assert_eq!(dashes(0.02), Some([12., 4.]));
        assert_eq!(dashes(0.5), Some([8., 8.]));
        assert_eq!(dashes(1.), Some([4., 12.]));
    }
}
