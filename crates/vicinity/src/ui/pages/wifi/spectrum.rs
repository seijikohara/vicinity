//! The networks of a band, with their channels and signals.
//!
//! GPUI Kit has no chart whose areas start and end at their own frequencies.

use gpui_kit::{
    App, Bounds, Context, Div, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    canvas,
    component::{ActiveTheme as _, h_flex},
    div, fill, point, px, size,
};
use vicinity_core::{
    channel::Band,
    channel_analysis::{BandAnalysis, ChannelLoad, Occupancy},
    wifi::WifiNetwork,
};

use super::WifiPage;
use crate::{
    format,
    theme::CAPTION,
    ui::{
        drawing::{paint_label, paint_text, shape},
        elements::caption,
    },
};

const HEIGHT: f32 = 264.;
/// The space for the numbers of the vertical axis.
const AXIS_WIDTH: f32 = 64.;
/// The space above the highest line, which half of a number needs.
const TOP: f32 = 8.;
/// The space below the plot for the use and the numbers of the channels.
const BOTTOM: f32 = 46.;
/// The largest height of the marks for the use of a channel.
const USE_HEIGHT: f32 = 14.;
/// The distance between the plot, the marks, and the numbers.
const GAP: f32 = 6.;
/// The limits of the vertical axis in dBm.
const WEAKEST: f32 = -90.;
const STRONGEST: f32 = -30.;
const TICKS: [f32; 3] = [WEAKEST, -60., STRONGEST];
/// The space on both sides of the outermost channels in MHz.
const MARGIN: f32 = 6.;
/// The share of the width that each slope of a network covers.
const SLOPE: f32 = 0.08;

/// The largest number of networks that VoiceOver reads for the chart.
const SPOKEN_NETWORKS: usize = 5;

/// The opacity of the background of a name.
const NAME_SURFACE: f32 = 0.7;

/// Why the chart emphasizes a network. The later variants cover the earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Emphasis {
    Other,
    Current,
    Selected,
}

/// A network as an area of the chart.
#[derive(Clone, Debug, PartialEq)]
struct Area {
    /// The frequencies in MHz.
    low: f32,
    high: f32,
    rssi: i32,
    name: Option<SharedString>,
    emphasis: Emphasis,
}

impl Area {
    fn new(network: &WifiNetwork, is_selected: bool) -> Self {
        let (low, high) = network.channel.frequencies();
        Self {
            low: low.into(),
            high: high.into(),
            rssi: network.rssi,
            name: network.ssid.clone().map(Into::into),
            emphasis: if is_selected {
                Emphasis::Selected
            } else if network.is_current {
                Emphasis::Current
            } else {
                Emphasis::Other
            },
        }
    }
}

/// Returns the lowest and the highest frequency of the chart in MHz.
fn frequencies(channels: &[ChannelLoad], areas: &[Area]) -> Option<(f32, f32)> {
    let of_channels = channels.iter().map(|load| {
        let (low, high) = load.channel.frequencies();
        (f32::from(low), f32::from(high))
    });
    of_channels
        .chain(areas.iter().map(|area| (area.low, area.high)))
        .reduce(|all, one| (all.0.min(one.0), all.1.max(one.1)))
        .map(|(low, high)| (low - MARGIN, high + MARGIN))
}

/// Returns the height of the mark for the use of a channel, from 0 to 1.
const fn level(occupancy: Occupancy) -> f32 {
    match occupancy {
        Occupancy::Free => 0.12,
        Occupancy::Light => 0.35,
        Occupancy::Busy => 0.7,
        Occupancy::Crowded => 1.,
    }
}

fn occupancy_color(occupancy: Occupancy, cx: &App) -> Hsla {
    let theme = cx.theme();
    match occupancy {
        Occupancy::Free => theme.muted_foreground.opacity(0.5),
        Occupancy::Light => theme.green,
        Occupancy::Busy => theme.yellow,
        Occupancy::Crowded => theme.red,
    }
}

/// Describes the use of a channel by other networks.
fn describe(load: &ChannelLoad) -> String {
    let use_of_channel = format!("Channel {}   {}", load.channel, load.occupancy.name());
    match load.strongest {
        Some(rssi) => format!(
            "{use_of_channel}   {}, strongest {rssi} dBm",
            format::count(load.networks, "other network")
        ),
        None => use_of_channel,
    }
}

/// Describes the chart for VoiceOver.
fn summary(analysis: &BandAnalysis, networks: &[WifiNetwork]) -> String {
    let mut networks: Vec<_> = networks
        .iter()
        .filter(|network| network.channel.band == analysis.band)
        .collect();
    let busy = analysis
        .channels
        .iter()
        .filter(|load| load.occupancy >= Occupancy::Busy)
        .count();
    let mut text = format!(
        "Channels and signals at {}. {}. {} busy or crowded.",
        analysis.band.name(),
        format::count(networks.len(), "network"),
        format::count(busy, "channel"),
    );
    networks.sort_by_key(|network| std::cmp::Reverse(network.rssi));
    let strongest: Vec<_> = networks
        .iter()
        .filter_map(|network| {
            let name = network.ssid.as_ref()?;
            Some(format!("{name}, channel {}", network.channel.number))
        })
        .take(SPOKEN_NETWORKS)
        .collect();
    if !strongest.is_empty() {
        text.push_str(&format!(" Strongest: {}.", strongest.join("; ")));
    }
    text.push_str(&format!(" The axis ends at {STRONGEST:.0} dBm."));
    text
}

/// Shows the networks of a band. Returns `None` for a band without channels and
/// without networks.
pub(super) fn render(
    analysis: &BandAnalysis,
    networks: &[WifiNetwork],
    selected: Option<&WifiNetwork>,
    is_pointed_at: bool,
    cx: &mut Context<WifiPage>,
) -> Option<impl IntoElement + use<>> {
    let mut areas: Vec<_> = networks
        .iter()
        .filter(|network| network.channel.band == analysis.band)
        .map(|network| Area::new(network, selected == Some(network)))
        .collect();
    // The strongest names are the most useful ones, so they come first.
    areas.sort_by_key(|area| (std::cmp::Reverse(area.emphasis), -area.rssi));
    let range = frequencies(&analysis.channels, &areas)?;
    let theme = cx.theme();
    let drawing = Drawing {
        range,
        areas,
        use_colors: analysis
            .channels
            .iter()
            .map(|load| occupancy_color(load.occupancy, cx))
            .collect(),
        channels: analysis.channels.clone(),
        is_pointed_at,
        colors: Colors {
            current: theme.primary,
            selected: theme.foreground,
            other: theme.muted_foreground,
            grid: theme.border,
            surface: theme.background,
        },
    };
    let chart = div()
        .id("spectrum")
        .role(Role::Image)
        .aria_label(summary(analysis, networks))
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
        );
    Some(chart)
}

/// Explains the marks for the use of the channels.
pub(super) fn render_legend(cx: &App) -> Div {
    let marks = [
        Occupancy::Free,
        Occupancy::Light,
        Occupancy::Busy,
        Occupancy::Crowded,
    ]
    .map(|occupancy| {
        h_flex()
            .id(occupancy.name())
            .gap_1p5()
            .child(
                div().h(px(USE_HEIGHT)).flex().items_end().child(
                    div()
                        .w(px(10.))
                        .h(px(USE_HEIGHT * level(occupancy)))
                        .bg(occupancy_color(occupancy, cx)),
                ),
            )
            .child(caption(occupancy.name(), cx))
    });
    h_flex()
        .flex_wrap()
        .pl(px(AXIS_WIDTH))
        .gap_x_4()
        .gap_y_1()
        .child(caption("Use by other networks:", cx))
        .children(marks)
}

struct Colors {
    current: Hsla,
    selected: Hsla,
    other: Hsla,
    grid: Hsla,
    surface: Hsla,
}

/// Everything that the chart needs for its drawing.
struct Drawing {
    /// The frequencies at the left and the right edge in MHz.
    range: (f32, f32),
    /// The most important network is the first.
    areas: Vec<Area>,
    channels: Vec<ChannelLoad>,
    /// The color for the use of each channel.
    use_colors: Vec<Hsla>,
    is_pointed_at: bool,
    colors: Colors,
}

impl Drawing {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let plot = Bounds::from_corners(
            bounds.origin + point(px(AXIS_WIDTH), px(TOP)),
            bounds.bottom_right() - point(px(0.), px(BOTTOM)),
        );
        self.paint_axis(plot, window, cx);
        // The most important network covers the others.
        for area in self.areas.iter().rev() {
            self.paint_area(area, plot, window);
        }
        self.paint_names(plot, window, cx);
        self.paint_use(plot, window);
        self.paint_numbers(plot, window, cx);
        let mouse = window.mouse_position();
        if self.is_pointed_at && plot.left() <= mouse.x && mouse.x <= plot.right() {
            self.paint_pointer(plot, mouse.x, window, cx);
        }
    }

    fn x(&self, plot: Bounds<Pixels>, frequency: f32) -> Pixels {
        let (low, high) = self.range;
        plot.left() + plot.size.width * ((frequency - low) / (high - low))
    }

    fn y(plot: Bounds<Pixels>, rssi: f32) -> Pixels {
        let position = ((rssi - WEAKEST) / (STRONGEST - WEAKEST)).clamp(0., 1.);
        plot.bottom() - plot.size.height * position
    }

    /// Returns the left and the right edge of the space for a channel.
    fn edges(&self, plot: Bounds<Pixels>, load: &ChannelLoad) -> (Pixels, Pixels) {
        /// The channels at 2.4 GHz overlap, so each one gets only the distance
        /// to the next one.
        const GHZ2_DISTANCE: f32 = 5.;
        let (low, high) = load.channel.frequencies();
        let (low, high) = (f32::from(low), f32::from(high));
        let half = if load.channel.band == Band::Ghz2 {
            GHZ2_DISTANCE / 2.
        } else {
            (high - low) / 2.
        };
        let center = f32::midpoint(low, high);
        (self.x(plot, center - half), self.x(plot, center + half))
    }

    fn paint_axis(&self, plot: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        for tick in TICKS {
            let y = Self::y(plot, tick);
            let line = Bounds::new(point(plot.left(), y), size(plot.size.width, px(1.)));
            window.paint_quad(fill(line, self.colors.grid));
            // The highest number explains the unit for the others.
            let unit = if tick >= STRONGEST { " dBm" } else { "" };
            let text = shape(format!("{tick:.0}{unit}"), self.colors.other, window);
            let left = plot.left() - px(8.) - text.width;
            let height = window.line_height();
            paint_text(&text, point(left, y - height / 2.), window, cx);
        }
    }

    const fn color(&self, emphasis: Emphasis) -> Hsla {
        match emphasis {
            Emphasis::Other => self.colors.other,
            Emphasis::Current => self.colors.current,
            Emphasis::Selected => self.colors.selected,
        }
    }

    fn paint_area(&self, area: &Area, plot: Bounds<Pixels>, window: &mut Window) {
        let slope = (area.high - area.low) * SLOPE;
        let top = Self::y(plot, area.rssi as f32);
        let corners = [
            point(self.x(plot, area.low), plot.bottom()),
            point(self.x(plot, area.low + slope), top),
            point(self.x(plot, area.high - slope), top),
            point(self.x(plot, area.high), plot.bottom()),
        ];
        let color = self.color(area.emphasis);
        let (width, line, surface) = match area.emphasis {
            Emphasis::Other => (1., 0.6, 0.07),
            Emphasis::Current => (2., 1., 0.28),
            Emphasis::Selected => (2., 1., 0.16),
        };
        let mut inside = PathBuilder::fill();
        inside.add_polygon(&corners, true);
        if let Ok(path) = inside.build() {
            window.paint_path(path, color.opacity(surface));
        }
        let mut outline = PathBuilder::stroke(px(width));
        outline.move_to(corners[0]);
        for corner in &corners[1..] {
            outline.line_to(*corner);
        }
        if let Ok(path) = outline.build() {
            window.paint_path(path, color.opacity(line));
        }
    }

    /// Writes the names that do not cover another name.
    fn paint_names(&self, plot: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let height = window.line_height();
        let mut used: Vec<Bounds<Pixels>> = Vec::new();
        for area in &self.areas {
            let Some(name) = area.name.clone() else {
                continue;
            };
            let text = shape(name, self.color(area.emphasis), window);
            let center = self.x(plot, f32::midpoint(area.low, area.high));
            let last = plot.right() - text.width;
            if last < plot.left() {
                continue;
            }
            let left = (center - text.width / 2.).clamp(plot.left(), last);
            let top = Self::y(plot, area.rssi as f32) - height - px(1.);
            let bounds = Bounds::new(point(left, top), size(text.width, height));
            if used.iter().any(|other| other.intersects(&bounds)) {
                continue;
            }
            // The background separates the name from the lines of other networks.
            let surface = self.colors.surface.opacity(NAME_SURFACE);
            window.paint_quad(fill(bounds, surface).corner_radii(px(4.)));
            paint_text(&text, bounds.origin, window, cx);
            used.push(bounds);
        }
    }

    /// Draws a mark for each channel. A higher mark means more use.
    fn paint_use(&self, plot: Bounds<Pixels>, window: &mut Window) {
        let bottom = plot.bottom() + px(GAP + USE_HEIGHT);
        for (load, color) in self.channels.iter().zip(&self.use_colors) {
            let (left, right) = self.edges(plot, load);
            let height = px(USE_HEIGHT * level(load.occupancy));
            let mark = Bounds::from_corners(
                point(left + px(1.), bottom - height),
                point(right - px(1.), bottom),
            );
            window.paint_quad(fill(mark, *color));
        }
    }

    /// Writes the numbers of the channels. A narrow chart omits some of them.
    fn paint_numbers(&self, plot: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        /// The smallest space between two numbers.
        const SPACE: f32 = 4.;
        let texts: Vec<_> = self
            .channels
            .iter()
            .map(|load| shape(load.channel.to_string(), self.colors.other, window))
            .collect();
        let widest = texts
            .iter()
            .map(|text| text.width)
            .fold(px(0.), Pixels::max);
        let Some(first) = self.channels.first() else {
            return;
        };
        let (left, right) = self.edges(plot, first);
        let distance = f32::from(right - left).max(1.);
        let step = ((f32::from(widest) + SPACE) / distance).ceil().max(1.);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the step is a small positive number"
        )]
        let step = step as usize;
        let top = plot.bottom() + px(GAP + USE_HEIGHT + GAP);
        for (load, text) in self.channels.iter().zip(&texts).step_by(step) {
            let (left, right) = self.edges(plot, load);
            let center = left + (right - left) / 2.;
            paint_text(text, point(center - text.width / 2., top), window, cx);
        }
    }

    fn paint_pointer(&self, plot: Bounds<Pixels>, x: Pixels, window: &mut Window, cx: &mut App) {
        let channel = self.channels.iter().find_map(|load| {
            let (left, right) = self.edges(plot, load);
            (left <= x && x <= right).then_some((load, left, right))
        });
        let Some((load, left, right)) = channel else {
            return;
        };
        let column = Bounds::from_corners(
            point(left, plot.top()),
            point(right, plot.bottom() + px(GAP + USE_HEIGHT)),
        );
        window.paint_quad(fill(column, self.colors.selected.opacity(0.08)));
        let center = left + (right - left) / 2.;
        let colors = (self.colors.surface, self.colors.selected);
        paint_label(describe(load), center, plot, colors, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use vicinity_core::{
        channel::{ChannelWidth, Regulation},
        channel_analysis::analyze,
    };

    use super::*;
    use crate::demo;

    fn analysis(band: Band) -> BandAnalysis {
        let networks = demo::networks(true);
        let regulation = Regulation::of(Some("JP"));
        analyze(band, ChannelWidth::Mhz20, &networks, regulation, &[])
    }

    #[test]
    fn the_chart_covers_all_channels() {
        let channels = analysis(Band::Ghz5).channels;
        assert_eq!(frequencies(&channels, &[]), Some((5_164., 5_736.)));
        // A network outside of the permitted channels stays visible.
        let area = Area {
            low: 5_735.,
            high: 5_815.,
            rssi: -60,
            name: None,
            emphasis: Emphasis::Other,
        };
        assert_eq!(frequencies(&channels, &[area]), Some((5_164., 5_821.)));
        assert_eq!(frequencies(&[], &[]), None);
    }

    #[test]
    fn a_channel_describes_its_use() {
        let channels = analysis(Band::Ghz2).channels;
        let texts: Vec<_> = channels.iter().map(describe).collect();
        assert!(
            texts[0].starts_with("Channel 1   Busy   3 other networks, strongest -60 dBm"),
            "{texts:?}"
        );
    }
}
