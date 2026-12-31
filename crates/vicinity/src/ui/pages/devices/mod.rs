//! The page with the devices of the network.

mod details;
mod list;

use std::ops::Range;

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    UniformListScrollHandle, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        alert::Alert,
        button::{Button, ButtonVariants as _},
        empty::{Empty, EmptyContent},
        h_flex,
        input::{InputEvent, InputState, TextareaState},
        menu::{DropdownMenu as _, PopupMenuItem},
        progress::Progress,
        scroll::Scrollbar,
        tab::{Tab, TabBar},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use jiff::Timestamp;
use vicinity_core::{conflict::AddressConflict, device::DeviceKey, ports::parse_ports};
use vicinity_macos::{Error, local_network};

use self::list::{Columns, Filter, Order};
use crate::{
    actions::{
        CopyRow, ExportDevices, LIST_CONTEXT, MarkAllKnown, Refresh, SelectFirst, SelectLast,
        SelectNext, SelectPrevious, SelectRange, WINDOW_CONTEXT, dispatch,
    },
    assets::IconName,
    format,
    model::{DeviceEntry, Devices},
    settings::Settings,
    ui::{
        elements::{banner, caption, copy, empty, notice},
        sidebar,
    },
};

/// The width of the details.
const DETAILS_WIDTH: f32 = 340.;
/// The time between two updates of texts such as "Seen 5 min ago".
const CLOCK: std::time::Duration = std::time::Duration::from_secs(30);

/// Shows the devices, and the details of the selected one.
pub struct DevicesPage {
    focus: FocusHandle,
    model: Entity<Devices>,
    search: Entity<InputState>,
    filter: Filter,
    order: Order,
    /// The visible rows.
    rows: Vec<DeviceEntry>,
    selected: Option<DeviceKey>,
    /// The name and the notes of the selected device.
    name: Entity<InputState>,
    notes: Entity<TextareaState>,
    /// The text with the ports of the user.
    own_ports: Entity<InputState>,
    /// Why the text with the ports is not valid.
    ports_problem: Option<String>,
    scroll: UniformListScrollHandle,
    /// The width of the page in the latest drawing.
    width: f32,
    _subscriptions: [Subscription; 5],
    _clock: Task<()>,
}

impl Focusable for DevicesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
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
        let subscriptions = [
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
            focus: cx.focus_handle(),
            model,
            search,
            filter: Filter::default(),
            order: Order::default(),
            rows: Vec::new(),
            selected: None,
            name,
            notes,
            own_ports,
            ports_problem: None,
            scroll: UniformListScrollHandle::new(),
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
        let entries = self.model.read(cx).entries(Timestamp::now(), cx);
        let is_gone = self
            .selected
            .is_some_and(|key| !entries.iter().any(|entry| entry.key == key));
        if is_gone {
            self.selected = None;
        }
        let query = self.search.read(cx).value();
        self.rows = list::arrange(entries, self.filter, self.order, &query);
        cx.notify();
    }

    /// Shows the details of a device, or closes them.
    fn select(&mut self, key: Option<DeviceKey>, window: &mut Window, cx: &mut Context<Self>) {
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
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn select_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.rows.get(index) {
            let key = entry.key;
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            self.select(Some(key), window, cx);
        }
    }

    fn step(&mut self, distance: isize, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.rows.len().saturating_sub(1);
        let current = self
            .rows
            .iter()
            .position(|entry| Some(entry.key) == self.selected);
        let index = match current {
            Some(index) => index.saturating_add_signed(distance).min(last),
            None if distance < 0 => last,
            None => 0,
        };
        self.select_row(index, window, cx);
    }

    fn copy_address(&mut self, _: &CopyRow, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self
            .rows
            .iter()
            .find(|entry| Some(entry.key) == self.selected);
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
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.filter = Filter::All;
                    this.select(Some(key), window, cx);
                    this.arrange(cx);
                }))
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
        let columns = Columns::for_width(self.width - details);
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(list::render_header(columns, cx))
            .child(
                div()
                    .id("devices")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .key_context(LIST_CONTEXT)
                    .track_focus(&self.focus)
                    .role(Role::List)
                    .aria_label("Devices")
                    .on_action(cx.listener(|this, _: &SelectNext, window, cx| {
                        this.step(1, window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectPrevious, window, cx| {
                        this.step(-1, window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectFirst, window, cx| {
                        this.select_row(0, window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &SelectLast, window, cx| {
                        this.select_row(this.rows.len().saturating_sub(1), window, cx);
                    }))
                    .on_action(cx.listener(Self::copy_address))
                    .child(
                        uniform_list(
                            "rows",
                            self.rows.len(),
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                let now = Timestamp::now();
                                let count = this.rows.len();
                                range
                                    .map(|index| {
                                        let entry = this.rows[index].clone();
                                        let is_selected = Some(entry.key) == this.selected;
                                        list::render_row(
                                            &entry,
                                            (index, count),
                                            is_selected,
                                            columns,
                                            now,
                                            cx,
                                        )
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full()
                        .track_scroll(&self.scroll),
                    )
                    .child(Scrollbar::vertical(&self.scroll)),
            )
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
                    .track_focus(&self.focus)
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

    use gpui_kit::{TestAppContext, test::TestWindowExt as _};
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
        ui::{Page, testing::TestWindow},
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
        test.update(cx, |window, _| {
            assert!(window.try_find("ports-problem").is_some())
        });
        assert_eq!(checks(&test), [""; 0]);
        assert_eq!(values(cx).own_ports, "");

        enter("22, 8090-8099", cx);
        assert_eq!(problem(cx), None);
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

    #[gpui_kit::test]
    fn a_conflict_shows_both_devices(cx: &mut TestAppContext) {
        let test = open(cx);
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
