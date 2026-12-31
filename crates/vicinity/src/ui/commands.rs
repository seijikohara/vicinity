//! The palette with all commands, and the palette with the ranges.

use gpui_kit::{App, Entity, Window};

use super::palette::{self, Entry};
use crate::{
    actions::{
        About, CopyReport, ExportDevices, Find, LargerText, MarkAllKnown, OpenWebsite, Refresh,
        ResetTextSize, SelectRange, ShowDevices, ShowDiagnosis, ShowInterfaces, ShowSettings,
        ShowWifi, SmallerText, StopScan, TogglePause, ToggleSidebar,
    },
    assets::IconName,
    format,
    model::Devices,
};

/// Shows all commands.
pub fn show_all(window: &mut Window, cx: &mut App) {
    palette::open("Search for a command", commands(), window, cx);
}

/// Shows the ranges that a scan can cover.
pub fn select_range(devices: &Entity<Devices>, window: &mut Window, cx: &mut App) {
    let model = devices.read(cx);
    let selected = model.range();
    let entries = model
        .ranges()
        .into_iter()
        .map(|range| {
            let devices = devices.clone();
            Entry::call(
                "Ranges of your network",
                IconName::Radar,
                model.range_label(range),
                move |_, cx| {
                    devices.update(cx, |devices, cx| devices.select_range(range, cx));
                },
            )
            .detail(format::count(range.count() as usize, "address"))
            .checked(selected == Some(range))
        })
        .collect();
    palette::open("Search for an address", entries, window, cx);
}

fn commands() -> Vec<Entry> {
    const PAGES: &str = "Pages";
    const NETWORK: &str = "Network";
    const DEVICES: &str = "Devices";
    const APP: &str = "App";
    vec![
        Entry::action(PAGES, IconName::Activity, "Show diagnosis", ShowDiagnosis),
        Entry::action(
            PAGES,
            IconName::MonitorSmartphone,
            "Show devices",
            ShowDevices,
        ),
        Entry::action(PAGES, IconName::Wifi, "Show Wi-Fi", ShowWifi),
        Entry::action(PAGES, IconName::Network, "Show interfaces", ShowInterfaces),
        Entry::action(PAGES, IconName::Search, "Find in the page", Find),
        Entry::action(
            NETWORK,
            IconName::RefreshCw,
            "Scan or measure again",
            Refresh,
        ),
        Entry::action(
            NETWORK,
            IconName::Pause,
            "Pause or resume the measurements",
            TogglePause,
        ),
        Entry::action(NETWORK, IconName::Copy, "Copy report", CopyReport),
        Entry::action(DEVICES, IconName::CircleStop, "Stop scan", StopScan),
        Entry::action(DEVICES, IconName::Radar, "Select range…", SelectRange),
        Entry::action(DEVICES, IconName::Check, "Mark all as known", MarkAllKnown),
        Entry::action(DEVICES, IconName::Download, "Export as CSV…", ExportDevices),
        Entry::action(APP, IconName::Settings, "Settings…", ShowSettings),
        Entry::action(
            APP,
            IconName::PanelLeft,
            "Show or hide the sidebar",
            ToggleSidebar,
        ),
        Entry::action(APP, IconName::Plus, "Larger text", LargerText),
        Entry::action(APP, IconName::Minus, "Smaller text", SmallerText),
        Entry::action(APP, IconName::Undo2, "Original text size", ResetTextSize),
        Entry::action(
            APP,
            IconName::ExternalLink,
            "Vicinity on GitHub",
            OpenWebsite,
        ),
        Entry::action(APP, IconName::CircleAlert, "About Vicinity", About),
    ]
}
