//! The page with the devices of the network.

mod details;
mod list;

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Task, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        alert::Alert,
        button::{Button, ButtonVariants as _},
        empty::{Empty, EmptyContent},
        h_flex,
        input::{InputEvent, InputState, TextareaState},
        menu::{DropdownMenu as _, PopupMenuItem},
        progress::Progress,
        tab::{Tab, TabBar},
        table::{TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use jiff::Timestamp;
use vicinity_core::{conflict::AddressConflict, device::DeviceKey, ports::parse_ports};
use vicinity_macos::{Error, local_network};

use self::list::{DeviceTable, Filter, Order};
use crate::{
    actions::{
        CopyRow, ExportDevices, MarkAllKnown, Refresh, SelectRange, WINDOW_CONTEXT, dispatch,
    },
    assets::IconName,
    format,
    model::{DeviceEntry, Devices},
    settings::Settings,
    theme::BODY,
    ui::{
        elements::{banner, caption, copy, empty, notice},
        sidebar, table,
    },
};

/// The width of the details.
const DETAILS_WIDTH: f32 = 340.;
/// The time between two updates of texts such as "Seen 5 min ago".
const CLOCK: std::time::Duration = std::time::Duration::from_secs(30);

/// Shows the devices, and the details of the selected one.
pub struct DevicesPage {
    model: Entity<Devices>,
    search: Entity<InputState>,
    filter: Filter,
    order: Order,
    /// The visible rows.
    rows: Rc<[DeviceEntry]>,
    table: Entity<TableState<DeviceTable>>,
    selected: Option<DeviceKey>,
    /// The name and the notes of the selected device.
    name: Entity<InputState>,
    notes: Entity<TextareaState>,
    /// The text with the ports of the user.
    own_ports: Entity<InputState>,
    /// Why the text with the ports is not valid.
    ports_problem: Option<String>,
    /// The width of the page in the latest drawing.
    width: f32,
    _subscriptions: [Subscription; 6],
    _clock: Task<()>,
}

impl Focusable for DevicesPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl DevicesPage {
    pub fn new(model: Entity<Devices>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search devices"));
        let name = cx.new(|cx| InputState::new(window, cx));
        let notes = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 6)
                .placeholder("Notes, such as the place of the device")
        });
        let text = Settings::get(cx).own_ports.clone();
        let own_ports = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("22, 80, 8000-8100")
                .default_value(text)
        });
        let table = DeviceTable::state(window, cx);
        let subscriptions = [
            cx.subscribe_in(&table, window, |this, _, event, window, cx| match event {
                TableEvent::SelectRow(index) => {
                    let key = this.rows.get(*index).map(|entry| entry.key);
                    this.show_details(key, window, cx);
                }
                TableEvent::ClearSelection => this.show_details(None, window, cx),
                _ => {}
            }),
            cx.observe(&model, |this, _, cx| this.arrange(cx)),
            cx.subscribe(&search, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.arrange(cx);
                }
            }),
            cx.subscribe(&name, |this, name, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let name = name.read(cx).value().trim().to_owned();
                    this.rename(&name, cx);
                }
            }),
            cx.subscribe(&notes, |this, notes, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let notes = notes.read(cx).value().trim().to_owned();
                    this.edit(cx, |record| {
                        record.notes = (!notes.is_empty()).then_some(notes);
                    });
                }
            }),
            cx.subscribe(&own_ports, |this, input, event, cx| match event {
                // The text can be incomplete while the user types, so only a
                // visible problem follows the text. The Enter key also causes the
                // event, without a change of the text.
                InputEvent::Change => {
                    if this.ports_problem.is_some() {
                        this.ports_problem = parse_ports(&input.read(cx).value()).err();
                        cx.notify();
                    }
                }
                InputEvent::Blur => {
                    this.apply_own_ports(cx);
                }
                InputEvent::PressEnter { .. } => this.check_ports(cx),
                InputEvent::Focus => {}
            }),
        ];
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK).await;
                if this.update(cx, Self::arrange).is_err() {
                    break;
                }
            }
        });
        let mut page = Self {
            model,
            search,
            filter: Filter::default(),
            order: Order::default(),
            rows: Rc::default(),
            table,
            selected: None,
            name,
            notes,
            own_ports,
            ports_problem: None,
            width: 0.,
            _subscriptions: subscriptions,
            _clock: clock,
        };
        page.arrange(cx);
        page
    }

    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    /// Computes the rows again.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let now = Timestamp::now();
        let entries = self.model.read(cx).entries(now, cx);
        let is_gone = self
            .selected
            .is_some_and(|key| !entries.iter().any(|entry| entry.key == key));
        let query = self.search.read(cx).value();
        self.rows = list::arrange(entries, self.filter, self.order, &query).into();
        let rows = self.rows.clone();
        table::update(&self.table, cx, |table| {
            table.rows = rows;
            table.now = now;
        });
        if is_gone {
            self.selected = None;
            self.table.update(cx, TableState::clear_selection);
        }
        cx.notify();
    }

    /// Selects a device, and shows its row and its details. The filter and the
    /// search can hide the row, so the list shows all devices.
    fn reveal(&mut self, key: DeviceKey, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = Filter::All;
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.arrange(cx);
        self.show_details(Some(key), window, cx);
        let index = self.rows.iter().position(|entry| entry.key == key);
        self.table.update(cx, |table, cx| {
            if let Some(index) = index {
                table.set_selected_row(index, cx);
                table.scroll_to_row(index, cx);
            }
        });
        self.focus_handle(cx).focus(window, cx);
    }

    /// Closes the details of a device that the search or the filter hides. The table
    /// handles the key only while the selected row is visible.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_some() {
            self.close_details(window, cx);
        } else {
            cx.propagate();
        }
    }

    /// Closes the details.
    fn close_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.table.update(cx, TableState::clear_selection);
        self.focus_handle(cx).focus(window, cx);
    }

    /// Shows the details of a device, or closes them.
    fn show_details(
        &mut self,
        key: Option<DeviceKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = key;
        let record = key.and_then(|key| self.model.read(cx).device(&key));
        let (name, notes) = record.map_or_else(Default::default, |record| {
            let notes = record.notes.clone().unwrap_or_default();
            (record.display_name().to_owned(), notes)
        });
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.notes
            .update(cx, |input, cx| input.set_value(notes, window, cx));
        cx.notify();
    }

    fn copy_address(&mut self, _: &CopyRow, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.table.read(cx).selected_row();
        let entry = row.and_then(|row| self.rows.get(row));
        if let Some(address) = entry.and_then(|entry| entry.address) {
            copy(address.to_string(), "Copied the address", "", window, cx);
        }
    }

    /// Changes the record of the selected device.
    fn edit(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut vicinity_core::inventory::DeviceRecord),
    ) {
        if let Some(key) = self.selected {
            self.model
                .update(cx, |model, cx| model.edit(&key, change, cx));
        }
    }

    /// Saves the ports of the user, or shows why the text is not valid. An empty
    /// field shows no problem until the user starts a check.
    fn apply_own_ports(&mut self, cx: &mut Context<Self>) {
        let text = self.own_ports.read(cx).value().trim().to_owned();
        self.ports_problem = match parse_ports(&text) {
            Err(problem) if !text.is_empty() => Some(problem),
            _ => {
                Settings::update(cx, |values| values.own_ports = text);
                None
            }
        };
        cx.notify();
    }

    /// Checks the selected device, unless the ports of the user are not valid.
    fn check_ports(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.selected else {
            return;
        };
        self.apply_own_ports(cx);
        let own = self.own_ports.read(cx).value();
        match Settings::get(cx).port_scope.numbers(&own) {
            Ok(numbers) => self
                .model
                .update(cx, |model, cx| model.check_ports(key, numbers, cx)),
            Err(problem) => self.ports_problem = Some(problem),
        }
    }

    /// Changes the name. An empty text restores the name of the device.
    fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        self.edit(cx, |record| {
            let is_custom = !name.is_empty() && name != record.label;
            record.custom_name = is_custom.then(|| name.to_owned());
        });
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = Filter::ALL
            .iter()
            .position(|filter| *filter == self.filter)
            .unwrap_or_default();
        let order = self.order;
        let page = cx.entity();
        let sort = Button::new("sort")
            .ghost()
            .small()
            .label(format!("Sort by {}", order.label().to_lowercase()))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, cx| {
                let selected = page.read(cx).order;
                Order::ALL.into_iter().fold(menu, |menu, order| {
                    let page = page.clone();
                    menu.item(
                        PopupMenuItem::new(order.label())
                            .checked(order == selected)
                            .on_click(move |_, _, cx| {
                                page.update(cx, |page, cx| {
                                    page.order = order;
                                    page.arrange(cx);
                                });
                            }),
                    )
                })
            });
        h_flex()
            .flex_none()
            .h(px(44.))
            .px_4()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.render_range(cx))
            .child(div().flex_1())
            .child(
                TabBar::new("filter")
                    .segmented()
                    .small()
                    .selected_index(selected)
                    .children(Filter::ALL.map(|filter| Tab::new().label(filter.label())))
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        this.filter = Filter::ALL[*index];
                        this.arrange(cx);
                    })),
            )
            .child(sort)
            .child(
                Button::new("export")
                    .ghost()
                    .small()
                    .icon(IconName::Download)
                    .accessibility_label("Export as CSV…")
                    .tooltip_with_action("Export as CSV…", &ExportDevices, Some(WINDOW_CONTEXT))
                    .on_click(dispatch(ExportDevices)),
            )
    }

    /// Shows the addresses of the next scan, or the progress of the current one.
    fn render_range(&self, cx: &App) -> Div {
        let model = self.model.read(cx);
        let row = h_flex().min_w_0().gap_2p5();
        if let Some(scan) = model.scan() {
            return row
                .child(
                    Progress::new("scan-progress")
                        .accessibility_label("Progress of the scan")
                        .w(px(120.))
                        .value(scan.fraction * 100.),
                )
                .child(caption(
                    format!(
                        "Scanning, {}",
                        format::count(self.model.read(cx).found_count(), "device")
                    ),
                    cx,
                ));
        }
        let Some(range) = model.range() else {
            return row;
        };
        let label = format!(
            "{}, {}",
            model.range_label(range),
            format::count(range.count() as usize, "address")
        );
        let has_choice = model.ranges().len() > 1;
        let label = if has_choice {
            Button::new("range")
                .outline()
                .small()
                .label(label)
                .dropdown_caret(true)
                .tooltip("Select the addresses that a scan covers")
                .on_click(dispatch(SelectRange))
                .into_any_element()
        } else {
            caption(label, cx).truncate().into_any_element()
        };
        row.child(label)
    }

    /// Shows what the user should know before the list.
    fn render_banners(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let model = self.model.read(cx);
        let theme = cx.theme();
        let mut banners = Vec::new();
        let text = |text: SharedString| div().flex_1().min_w_0().child(text);
        if let Some(error) = model.error() {
            let button = if matches!(error, Error::LocalNetworkDenied) {
                Button::new("local-network-settings")
                    .label("Open System Settings")
                    .on_click(|_, _, cx| cx.open_url(local_network::SETTINGS_URL))
            } else {
                Button::new("scan-again")
                    .label("Scan again")
                    .on_click(dispatch(Refresh))
            };
            let content = h_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(text(format!("{error}.").into()))
                .child(button.outline().small());
            let banner = banner(IconName::CircleAlert, theme.red, content, cx);
            banners.push(banner.into_any_element());
        }
        if let Some(warning) = model.warning() {
            banners.push(notice(
                Alert::warning("scan-warning", warning.to_owned()),
                IconName::TriangleAlert,
            ));
        }
        for (index, conflict) in model.conflicts(cx).iter().enumerate() {
            let banner = self.render_conflict(index, conflict, cx);
            banners.push(banner.into_any_element());
        }
        let new = model.new_count();
        if new > 0 && self.filter != Filter::New {
            let show = cx.listener(|this, _, _, cx| {
                this.filter = Filter::New;
                this.arrange(cx);
            });
            let content = h_flex()
                .flex_1()
                .gap_2()
                .child(text(format::count(new, "new device").into()))
                .child(
                    Button::new("show-new")
                        .ghost()
                        .small()
                        .label("Show")
                        .on_click(show),
                )
                .child(
                    Button::new("mark-known")
                        .outline()
                        .small()
                        .label("Mark all as known")
                        .on_click(dispatch(MarkAllKnown)),
                );
            let banner = banner(IconName::Plus, theme.primary, content, cx);
            banners.push(banner.into_any_element());
        }
        banners
    }

    /// Shows both devices with the same address side by side.
    fn render_conflict(&self, index: usize, conflict: &AddressConflict, cx: &Context<Self>) -> Div {
        let model = self.model.read(cx);
        let owners = conflict.owners.iter().enumerate().map(|(position, mac)| {
            let key = DeviceKey::Mac(*mac);
            let record = model.device(&key);
            let name =
                record.map_or_else(|| mac.to_string(), |record| record.display_name().into());
            Button::new(SharedString::from(format!("conflict-{index}-{position}")))
                .outline()
                .small()
                .label(name)
                .disabled(record.is_none())
                .on_click(cx.listener(move |this, _, window, cx| this.reveal(key, window, cx)))
        });
        let content = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(div().flex_1().min_w_0().child(format!(
                "These devices use the same address, {}. Restart both of them.",
                conflict.address
            )))
            .children(owners.collect::<Vec<_>>());
        banner(IconName::TriangleAlert, cx.theme().yellow, content, cx)
    }

    /// Explains why the list has no rows.
    fn render_placeholder(&self, cx: &App) -> Option<Empty> {
        let model = self.model.read(cx);
        if !self.rows.is_empty() {
            return None;
        }
        let has_devices = model.record().is_some() || model.found_count() > 0;
        Some(if model.interface().is_none() {
            empty(
                IconName::WifiOff,
                "This Mac is not connected to a network",
                Some("Connect to a Wi-Fi network or plug in a cable to find its devices.".into()),
            )
        } else if model.scan().is_some() && !has_devices {
            empty(
                IconName::Radar,
                "Looking for devices",
                Some("The first devices appear after a few seconds.".into()),
            )
        } else if has_devices {
            empty(
                IconName::Search,
                "No device matches",
                Some("Change the filter or the text in the search field.".into()),
            )
        } else {
            let count = model.range().map_or(0, |range| range.count() as usize);
            let explanation = format!(
                "A scan sends short messages to {} and to all devices of your own network, and to \
                 no other network.",
                format::count(count, "address")
            );
            empty(
                IconName::Radar,
                "Find the devices on your network",
                Some(explanation.into()),
            )
            .content(
                EmptyContent::new().child(
                    Button::new("first-scan")
                        .primary()
                        .label("Scan")
                        .on_click(dispatch(Refresh)),
                ),
            )
        })
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let details = if self.selected.is_some() {
            DETAILS_WIDTH
        } else {
            0.
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .text_size(BODY)
            .on_action(cx.listener(Self::copy_address))
            .on_action(cx.listener(Self::cancel))
            .child(DeviceTable::render(&self.table, self.width - details, cx))
    }
}

impl Render for DevicesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = if Settings::get(cx).hides_sidebar {
            0.
        } else {
            f32::from(sidebar::width(window))
        };
        self.width = f32::from(window.viewport_size().width) - sidebar;
        let model = self.model.read(cx);
        let has_content = model.record().is_some() || model.scan().is_some();
        let page = v_flex()
            .size_full()
            .children(self.render_banners(cx))
            .when(has_content, |this| this.child(self.render_toolbar(cx)));
        if let Some(placeholder) = self.render_placeholder(cx) {
            return page.child(
                div()
                    .id("devices")
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.focus_handle(cx))
                    .child(placeholder),
            );
        }
        let details = self
            .selected
            .and_then(|key| self.render_details(key, window, cx));
        page.child(
            h_flex()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(self.render_list(cx))
                .children(details),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{
        ClipboardItem, Pixels, Role, ScrollDelta, TestAppContext, point, size,
        test::TestWindowExt as _,
    };
    use vicinity_core::{
        MacAddress,
        device::{Device, DeviceCollector, Neighbor, Observation},
        network::Ipv4Network,
        ports::PortScope,
    };
    use vicinity_macos::Error;

    use super::*;
    use crate::{
        demo::{self, DemoEngine, Story},
        ui::{
            Page,
            testing::{TestWindow, drag_column_edge},
        },
    };

    fn open(cx: &mut TestAppContext) -> TestWindow {
        TestWindow::open(cx, Page::Devices, DemoEngine::default())
    }

    fn page<R>(
        test: &TestWindow,
        cx: &mut TestAppContext,
        read: impl FnOnce(&DevicesPage, &Devices) -> R,
    ) -> R {
        cx.update(|cx| {
            let page = test.shell.read(cx).devices_page().read(cx);
            read(page, page.model.read(cx))
        })
    }

    #[gpui_kit::test]
    fn the_first_visit_sends_nothing(cx: &mut TestAppContext) {
        let test = TestWindow::open_new(cx, Page::Devices, DemoEngine::default());
        assert!(!test.calls().iter().any(|call| call.starts_with("scan")));
        test.update(cx, |window, cx| window.click("first-scan", cx));
        assert!(
            test.calls()
                .contains(&"scan 192.168.4.1 – 192.168.4.254 Normal".to_owned()),
            "{:?}",
            test.calls()
        );
        assert_eq!(page(&test, cx, |page, _| page.rows.len()), 14);
    }

    #[gpui_kit::test]
    fn the_keyboard_selects_a_row_and_copies_its_address(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| {
            window.press("down", cx);
            window.press("down", cx);
            window.press("cmd-c", cx);
        });
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("192.168.4.23"));
        test.update(cx, |window, cx| {
            window.press("end", cx);
            assert_eq!(window.find(("device", 15_usize)).selected(), Some(true));
        });
    }

    #[gpui_kit::test]
    fn the_user_changes_a_device(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| window.click(("device", 0_usize), cx));
        let key = page(&test, cx, |page, _| page.selected.unwrap());
        let input = page(&test, cx, |page, _| page.name.clone());
        test.update(cx, |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
            window.press("cmd-a", cx);
            window.input("Upstairs", cx);
        });
        let name = |cx: &mut TestAppContext| {
            page(&test, cx, |_, model| {
                model.device(&key).unwrap().display_name().to_owned()
            })
        };
        assert_eq!(name(cx), "Upstairs");
        // An empty name restores the name of the device.
        test.update(cx, |window, cx| {
            window.press("cmd-a", cx);
            window.press("backspace", cx);
        });
        assert_eq!(name(cx), "Dream Router");
    }

    #[gpui_kit::test]
    fn a_port_check_shows_what_the_user_can_open(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
        test.update(cx, |window, cx| window.click("check-ports", cx));
        let key = page(&test, cx, |page, _| page.selected.unwrap());
        let DeviceKey::Mac(mac) = key else {
            panic!("the device has a hardware address");
        };
        let call = format!("check 192.168.4.40 {mac} from 0 to 100");
        assert!(test.calls().contains(&call), "{:?}", test.calls());
        test.update(cx, |window, cx| {
            window.click(("open-port", 80_usize), cx);
        });
        assert_eq!(cx.opened_url().as_deref(), Some("http://192.168.4.40"));
        test.update(cx, |window, cx| window.click("wake", cx));
        assert!(test.calls().iter().any(|call| call.starts_with("wake ")));
    }

    #[gpui_kit::test]
    fn the_user_selects_the_ports_of_a_check(cx: &mut TestAppContext) {
        let test = open(cx);
        let checks = |test: &TestWindow| {
            let calls = test.calls().into_iter();
            let checks = calls.filter(|call| call.starts_with("check "));
            checks.collect::<Vec<_>>()
        };
        test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
        // The last item of the menu.
        test.update(cx, |window, cx| window.click("port-scope", cx));
        test.update(cx, |window, cx| {
            window.press("up", cx);
            window.press("enter", cx);
        });
        let values = |cx: &mut TestAppContext| cx.update(|cx| Settings::get(cx).clone());
        assert_eq!(values(cx).port_scope, PortScope::Own);

        // A wrong text starts no check, and the page names the wrong part.
        let enter = |text: &str, cx: &mut TestAppContext| {
            test.update(cx, |window, cx| window.click("own-ports", cx));
            test.update(cx, |window, cx| {
                window.press("cmd-a", cx);
                window.input(text, cx);
            });
            test.update(cx, |window, cx| window.click("check-ports", cx));
        };
        let problem =
            |cx: &mut TestAppContext| page(&test, cx, |page, _| page.ports_problem.clone());
        test.update(cx, |window, cx| window.click("check-ports", cx));
        assert!(problem(cx).unwrap().contains("at least one port"));
        enter("22, 80-70", cx);
        assert!(problem(cx).unwrap().contains("“80-70”"));
        let shows_problem = |cx: &mut TestAppContext| {
            test.update(cx, |window, _| {
                let texts = gpui_kit::base::test_support::texts(window);
                texts.iter().any(|text| text.text().contains("“80-70”"))
            })
        };
        assert!(shows_problem(cx));
        assert_eq!(checks(&test), [""; 0]);
        assert_eq!(values(cx).own_ports, "");

        enter("22, 8090-8099", cx);
        assert_eq!(problem(cx), None);
        assert!(!shows_problem(cx));
        assert_eq!(values(cx).own_ports, "22, 8090-8099");
        assert_eq!(checks(&test).len(), 1);
        assert!(checks(&test)[0].ends_with(" from 0 to 11"));
        test.update(cx, |window, _| {
            assert!(window.try_find(("port", 8099_usize)).is_some());
            assert!(window.try_find(("port", 80_usize)).is_none());
        });
        // The Enter key in the field also starts the check.
        test.update(cx, |window, cx| window.click("own-ports", cx));
        test.update(cx, |window, cx| window.press("enter", cx));
        assert_eq!(checks(&test).len(), 2);
        test.update(cx, |window, cx| {
            for key in ["cmd-a", "9", "-", "8", "enter"] {
                window.press(key, cx);
            }
        });
        assert!(problem(cx).unwrap().contains("“9-8”"));
        assert_eq!(checks(&test).len(), 2);
    }

    #[gpui_kit::test]
    fn only_a_click_identifies_the_services(cx: &mut TestAppContext) {
        let test = open(cx);
        let identifications = |test: &TestWindow| {
            let calls = test.calls().into_iter();
            let calls = calls.filter(|call| call.starts_with("identify "));
            calls.collect::<Vec<_>>()
        };
        test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
        test.update(cx, |window, _| {
            assert!(window.try_find("identify-services").is_none());
        });
        test.update(cx, |window, cx| window.click("check-ports", cx));
        assert_eq!(identifications(&test), [""; 0]);
        test.update(cx, |window, cx| window.click("identify-services", cx));
        assert_eq!(
            identifications(&test),
            ["identify 192.168.4.40 [22, 80, 445, 5000]"]
        );
        let product = |cx: &mut TestAppContext| {
            page(&test, cx, |page, model| {
                let check = model.port_check(&page.selected.unwrap()).unwrap();
                assert!(!check.is_identifying());
                check.services.get(&22)?.product.clone()
            })
        };
        assert_eq!(product(cx).as_deref(), Some("OpenSSH 9.7"));
        // Another check removes the results.
        test.update(cx, |window, cx| window.click("check-ports", cx));
        assert_eq!(product(cx), None);
        assert_eq!(identifications(&test).len(), 1);
    }

    #[gpui_kit::test]
    fn the_user_continues_the_check_of_a_silent_device(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            is_silent: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        cx.update(|cx| Settings::update(cx, |values| values.port_scope = PortScope::All));
        test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
        test.update(cx, |window, cx| window.click("check-ports", cx));
        let check = |cx: &mut TestAppContext| {
            page(&test, cx, |page, model| {
                let check = model.port_check(&page.selected.unwrap()).unwrap();
                (check.is_silent, check.done, check.open.len())
            })
        };
        assert_eq!(check(cx), (true, 200, 0));
        test.update(cx, |window, cx| window.click("continue-ports", cx));
        assert_eq!(check(cx), (false, 65_535, 5));
        assert!(test.calls().last().unwrap().ends_with(" from 200 to 65535"));
        test.update(cx, |window, _| {
            assert!(window.try_find("continue-ports").is_none())
        });
    }

    #[gpui_kit::test]
    fn no_message_reaches_the_network_after_a_change(cx: &mut TestAppContext) {
        let is_operation = |call: &String| {
            let mut operations = ["scan ", "check ", "identify ", "wake "].into_iter();
            operations.any(|operation| call.starts_with(operation))
        };
        for operation in ["scan", "check-ports", "wake"] {
            let engine = DemoEngine::default();
            let configuration = engine.configuration.clone();
            let test = TestWindow::open(cx, Page::Devices, engine);
            test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
            // The measurements are paused, so the list does not notice the change.
            let mut interface = demo::interface();
            let network = Ipv4Network::new([10, 0, 0, 5].into(), 24).unwrap();
            interface.ipv4 = vec![network];
            interface.router = Some([10, 0, 0, 1].into());
            *configuration.lock().unwrap() = demo::configuration_of(interface);
            test.update(cx, |window, cx| match operation {
                "scan" => window.press("cmd-r", cx),
                button => window.click(button, cx),
            });
            assert!(!test.calls().iter().any(is_operation), "{:?}", test.calls());
            assert!(page(&test, cx, |_, model| model.scan().is_none()));
            let range = page(&test, cx, |_, model| model.range().unwrap());
            assert_eq!(range, network.default_range());
            // The next scan uses the current network.
            test.update(cx, |window, cx| window.press("cmd-r", cx));
            let call = format!("scan {range} Normal");
            assert!(test.calls().contains(&call), "{:?}", test.calls());
        }
    }

    #[gpui_kit::test]
    fn all_devices_become_known(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| window.click("show-new", cx));
        assert_eq!(page(&test, cx, |page, _| page.rows.len()), 2);
        test.update(cx, |window, cx| {
            window.dispatch_action(Box::new(MarkAllKnown), cx)
        });
        assert_eq!(page(&test, cx, |_, model| model.new_count()), 0);
        assert_eq!(page(&test, cx, |page, _| page.rows.len()), 0);
    }

    #[gpui_kit::test]
    fn a_device_disappears_only_after_a_confirmation(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| window.click(("device", 3_usize), cx));
        test.update(cx, |window, cx| window.click("forget", cx));
        assert_eq!(page(&test, cx, |page, _| page.rows.len()), 16);
        test.update(cx, |window, cx| {
            window.render_frame(cx);
            window.click("ok", cx);
        });
        assert_eq!(page(&test, cx, |page, _| page.rows.len()), 15);
        assert_eq!(page(&test, cx, |page, _| page.selected), None);
    }

    #[gpui_kit::test]
    fn the_return_key_presses_the_focused_button_of_the_question(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| window.click(("device", 3_usize), cx));
        // “Cancel” has the focus at first, and the Tab key moves the focus.
        for (keys, rows) in [
            (&["enter"][..], 16),
            (&["tab", "shift-tab", "enter"], 16),
            (&["tab", "enter"], 15),
        ] {
            test.update(cx, |window, cx| window.click("forget", cx));
            test.update(cx, |window, _| assert!(window.try_find("ok").is_some()));
            for key in keys {
                test.update(cx, |window, cx| window.press(key, cx));
            }
            assert_eq!(page(&test, cx, |page, _| page.rows.len()), rows, "{keys:?}");
            test.update(cx, |window, _| assert!(window.try_find("ok").is_none()));
        }
    }

    #[gpui_kit::test]
    fn a_failed_scan_explains_the_permission(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            fails: true,
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        assert!(page(&test, cx, |_, model| {
            matches!(model.error(), Some(Error::LocalNetworkDenied))
        }));
        test.update(cx, |window, cx| window.click("local-network-settings", cx));
        assert_eq!(
            cx.opened_url().as_deref(),
            Some(local_network::SETTINGS_URL)
        );
    }

    /// Returns the devices that the observations describe.
    fn observe(observations: impl IntoIterator<Item = Observation>) -> Vec<Device> {
        let mut collector = DeviceCollector::default();
        for observation in observations {
            collector.observe(observation);
        }
        collector.devices()
    }

    #[gpui_kit::test]
    fn a_device_without_an_ipv4_address_has_its_own_row(cx: &mut TestAppContext) {
        let mac = MacAddress::new([0x00, 0x03, 0x93, 0, 0, 0x7a]);
        let address = "fe80::7a".parse().unwrap();
        let engine = DemoEngine {
            visitors: observe([
                Observation::Neighbor(Neighbor { address, mac }),
                Observation::Echo {
                    address,
                    latency: Duration::from_millis(4),
                },
            ]),
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        test.update(cx, |window, cx| window.press("end", cx));
        page(&test, cx, |page, _| {
            assert_eq!(page.rows.len(), 17);
            assert_eq!(page.selected, Some(DeviceKey::Mac(mac)));
            assert_eq!(page.rows[16].address, Some(address));
        });
        // The details show the address with a button that copies it.
        test.update(cx, |window, cx| window.click("Copy fe80::7a", cx));
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("fe80::7a"));
    }

    #[gpui_kit::test]
    fn a_device_without_an_answer_has_its_own_state(cx: &mut TestAppContext) {
        let device = |last: u8| {
            let mac = MacAddress::new([0x00, 0x03, 0x93, 0, 0, last]);
            let address = [192, 168, 4, last].into();
            Observation::Neighbor(Neighbor { address, mac })
        };
        let answer = Observation::Echo {
            address: [192, 168, 4, 250].into(),
            latency: Duration::from_millis(4),
        };
        let engine = DemoEngine {
            visitors: observe([device(250), answer, device(251)]),
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        let states = page(&test, cx, |page, _| {
            let rows = page.rows[16..].iter();
            rows.map(|row| list::state(row, Timestamp::now()))
                .collect::<Vec<_>>()
        });
        assert_eq!(states, ["Here now", "No answer"]);

        // Only the details of the silent device explain the state.
        test.update(cx, |window, cx| window.press("end", cx));
        test.update(cx, |window, _| {
            assert!(window.try_find("no-answer").is_some())
        });
        test.update(cx, |window, cx| window.press("up", cx));
        test.update(cx, |window, _| {
            assert!(window.try_find("no-answer").is_none())
        });
    }

    /// Returns the selected row, the position of the rows, and the widths of the
    /// columns.
    fn view(test: &TestWindow, cx: &mut TestAppContext) -> (usize, Pixels, Vec<Pixels>) {
        test.update(cx, |_, _| ());
        cx.update(|cx| {
            let page = test.shell.read(cx).devices_page().read(cx);
            let table = page.table.read(cx);
            let offset = table.vertical_scroll_handle.0.borrow().base_handle.offset();
            let widths = (0..).map_while(|column| table.col_width(column));
            (table.selected_row().unwrap(), offset.y, widths.collect())
        })
    }

    #[gpui_kit::test]
    fn an_update_keeps_the_view_of_the_list(cx: &mut TestAppContext) {
        let engine = DemoEngine {
            visitors: demo::crowd_of_devices(200),
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        test.update(cx, |window, cx| window.press("cmd-r", cx));
        test.update(cx, |window, cx| window.click(("device", 5_usize), cx));
        test.update(cx, |window, cx| {
            drag_column_edge(window, 2, px(-30.), cx);
        });
        test.update(cx, |window, cx| {
            let delta = ScrollDelta::Pixels(point(px(0.), px(-900.)));
            window.scroll("table-inner", delta, cx);
        });
        let before = view(&test, cx);
        assert_eq!((before.0, before.1, before.2[2]), (5, px(-900.), px(98.)));
        let key = page(&test, cx, |page, _| page.selected.unwrap());

        // Another order moves the selected device to another row.
        let list = cx.update(|cx| test.shell.read(cx).devices_page().clone());
        list.update(cx, |page, cx| {
            page.order = Order::Name;
            page.arrange(cx);
        });
        let after = view(&test, cx);
        assert_ne!(after.0, before.0);
        assert_eq!((after.1, &after.2), (before.1, &before.2));
        page(&test, cx, |page, _| {
            assert_eq!(page.rows[after.0].key, key);
            assert_eq!(page.selected, Some(key));
        });

        // An update of the model keeps the order, too.
        let model = cx.update(|cx| test.shell.read(cx).devices().clone());
        let names = |cx: &mut TestAppContext| {
            page(&test, cx, |page, _| {
                page.rows
                    .iter()
                    .map(|row| row.name.clone())
                    .collect::<Vec<_>>()
            })
        };
        let order = names(cx);
        model.update(cx, |_, cx| cx.notify());
        assert_eq!(view(&test, cx), after);
        assert_eq!(names(cx), order);
    }

    #[gpui_kit::test]
    fn a_column_keeps_its_width_while_it_is_hidden(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| {
            drag_column_edge(window, 1, px(40.), cx);
        });
        let widths = |test: &TestWindow, cx: &mut TestAppContext| {
            test.update(cx, |_, _| ());
            cx.update(|cx| {
                let table = test.shell.read(cx).devices_page().read(cx).table.read(cx);
                (0..)
                    .map_while(|column| table.col_width(column))
                    .collect::<Vec<_>>()
            })
        };
        let before = widths(&test, cx);
        assert_eq!((before.len(), before[1]), (4, px(220.)));
        cx.simulate_window_resize(test.window, size(px(960.), px(700.)));
        test.update(cx, |window, cx| window.press("down", cx));
        let narrow = widths(&test, cx);
        assert_eq!(narrow.len(), 2);
        // The table fits into the page.
        let width = narrow
            .iter()
            .copied()
            .fold(px(0.), |sum, width| sum + width);
        assert!(width <= px(960. - 220. - DETAILS_WIDTH), "{width}");
        cx.simulate_window_resize(test.window, size(px(1_280.), px(2_000.)));
        test.update(cx, |window, cx| window.press("escape", cx));
        assert_eq!(widths(&test, cx), before);
    }

    #[gpui_kit::test]
    fn the_keyboard_moves_the_selection(cx: &mut TestAppContext) {
        let test = open(cx);
        for (key, row) in [
            ("j", 0),
            ("j", 1),
            ("k", 0),
            ("cmd-down", 15),
            ("j", 15),
            ("cmd-up", 0),
            ("pagedown", 15),
            ("home", 0),
        ] {
            test.update(cx, |window, cx| window.press(key, cx));
            assert_eq!(view(&test, cx).0, row, "{key}");
            page(&test, cx, |page, _| {
                assert_eq!(page.selected, Some(page.rows[row].key), "{key}");
            });
        }
        // The Escape key closes the details.
        test.update(cx, |window, cx| window.press("escape", cx));
        assert_eq!(page(&test, cx, |page, _| page.selected), None);
        test.update(cx, |window, _| {
            assert!(window.try_find("close-details").is_none());
            assert_eq!(window.find(("device", 0_usize)).selected(), Some(false));
        });
    }

    #[gpui_kit::test]
    fn the_escape_key_closes_the_details_of_a_hidden_device(cx: &mut TestAppContext) {
        let has_details = |test: &TestWindow, cx: &mut TestAppContext| {
            let is_open = test.update(cx, |window, _| window.try_find("close-details").is_some());
            assert_eq!(page(test, cx, |page, _| page.selected.is_some()), is_open);
            is_open
        };
        for hides_by_search in [true, false] {
            let test = open(cx);
            test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
            let list = cx.update(|cx| test.shell.read(cx).devices_page().clone());
            if hides_by_search {
                test.update(cx, |window, cx| window.press("cmd-f", cx));
                test.update(cx, |window, cx| window.input("dream", cx));
                // The key closes nothing while the search field has the focus.
                test.update(cx, |window, cx| window.press("escape", cx));
                assert!(has_details(&test, cx));
            } else {
                list.update(cx, |page, cx| {
                    page.filter = Filter::New;
                    page.arrange(cx);
                });
            }
            let focus = cx.update(|cx| list.focus_handle(cx));
            test.update(cx, |window, cx| focus.focus(window, cx));
            assert!(has_details(&test, cx));
            assert_eq!(
                cx.update(|cx| list.read(cx).table.read(cx).selected_row()),
                None
            );

            test.update(cx, |window, cx| window.press("escape", cx));
            assert!(!has_details(&test, cx), "by search: {hides_by_search}");
            assert!(test.update(cx, |window, _| focus.is_focused(window)));
            // The device stays closed after its row appears again.
            test.update(cx, |window, cx| {
                list.update(cx, |page, cx| {
                    page.filter = Filter::All;
                    page.search
                        .update(cx, |search, cx| search.set_value("", window, cx));
                    page.arrange(cx);
                });
            });
            assert!(!has_details(&test, cx));
        }
    }

    #[gpui_kit::test]
    fn the_menu_of_a_row_copies_the_address(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, cx| window.right_click(("device", 1_usize), cx));
        test.update(cx, |window, cx| {
            window.press("down", cx);
            window.press("enter", cx);
        });
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("192.168.4.23"));
        // The menu does not change the selection.
        assert_eq!(page(&test, cx, |page, _| page.selected), None);
    }

    #[gpui_kit::test]
    fn the_keys_do_not_reach_the_table_below_a_menu(cx: &mut TestAppContext) {
        let mut wrong = Vec::new();
        for key in [
            "cmd-c", "j", "k", "cmd-up", "cmd-down", "pageup", "pagedown",
        ] {
            let test = open(cx);
            test.update(cx, |window, cx| window.click(("device", 4_usize), cx));
            test.update(cx, |window, cx| window.right_click(("device", 1_usize), cx));
            cx.write_to_clipboard(ClipboardItem::new_string("before".to_owned()));
            test.update(cx, |window, cx| window.press(key, cx));
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            let row = view(&test, cx).0;
            if (text.as_deref(), row) != (Some("before"), 4) {
                wrong.push((key, text, row));
            }
            // The menu is still open, and copies the address of its own device.
            test.update(cx, |window, cx| window.press("home", cx));
            test.update(cx, |window, cx| window.press("enter", cx));
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            assert_eq!(text.as_deref(), Some("192.168.4.23"), "{key}");
        }
        assert_eq!(wrong, []);
    }

    #[gpui_kit::test]
    fn the_mark_of_a_menu_follows_its_device(cx: &mut TestAppContext) {
        let mac = MacAddress::new([0x00, 0x03, 0x93, 0, 0, 2]);
        let address = [192, 168, 4, 2].into();
        let engine = DemoEngine {
            visitors: observe([Observation::Neighbor(Neighbor { address, mac })]),
            ..DemoEngine::default()
        };
        let test = TestWindow::open(cx, Page::Devices, engine);
        let list = cx.update(|cx| test.shell.read(cx).devices_page().clone());
        // Returns the row with the mark and the device in the row.
        let marked = |cx: &mut TestAppContext| {
            list.read_with(cx, |page, cx| {
                let row = page.table.read(cx).right_clicked_row()?;
                Some((row, page.rows[row].key))
            })
        };
        let key = page(&test, cx, |page, _| page.rows[1].key);
        test.update(cx, |window, cx| window.right_click(("device", 1_usize), cx));
        assert_eq!(marked(cx), Some((1, key)));

        // The scan finds a device with a lower address.
        let model = cx.update(|cx| test.shell.read(cx).devices().clone());
        model.update(cx, Devices::start_scan);
        cx.run_until_parked();
        assert_eq!(page(&test, cx, |page, _| page.rows.len()), 17);
        assert_eq!(marked(cx), Some((2, key)));

        // The mark disappears together with the row, and does not move to another
        // device.
        list.update(cx, |page, cx| {
            page.filter = Filter::New;
            page.arrange(cx);
        });
        assert_eq!(marked(cx), None);
        list.update(cx, |page, cx| {
            page.filter = Filter::All;
            page.arrange(cx);
        });
        assert_eq!(marked(cx), None);

        // The menu still copies the address of its device.
        test.update(cx, |window, cx| {
            window.press("down", cx);
            window.press("enter", cx);
        });
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(text.as_deref(), Some("192.168.4.23"));
    }

    #[gpui_kit::test]
    fn a_screen_reader_reads_the_state_of_a_row(cx: &mut TestAppContext) {
        let test = open(cx);
        test.update(cx, |window, _| {
            let row = window.find(("device", 0_usize));
            assert_eq!(row.role(), Some(Role::Row));
            assert_eq!(row.selected(), Some(false));
            let label = row.label().unwrap();
            assert!(label.starts_with("Dream Router, Router, "), "{label}");
        });
    }

    #[gpui_kit::test]
    fn a_conflict_shows_a_device_that_the_search_hides(cx: &mut TestAppContext) {
        let test = open(cx);
        let macs = show_conflict(&test, cx);
        test.update(cx, |window, cx| window.click(("device", 0_usize), cx));
        test.update(cx, |window, cx| window.press("cmd-f", cx));
        test.update(cx, |window, cx| window.input("router", cx));
        test.update(cx, |window, cx| window.click("conflict-0-1", cx));
        let (row, ..) = view(&test, cx);
        page(&test, cx, |page, _| {
            assert_eq!(page.selected, Some(DeviceKey::Mac(macs[1])));
            assert_eq!(page.rows[row].key, DeviceKey::Mac(macs[1]));
        });
    }

    /// Adds an address that two devices share, and returns the devices.
    fn show_conflict(test: &TestWindow, cx: &mut TestAppContext) -> Vec<MacAddress> {
        let (at, mut snapshot) = demo::snapshots(Story::Good).pop().unwrap();
        let macs: Vec<_> = demo::present_devices()
            .iter()
            .filter_map(|device| device.mac)
            .skip(2)
            .take(2)
            .collect();
        snapshot.measurements.conflicts = vec![AddressConflict {
            address: [192, 168, 4, 31].into(),
            owners: macs.clone(),
            victim: vicinity_core::conflict::Victim::Other,
        }];
        let connection = cx.update(|cx| test.shell.read(cx).connection().clone());
        connection.update(cx, |connection, cx| connection.receive(snapshot, at, cx));
        macs
    }

    #[gpui_kit::test]
    fn a_conflict_shows_both_devices(cx: &mut TestAppContext) {
        let test = open(cx);
        let macs = show_conflict(&test, cx);
        test.update(cx, |window, cx| window.click("conflict-0-1", cx));
        assert_eq!(
            page(&test, cx, |page, _| page.selected),
            Some(DeviceKey::Mac(macs[1]))
        );
    }

    #[gpui_kit::test]
    fn the_app_scans_a_known_network_if_the_user_wants_it(cx: &mut TestAppContext) {
        let test = TestWindow::open(cx, Page::Diagnosis, DemoEngine::default());
        cx.update(|cx| Settings::update(cx, |values| values.scans_automatically = true));
        test.update(cx, |window, cx| window.press("cmd-2", cx));
        let scans = |test: &TestWindow| {
            let calls = test.calls();
            calls.iter().filter(|call| call.starts_with("scan")).count()
        };
        assert_eq!(scans(&test), 1);
        test.update(cx, |window, cx| {
            window.press("cmd-1", cx);
            window.press("cmd-2", cx);
        });
        assert_eq!(scans(&test), 1);
    }

    #[gpui_kit::test]
    fn the_user_stops_a_scan(cx: &mut TestAppContext) {
        let test = open(cx);
        // The scan starts after the update, so it receives the stop at once.
        test.update(cx, |window, cx| {
            window.press("cmd-r", cx);
            window.press("cmd-.", cx);
        });
        assert_eq!(test.calls().last().map(String::as_str), Some("stop"));
        assert!(page(&test, cx, |_, model| model.scan().is_none()));
    }

    #[gpui_kit::test]
    fn the_app_exports_the_devices(cx: &mut TestAppContext) {
        let test = open(cx);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("devices.csv");
        test.update(cx, |window, cx| window.press("shift-cmd-e", cx));
        cx.simulate_new_path_selection(|_| Some(file.clone()));
        cx.run_until_parked();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.lines().count(), 17, "{text}");
    }
}
