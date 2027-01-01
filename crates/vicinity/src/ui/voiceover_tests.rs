//! The texts that VoiceOver reads.

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use vicinity_core::ports::PortScope;

use super::{
    Page, notices,
    testing::{DISCLOSURE, TestWindow},
};
use crate::{
    demo::{DemoEngine, Story},
    settings::Settings,
};

#[gpui_kit::test]
fn voiceover_reads_the_diagnosis(cx: &mut TestAppContext) {
    let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
    test.expect_spoken(cx, &["Measuring your connection…"]);
    test.measure(cx, Story::ProviderLoss);
    test.expect_spoken(cx, &["Measured servers, 4, Collapsed"]);
    test.update(cx, |window, cx| {
        window.within("servers").click(DISCLOSURE, cx);
    });
    test.expect_spoken(
        cx,
        &[
            // The pages and the current network
            "Diagnosis, Problem",
            "Hinoki",
            "This Mac: 192.168.4.23",
            "Devices, 16, 2 new",
            // The headline and the chart
            "Data gets lost between your router and the provider",
            "Latest: 33 ms",
            "Response time of the Internet. Latest: 33 ms. 43 requests without an answer. The \
             axis ends at 80 ms.",
            "43 requests without an answer",
            // The finding
            "What you can do",
            "1. Restart the modem, and make sure that its cables are connected.",
            "Provider: lost",
            "13 of 60 (22 %)",
            // The table with the servers
            "Measured servers, 4, Expanded",
            "Jitter",
            "Name server",
        ],
    );
}

#[gpui_kit::test]
fn voiceover_reads_the_devices(cx: &mut TestAppContext) {
    let test = TestWindow::open(cx, Page::Devices, DemoEngine::default());
    test.update(cx, |window, cx| window.click("scan", cx));
    test.update(cx, |window, cx| window.click(("device", 0_usize), cx));
    test.expect_spoken(
        cx,
        &[
            "2 new devices",
            "192.168.4.0/24, 254 addresses",
            // A cell, and the row with the visible values
            "Espressif device, New",
            "Espressif device, Smart device, New, Espressif, 192.168.4.114, Here now",
            // The details
            "Kind of the device: Probably a router",
            "Ports to check: Common ports",
            "MAC",
            "24:5a:4c:10:20:30",
            "Found by",
            "Network settings, Address table, UPnP",
            "Made by Ubiquiti",
            "First seen",
        ],
    );
    cx.update(|cx| Settings::update(cx, |values| values.port_scope = PortScope::Own));
    test.update(cx, |window, cx| window.click("own-ports", cx));
    test.update(cx, |window, cx| window.input("90-80", cx));
    test.update(cx, |window, cx| window.press("enter", cx));
    test.expect_spoken(cx, &["“90-80” ends before it starts. Enter 80-90."]);
}

#[gpui_kit::test]
fn voiceover_reads_the_networks_and_the_interfaces(cx: &mut TestAppContext) {
    let test = TestWindow::open(cx, Page::Wifi, DemoEngine::default());
    test.measure(cx, Story::Good);
    test.expect_spoken(
        cx,
        &[
            "Connected to",
            "Transmit rate",
            "864 Mbit/s",
            "Channels and signals at 5 GHz. 7 networks. 8 channels busy or crowded. Strongest: \
             Hinoki, channel 36; Maple Court 3F, channel 36; tanuki-net, channel 44; Yuzu, \
             channel 52; Studio Kumo, channel 100. The axis ends at -30 dBm.",
            "Lightly used",
            "15 networks",
            "Hinoki, Connected, 5 GHz, channel 36, 80 MHz, -54 dBm, Excellent, Wi-Fi 6, \
             security: WPA2/WPA3, 24:5a:4c:10:20:31",
            "security: Open",
            "Everyone nearby can read data that apps do not encrypt.",
        ],
    );
    test.update(cx, |window, cx| window.press("cmd-4", cx));
    test.expect_spoken(
        cx,
        &[
            "In use",
            "Wi-Fi (en0), Main connection, Connected, Expanded",
            "Name server",
            "Link-local",
        ],
    );
}

#[gpui_kit::test]
fn voiceover_reads_the_dialogs_and_the_messages(cx: &mut TestAppContext) {
    let test = TestWindow::open(cx, Page::Interfaces, DemoEngine::default());
    test.update(cx, |window, cx| window.press("cmd-k", cx));
    // The first row also names the group.
    test.expect_spoken(cx, &["Show diagnosis, ⌘1, Pages", "Show devices, ⌘2"]);
    test.update(cx, |window, cx| window.press("escape", cx));
    test.update(cx, |window, cx| window.press("cmd-,", cx));
    test.expect_spoken(
        cx,
        &[
            "Appearance",
            "Text size",
            "The size applies to the entire window.",
            "16",
        ],
    );
    test.update(cx, |window, cx| {
        window.within("0-1-0").click("sidebar-item", cx);
    });
    test.expect_spoken(
        cx,
        &[
            "Servers on the Internet",
            "Vicinity measures the time to these servers. Separate the addresses with commas.",
            "A gentle scan takes longer. Use it if a scan disturbs your network.",
        ],
    );
    test.update(cx, |window, cx| window.press("escape", cx));
    test.update(cx, |window, cx| {
        notices::failed("The export failed", "The disk is full.", window, cx);
    });
    test.expect_spoken(cx, &["The export failed", "The disk is full."]);
}
