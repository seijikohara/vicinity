//! The details of the selected device, and the operations on it.

use std::net::IpAddr;

use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, InteractiveElement as _, IntoElement,
    ParentElement as _, Rems, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, Sizable as _,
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
    px, relative, rems,
};
use jiff::Timestamp;
use vicinity_core::{
    classification::DeviceKind,
    device::{Device, DeviceKey},
    diagnosis::milliseconds,
    identification::Identification,
    inventory::{Change, DeviceRecord, Event},
    ports::{Port, PortScope, SHOWN_PORTS},
};

use super::{DETAILS_WIDTH, DevicesPage, list::kind_icon};
use crate::{
    assets::IconName,
    format,
    model::{PortCheck, Presence},
    settings::Settings,
    theme::{BODY, CAPTION, tabular},
    ui::{
        dialogs,
        elements::{caption, fact, quiet_icon, section},
    },
};

/// The number of changes that the history shows.
const HISTORY: usize = 20;
/// The width of the numbers in the list of the open ports.
const PORT_WIDTH: Rems = rems(3.);
/// Explains what the identification sends.
const IDENTIFICATION: &str = "“Identify services” connects to each open port of this device. A \
                              service that sends nothing gets a request for its start page, \
                              “GET /”. Some ports get a second connection, with or without \
                              encryption. The requests contain no names and no passwords.";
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
                .on_click(cx.listener(|this, _, _, cx| this.check_ports(cx)))
        };
        let scope = Settings::get(cx).port_scope;
        let can_wake = matches!(key, DeviceKey::Mac(_)) && !is_this_mac;
        let name = record.display_name().to_owned();
        let forget = {
            let model = self.model.clone();
            move |window: &mut Window, cx: &mut App| {
                dialogs::forget(&model, key, &name, window, cx);
            }
        };
        let results = check.map(|check| self.render_ports(key, check, main_address(record), cx));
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
            .child(self.render_scope(scope, is_running, cx))
            .when(results.is_none(), |this| {
                this.child(explanation(
                    if is_here {
                        format!(
                            "“Check ports” connects to {} on this device, and to no other \
                             device. The check sends no data.",
                            match scope {
                                PortScope::Common => "100 common ports",
                                PortScope::WellKnown => "the ports 1 to 1,023",
                                PortScope::All => "all 65,535 ports",
                                PortScope::Own => "the ports that you enter",
                            }
                        )
                    } else {
                        "The device is not in the network now, so it does not answer.".to_owned()
                    },
                    cx,
                ))
            })
            .children(results)
    }

    /// Shows which ports a check asks.
    fn render_scope(&self, selected: PortScope, is_running: bool, cx: &mut Context<Self>) -> Div {
        let page = cx.entity();
        let menu = Button::new("port-scope")
            .outline()
            .small()
            .label(selected.label())
            .dropdown_caret(true)
            .disabled(is_running)
            .accessibility_label("Ports to check")
            .dropdown_menu(move |menu, _, _| {
                PortScope::ALL.into_iter().fold(menu, |menu, scope| {
                    let page = page.clone();
                    menu.item(
                        PopupMenuItem::new(scope.label())
                            .checked(scope == selected)
                            .on_click(move |_, _, cx| {
                                Settings::update(cx, |values| values.port_scope = scope);
                                page.update(cx, |page, cx| {
                                    page.ports_problem = None;
                                    cx.notify();
                                });
                            }),
                    )
                })
            });
        let is_own = selected == PortScope::Own;
        v_flex()
            .gap_2()
            .child(menu)
            .when(is_own, |this| {
                this.child(
                    div().id("own-ports").test_support().child(
                        Input::new(&self.own_ports)
                            .small()
                            .disabled(is_running)
                            .aria_label("Own ports"),
                    ),
                )
            })
            .children(
                self.ports_problem
                    .clone()
                    .filter(|_| is_own)
                    .map(|problem| {
                        problem_text(&problem, cx)
                            .id("ports-problem")
                            .test_support()
                    }),
            )
    }

    /// Shows the progress and the result of a check.
    fn render_ports(
        &self,
        key: DeviceKey,
        check: &PortCheck,
        address: Option<IpAddr>,
        cx: &Context<Self>,
    ) -> Div {
        let rows = check
            .shown()
            .iter()
            .map(|port| render_port(*port, check.services.get(&port.number), address, cx));
        let continues = cx.listener(move |this, _, _, cx| {
            this.model
                .update(cx, |model, cx| model.continue_port_check(key, cx));
        });
        v_flex()
            .gap_1()
            .when(check.is_running(), |this| {
                this.child(render_progress(check, cx))
            })
            .children(rows)
            .when(check.open.len() > SHOWN_PORTS, |this| {
                this.child(explanation(
                    format!("The list shows the first {SHOWN_PORTS} open ports."),
                    cx,
                ))
            })
            .children(result(check).map(|result| explanation(result, cx)))
            .when(check.is_silent, |this| {
                this.child(
                    h_flex().pt_1().child(
                        Button::new("continue-ports")
                            .outline()
                            .small()
                            .label("Continue anyway")
                            .on_click(continues),
                    ),
                )
            })
            .children(check.error.as_deref().map(|error| problem_text(error, cx)))
            .when(!check.is_running() && !check.open.is_empty(), |this| {
                this.child(self.render_identification(key, check, cx))
            })
    }

    /// Shows the operation that asks the open ports for their services.
    fn render_identification(&self, key: DeviceKey, check: &PortCheck, cx: &Context<Self>) -> Div {
        let (done, total) = (check.services.len(), check.shown().len());
        let button = if check.is_identifying() {
            Button::new("stop-identification")
                .label("Stop")
                .icon(IconName::CircleStop)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .update(cx, |model, _| model.cancel_identification(&key));
                }))
        } else {
            Button::new("identify-services")
                .label("Identify services")
                .icon(IconName::Search)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .update(cx, |model, cx| model.identify_services(key, cx));
                }))
        };
        v_flex()
            .gap_2()
            .pt_1()
            .child(h_flex().gap_2().child(button.outline().small()).when(
                check.is_identifying(),
                |this| {
                    this.child(
                        caption(format!("{done} of {total} ports"), cx).font_features(tabular()),
                    )
                },
            ))
            .when(done == 0 && !check.is_identifying(), |this| {
                this.child(explanation(IDENTIFICATION, cx))
            })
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

/// Shows why an operation failed. `problem` has no full stop.
fn problem_text(problem: &str, cx: &App) -> Div {
    h_flex()
        .items_start()
        .gap_1p5()
        .text_size(CAPTION)
        .text_color(cx.theme().red)
        .child(Icon::new(IconName::CircleAlert).xsmall().mt_0p5())
        .child(div().flex_1().min_w_0().child(format!("{problem}.")))
}

fn render_progress(check: &PortCheck, cx: &App) -> Div {
    let (done, total) = (check.done, check.total());
    #[allow(clippy::cast_precision_loss, reason = "a device has 65,535 ports")]
    let value = done as f32 / total.max(1) as f32 * 100.;
    let count = format!("{} of {}", format::digits(done), format::digits(total));
    let text = match check.time_left {
        Some(time) => format!("{count} ports, {}", format::time_left(time)),
        None => format!("{count} ports"),
    };
    v_flex()
        .gap_1()
        .child(
            Progress::new("ports-progress")
                .accessibility_label("Progress of the port check")
                .value(value),
        )
        .child(caption(text, cx).font_features(tabular()))
}

/// Describes the result of a check. An error can end a check early, and the open
/// ports until then stay in the list.
fn result(check: &PortCheck) -> Option<String> {
    if check.is_running() || (check.error.is_some() && check.open.is_empty()) {
        return None;
    }
    let done = format::digits(check.done);
    Some(if check.is_silent {
        format!(
            "The device does not answer. Vicinity stopped after {done} of {} ports. The device is \
             off, or it ignores the connections.",
            format::digits(check.total())
        )
    } else if check.open.is_empty() {
        format!("None of the {done} checked ports is open.")
    } else {
        let open = format::digits(check.open.len());
        format!("{open} of {done} checked ports accept connections.")
    })
}

/// Describes what a service told about itself, with one text in each line.
fn describe_service(service: &Identification) -> Vec<String> {
    let mut lines: Vec<String> = service.product.iter().cloned().collect();
    lines.extend(service.greeting.iter().map(|text| format!("“{text}”")));
    if let Some(web) = &service.web {
        lines.push(match &web.title {
            Some(title) => format!("Title: {title}"),
            None => format!("Web server, status {}", web.status),
        });
    }
    if let Some(certificate) = &service.certificate {
        let issuer = if certificate.is_self_signed {
            "self-signed".to_owned()
        } else {
            format!("issued by {}", certificate.issuer)
        };
        let end = certificate.valid_until.map_or_else(
            || "does not expire".to_owned(),
            |end| format!("valid until {}", format::date(end)),
        );
        lines.push(format!(
            "Certificate: {}, {issuer}, {end}",
            certificate.name
        ));
    }
    lines.extend(service.note.map(|note| note.text().to_owned()));
    if lines.is_empty() {
        lines.push("The service sent no readable text.".to_owned());
    }
    lines
}

fn render_port(
    port: Port,
    service: Option<&Identification>,
    address: Option<IpAddr>,
    cx: &App,
) -> impl IntoElement {
    let lines = service.map(describe_service).unwrap_or_default();
    let label = [
        Some(format!("Port {}", port.number)),
        port.service.map(str::to_owned),
    ];
    let label: Vec<_> = label.into_iter().flatten().chain(lines.clone()).collect();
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
    let row = h_flex()
        .items_start()
        .gap_2()
        .text_size(BODY)
        .line_height(px(28.))
        .child(
            div()
                .flex_none()
                .w(PORT_WIDTH)
                .font_features(tabular())
                .text_color(cx.theme().muted_foreground)
                .child(port.number.to_string()),
        )
        .child(
            // With a large text, the button needs a line of its own.
            h_flex()
                .flex_1()
                .min_w_0()
                .min_h(px(28.))
                .flex_wrap()
                .justify_between()
                .gap_x_2()
                .children(port.service)
                .children(open),
        );
    v_flex()
        .id(("port", usize::from(port.number)))
        .test_support()
        .role(Role::ListItem)
        .aria_label(label.join(", "))
        .child(row)
        .when(!lines.is_empty(), |this| {
            this.child(
                v_flex()
                    .pl(PORT_WIDTH)
                    .ml_2()
                    .pb_1()
                    .children(lines.into_iter().map(|line| explanation(line, cx))),
            )
        })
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
        identification::{Certificate, WebPage},
        protocol::ws_discovery::DeviceDescription,
    };

    use gpui_kit::{TestAppContext, test::TestWindowExt as _};

    use super::*;
    use crate::{
        demo::{self, DemoEngine},
        ui::{Page, testing::TestWindow},
    };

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

    #[gpui_kit::test]
    fn a_check_keeps_the_ports_of_a_device_that_left(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            leaves: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
        test.update(cx, |window, cx| window.click("check-ports", cx));
        cx.update(|cx| {
            let page = test.shell.read(cx).devices_page().read(cx);
            let model = page.model.read(cx);
            let check = model.port_check(&page.selected.unwrap()).unwrap();
            assert_eq!(check.open, [Port::of(22)]);
            let expected = "1 of 40 checked ports accept connections.";
            assert_eq!(result(check).as_deref(), Some(expected));
            let error = check.error.as_deref().unwrap();
            assert!(error.starts_with("The device stopped answering"), "{error}");
        });
        test.update(cx, |window, _| {
            assert!(window.try_find(("port", 22_usize)).is_some());
        });
    }

    #[test]
    fn a_service_has_a_line_for_each_fact() {
        let certificate = |issuer: &str| Certificate {
            name: "archive".into(),
            issuer: issuer.into(),
            valid_until: Some("2027-03-12T12:00:00Z".parse().unwrap()),
            is_self_signed: issuer == "archive",
        };
        let web = |title: Option<&str>| WebPage {
            status: 401,
            title: title.map(str::to_owned),
        };
        let service = Identification {
            product: Some("nginx 1.27".into()),
            web: Some(web(Some("Files"))),
            certificate: Some(certificate("Home CA")),
            ..Identification::default()
        };
        let expected = [
            "nginx 1.27",
            "Title: Files",
            "Certificate: archive, issued by Home CA, valid until 12 March 2027",
        ];
        assert_eq!(describe_service(&service), expected);
        let service = Identification {
            web: Some(web(None)),
            certificate: Some(certificate("archive")),
            ..Identification::default()
        };
        let expected = [
            "Web server, status 401",
            "Certificate: archive, self-signed, valid until 12 March 2027",
        ];
        assert_eq!(describe_service(&service), expected);
        let service = Identification {
            certificate: Some(Certificate {
                valid_until: None,
                ..certificate("archive")
            }),
            ..Identification::default()
        };
        let expected = ["Certificate: archive, self-signed, does not expire"];
        assert_eq!(describe_service(&service), expected);
        assert_eq!(describe_service(&Identification::default()).len(), 1);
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
