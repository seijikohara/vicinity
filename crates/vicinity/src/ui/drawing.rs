//! Texts inside of the charts.

use gpui_kit::{
    App, Bounds, FontWeight, Hsla, Pixels, Point, ShapedLine, SharedString, TextAlign, TextRun,
    Window, fill, font, point, px, size,
};

use crate::theme::tabular;

/// Prepares a text in the current text size.
pub fn shape(text: impl Into<SharedString>, color: Hsla, window: &Window) -> ShapedLine {
    let text = text.into();
    let style = window.text_style();
    let mut font = font(style.font_family);
    font.features = tabular();
    font.weight = FontWeight::NORMAL;
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let size = style.font_size.to_pixels(window.rem_size());
    window.text_system().shape_line(text, size, &[run], None)
}

/// Draws a text whose upper left corner is at `origin`.
pub fn paint_text(text: &ShapedLine, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let height = window.line_height();
    if let Err(error) = text.paint(origin, height, TextAlign::Left, None, window, cx) {
        log::warn!("a text of the chart is not visible: {error}");
    }
}

/// Draws a text on a background at the upper edge of a chart. The label stays
/// inside of the chart. `colors` contains the text and the background.
pub fn paint_label(
    text: String,
    center: Pixels,
    plot: Bounds<Pixels>,
    colors: (Hsla, Hsla),
    window: &mut Window,
    cx: &mut App,
) {
    let text = shape(text, colors.0, window);
    let padding = point(px(8.), px(3.));
    let label = size(
        text.width + padding.x * 2.,
        window.line_height() + padding.y * 2.,
    );
    let last = (plot.right() - label.width).max(plot.left());
    let left = (center - label.width / 2.).clamp(plot.left(), last);
    let bounds = Bounds::new(point(left, plot.top()), label);
    window.paint_quad(fill(bounds, colors.1).corner_radii(px(4.)));
    paint_text(&text, bounds.origin + padding, window, cx);
}
