//! Commands, key bindings, and menus.

use gpui_kit::{
    Action, App, ClickEvent, KeyBinding, Menu, MenuItem, NoAction, OsAction, SystemMenuType,
    Window, actions,
    base::actions::{SelectDown, SelectFirst, SelectLast, SelectUp},
    component::input,
};

/// The key context of the main window.
pub const WINDOW_CONTEXT: &str = "Vicinity";
/// The key context of a table with rows that the user can select. GPUI Kit binds
/// the arrow keys, Home, End, Page Up, and Page Down.
const TABLE_CONTEXT: &str = "DataTable";
/// The key context of a table without an open menu. The menu of a row is a part of
/// the table, but its keys must not use the selected row.
const TABLE_WITHOUT_MENU_CONTEXT: &str = "DataTable && !PopupMenu";
/// The key context of the menu of a row.
const ROW_MENU_CONTEXT: &str = "DataTable > PopupMenu";
/// The key context of the search field of a palette.
const PALETTE_CONTEXT: &str = "Command > Input";
/// The key context of a button that opens a menu.
pub const MENU_BUTTON_CONTEXT: &str = "Popover";

/// The website of the project.
pub const WEBSITE: &str = env!("CARGO_PKG_REPOSITORY");

actions!(
    vicinity,
    [
        /// Shows the version of the app.
        About,
        /// Shows the settings.
        ShowSettings,
        /// Closes the app.
        Quit,
        /// Hides the window.
        Hide,
        /// Hides the windows of all other apps.
        HideOthers,
        /// Shows the windows of all apps.
        ShowAll,
        /// Opens the website of the project.
        OpenWebsite,
        /// Closes the window.
        CloseWindow,
        /// Moves the window to the Dock.
        Minimize,
        /// Resizes the window to fit the screen.
        Zoom,
        /// Moves the keyboard focus to the search field of the page.
        Find,
        /// Shows the page with the state of the connection.
        ShowDiagnosis,
        /// Shows the page with the devices of the network.
        ShowDevices,
        /// Shows the page with the Wi-Fi networks nearby.
        ShowWifi,
        /// Shows the page with the network interfaces of this Mac.
        ShowInterfaces,
        /// Shows or hides the sidebar.
        ToggleSidebar,
        /// Makes the text larger.
        LargerText,
        /// Makes the text smaller.
        SmallerText,
        /// Selects the original size of the text.
        ResetTextSize,
        /// Scans the devices or the Wi-Fi networks, reads the interfaces, or starts
        /// the measurements from the beginning.
        Refresh,
        /// Ends the scan of the devices.
        StopScan,
        /// Selects the addresses that a scan covers.
        SelectRange,
        /// Marks all devices as known.
        MarkAllKnown,
        /// Writes the list of the devices to a file.
        ExportDevices,
        /// Pauses or continues the measurements.
        TogglePause,
        /// Copies the state of the connection as text.
        CopyReport,
        /// Shows all commands.
        ShowCommands,
        /// Copies the main value of the selected row.
        CopyRow,
    ]
);

/// Registers the commands that work without a window, the keys, and the menus.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenWebsite, cx| cx.open_url(WEBSITE));

    let window = Some(WINDOW_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-,", ShowSettings, window),
        KeyBinding::new("cmd-w", CloseWindow, window),
        KeyBinding::new("cmd-m", Minimize, window),
        KeyBinding::new("cmd-f", Find, window),
        KeyBinding::new("cmd-1", ShowDiagnosis, window),
        KeyBinding::new("cmd-2", ShowDevices, window),
        KeyBinding::new("cmd-3", ShowWifi, window),
        KeyBinding::new("cmd-4", ShowInterfaces, window),
        KeyBinding::new("alt-cmd-s", ToggleSidebar, window),
        KeyBinding::new("cmd-=", LargerText, window),
        // The key that types a plus sign needs Shift on most keyboards.
        KeyBinding::new("cmd-+", LargerText, window),
        KeyBinding::new("cmd--", SmallerText, window),
        KeyBinding::new("cmd-0", ResetTextSize, window),
        KeyBinding::new("cmd-r", Refresh, window),
        KeyBinding::new("cmd-k", ShowCommands, window),
        KeyBinding::new("cmd-.", StopScan, window),
        KeyBinding::new("shift-cmd-p", TogglePause, window),
        KeyBinding::new("shift-cmd-c", CopyReport, window),
        KeyBinding::new("shift-cmd-e", ExportDevices, window),
    ]);

    // GPUI Kit also performs the actions of the keys while the keys repeat. The
    // palette and the window handle the keys, and ignore the repetitions.
    cx.bind_keys([
        KeyBinding::new("enter", NoAction, Some(PALETTE_CONTEXT)),
        KeyBinding::new("enter", NoAction, Some(MENU_BUTTON_CONTEXT)),
        KeyBinding::new("space", NoAction, Some(MENU_BUTTON_CONTEXT)),
    ]);

    let table = Some(TABLE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("j", SelectDown, table),
        KeyBinding::new("k", SelectUp, table),
        KeyBinding::new("cmd-up", SelectFirst, table),
        KeyBinding::new("cmd-down", SelectLast, table),
        KeyBinding::new("cmd-c", CopyRow, Some(TABLE_WITHOUT_MENU_CONTEXT)),
        // The keys of GPUI Kit move the selection below the menu.
        KeyBinding::new("pageup", NoAction, Some(ROW_MENU_CONTEXT)),
        KeyBinding::new("pagedown", NoAction, Some(ROW_MENU_CONTEXT)),
    ]);
    cx.set_menus(menus());
}

/// Returns a click handler that runs `action`. Buttons, menus, and keys
/// therefore share one implementation.
pub fn dispatch(
    action: impl Action + Clone,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx)
}

fn menus() -> Vec<Menu> {
    let menu = |name: &'static str, items: Vec<MenuItem>| Menu::new(name).items(items);
    vec![
        menu(
            "Vicinity",
            vec![
                MenuItem::action("About Vicinity", About),
                MenuItem::separator(),
                MenuItem::action("Settings…", ShowSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Vicinity", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Vicinity", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("Export as CSV…", ExportDevices),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
                MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
                MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Find", Find),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Diagnosis", ShowDiagnosis),
                MenuItem::action("Devices", ShowDevices),
                MenuItem::action("Wi-Fi", ShowWifi),
                MenuItem::action("Interfaces", ShowInterfaces),
                MenuItem::separator(),
                MenuItem::action("Show or Hide Sidebar", ToggleSidebar),
                MenuItem::separator(),
                MenuItem::action("Larger Text", LargerText),
                MenuItem::action("Smaller Text", SmallerText),
                MenuItem::action("Original Text Size", ResetTextSize),
                MenuItem::separator(),
                MenuItem::action("All Commands…", ShowCommands),
            ],
        ),
        menu(
            "Network",
            vec![
                MenuItem::action("Scan or Measure Again", Refresh),
                MenuItem::action("Stop Scan", StopScan),
                MenuItem::action("Select Range…", SelectRange),
                MenuItem::separator(),
                MenuItem::action("Mark All Devices as Known", MarkAllKnown),
                MenuItem::separator(),
                MenuItem::action("Pause or Resume Measurements", TogglePause),
                MenuItem::action("Copy Report", CopyReport),
            ],
        ),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
            ],
        ),
        menu(
            "Help",
            vec![MenuItem::action("Vicinity on GitHub", OpenWebsite)],
        ),
    ]
}
