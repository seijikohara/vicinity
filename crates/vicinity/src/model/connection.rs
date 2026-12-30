//! The measurements of the connection.

use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Subscription, Task};
use jiff::Timestamp;
use vicinity_core::diagnosis::{Diagnosis, Stage};
use vicinity_macos::{
    Error,
    monitor::{MonitorOptions, Snapshot},
};

use super::History;
use crate::{engine::Engine, settings::Settings};

/// Measures the connection until the window closes.
pub struct Connection {
    engine: Arc<dyn Engine>,
    options: MonitorOptions,
    /// The measurements end when the task is dropped.
    measuring: Option<Task<()>>,
    snapshot: Option<Snapshot>,
    history: History,
    /// The time when the headline changed.
    since: Option<Timestamp>,
    error: Option<String>,
    _settings: Subscription,
}

impl Connection {
    /// Creates the entity without measurements.
    pub fn new(engine: Arc<dyn Engine>, cx: &mut Context<Self>) -> Self {
        let settings = cx.observe_global::<Settings>(|this, cx| {
            let options = Settings::get(cx).monitor_options();
            if options != this.options {
                this.options = options;
                if !this.is_paused() {
                    this.start(cx);
                }
            }
        });
        Self {
            engine,
            options: Settings::get(cx).monitor_options(),
            measuring: None,
            snapshot: None,
            history: History::default(),
            since: None,
            error: None,
            _settings: settings,
        }
    }

    /// Starts the measurements from the beginning.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.history = History::default();
        self.since = None;
        self.resume(cx);
    }

    /// Continues after a pause, and keeps the earlier results.
    pub fn resume(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let (engine, options) = (self.engine.clone(), self.options.clone());
        let start = cx.background_spawn(async move { engine.measure(options) });
        self.measuring = Some(cx.spawn(async move |this, cx| {
            let mut measuring = match start.await {
                Ok(measuring) => measuring,
                Err(error) => {
                    // The window can be closed.
                    let _ = this.update(cx, |this, cx| this.fail(&error, cx));
                    return;
                }
            };
            while let Ok(snapshot) = measuring.snapshots.recv().await {
                let result = this.update(cx, |this, cx| {
                    this.receive(snapshot, Timestamp::now(), cx);
                });
                if result.is_err() {
                    break;
                }
            }
            drop(measuring.monitor);
        }));
        cx.notify();
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.measuring = None;
        cx.notify();
    }

    pub fn is_paused(&self) -> bool {
        self.measuring.is_none()
    }

    /// Adds the results of a round.
    pub fn receive(&mut self, snapshot: Snapshot, now: Timestamp, cx: &mut Context<Self>) {
        let has_changed = self
            .diagnosis()
            .is_none_or(|diagnosis| diagnosis.headline != snapshot.diagnosis.headline);
        if has_changed {
            self.since = Some(now);
        }
        self.history.record(&snapshot, now);
        self.snapshot = Some(snapshot);
        cx.notify();
    }

    fn fail(&mut self, error: &Error, cx: &mut Context<Self>) {
        log::error!("the measurements did not start: {error}");
        self.measuring = None;
        self.error = Some(error.to_string());
        cx.notify();
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    pub fn diagnosis(&self) -> Option<&Diagnosis> {
        self.snapshot.as_ref().map(|snapshot| &snapshot.diagnosis)
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// Returns the time when the connection got into the current state.
    pub fn since(&self) -> Option<Timestamp> {
        self.since
    }

    /// Returns the time of the latest result.
    pub fn latest(&self) -> Option<Timestamp> {
        Stage::ALL
            .into_iter()
            .filter_map(|stage| self.history.series(stage)?.points().next_back())
            .map(|point| point.at)
            .max()
    }

    /// Returns why the measurements did not start.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
