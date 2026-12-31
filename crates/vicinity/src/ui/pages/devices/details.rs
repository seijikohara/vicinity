//! The details of the selected device, and the operations on it.

use std::net::IpAddr;

use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, Textarea},
        menu::{DropdownMenu as _, PopupMenuItem},
        progress::Progress,
        scroll::ScrollableElement as _,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, relative,
};
use jiff::Timestamp;
use vicinity_core::{
    classification::DeviceKind,
    device::{Device, DeviceKey},
    diagnosis::milliseconds,
    inventory::{Change, DeviceRecord, Event},
    ports::{COMMON_PORTS, Port},
};

use super::{DETAILS_WIDTH, DevicesPage, list::kind_icon};
use crate::{
    assets::IconName,
    format,
    model::{PortCheck, Presence},
    theme::{BODY, CAPTION, tabular},
    ui::{
        dialogs,
        elements::{caption, fact, quiet_icon, section},
    },
};

/// The number of changes that the history shows.
const HISTORY: usize = 20;
/// Explains the state “No answer”.
const NO_ANSWER: &str = "The device did not answer the latest scan. Only the address table of \
                         macOS contains it, for up to 20 minutes after the device left. A device \
                         that sleeps or ignores requests also does not answer.";

impl DevicesPage {
    pub(super) fn render_details(
        &self,
        key: DeviceKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let model = self.model.read(cx);
        let entry = self
            .model
            .read(cx)
            .entries(Timestamp::now(), cx)
            .into_iter()
            .find(|entry| entry.key == key)?;
        let record = model.device(&key).cloned();
        let found = model.details(&key).cloned();
        let events: Vec<Event> = model
            .record()
            .into_iter()
            .flat_map(|network| network.events.iter().rev())
            .filter(|event| event.device == key)
            .take(HISTORY)
            .cloned()
            .collect();
        let addresses = record.as_ref().map_or_else(
            || found.as_ref().map(|device| device.addresses.clone()),
            |record| Some(record.addresses.clone()),
        );
        let content = v_flex()
            .gap_5()
            .p_4()
            .child(self.render_identity(entry.kind, record.as_ref(), &entry.name, cx))
            .when(entry.presence == Presence::Silent, |this| {
                this.child(explanation(NO_ANSWER, cx).id("no-answer").test_support())
            })
            .when_some(record.as_ref(), |this, record| {
                this.child(self.render_operations(
                    record,
                    // A device that ignores a scan can still have open ports.
                    matches!(
                        entry.presence,
                        Presence::Here | Presence::Silent | Presence::Waiting
                    ),
                    entry.is_this_mac,
                    cx,
                ))
            })
            .child(self.render_addresses(key, &addresses.unwrap_or_default(), record.as_ref(), cx))
            .child(render_facts(found.as_ref(), entry.vendor.as_deref(), cx))
            .when_some(found.as_ref(), |this, device| {
                this.children(render_services(device, cx))
                    .child(render_reasons(device, cx))
            })
            .when_some(record.as_ref(), |this, record| {
                this.child(render_history(record, &events, cx))
            });
        // A small window keeps space for the list.
        let width = px(DETAILS_WIDTH).min(window.viewport_size().width / 2.);
        Some(
            div()
                .id("details")
                .role(Role::Region)
                .aria_label("Details of the device")
                .flex_none()
                .w(width)
                .h_full()
                .border_l_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .id("details-content")
                        .size_full()
                        .overflow_y_scrollbar()
                        .child(content),
                ),
        )
    }

    /// Shows the name, the kind, and the notes that the user can change.
    fn render_identity(
        &self,
        kind: DeviceKind,
        record: Option<&DeviceRecord>,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let close = Button::new("close-details")
            .ghost()
            .small()
            .icon(IconName::X)
            .accessibility_label("Close the details")
            .tooltip("Close the details")
            .on_click(cx.listener(|this, _, window, cx| this.select(None, window, cx)));
        let header = h_flex()
            .gap_2()
            .child(
                Icon::new(kind_icon(kind))
                    .size_5()
                    .flex_none()
                    .text_color(cx.theme().primary),
            )
            .child(if record.is_some() {
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.name).small().aria_label("Name"))
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(BODY)
                    .child(name.to_owned())
            })
            .child(close);
        v_flex()
            .gap_2()
            .child(header)
            .when_some(record, |this, record| {
                this.child(self.render_kind(record, cx))
                    .child(Textarea::new(&self.notes).small().aria_label("Notes"))
            })
    }

    fn render_kind(
        &self,
        record: &DeviceRecord,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = cx.entity();
        let (custom, presumed) = (record.custom_kind, record.kind);
        let label = if custom.is_none() && presumed != DeviceKind::Unknown {
            format!(
                "Probably a {}",
                presumed.name().to_lowercase().replace("tv", "TV")
            )
        } else {
            record.display_kind().name().to_owned()
        };
        Button::new("kind")
            .outline()
            .small()
            .label(label)
            .dropdown_caret(true)
            .accessibility_label("Kind of the device")
            .dropdown_menu(move |menu, _, _| {
                let item = |label: String, kind: Option<DeviceKind>| {
                    let page = page.clone();
                    PopupMenuItem::new(label)
                        .checked(kind == custom)
                        .on_click(move |_, _, cx| {
                            page.update(cx, |page, cx| {
                                page.edit(cx, |record| record.custom_kind = kind);
                            });
                        })
                };
                let automatic = item(format!("Automatic ({})", presumed.name()), None);
                DeviceKind::ALL
                    .into_iter()
                    .fold(menu.item(automatic).separator(), |menu, kind| {
                        menu.item(item(kind.name().to_owned(), Some(kind)).icon(kind_icon(kind)))
                    })
            })
    }

    fn render_operations(
        &self,
        record: &DeviceRecord,
        is_here: bool,
        is_this_mac: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = record.key;
        let check = self.model.read(cx).port_check(&key);
        let is_running = check.is_some_and(PortCheck::is_running);
        let ports = if is_running {
            Button::new("stop-ports")
                .label("Stop")
                .icon(IconName::CircleStop)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .update(cx, |model, _| model.cancel_port_check(&key));
                }))
        } else {
            Button::new("check-ports")
                .label("Check ports")
                .icon(IconName::Plug)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .update(cx, |model, cx| model.check_ports(key, cx));
                }))
        };
        let can_wake = matches!(key, DeviceKey::Mac(_)) && !is_this_mac;
        let name = record.display_name().to_owned();
        let forget = {
            let model = self.model.clone();
            move |window: &mut Window, cx: &mut App| {
                dialogs::forget(&model, key, &name, window, cx);
            }
        };
        let results = check.map(|check| render_ports(check, main_address(record), cx));
        let is_new = !record.is_known;
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(ports.outline().small())
                    .when(can_wake, |this| {
                        this.child(
                            Button::new("wake")
                                .outline()
                                .small()
                                .label("Wake")
                                .icon(IconName::Power)
                                .tooltip("Send a message that wakes a sleeping device")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.model.update(cx, |model, cx| model.wake(key, cx));
                                })),
                        )
                    })
                    .child(
                        Button::new("forget")
                            .outline()
                            .small()
                            .label("Forget…")
                            .icon(IconName::Trash)
                            .on_click(move |_, window, cx| forget(window, cx)),
                    )
                    .when(is_new, |this| {
                        this.child(
                            Button::new("known")
                                .outline()
                                .small()
                                .label("Mark as known")
                                .icon(IconName::Check)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.edit(cx, |record| record.is_known = true);
                                })),
                        )
                    }),
            )
            .when(results.is_none(), |this| {
                this.child(explanation(
                    if is_here {
                        format!(
                            "“Check ports” connects to {} common ports of this device, and of no \
                             other device.",
                            COMMON_PORTS.len()
                        )
                    } else {
                        "The device is not in the network now, so it does not answer.".to_owned()
                    },
                    cx,
                ))
            })
            .children(results)
    }

    fn render_addresses(
        &self,
        key: DeviceKey,
        addresses: &[IpAddr],
        record: Option<&DeviceRecord>,
        cx: &App,
    ) -> Div {
        let (ipv4, ipv6): (Vec<IpAddr>, Vec<IpAddr>) =
            addresses.iter().partition(|address| address.is_ipv4());
        let rows = [("IPv4", ipv4), ("IPv6", ipv6)]
            .into_iter()
            .flat_map(|(name, addresses)| {
                addresses
                    .into_iter()
                    .enumerate()
                    .map(move |(index, address)| {
                        // The name appears only once for several addresses.
                        let name = if index == 0 { name } else { "" };
                        (name, address.to_string())
                    })
            })
            .chain(match key {
                DeviceKey::Mac(mac) => Some(("MAC", mac.to_string())),
                DeviceKey::Address(_) => None,
            });
        let is_private = matches!(key, DeviceKey::Mac(mac) if mac.is_private());
        let similar = record
            .and_then(|record| self.model.read(cx).device(&record.resembles?))
            .map(|record| record.display_name().to_owned());
        v_flex()
            .gap_1()
            .child(section("Addresses"))
            .children(rows.map(|(name, value)| fact(name, copyable(value), cx)))
            .when(is_private, |this| {
                this.child(explanation(
                    "This is a private MAC address. The device invents it for each network to \
                     prevent tracking, and can change it. After a change, the device looks new.",
                    cx,
                ))
            })
            .children(similar.map(|name| {
                explanation(
                    format!("This is probably {name} with a new private address."),
                    cx,
                )
            }))
    }
}

/// Returns the address for the operations.
fn main_address(record: &DeviceRecord) -> Option<IpAddr> {
    let ipv4 = record.addresses.iter().find(|address| address.is_ipv4());
    ipv4.or(record.addresses.first()).copied()
}

fn explanation(text: impl Into<SharedString>, cx: &App) -> Div {
    caption(text, cx).line_height(relative(1.45))
}

/// Shows an address with a button that copies it.
fn copyable(value: String) -> impl IntoElement {
    let label = format!("Copy {value}");
    h_flex()
        .items_start()
        .gap_1()
        .child(div().flex_1().min_w_0().child(value.clone()))
        .child(
            Button::new(SharedString::from(label.clone()))
                .ghost()
                .xsmall()
                .icon(IconName::Copy)
                .accessibility_label(label)
                .tooltip("Copy")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                }),
        )
}

fn render_facts(device: Option<&Device>, vendor: Option<&str>, cx: &App) -> Div {
    let text = |value: Option<&String>| value.cloned();
    let rows = [
        ("Manufacturer", vendor.map(str::to_owned)),
        (
            "Model",
            text(device.and_then(|device| device.model.as_ref())),
        ),
        (
            "Host name",
            text(device.and_then(|device| device.host_name.as_ref())),
        ),
        (
            "Response",
            device.and_then(|device| device.latency).map(milliseconds),
        ),
    ];
    let rows: Vec<Div> = rows
        .into_iter()
        .filter_map(|(name, value)| Some(fact(name, value?, cx)))
        .collect();
    v_flex()
        .gap_1()
        .child(section("Device"))
        .children(rows)
        .when(device.is_none(), |this| {
            this.child(explanation(
                "Scan the network to see the model and the services.",
                cx,
            ))
        })
}

fn render_services(device: &Device, cx: &App) -> Option<Div> {
    if device.services.is_empty() {
        return None;
    }
    let rows = device.services.iter().map(|service| {
        h_flex()
            .justify_between()
            .gap_3()
            .text_size(BODY)
            .child(div().min_w_0().truncate().child(service.label().to_owned()))
            .children(service.port.map(|port| {
                caption(format!("Port {port}"), cx)
                    .flex_none()
                    .font_features(tabular())
            }))
    });
    Some(
        v_flex()
            .gap_1()
            .child(section("Announced services"))
            .children(rows),
    )
}

/// Returns the ways in which the scan found a device.
fn methods(device: &Device) -> Vec<&'static str> {
    [
        (device.is_this_mac, "Settings of this Mac"),
        (device.is_router, "Network settings"),
        (device.latency.is_some(), "Answer to a request"),
        (device.mac.is_some() && !device.is_this_mac, "Address table"),
        (!device.services.is_empty(), "Bonjour"),
        (device.upnp_kind.is_some(), "UPnP"),
        (device.has_netbios, "NetBIOS"),
        (device.has_ws_discovery, "WS-Discovery"),
    ]
    .into_iter()
    .filter_map(|(applies, name)| applies.then_some(name))
    .collect()
}

fn render_reasons(device: &Device, cx: &App) -> Div {
    let reasons = &device.classification.reasons;
    v_flex()
        .gap_1()
        .child(section("How Vicinity knows"))
        .child(fact("Found by", methods(device).join(", "), cx))
        .when(!reasons.is_empty(), |this| {
            this.child(fact("Kind", v_flex().children(reasons.iter().cloned()), cx))
        })
}

fn render_ports(check: &PortCheck, address: Option<IpAddr>, cx: &App) -> Div {
    let theme = cx.theme();
    let count = COMMON_PORTS.len();
    #[allow(clippy::cast_precision_loss, reason = "the list has 100 ports")]
    let value = check.done as f32 / count as f32 * 100.;
    let rows = check
        .open
        .iter()
        .map(|port| render_port(*port, address, cx));
    v_flex()
        .gap_1()
        .when(check.is_running(), |this| {
            this.child(
                h_flex()
                    .gap_2()
                    .child(
                        Progress::new("ports-progress")
                            .accessibility_label("Progress of the port check")
                            .flex_1()
                            .value(value),
                    )
                    .child(
                        caption(format!("{} of {count}", check.done), cx).font_features(tabular()),
                    ),
            )
        })
        .children(rows)
        .when(!check.is_running() && check.error.is_none(), |this| {
            this.child(explanation(
                if check.open.is_empty() {
                    format!("None of the {} checked ports is open.", check.done)
                } else {
                    format!(
                        "{} of {} checked ports accept connections.",
                        check.open.len(),
                        check.done
                    )
                },
                cx,
            ))
        })
        .children(check.error.clone().map(|error| {
            h_flex()
                .items_start()
                .gap_1p5()
                .text_size(CAPTION)
                .text_color(theme.red)
                .child(Icon::new(IconName::CircleAlert).xsmall().mt_0p5())
                .child(div().flex_1().min_w_0().child(format!("{error}.")))
        }))
}

fn render_port(port: Port, address: Option<IpAddr>, cx: &App) -> impl IntoElement {
    let open = port.open_with.zip(address).map(|(open_with, address)| {
        let url = open_with.url(address, port.number);
        Button::new(("open-port", usize::from(port.number)))
            .link()
            .small()
            .label(open_with.action())
            .tooltip(url.clone())
            .on_click(move |_, _, cx| cx.open_url(&url))
            .into_any_element()
    });
    h_flex()
        .id(("port", usize::from(port.number)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("Port {}, {}", port.number, port.service))
        .min_h(px(28.))
        .gap_2()
        .text_size(BODY)
        .child(
            div()
                .flex_none()
                .w(px(48.))
                .font_features(tabular())
                .text_color(cx.theme().muted_foreground)
                .child(port.number.to_string()),
        )
        .child(div().flex_1().min_w_0().truncate().child(port.service))
        .children(open)
}

fn describe(change: &Change) -> String {
    let join = |addresses: &[IpAddr]| {
        let texts: Vec<_> = addresses.iter().map(ToString::to_string).collect();
        texts.join(", ")
    };
    match change {
        Change::Appeared => "Appeared for the first time".to_owned(),
        Change::Returned => "Came back".to_owned(),
        Change::Disappeared => "Left the network".to_owned(),
        Change::AddressChanged { from, to } => {
            format!("Changed its address from {} to {}", join(from), join(to))
        }
    }
}

fn render_history(record: &DeviceRecord, events: &[Event], cx: &App) -> Div {
    let line = |icon: IconName, text: String, at: Timestamp| -> AnyElement {
        h_flex()
            .items_start()
            .gap_2()
            .text_size(BODY)
            .child(quiet_icon(icon, cx).xsmall().mt_0p5())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(text)
                    .child(caption(format::date_time(at), cx).font_features(tabular())),
            )
            .into_any_element()
    };
    let rows = events.iter().map(|event| {
        let icon = match event.change {
            Change::Appeared => IconName::Plus,
            Change::Returned => IconName::ArrowUp,
            Change::Disappeared => IconName::ArrowDown,
            Change::AddressChanged { .. } => IconName::RefreshCw,
        };
        line(icon, describe(&event.change), event.at)
    });
    v_flex()
        .gap_2()
        .child(section("History"))
        .child(
            v_flex()
                .gap_1()
                .child(fact("First seen", format::date_time(record.first_seen), cx))
                .child(fact("Last seen", format::date_time(record.last_seen), cx)),
        )
        .children(rows)
}

#[cfg(test)]
mod tests {
    use vicinity_core::{
        device::{DeviceCollector, Observation},
        protocol::ws_discovery::DeviceDescription,
    };

    use super::*;
    use crate::demo;

    #[test]
    fn a_change_is_a_sentence() {
        let change = Change::AddressChanged {
            from: vec![[192, 168, 4, 2].into()],
            to: vec![[192, 168, 4, 9].into(), [192, 168, 4, 10].into()],
        };
        assert_eq!(
            describe(&change),
            "Changed its address from 192.168.4.2 to 192.168.4.9, 192.168.4.10"
        );
    }

    #[test]
    fn names_the_method_of_a_windows_computer() {
        let mut collector = DeviceCollector::default();
        collector.observe(Observation::WsDiscovery {
            address: [192, 168, 4, 2].into(),
            description: DeviceDescription::default(),
        });
        assert_eq!(methods(&collector.devices()[0]), ["WS-Discovery"]);
    }

    #[test]
    fn every_device_has_a_method() {
        for device in demo::devices() {
            assert!(!methods(&device).is_empty(), "{}", device.label());
        }
    }
}
