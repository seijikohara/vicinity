//! The Vicinity user interface.
#![allow(
    missing_docs,
    missing_debug_implementations,
    reason = "the library exists only for the app and its tests"
)]

// The tests use the invented network of the example, which names this crate.
#[cfg(test)]
extern crate self as vicinity;

#[cfg(test)]
#[path = "../examples/screenshots/demo/mod.rs"]
mod demo;

pub mod actions;
pub mod assets;
pub mod engine;
pub mod format;
pub mod model;
pub mod settings;
pub mod theme;
pub mod ui;

use std::sync::Arc;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Pixels, QuitMode, Result, Size,
    TaskExt as _, TitlebarOptions, Window, WindowBounds, WindowOptions, component::TitleBar, point,
    px, size,
};
use vicinity_macos::WindowFrame;

use crate::{assets::Assets, engine::SystemEngine, model::Storage, settings::Settings, ui::Shell};

/// The version of the app. `script/bundle` writes the same version to the
/// information of the app bundle.
pub const VERSION: &str = match option_env!("VICINITY_VERSION") {
    // A build without a version can pass an empty text.
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};
/// The kind and the commit of the build, such as "Release build of commit
/// abc1234". A build on the Mac of a developer has none.
pub const BUILD: Option<&str> = match option_env!("VICINITY_BUILD") {
    Some(build) if !build.is_empty() => Some(build),
    _ => None,
};

const WINDOW_SIZE: Size<Pixels> = size(px(1_280.), px(800.));
const MIN_WINDOW_SIZE: Size<Pixels> = size(px(960.), px(600.));
/// The distance of the window buttons from the corner. The buttons are in the
/// middle of the title bar.
const WINDOW_BUTTONS: (f32, f32) = (16., 17.);

/// Runs the app until the user closes its window.
///
/// A second start shows the window of the first one.
pub fn run() {
    if vicinity_macos::show_earlier_instance() {
        return;
    }
    vicinity_macos::raise_file_limit();
    let app = gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        Settings::load(cx);
        actions::init(cx);
        // No command opens the window again, and the measurements must end.
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let window = gpui_kit::open_window(window_options(cx), cx, |window, cx| {
            let storage = Storage::in_home();
            cx.new(|cx| Shell::new(Arc::new(SystemEngine), storage, window, cx))
        });
        cx.spawn(async move |cx| {
            let (window, shell) = window.await?;
            show(window, &shell, cx)
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

/// Shows the window at its previous position, and saves all later positions.
fn show(window: AnyWindowHandle, shell: &Entity<Shell>, cx: &mut AsyncApp) -> Result<()> {
    let frame = window.update(cx, |_, window, _| WindowFrame::new(window))?;
    if let Some(frame) = frame {
        let minimum = (
            f64::from(MIN_WINDOW_SIZE.width),
            f64::from(MIN_WINDOW_SIZE.height),
        );
        frame.restore(minimum);
        frame.show();
    }
    window.update(cx, |_, window, cx| {
        shell.update(cx, |_, cx| {
            cx.observe_window_bounds(window, |_, window, _| save_frame(window))
                .detach();
        });
    })
}

/// A window in full-screen mode has no position, so the last frame stays saved.
fn save_frame(window: &Window) {
    if !window.is_fullscreen()
        && let Some(frame) = WindowFrame::new(window)
    {
        frame.save();
    }
}

fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, WINDOW_SIZE, cx)),
        // The window appears after it has the position of the previous start.
        show: false,
        window_min_size: Some(MIN_WINDOW_SIZE),
        titlebar: Some(TitlebarOptions {
            title: Some("Vicinity".into()),
            traffic_light_position: Some(point(px(WINDOW_BUTTONS.0), px(WINDOW_BUTTONS.1))),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    }
}
