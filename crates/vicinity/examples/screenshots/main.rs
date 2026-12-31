//! Renders the window with an invented network and saves the images.
//!
//! The example uses the headless renderer of GPUI, so it needs no permission to
//! record the screen. It sends nothing to a network, and the images contain no
//! data of this Mac.
//!
//! ```sh
//! cargo run --package vicinity --example screenshots -- docs/images
//! ```
//!
//! A name after the folder renders only the scenes whose names contain it. With
//! `--all`, the example also renders the states that the documentation does not
//! show.

mod demo;

use std::{
    fs::File,
    io::BufWriter,
    path::Path,
    sync::{Arc, Mutex},
};

use anyhow::{Context as _, Result, ensure};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, HeadlessAppContext, Keystroke, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Size, Window, WindowAppearance,
    base::Root, point, px, size,
};
use image::{
    DynamicImage, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use jiff::SignedDuration;
use vicinity::{
    actions::{self, About},
    assets::Assets,
    model::Storage,
    settings::{Settings, Values},
    theme,
    ui::{Page, Shell},
};
use vicinity_core::{
    ports::PortScope,
    wifi::{Security, WifiConnection},
};
use vicinity_macos::{location::LocationAccess, wifi::WifiState};

use crate::demo::{DemoEngine, Story};

const WINDOW: Size<Pixels> = size(px(1_280.), px(800.));
/// Shows the entire page of the diagnosis.
const TALL_WINDOW: Size<Pixels> = size(px(1_280.), px(1_260.));
const SMALL_WINDOW: Size<Pixels> = size(px(960.), px(600.));
/// Shows all details of a device in the smallest width.
const NARROW_WINDOW: Size<Pixels> = size(px(960.), px(2_300.));

/// Changes the window before the picture.
type Act = fn(&mut Stage<'_>) -> Result<()>;

/// What a picture shows.
struct Scene {
    name: &'static str,
    story: Story,
    size: Size<Pixels>,
    /// Whether the app remembers devices from earlier scans.
    has_devices: bool,
    prepare: fn(&mut DemoEngine),
    act: Act,
}

impl Scene {
    const fn new(name: &'static str, story: Story, act: Act) -> Self {
        Self {
            name,
            story,
            size: WINDOW,
            has_devices: true,
            prepare: |_| {},
            act,
        }
    }

    const fn without_devices(mut self) -> Self {
        self.has_devices = false;
        self
    }

    const fn prepare(mut self, prepare: fn(&mut DemoEngine)) -> Self {
        self.prepare = prepare;
        self
    }

    const fn small(mut self) -> Self {
        self.size = SMALL_WINDOW;
        self
    }

    const fn narrow(mut self) -> Self {
        self.size = NARROW_WINDOW;
        self
    }

    const fn tall(mut self) -> Self {
        self.size = TALL_WINDOW;
        self
    }
}

/// An open window.
struct Stage<'a> {
    cx: &'a mut HeadlessAppContext,
    window: AnyWindowHandle,
    shell: Entity<Shell>,
}

impl Stage<'_> {
    fn show(&mut self, page: Page) -> Result<()> {
        let shell = self.shell.clone();
        self.update(|window, cx| shell.update(cx, |shell, cx| shell.show(page, window, cx)))
    }

    /// Presses keys, such as `cmd-k`.
    fn press(&mut self, keys: &'static str) -> Result<()> {
        for key in keys.split_whitespace() {
            let key = Keystroke::parse(key)?;
            self.update(|window, cx| {
                window.dispatch_keystroke(key, cx);
            })?;
        }
        Ok(())
    }

    /// Starts a speed test 40 seconds ago. The demo ends the test at once, or
    /// never.
    fn test_speed(&mut self) -> Result<()> {
        let speed = self
            .shell
            .read_with(self.cx, |shell, _| shell.speed().clone());
        let start = demo::now() - SignedDuration::from_secs(40);
        self.update(|_, cx| speed.update(cx, |speed, cx| speed.start(start, cx)))
    }

    /// Moves the pointer to a position of the window.
    fn point_at(&mut self, x: f32, y: f32) -> Result<()> {
        let position = point(px(x), px(y));
        self.update(|window, cx| {
            let event = MouseMoveEvent {
                position,
                ..MouseMoveEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
    }

    fn click(&mut self, x: f32, y: f32) -> Result<()> {
        self.point_at(x, y)?;
        let position = point(px(x), px(y));
        self.update(|window, cx| {
            let down = MouseDownEvent {
                position,
                click_count: 1,
                ..MouseDownEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                position,
                click_count: 1,
                ..MouseUpEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
    }

    fn update(&mut self, act: impl FnOnce(&mut Window, &mut App)) -> Result<()> {
        self.cx.update_window(self.window, |_, window, cx| {
            window.draw(cx).clear(cx);
            act(window, cx);
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
}

/// The pictures of the documentation.
const DOCUMENTED: &[Scene] = &[
    Scene::new("diagnosis-problem", Story::ProviderLoss, |_| Ok(())),
    Scene::new("diagnosis", Story::Good, |_| Ok(())),
    Scene::new("devices", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("cmd-r")?;
        stage.press(FOURTH)
    }),
    Scene::new("devices-services", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("cmd-r")?;
        stage.press("down down down down down")?;
        stage.click(1_010., 290.)?;
        stage.click(1_010., 505.)
    }),
    Scene::new("wifi", Story::Good, |stage| stage.show(Page::Wifi)),
    Scene::new("interfaces", Story::Interfaces, |stage| {
        stage.show(Page::Interfaces)?;
        // The speed needs two readings.
        stage.press("cmd-r")
    }),
];

/// The keys that select the fourth device.
const FOURTH: &str = "down down down down";

/// Other states that show problems of the layout.
const OTHER: &[Scene] = &[
    Scene::new("other-devices-small", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("end")
    })
    .small(),
    Scene::new("other-devices-ports", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("cmd-r")?;
        stage.press("down down down down down")?;
        stage.click(1_010., 290.)
    }),
    Scene::new("other-devices-large", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-r")?;
        stage.press("down down down down down")?;
        stage.update(|_, cx| {
            Settings::update(cx, |values| values.port_scope = PortScope::All);
        })?;
        let devices = stage
            .shell
            .read_with(stage.cx, |shell, _| shell.devices().clone());
        let key = demo::file_server();
        stage.update(|_, cx| {
            devices.update(cx, |devices, cx| {
                devices.check_ports(key, (1..=u16::MAX).collect(), cx);
            });
        })?;
        stage.update(|_, cx| devices.update(cx, |devices, cx| devices.identify_services(key, cx)))
    })
    .narrow(),
    Scene::new("other-devices-own-ports", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.update(|_, cx| {
            Settings::update(cx, |values| values.port_scope = PortScope::Own);
        })?;
        stage.press("down down down down down")?;
        stage.click(1_010., 355.)?;
        stage.press("2 2 , space 9 0 - 8 0 enter")
    }),
    Scene::new("other-devices-no-answer", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.update(|_, cx| {
            Settings::update(cx, |values| values.port_scope = PortScope::All);
        })?;
        stage.press("down down down down down")?;
        stage.click(1_010., 290.)
    })
    .prepare(|engine| engine.is_silent = true),
    Scene::new("other-devices-silent", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("cmd-r")?;
        stage.press("end")
    }),
    Scene::new("other-devices-scan", Story::Good, |stage| {
        stage.show(Page::Devices)?;
        stage.press("cmd-r")
    })
    .without_devices()
    .prepare(|engine| engine.fails = true),
    Scene::new("other-devices-first", Story::Good, |stage| {
        stage.show(Page::Devices)
    })
    .without_devices(),
    Scene::new("other-devices-offline", Story::Offline, |stage| {
        stage.show(Page::Devices)
    }),
    Scene::new("other-wifi-names", Story::Good, |stage| {
        stage.show(Page::Wifi)
    })
    .prepare(|engine| engine.access = LocationAccess::NotDetermined),
    Scene::new("other-wifi-small", Story::Good, |stage| {
        stage.show(Page::Wifi)?;
        stage.press("end")
    })
    .small(),
    Scene::new("other-wifi-band", Story::Good, |stage| {
        stage.show(Page::Wifi)?;
        stage.press("down")?;
        stage.point_at(700., 300.)
    }),
    Scene::new("other-wifi-restricted", Story::Office, |stage| {
        stage.show(Page::Wifi)
    })
    .prepare(|engine| {
        engine.access = LocationAccess::Restricted;
        engine.radio.state = WifiState::Connected(WifiConnection {
            security: Security::Open,
            ..demo::wifi()
        });
    })
    .small(),
    Scene::new("other-wifi-off", Story::Office, |stage| {
        stage.show(Page::Wifi)
    })
    .prepare(|engine| engine.radio.state = WifiState::Off),
    Scene::new("other-interfaces-problem", Story::Interfaces, |stage| {
        stage.show(Page::Interfaces)?;
        stage.press("cmd-r cmd-r cmd-r cmd-r")
    })
    .tall()
    .prepare(|engine| engine.interfaces = demo::problem_reading),
    Scene::new("other-interfaces-small", Story::Interfaces, |stage| {
        stage.show(Page::Interfaces)?;
        stage.press("cmd-r")
    })
    .small(),
    Scene::new("other-interfaces-failed", Story::Good, |stage| {
        stage.show(Page::Interfaces)
    })
    .prepare(|engine| engine.fails = true),
    Scene::new("other-settings", Story::Good, |stage| stage.press("cmd-,")),
    Scene::new("other-settings-measurement", Story::Good, |stage| {
        stage.press("cmd-, tab down down down enter tab")
    }),
    Scene::new("other-settings-measurement-small", Story::Good, |stage| {
        stage.press("cmd-= cmd-= cmd-, tab down down down enter tab")
    })
    .small(),
    Scene::new("other-settings-small", Story::Good, |stage| {
        stage.press("cmd-,")
    })
    .small(),
    Scene::new("other-settings-large", Story::Good, |stage| {
        stage.press("cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-,")
    })
    .small(),
    Scene::new("other-about", Story::Good, |stage| {
        stage.update(|window, cx| window.dispatch_action(Box::new(About), cx))
    }),
    Scene::new("other-commands", Story::Good, |stage| stage.press("cmd-k")),
    Scene::new("other-pointer", Story::Good, |stage| {
        stage.click(460., 180.)?;
        stage.click(300., 680.)?;
        stage.point_at(700., 420.)
    }),
    Scene::new("other-speed", Story::Good, |_| Ok(())).tall(),
    Scene::new("other-speed-result", Story::Good, |stage| {
        stage.test_speed()
    })
    .tall(),
    Scene::new("other-servers", Story::Good, |stage| {
        stage.test_speed()?;
        stage.click(700., 928.)
    })
    .tall(),
    Scene::new("other-speed-running", Story::WeakSignal, |stage| {
        stage.test_speed()
    })
    .tall()
    .prepare(|engine| engine.speed = None),
    Scene::new("other-speed-restart", Story::Good, |stage| {
        stage.test_speed()?;
        stage.press("cmd-r")
    })
    .prepare(|engine| engine.speed = None),
    Scene::new("other-speed-failed", Story::Good, |stage| {
        stage.test_speed()
    })
    .tall()
    .prepare(|engine| engine.fails = true),
    Scene::new("other-weak", Story::WeakSignal, |_| Ok(())).small(),
    Scene::new("other-down", Story::RouterDown, |_| Ok(())),
    Scene::new("other-denied", Story::Denied, |_| Ok(())),
    Scene::new("other-office", Story::Office, |_| Ok(())),
    Scene::new("other-offline", Story::Offline, |_| Ok(())),
];

fn main() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let folder = arguments.next().context("Pass the folder for the images")?;
    let arguments: Vec<String> = arguments.collect();
    let (options, names): (Vec<_>, Vec<_>) = arguments
        .into_iter()
        .partition(|argument| argument.starts_with("--"));
    let has_all = options.iter().any(|option| option == "--all");
    let other = if has_all || !names.is_empty() {
        OTHER
    } else {
        &[]
    };
    std::fs::create_dir_all(&folder)?;
    let mut count = 0;
    for scene in DOCUMENTED.iter().chain(other) {
        if !names.is_empty() && !names.iter().any(|part| scene.name.contains(part.as_str())) {
            continue;
        }
        for (suffix, appearance) in [
            ("light", WindowAppearance::Light),
            ("dark", WindowAppearance::Dark),
        ] {
            let name = format!("{}-{suffix}", scene.name);
            let image =
                render(scene, appearance).with_context(|| format!("Failed to render {name}"))?;
            save(Path::new(&folder), &name, image)?;
            count += 1;
        }
    }
    ensure!(count > 0, "No scene has this name");
    Ok(())
}

/// Opens the window, performs the steps, and returns the image.
fn render(scene: &Scene, appearance: WindowAppearance) -> Result<RgbaImage> {
    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_kit::platform::current_headless_renderer()
    });
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        Settings::temporary(Values::default(), cx);
        actions::init(cx);
        cx.set_reduce_motion(true);
    });
    let snapshots = demo::snapshots(scene.story);
    let mut engine = DemoEngine::default();
    if let Some((_, snapshot)) = snapshots.last() {
        engine.configuration = Arc::new(Mutex::new(snapshot.configuration.clone()));
    }
    (scene.prepare)(&mut engine);
    let folder = tempfile::tempdir()?;
    let storage = Storage::at(folder.path().join("devices.json"));
    if scene.has_devices {
        storage.save(&demo::inventory(), 1)?;
    }
    let mut shell = None;
    let window = cx.open_window(scene.size, |window, cx| {
        let view = cx.new(|cx| Shell::new(Arc::new(engine), storage, window, cx));
        shell = Some(view.clone());
        cx.new(|cx| Root::new(view, window, cx))
    })?;
    cx.run_until_parked();
    let shell = shell.context("The window has a content")?;
    cx.update(|cx| {
        // GPUI announces the appearance of a new window, which selects the theme.
        theme::apply(appearance, cx);
        let connection = shell.read(cx).connection().clone();
        connection.update(cx, |connection, cx| {
            for (at, snapshot) in snapshots {
                connection.receive(snapshot, at, cx);
            }
        });
    });
    cx.run_until_parked();
    let mut stage = Stage {
        cx: &mut cx,
        window: window.into(),
        shell,
    };
    (scene.act)(&mut stage)?;
    // A part of the layout needs the size from the previous drawing.
    for _ in 0..3 {
        stage.update(|_, _| {})?;
    }
    cx.capture_screenshot(window.into())
}

fn save(folder: &Path, name: &str, image: RgbaImage) -> Result<()> {
    let path = folder.join(format!("{name}.png"));
    let file = BufWriter::new(File::create(&path)?);
    // The window is opaque, so the image needs no transparency.
    let image = DynamicImage::from(DynamicImage::from(image).into_rgb8());
    image.write_with_encoder(PngEncoder::new_with_quality(
        file,
        CompressionType::Best,
        FilterType::Adaptive,
    ))?;
    println!("{}", path.display());
    Ok(())
}
