//! A window with the invented network for the tests.

use std::sync::{Arc, Mutex};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Pixels,
    PlatformInput, TestAppContext, VisualTestContext, Window, WindowAppearance, base::Root, point,
    px, size, test::TestWindowExt as _,
};

use super::{Page, Shell};
use crate::{
    actions,
    demo::{self, DemoEngine, Story},
    model::Storage,
    settings::{Settings, Values},
    theme,
};

/// The header of a disclosure, inside the scope of its name.
pub const DISCLOSURE: (&str, usize) = ("trigger", 0);

/// Moves the right edge of a column of a table, as the user does.
pub fn drag_column_edge(window: &mut Window, column: usize, distance: Pixels, cx: &mut App) {
    /// The part of the column that the user can grab.
    const HANDLE: Pixels = px(2.);
    window.render_frame(cx);
    let header = window.find(("col-header", column)).bounds();
    let start = point(header.right() - HANDLE, header.center().y);
    window.drag(start, start + point(distance, px(0.)), cx);
}

/// An open window whose content the test can change.
pub struct TestWindow {
    pub window: AnyWindowHandle,
    pub shell: Entity<Shell>,
    /// The calls of the engine.
    pub calls: Arc<Mutex<Vec<String>>>,
    _folder: tempfile::TempDir,
}

impl TestWindow {
    /// Opens a page. The app remembers the devices from earlier scans.
    pub fn open(cx: &mut TestAppContext, page: Page, engine: DemoEngine) -> Self {
        Self::open_with(cx, page, engine, true)
    }

    /// Opens a page of an app without earlier scans.
    pub fn open_new(cx: &mut TestAppContext, page: Page, engine: DemoEngine) -> Self {
        Self::open_with(cx, page, engine, false)
    }

    fn open_with(
        cx: &mut TestAppContext,
        page: Page,
        engine: DemoEngine,
        has_devices: bool,
    ) -> Self {
        // The scans run on threads of their own.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            theme::apply(WindowAppearance::Light, cx);
            Settings::temporary(Values::default(), cx);
            actions::init(cx);
            // A test does not wait for the end of a motion.
            cx.set_reduce_motion(true);
        });
        let folder = tempfile::tempdir().unwrap();
        let storage = Storage::at(folder.path().join("devices.json"));
        if has_devices {
            storage.save(&demo::inventory(), 1).unwrap();
        }
        let calls = engine.calls.clone();
        let mut shell = None;
        let window = cx.open_window(size(px(1_280.), px(2_000.)), |window, cx| {
            let view = cx.new(|cx| Shell::new(Arc::new(engine), storage, window, cx));
            shell = Some(view.clone());
            Root::new(view, window, cx)
        });
        let this = Self {
            window: window.into(),
            shell: shell.unwrap(),
            calls,
            _folder: folder,
        };
        cx.run_until_parked();
        let shell = this.shell.clone();
        this.update(cx, |window, cx| {
            shell.update(cx, |shell, cx| shell.show(page, window, cx));
        });
        this
    }

    /// Adds the measurements of a story.
    pub fn measure(&self, cx: &mut TestAppContext, story: Story) {
        let connection = cx.update(|cx| self.shell.read(cx).connection().clone());
        connection.update(cx, |connection, cx| {
            for (at, snapshot) in demo::snapshots(story) {
                connection.receive(snapshot, at, cx);
            }
        });
    }

    /// Uses the window, and waits for the effects.
    pub fn update<R>(
        &self,
        cx: &mut TestAppContext,
        act: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let result = cx
            .update_window(self.window, |_, window, cx| {
                window.draw(cx).clear(cx);
                act(window, cx)
            })
            .unwrap();
        cx.run_until_parked();
        result
    }

    /// Returns the names, the values, and the descriptions that VoiceOver reads.
    pub fn spoken(&self, cx: &mut TestAppContext) -> Vec<String> {
        VisualTestContext::from_window(self.window, cx).simulate_accessibility_activation();
        // The function `update` draws the window before the step.
        let tree = self.update(cx, |window, _| window.debug_a11y_tree_json().unwrap());
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let nodes = tree["nodes"].as_object().unwrap().values();
        nodes
            .flat_map(|node| {
                ["label", "value", "description"].map(|key| node["aria"][key].as_str())
            })
            .flatten()
            .map(str::to_owned)
            .collect()
    }

    /// Fails if VoiceOver does not read one of the texts.
    pub fn expect_spoken(&self, cx: &mut TestAppContext, texts: &[&str]) {
        let spoken = self.spoken(cx);
        for text in texts {
            assert!(
                spoken.iter().any(|spoken| spoken == text),
                "VoiceOver does not read {text:?}: {spoken:#?}"
            );
        }
    }

    /// Moves the keyboard focus to a button with the Tab key.
    pub fn focus(&self, cx: &mut TestAppContext, id: &'static str) {
        const STOPS: usize = 40;
        for _ in 0..STOPS {
            self.update(cx, |window, cx| window.press("tab", cx));
            if self.update(cx, |window, _| window.find(id).focused()) == Some(true) {
                return;
            }
        }
        panic!("the Tab key does not reach {id}");
    }

    /// Presses a key, and releases the key after it repeats a few times.
    pub fn hold(&self, cx: &mut TestAppContext, key: &'static str) {
        self.hold_with(cx, key, key);
    }

    /// Presses a key that repeats as another key. The user releases the Command key
    /// first, for example.
    pub fn hold_with(&self, cx: &mut TestAppContext, key: &'static str, repeated: &'static str) {
        let parse = |key| Keystroke::parse(key).unwrap().with_simulated_ime();
        for (key, is_held) in [(key, false), (repeated, true), (repeated, true)] {
            let event = KeyDownEvent {
                keystroke: parse(key),
                is_held,
                prefer_character_input: false,
            };
            // macOS types the character if no part of the window uses the key.
            let character = event.keystroke.key_char.clone();
            self.update(cx, |window, cx| {
                let result = window.dispatch_event(PlatformInput::KeyDown(event), cx);
                if let Some(character) = character.filter(|_| result.propagate) {
                    window.input(&character, cx);
                }
            });
        }
        let keystroke = parse(repeated);
        self.update(cx, |window, cx| {
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        });
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}
