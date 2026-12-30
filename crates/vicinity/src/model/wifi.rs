//! The Wi-Fi networks nearby.

use std::{sync::Arc, time::Duration};

use futures_channel::mpsc;
use gpui_kit::{App, AppContext as _, Context, Entity, Task};
use vicinity_core::{
    channel::{Band, Regulation},
    channel_analysis::{BandAnalysis, analyze, usual_width},
    wifi::{WifiConnection, WifiNetwork},
};
use vicinity_macos::{Error, location::LocationAccess, wifi::WifiState};

use super::Connection;
use crate::engine::{Engine, Location, Radio};

/// The time between two scans while the page is visible.
const INTERVAL: Duration = Duration::from_secs(30);

/// Finds the networks nearby while the page is visible.
pub struct Wifi {
    engine: Arc<dyn Engine>,
    connection: Entity<Connection>,
    radio: Option<Radio>,
    networks: Vec<WifiNetwork>,
    has_scanned: bool,
    scan: Option<Task<()>>,
    /// Repeats the scan. The task exists only while the page is visible.
    repetition: Option<Task<()>>,
    location: Location,
    error: Option<String>,
    _location_changes: Task<()>,
}

impl Wifi {
    pub fn new(
        engine: Arc<dyn Engine>,
        connection: Entity<Connection>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (sender, mut changes) = mpsc::unbounded();
        let location = engine.location(Box::new(move |access| {
            // The receiver is gone after the window closed.
            let _ = sender.unbounded_send(access);
        }));
        let location_changes = cx.spawn(async move |this, cx| {
            while let Ok(access) = changes.recv().await {
                let _ = this.update(cx, |this: &mut Self, cx| this.set_access(access, cx));
            }
        });
        Self {
            engine,
            connection,
            radio: None,
            networks: Vec::new(),
            has_scanned: false,
            scan: None,
            repetition: None,
            location,
            error: None,
            _location_changes: location_changes,
        }
    }

    fn set_access(&mut self, access: LocationAccess, cx: &mut Context<Self>) {
        if self.location.access != access {
            self.location.access = access;
            // The next scan returns the names, or hides them.
            if self.repetition.is_some() {
                self.start_scan(cx);
            }
            cx.notify();
        }
    }

    /// Scans now and then again while the page stays visible.
    pub fn set_visible(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        if is_visible == self.repetition.is_some() {
            return;
        }
        if !is_visible {
            self.repetition = None;
            return;
        }
        self.start_scan(cx);
        self.repetition = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(INTERVAL).await;
                if this.update(cx, |this, cx| this.start_scan(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    pub fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        let engine = self.engine.clone();
        let work = cx.background_spawn(async move { (engine.radio(), engine.scan_wifi()) });
        self.scan = Some(cx.spawn(async move |this, cx| {
            let (radio, result) = work.await;
            // The window can be closed.
            let _ = this.update(cx, |this, cx| this.finish_scan(radio, result, cx));
        }));
        cx.notify();
    }

    fn finish_scan(
        &mut self,
        radio: Radio,
        result: Result<Vec<WifiNetwork>, Error>,
        cx: &mut Context<Self>,
    ) {
        self.scan = None;
        self.radio = Some(radio);
        match result {
            Ok(networks) => {
                self.networks = networks;
                self.has_scanned = true;
                self.error = None;
            }
            Err(error) => {
                log::warn!("the scan for Wi-Fi networks failed: {error}");
                if matches!(error, Error::NoWifi | Error::WifiOff) {
                    self.networks.clear();
                }
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    pub fn is_scanning(&self) -> bool {
        self.scan.is_some()
    }

    /// Returns whether a scan returned networks since the start of the app.
    pub fn has_scanned(&self) -> bool {
        self.has_scanned
    }

    pub fn networks(&self) -> &[WifiNetwork] {
        &self.networks
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn state(&self) -> Option<&WifiState> {
        self.radio.as_ref().map(|radio| &radio.state)
    }

    pub fn country(&self) -> Option<&str> {
        self.radio.as_ref()?.country.as_deref()
    }

    /// Returns the connection of this Mac. The measurements are newer than the
    /// latest scan.
    pub fn current<'a>(&'a self, cx: &'a App) -> Option<&'a WifiConnection> {
        let connection = self.connection.read(cx);
        let measured = connection.snapshot().filter(|_| !connection.is_paused());
        measured
            .and_then(|snapshot| snapshot.wifi.as_ref())
            .or(match self.state() {
                Some(WifiState::Connected(connection)) => Some(connection),
                _ => None,
            })
    }

    /// Finds the best channel of a band.
    pub fn analysis(&self, band: Band) -> BandAnalysis {
        let current = self
            .networks
            .iter()
            .find(|network| network.is_current && network.channel.band == band);
        // Another width needs another setting of the access point.
        let width = current.map_or(usual_width(band), |network| network.channel.width);
        let channels = self.radio.as_ref().map_or(&[][..], |radio| &radio.channels);
        analyze(
            band,
            width,
            &self.networks,
            Regulation::of(self.country()),
            channels,
        )
    }

    pub fn access(&self) -> LocationAccess {
        self.location.access
    }

    /// Makes macOS ask for the location.
    pub fn request_location(&self) {
        (self.location.request)();
    }
}
