//! Commands and menu contents for the folder browser.
use crate::smooth_ui::icons;
use crate::smooth_ui::model::{SortCol, ViewMode, ZOOM_STEPS};
use crate::smooth_ui::theme::{SmoothTheme, WallScreen};
use super::popup::{show_popup, MenuConfig, MenuItem};
use smooth_compose::Gfx;
use std::path::PathBuf;
use std::rc::Rc;

pub const ID_OPEN: u32 = 1;
pub const ID_OPEN_TAB: u32 = 2;
pub const ID_OPEN_WITH: u32 = 3;
pub const ID_RUN_ADMIN: u32 = 4;
pub const ID_EDIT: u32 = 5;
pub const ID_OPEN_LOCATION: u32 = 6;
pub const ID_CUT: u32 = 10;
pub const ID_COPY: u32 = 11;
pub const ID_PASTE: u32 = 12;
pub const ID_COPY_PATH: u32 = 13;
pub const ID_RENAME: u32 = 14;
pub const ID_DELETE: u32 = 15;
pub const ID_DELETE_PERM: u32 = 16;
pub const ID_SHORTCUT: u32 = 17;
pub const ID_SEND_DESKTOP: u32 = 18;
pub const ID_TERM_PS: u32 = 20;
pub const ID_TERM_PS_ADMIN: u32 = 21;
pub const ID_TERM_CMD: u32 = 22;
pub const ID_TERM_CMD_ADMIN: u32 = 23;
pub const ID_TERM_WT: u32 = 24;
pub const ID_TERM_SMOOTH: u32 = 25;
pub const ID_APP_VSCODE: u32 = 26;
pub const ID_APP_CURSOR: u32 = 27;
pub const ID_APP_WINDSURF: u32 = 28;
pub const ID_APP_ZED: u32 = 29;
pub const ID_APP_EXPLORER: u32 = 39;
pub const ID_APP_CHOOSE: u32 = 63;
pub const ID_ZIP: u32 = 33;
pub const ID_EXTRACT: u32 = 34;
pub const ID_PIN: u32 = 35;
pub const ID_UNPIN: u32 = 36;
pub const ID_PROPERTIES: u32 = 37;
pub const ID_MORE_SHELL: u32 = 38;
pub const ID_CALC_SIZE: u32 = 60;
pub const ID_CHECKSUM: u32 = 61;
pub const ID_REFRESH: u32 = 30;
pub const ID_NEW_FOLDER: u32 = 31;
pub const ID_NEW_TEXT: u32 = 32;
pub const ID_NEW_PS1: u32 = 62;
pub const ID_VIEW_DETAILS: u32 = 40;
pub const ID_VIEW_LIST: u32 = 41;
pub const ID_VIEW_SMALL: u32 = 42;
pub const ID_VIEW_MEDIUM: u32 = 43;
pub const ID_VIEW_LARGE: u32 = 44;
pub const ID_VIEW_XLARGE: u32 = 45;
pub const ID_COMPACT: u32 = 46;
pub const ID_HIDDEN: u32 = 47;
pub const ID_SYSTEM: u32 = 48;
pub const ID_DEFAULT_ICONS: u32 = 49;
pub const ID_SORT_NAME: u32 = 50;
pub const ID_SORT_DATE: u32 = 51;
pub const ID_SORT_TYPE: u32 = 52;
pub const ID_SORT_SIZE: u32 = 53;
pub const ID_SORT_ASC: u32 = 54;
pub const ID_SORT_DESC: u32 = 55;
pub const ID_SHOW_DETAILS: u32 = 56;
pub const ID_SELECT_ALL: u32 = 57;
pub const ID_FULL_PATH: u32 = 64;
pub const ID_EXTENSIONS: u32 = 65;
pub const ID_NEW_WINDOW: u32 = 66;


/// Finds installed code editors/apps that can open folders directly.
pub fn find_editor(name: &str) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let candidates: Vec<PathBuf> = match name {
        "vscode" => [
            local.as_ref().map(|d| d.join(r"Programs\Microsoft VS Code\Code.exe")),
            pf.as_ref().map(|d| d.join(r"Microsoft VS Code\Code.exe")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        "cursor" => [
            local.as_ref().map(|d| d.join(r"Programs\cursor\Cursor.exe")),
            pf.as_ref().map(|d| d.join(r"Cursor\Cursor.exe")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        "windsurf" => [
            local.as_ref().map(|d| d.join(r"Programs\Windsurf\Windsurf.exe")),
            pf.as_ref().map(|d| d.join(r"Windsurf\Windsurf.exe")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        "zed" => [
            local.as_ref().map(|d| d.join(r"Programs\Zed\Zed.exe")),
            pf.as_ref().map(|d| d.join(r"Zed\Zed.exe")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        _ => Vec::new(),
    };
    candidates.into_iter().find(|p| p.is_file())
}

pub fn terminal_submenu() -> Vec<MenuItem> {
    let mut v = vec![
        MenuItem::item(ID_TERM_PS, icons::TERMINAL, "PowerShell"),
        MenuItem::item(ID_TERM_PS_ADMIN, icons::SHIELD, "PowerShell (Administrator)"),
        MenuItem::sep(),
        MenuItem::item(ID_TERM_CMD, icons::TERMINAL, "Command Prompt"),
        MenuItem::item(ID_TERM_CMD_ADMIN, icons::SHIELD, "Command Prompt (Administrator)"),
        MenuItem::sep(),
        MenuItem::item(ID_TERM_SMOOTH, icons::TERMINAL, "Smooth Terminal"),
    ];
    if crate::menus::wt().is_some() {
        v.push(MenuItem::item(ID_TERM_WT, icons::TERMINAL, "Windows Terminal"));
    }
    v
}

pub fn open_folder_in_submenu() -> Vec<MenuItem> {
    let mut v = Vec::new();
    if find_editor("vscode").is_some() {
        v.push(MenuItem::item(ID_APP_VSCODE, icons::CODE, "VS Code"));
    }
    if find_editor("cursor").is_some() {
        v.push(MenuItem::item(ID_APP_CURSOR, icons::CODE, "Cursor"));
    }
    if find_editor("windsurf").is_some() {
        v.push(MenuItem::item(ID_APP_WINDSURF, icons::CODE, "Windsurf"));
    }
    if find_editor("zed").is_some() {
        v.push(MenuItem::item(ID_APP_ZED, icons::CODE, "Zed"));
    }
    if !v.is_empty() {
        v.push(MenuItem::sep());
    }
    v.push(MenuItem::item(ID_APP_EXPLORER, icons::FOLDER_OPEN, "Windows Explorer"));
    v.push(MenuItem::item(ID_APP_CHOOSE, icons::CODE, "Choose another application…"));
    v
}

pub fn show(
    gfx: &Rc<Gfx>,
    owner: isize,
    theme: &SmoothTheme,
    walls: &[WallScreen],
    anchor: (i32, i32),
    exclude: Option<(i32, i32, i32, i32)>,
    items: Vec<MenuItem>,
) -> Option<u32> {
    let cfg = MenuConfig {
        owner,
        anchor,
        exclude,
        palette: theme.palette,
        backdrop: theme.menu_backdrop(walls),
        font_family: &theme.font,
        locale: &theme.locale,
        motion: theme.motion,
    };
    show_popup(gfx, items, cfg)
}

#[allow(clippy::too_many_arguments)]
pub fn item_menu(
    single_dir: bool,
    single_file: bool,
    is_exe: bool,
    is_archive: bool,
    is_link: bool,
    is_pinned: bool,
    can_paste: bool,
) -> Vec<MenuItem> {
    let mut v = vec![MenuItem::item(ID_OPEN, icons::OPEN, "Open")];
    if single_dir {
        v.push(MenuItem::item(ID_OPEN_TAB, icons::ADD, "Open in new tab"));
        v.push(MenuItem::submenu(icons::CODE, "Open folder in", open_folder_in_submenu()));
    }
    if single_file {
        v.push(MenuItem::item(ID_OPEN_WITH, icons::OPEN_WITH, "Open with…"));
    }
    if is_exe {
        v.push(MenuItem::item(ID_RUN_ADMIN, icons::SHIELD, "Run as administrator"));
    }
    if single_file {
        v.push(MenuItem::item(ID_EDIT, icons::EDIT, "Edit"));
    }
    if is_link {
        v.push(MenuItem::item(ID_OPEN_LOCATION, icons::FOLDER_OPEN, "Open file location"));
    }
    v.push(MenuItem::sep());
    v.push(MenuItem::item(ID_CUT, icons::CUT, "Cut").shortcut("Ctrl+X"));
    v.push(MenuItem::item(ID_COPY, icons::COPY, "Copy").shortcut("Ctrl+C"));
    if single_dir && can_paste {
        v.push(MenuItem::item(ID_PASTE, icons::PASTE, "Paste").shortcut("Ctrl+V"));
    }
    v.push(MenuItem::item(ID_COPY_PATH, icons::LINK, "Copy as path"));
    v.push(MenuItem::item(ID_SHORTCUT, icons::LINK, "Create shortcut"));
    v.push(MenuItem::item(ID_SEND_DESKTOP, icons::DESKTOP, "Send to Desktop"));
    v.push(MenuItem::item(ID_RENAME, icons::RENAME, "Rename").shortcut("F2"));
    v.push(MenuItem::sep());
    if is_archive {
        v.push(MenuItem::item(ID_EXTRACT, icons::DOWNLOADS, "Extract here"));
    }
    v.push(MenuItem::item(ID_ZIP, icons::ARCHIVE, "Compress to ZIP"));
    v.push(MenuItem::submenu(icons::TERMINAL, "Open in Terminal", terminal_submenu()));
    if single_dir {
        v.push(if is_pinned {
            MenuItem::item(ID_UNPIN, icons::UNPIN, "Unpin from Quick access")
        } else {
            MenuItem::item(ID_PIN, icons::PIN, "Pin to Quick access")
        });
        v.push(MenuItem::item(ID_CALC_SIZE, icons::CALC, "Calculate size"));
    }
    if single_file {
        v.push(MenuItem::item(ID_CHECKSUM, icons::CHECKSUM, "SHA-256 checksum"));
    }
    v.push(MenuItem::sep());
    v.push(MenuItem::item(ID_PROPERTIES, icons::INFO, "Properties").shortcut("Alt+Enter"));
    v.push(MenuItem::item(ID_MORE_SHELL, icons::MORE, "Show more options…"));
    v.push(MenuItem::sep());
    v.push(MenuItem::bad(ID_DELETE, icons::DELETE, "Delete").shortcut("Del"));
    v.push(MenuItem::bad(ID_DELETE_PERM, icons::DELETE, "Delete permanently").shortcut("Shift+Del"));
    v
}

#[allow(clippy::too_many_arguments)]
pub fn view_submenu(
    view: ViewMode,
    zoom: f32,
    compact: bool,
    default_icons: bool,
    show_hidden: bool,
    show_system: bool,
    show_details: bool,
) -> Vec<MenuItem> {
    let icon_step = |target: f32| view == ViewMode::Icons && (zoom - target).abs() < 12.0;
    vec![
        MenuItem::item(ID_VIEW_DETAILS, icons::VIEW_DETAILS, "Details").checked(view == ViewMode::Details),
        MenuItem::item(ID_VIEW_LIST, icons::VIEW_LIST, "List").checked(view == ViewMode::List),
        MenuItem::sep(),
        MenuItem::item(ID_VIEW_SMALL, icons::VIEW_GRID, "Small icons").checked(icon_step(ZOOM_STEPS[0])),
        MenuItem::item(ID_VIEW_MEDIUM, icons::VIEW_GRID, "Medium icons").checked(icon_step(ZOOM_STEPS[3])),
        MenuItem::item(ID_VIEW_LARGE, icons::VIEW_GRID, "Large icons").checked(icon_step(ZOOM_STEPS[5])),
        MenuItem::item(ID_VIEW_XLARGE, icons::VIEW_GRID, "Extra large icons").checked(icon_step(ZOOM_STEPS[7])),
        MenuItem::sep(),
        MenuItem::item(ID_DEFAULT_ICONS, icons::PICTURES, "Default Windows icons").checked(default_icons),
        MenuItem::item(ID_COMPACT, super::popup::NONE, "Compact spacing").checked(compact),
        MenuItem::item(ID_SHOW_DETAILS, icons::INFO, "Details pane").checked(show_details),
        MenuItem::sep(),
        MenuItem::item(ID_HIDDEN, icons::EYE, "Hidden items").shortcut("Ctrl+H").checked(show_hidden),
        MenuItem::item(ID_SYSTEM, icons::HIDE, "Protected system files").checked(show_system),
    ]
}

pub fn sort_submenu(col: SortCol, asc: bool) -> Vec<MenuItem> {
    vec![
        MenuItem::item(ID_SORT_NAME, super::popup::NONE, "Name").checked(col == SortCol::Name),
        MenuItem::item(ID_SORT_DATE, super::popup::NONE, "Date modified").checked(col == SortCol::Modified),
        MenuItem::item(ID_SORT_TYPE, super::popup::NONE, "Type").checked(col == SortCol::Type),
        MenuItem::item(ID_SORT_SIZE, super::popup::NONE, "Size").checked(col == SortCol::Size),
        MenuItem::sep(),
        MenuItem::item(ID_SORT_ASC, super::popup::NONE, "Ascending").checked(asc),
        MenuItem::item(ID_SORT_DESC, super::popup::NONE, "Descending").checked(!asc),
    ]
}

pub fn new_submenu() -> Vec<MenuItem> {
    vec![
        MenuItem::item(ID_NEW_FOLDER, icons::FOLDER, "Folder").shortcut("Ctrl+Shift+N"),
        MenuItem::item(ID_NEW_TEXT, icons::FILE, "Text document"),
        MenuItem::item(ID_NEW_PS1, icons::TERMINAL, "PowerShell script"),
    ]
}

#[allow(clippy::too_many_arguments)]
pub fn bg_menu(
    view: ViewMode,
    zoom: f32,
    compact: bool,
    default_icons: bool,
    show_hidden: bool,
    show_system: bool,
    show_details: bool,
    sort_col: SortCol,
    sort_asc: bool,
    can_paste: bool,
) -> Vec<MenuItem> {
    vec![
        MenuItem::submenu(icons::VIEW_GRID, "View", view_submenu(view, zoom, compact, default_icons, show_hidden, show_system, show_details)),
        MenuItem::submenu(icons::SORT, "Sort by", sort_submenu(sort_col, sort_asc)),
        MenuItem::item(ID_REFRESH, icons::REFRESH, "Refresh").shortcut("F5"),
        MenuItem::sep(),
        MenuItem::submenu(icons::ADD, "New", new_submenu()),
        MenuItem::item(ID_PASTE, icons::PASTE, "Paste").shortcut("Ctrl+V").disabled(!can_paste),
        MenuItem::item(ID_SELECT_ALL, icons::CHECK, "Select all").shortcut("Ctrl+A"),
        MenuItem::sep(),
        MenuItem::submenu(icons::TERMINAL, "Open in Terminal", terminal_submenu()),
        MenuItem::submenu(icons::CODE, "Open folder in", open_folder_in_submenu()),
        MenuItem::item(ID_MORE_SHELL, icons::MORE, "Show more options…"),
        MenuItem::sep(),
        MenuItem::item(ID_PROPERTIES, icons::INFO, "Properties"),
    ]
}

pub fn nav_menu(is_real_dir: bool, is_pinned: bool) -> Vec<MenuItem> {
    let mut v = vec![MenuItem::item(ID_OPEN, icons::OPEN, "Open")];
    if is_real_dir {
        v.push(MenuItem::item(ID_OPEN_TAB, icons::ADD, "Open in new tab"));
        v.push(MenuItem::submenu(icons::CODE, "Open folder in", open_folder_in_submenu()));
        v.push(if is_pinned {
            MenuItem::item(ID_UNPIN, icons::UNPIN, "Unpin from Quick access")
        } else {
            MenuItem::item(ID_PIN, icons::PIN, "Pin to Quick access")
        });
        v.push(MenuItem::sep());
        v.push(MenuItem::item(ID_COPY_PATH, icons::LINK, "Copy as path"));
        v.push(MenuItem::submenu(icons::TERMINAL, "Open in Terminal", terminal_submenu()));
        v.push(MenuItem::item(ID_PROPERTIES, icons::INFO, "Properties"));
    }
    v
}

#[allow(clippy::too_many_arguments)]
pub(super) fn more_menu(
    view: ViewMode,
    zoom: f32,
    compact: bool,
    default_icons: bool,
    show_hidden: bool,
    show_system: bool,
    show_details: bool,
    sort_col: SortCol,
    sort_asc: bool,
    options: super::ExplorerOptions,
) -> Vec<MenuItem> {
    vec![
        MenuItem::submenu(icons::VIEW_GRID, "View", view_submenu(view, zoom, compact, default_icons, show_hidden, show_system, show_details)),
        MenuItem::submenu(icons::SORT, "Sort by", sort_submenu(sort_col, sort_asc)),
        MenuItem::sep(),
        MenuItem::submenu(icons::TERMINAL, "Open in Terminal", terminal_submenu()),
        MenuItem::submenu(icons::CODE, "Open folder in", open_folder_in_submenu()),
        MenuItem::item(ID_SELECT_ALL, icons::CHECK, "Select all").shortcut("Ctrl+A"),
        MenuItem::item(ID_REFRESH, icons::REFRESH, "Refresh").shortcut("F5"),
        MenuItem::sep(),
        MenuItem::submenu(icons::SETTINGS, "Explorer settings", vec![
            MenuItem::item(ID_FULL_PATH, icons::FOLDER, "Display full path in window title").checked(options.full_path),
            MenuItem::item(ID_EXTENSIONS, icons::FILE, "Show file extensions").checked(options.extensions),
            MenuItem::item(ID_NEW_WINDOW, icons::FOLDER_OPEN, "Open folders in a new window").checked(options.new_window),
        ]),
    ]
}
