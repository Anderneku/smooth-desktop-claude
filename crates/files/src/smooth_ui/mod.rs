//! Folder browser using the same compositor and glass as the shell.
mod popup;
pub mod icons;
pub mod menus;
pub mod model;
pub mod paint;
pub mod theme;
pub mod thumbs;

use model::{
    content_height, nav_content_height, step_zoom, FileEntry, Hit, Layout, NavEntry, NavSection,
    SortCol, TabState, ViewMode, DETAILS_MAX_W, DETAILS_MIN_W, NAV_MAX_W, NAV_MIN_W, ZOOM_STEPS,
};
use paint::PaintCtx;
use smooth_compose::glass::{span, ui_color};
use smooth_compose::parts::glide;
use smooth_compose::{Backdrop, Gfx, Glass, GlassStyle, Layer, Shape};
use smooth_motion::Spring;
use smooth_shapes::rect;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Once;
use std::time::{Duration, Instant};
use theme::{GlassMode, SmoothTheme, WallCache};
use thumbs::{ThumbCache, WM_SMOOTH_THUMB};
use windows::core::{w, Interface};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::CoInitializeEx;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_SINGLETHREADED};

use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F2, VK_F4, VK_F5, VK_HOME,
    VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Vector2, Vector3};

const ZOOM_TIMER: usize = 0x5345_02;
const TAB_TIMER: usize = 0x5345_03;
/// Vertical strip height (DIP) for tiled list painting, matching `shell/src/surface.rs`.
const STRIP_H: f32 = 512.0;

struct SmoothExplorer {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    gfx: Rc<Gfx>,
    glass: Glass,
    chrome_layer: Layer,
    nav_clip: ContainerVisual,
    nav_scroller: ContainerVisual,
    nav_layer: Layer,
    nav_thumb: SpriteVisual,
    list_clip: ContainerVisual,
    list_scroller: ContainerVisual,
    list_strips: BTreeMap<i32, Layer>,
    list_thumb: SpriteVisual,
    wall_layer: Option<Layer>,
    wall_screen_at: (i32, i32),
    wall_screen_size: (i32, i32),
    walls: WallCache,
    theme: SmoothTheme,
    applied_mode: GlassMode,
    scale: f32,
    size_px: (i32, i32),
    size_dip: (f32, f32),
    maximized: bool,
    focused: bool,

    // Explorer state
    tabs: Vec<TabState>,
    active_tab: usize,
    nav_items: Vec<NavEntry>,
    folded_sections: u8,
    entries: Vec<FileEntry>,
    all_entries: Vec<FileEntry>,
    view: ViewMode,
    zoom: f32,
    zoom_target: f32,
    scroll_y: f32,
    nav_scroll_y: f32,
    compact: bool,
    default_icons: bool,
    options: ExplorerOptions,
    show_hidden: bool,
    show_system: bool,
    show_details: bool,
    nav_w: f32,
    details_w: f32,
    sort_col: SortCol,
    sort_asc: bool,
    is_loading: bool,
    is_searching: bool,
    search_query: String,
    jump: String,
    last_jump: Option<Instant>,

    // Interaction state
    hot: Hit,
    pressed: Hit,
    selected: BTreeSet<PathBuf>,
    last_selected: Option<usize>,
    cut_paths: BTreeSet<PathBuf>,
    address_editing: bool,
    address_text: String,
    address_caret: usize,
    rename_idx: Option<usize>,
    rename_text: String,
    rename_caret: usize,
    drag_split: Option<Hit>,
    marquee_start: Option<(f32, f32)>,
    marquee_cur: Option<(f32, f32)>,
    last_click: Option<(Instant, Hit)>,
    layout: Layout,
    thumbs: ThumbCache,
    status_override: Option<String>,
    wheel_rest_zoom: i32,
    zoom_animating: bool,
    tabs_animating: bool,
}

#[derive(Clone, Copy)]
struct ExplorerOptions { full_path: bool, extensions: bool, new_window: bool }
impl ExplorerOptions {
    fn file() -> Option<PathBuf> { Some(PathBuf::from(winrust_common::home::local()?).join("SmoothExplorer").join("options.txt")) }
    fn load() -> Self {
        let bits = Self::file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<u8>().ok()).unwrap_or(2);
        Self { full_path: bits & 1 != 0, extensions: bits & 2 != 0, new_window: bits & 4 != 0 }
    }
    fn save(self) {
        if let Some(p) = Self::file() {
            if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
            let bits = self.full_path as u8 | (self.extensions as u8) << 1 | (self.new_window as u8) << 2;
            let _ = std::fs::write(p, bits.to_string());
        }
    }
}
thread_local! {
    static APP: RefCell<Option<SmoothExplorer>> = const { RefCell::new(None) };
    static STYLE_MSG: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn with_app<R>(f: impl FnOnce(&mut SmoothExplorer) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn key_down(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

fn win_rect(hwnd: HWND) -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn is_this_pc(dir: &Path) -> bool {
    crate::this_pc(dir)
}

fn scroll_spring(theme: &SmoothTheme) -> Option<Spring> {
    theme.motion.follow().map(|s| Spring::new(s.omega, 1.0))
}

fn build_nav_items(folded: u8) -> Vec<NavEntry> {
    let mut out = Vec::new();
    let head = |sec: NavSection, title: &str| NavEntry {
        title: title.into(),
        path: PathBuf::new(),
        glyph: ' ',
        cap: None,
        section: Some(sec),
        is_header: true,
        pinned: false,
        color_label: None,
    };

    out.push(head(NavSection::Quick, "Quick access"));
    if folded & (1 << NavSection::Quick as u8) == 0 {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
        out.push(NavEntry { title: "Home".into(), path: home, glyph: icons::HOME, cap: None, section: None, is_header: false, pinned: false, color_label: None });
        let known = crate::pins::known_folders();
        for p in crate::pins::load(&known) {
            let title = crate::label(&p);
            let glyph = icons::known_folder_glyph(&p, &title);
            let color_label = crate::labels::color(&p);
            out.push(NavEntry { title, path: p, glyph, cap: None, section: None, is_header: false, pinned: true, color_label });
        }
        if let Some(od) = crate::ui::onedrive().filter(|_| !crate::ui::onedrive_hidden()) {
            out.push(NavEntry { title: "OneDrive".into(), path: od, glyph: icons::ONEDRIVE, cap: None, section: None, is_header: false, pinned: false, color_label: None });
        }
        out.push(NavEntry { title: "Recycle Bin".into(), path: PathBuf::from(crate::BIN), glyph: icons::TRASH, cap: None, section: None, is_header: false, pinned: false, color_label: None });
        out.push(NavEntry { title: "This PC".into(), path: PathBuf::from(crate::THIS_PC), glyph: icons::PC, cap: None, section: None, is_header: false, pinned: false, color_label: None });
    }

    let drives = crate::ui::known_drives();
    out.push(head(NavSection::Drives, "Drives"));
    if folded & (1 << NavSection::Drives as u8) == 0 {
        for d in &drives {
            if d.icon != windows_sys::Win32::UI::Shell::SIID_DRIVENET {
                out.push(NavEntry { title: d.title.clone(), path: PathBuf::from(&d.root), glyph: icons::DISK, cap: d.cap, section: None, is_header: false, pinned: false, color_label: None });
            }
        }
    }

    out.push(head(NavSection::Network, "Network"));
    if folded & (1 << NavSection::Network as u8) == 0 {
        out.push(NavEntry { title: "Network computers".into(), path: PathBuf::from(crate::NETWORK), glyph: icons::NETWORK, cap: None, section: None, is_header: false, pinned: false, color_label: None });
        for d in &drives {
            if d.icon == windows_sys::Win32::UI::Shell::SIID_DRIVENET {
                out.push(NavEntry { title: d.title.clone(), path: PathBuf::from(&d.root), glyph: icons::NET_DRIVE, cap: d.cap, section: None, is_header: false, pinned: false, color_label: None });
            }
        }
    }
    out
}

fn friendly_type(name: &str, is_dir: bool) -> String {
    if is_dir {
        return "File folder".into();
    }
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
    if ext.is_empty() { "File".into() } else { format!("{ext} File") }
}

fn read_directory(dir: &Path, show_hidden: bool, show_system: bool) -> Vec<FileEntry> {
    if is_this_pc(dir) {
        return crate::ui::known_drives()
            .into_iter()
            .map(|d| FileEntry {
                path: PathBuf::from(&d.root),
                name: d.title,
                is_dir: true,
                is_drive: true,
                size: d.cap.map_or(0, |(_, t)| t),
                modified: 0,
                file_type: d.kind.to_string(),
                drive_cap: d.cap,
                hidden: false,
            })
            .collect();
    }
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let path = item.path();
        let meta = item.metadata().ok();
        let attrs = meta.as_ref().map_or(0, |m| m.file_attributes());
        let hidden = attrs & 2 != 0;
        if crate::concealed(attrs, show_hidden, show_system) {
            continue;
        }
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size = if is_dir { crate::SIZE_UNKNOWN } else { meta.as_ref().map_or(0, |m| m.len()) };
        let modified = meta.as_ref().map_or(0, |m| m.last_write_time());
        out.push(FileEntry { file_type: friendly_type(&name, is_dir), path, name, is_dir, is_drive: false, size, modified, drive_cap: None, hidden });
    }
    out
}

fn sort_entries(entries: &mut [FileEntry], col: SortCol, asc: bool) {
    entries.sort_by(|a, b| {
        if a.is_drive != b.is_drive {
            return b.is_drive.cmp(&a.is_drive);
        }
        if a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        let ord = match col {
            SortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortCol::Modified => a.modified.cmp(&b.modified),
            SortCol::Type => a.file_type.to_lowercase().cmp(&b.file_type.to_lowercase()).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortCol::Size => a.size.cmp(&b.size),
        };
        if asc { ord } else { ord.reverse() }
    });
}

fn spawn_editor(exe: PathBuf, target: &Path) {
    let _ = std::process::Command::new(exe).arg(target).spawn();
}

impl SmoothExplorer {
    fn cur_dir(&self) -> PathBuf {
        self.tabs.get(self.active_tab).map(|t| t.dir.clone()).unwrap_or_else(|| PathBuf::from(crate::THIS_PC))
    }
    fn cur_tab(&self) -> &TabState {
        &self.tabs[self.active_tab]
    }
    fn cur_tab_mut(&mut self) -> &mut TabState {
        &mut self.tabs[self.active_tab]
    }

    fn rebuild_layout(&mut self) {
        let separate = self.size_dip.0 < 1040.0;
        let dir = self.cur_dir();
        let this_pc = is_this_pc(&dir);
        let can_create = !this_pc && !crate::no_folder(&dir);
        self.layout = Layout::compute(
            self.size_dip.0,
            self.size_dip.1,
            self.tabs.len(),
            self.active_tab,
            self.nav_w,
            self.show_details,
            self.details_w,
            self.view,
            separate,
            can_create,
            this_pc,
            &dir,
        );
        self.place_clips();
    }

    fn place_clips(&self) {
        let k = self.scale;
        let sb = self.layout.sidebar;
        let _ = self.nav_clip.SetIsVisible(sb.w > 0.0 && sb.h > 0.0);
        let _ = self.nav_clip.SetOffset(Vector3 { X: (sb.x * k).round(), Y: (sb.y * k).round(), Z: 0.0 });
        let _ = self.nav_clip.SetSize(Vector2 { X: (sb.w * k).round().max(1.0), Y: (sb.h * k).round().max(1.0) });

        let area = self.layout.content_rect;
        let _ = self.list_clip.SetIsVisible(area.w > 0.0 && area.h > 0.0);
        let _ = self.list_clip.SetOffset(Vector3 { X: (area.x * k).round(), Y: (area.y * k).round(), Z: 0.0 });
        let _ = self.list_clip.SetSize(Vector2 { X: (area.w * k).round().max(1.0), Y: (area.h * k).round().max(1.0) });
    }

    fn apply_theme(&mut self, animate: bool) {
        self.theme = SmoothTheme::load();
        self.walls.refresh(self.theme.mode);
        self.gfx.shared.set_family(&self.theme.font);
        self.gfx.shared.set_locale(&self.theme.locale);

        let effective = self.theme.effective_mode(!self.walls.screens().is_empty());
        let (wx, wy, _, _) = win_rect(self.hwnd);
        let (backdrop, wall_layer, screen_at, screen_size) = if effective == GlassMode::Wallpaper {
            if let Some(ws) = self.walls.for_point(wx + self.size_px.0 / 2, wy + self.size_px.1 / 2) {
                if let Ok(l) = self.gfx.layer() {
                    let b = &ws.bitmap;
                    if l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0)).is_ok() && l.stretch().is_ok() {
                        if let Ok(brush) = l.brush().cast() {
                            (Backdrop::Wallpaper(brush), Some(l), ws.at, ws.size)
                        } else {
                            (Backdrop::Solid, None, (0, 0), (1, 1))
                        }
                    } else {
                        (Backdrop::Solid, None, (0, 0), (1, 1))
                    }
                } else {
                    (Backdrop::Solid, None, (0, 0), (1, 1))
                }
            } else {
                (Backdrop::Solid, None, (0, 0), (1, 1))
            }
        } else {
            (self.theme.backdrop_for(None), None, (0, 0), (1, 1))
        };

        self.wall_layer = wall_layer;
        self.wall_screen_at = screen_at;
        self.wall_screen_size = screen_size;
        self.applied_mode = effective;

        if let Ok(style) = GlassStyle::new(&self.gfx, backdrop, self.scale, self.theme.shadow_strength, Default::default()) {
            let time = if animate && !self.theme.motion.reduced { Duration::from_millis(160) } else { Duration::ZERO };
            let _ = self.glass.style(&style, &self.theme.palette, time);
            let _ = self.glass.flat();
        }
        if let Ok(br) = self.gfx.compositor.CreateColorBrushWithColor(ui_color(self.theme.palette.faint.alpha(0.65))) {
            let _ = self.list_thumb.SetBrush(&br);
            let _ = self.nav_thumb.SetBrush(&br);
        }
        self.sync_wallpaper_offset();
        self.repaint_all();
    }

    fn sync_wallpaper_offset(&mut self) {
        if self.applied_mode != GlassMode::Wallpaper {
            return;
        }
        let mut pt = POINT::default();
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut pt);
        }
        let cx = pt.x + self.size_px.0 / 2;
        let cy = pt.y + self.size_px.1 / 2;
        if let Some(ws) = self.walls.for_point(cx, cy) {
            if ws.at != self.wall_screen_at || ws.size != self.wall_screen_size {
                if let Ok(l) = self.gfx.layer() {
                    let b = &ws.bitmap;
                    if l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0)).is_ok() && l.stretch().is_ok() {
                        if let Ok(brush) = l.brush().cast() {
                            self.wall_screen_at = ws.at;
                            self.wall_screen_size = ws.size;
                            self.wall_layer = Some(l);
                            if let Ok(style) = GlassStyle::new(&self.gfx, Backdrop::Wallpaper(brush), self.scale, self.theme.shadow_strength, Default::default()) {
                                let _ = self.glass.style(&style, &self.theme.palette, Duration::ZERO);
                                let _ = self.glass.flat();
                            }
                        }
                    }
                }
            }
        }
        let ox = (self.wall_screen_at.0 - pt.x) as f32;
        let oy = (self.wall_screen_at.1 - pt.y) as f32;
        let _ = self.glass.set_wallpaper_region(ox, oy, self.wall_screen_size.0 as f32, self.wall_screen_size.1 as f32);
    }

    fn resize(&mut self, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.size_px = (w, h);
        self.size_dip = (w as f32 / self.scale, h as f32 / self.scale);
        let _ = self.glass.resize_overlay(w as f32, h as f32);
        let shape = Shape { rect: rect(0.0, 0.0, w as f32, h as f32), radius: 0.0 };
        let _ = self.glass.move_to(shape, None);
        self.rebuild_layout();
        self.clamp_scrolls(false);
        self.sync_wallpaper_offset();
        self.repaint_all();
    }

    fn list_total_h(&self) -> f32 {
        content_height(self.entries.len(), self.layout.content_rect.w, self.layout.content_rect.h, self.view, self.zoom, self.compact, is_this_pc(&self.cur_dir()))
    }

    fn max_scroll(&self) -> f32 {
        (self.list_total_h() - self.layout.content_rect.h).max(0.0)
    }

    fn max_nav_scroll(&self) -> f32 {
        (nav_content_height(&self.nav_items) - self.layout.sidebar.h).max(0.0)
    }

    fn clamp_scrolls(&mut self, animate: bool) {
        let spring = animate.then(|| scroll_spring(&self.theme)).flatten();
        let ms = self.max_scroll();
        if self.scroll_y > ms {
            self.scroll_y = ms;
            let _ = glide(&self.list_scroller, 0.0, -(self.scroll_y * self.scale).round(), spring);
        }
        let mns = self.max_nav_scroll();
        if self.nav_scroll_y > mns {
            self.nav_scroll_y = mns;
            let _ = glide(&self.nav_scroller, 0.0, -(self.nav_scroll_y * self.scale).round(), spring);
        }
    }

    fn set_scroll_y(&mut self, to: f32, animate: bool) {
        let clamped = to.clamp(0.0, self.max_scroll());
        if (clamped - self.scroll_y).abs() < 0.1 && animate {
            return;
        }
        self.scroll_y = clamped;
        self.paint_list_strips(false);
        let spring = animate.then(|| scroll_spring(&self.theme)).flatten();
        let _ = glide(&self.list_scroller, 0.0, -(self.scroll_y * self.scale).round(), spring);
        self.update_thumb(&self.list_thumb, self.layout.content_rect, self.scroll_y, self.list_total_h(), spring, animate);
    }

    fn set_nav_scroll_y(&mut self, to: f32, animate: bool) {
        let clamped = to.clamp(0.0, self.max_nav_scroll());
        if (clamped - self.nav_scroll_y).abs() < 0.1 && animate {
            return;
        }
        self.nav_scroll_y = clamped;
        let spring = animate.then(|| scroll_spring(&self.theme)).flatten();
        let _ = glide(&self.nav_scroller, 0.0, -(self.nav_scroll_y * self.scale).round(), spring);
        self.update_thumb(&self.nav_thumb, self.layout.sidebar, self.nav_scroll_y, nav_content_height(&self.nav_items), spring, animate);
    }

    fn update_thumb(&self, thumb: &SpriteVisual, area: smooth_shapes::Rect, scroll: f32, total: f32, spring: Option<Spring>, flash: bool) {
        let k = self.scale;
        if total <= area.h || area.h <= 0.0 {
            let _ = thumb.SetOpacity(0.0);
            return;
        }
        let max_s = (total - area.h).max(1.0);
        let h = (area.h * area.h / total).clamp(28.0, area.h);
        let y = (area.h - h) * (scroll / max_s).clamp(0.0, 1.0);
        let _ = thumb.SetSize(Vector2 { X: (3.5 * k).round().max(2.0), Y: (h * k).round() });
        let _ = glide(thumb, ((area.w - 6.0) * k).round(), (y * k).round(), spring);
        if flash {
            if let Ok(a) = self.gfx.compositor.CreateScalarKeyFrameAnimation() {
                let _ = a.InsertKeyFrame(0.08, 1.0);
                let _ = a.InsertKeyFrame(0.65, 1.0);
                let _ = a.InsertKeyFrame(1.0, 0.0);
                let _ = a.SetDuration(span(Duration::from_millis(900)));
                let _ = thumb.StartAnimation(windows::core::h!("Opacity"), &a);
            }
        }
    }

    fn paint_all_ctx<R>(&mut self, f: impl FnOnce(&mut PaintCtx<'_>) -> R) -> R {
        let title = if self.options.full_path { self.cur_dir().display().to_string() } else { self.cur_tab().title.clone() };
        let can_back = self.cur_tab().can_back();
        let can_fwd = self.cur_tab().can_forward();
        let is_this_pc = is_this_pc(&self.cur_dir());
        let marquee = self.marquee_rect();
        let hwnd = self.hwnd.0 as isize;
        let mut cx = PaintCtx {
            hwnd,
            theme: &self.theme,
            layout: &mut self.layout,
            tabs: &self.tabs,
            active_tab: self.active_tab,
            nav_items: &self.nav_items,
            folded_sections: self.folded_sections,
            entries: &self.entries,
            view: self.view,
            zoom: self.zoom,
            compact: self.compact,
            default_icons: self.default_icons,
            show_extensions: self.options.extensions,
            is_this_pc,
            is_loading: self.is_loading,
            is_searching: self.is_searching,
            search_query: &self.search_query,
            sort_col: self.sort_col,
            sort_asc: self.sort_asc,
            hot: &self.hot,
            pressed: &self.pressed,
            selected: &self.selected,
            cut_paths: &self.cut_paths,
            scroll_y: self.scroll_y,
            nav_scroll_y: self.nav_scroll_y,
            address_editing: self.address_editing,
            address_text: &self.address_text,
            address_caret: self.address_caret,
            rename_idx: self.rename_idx,
            rename_text: &self.rename_text,
            rename_caret: self.rename_caret,
            show_details: self.show_details,
            maximized: self.maximized,
            focused: self.focused,
            status_override: self.status_override.as_deref(),
            marquee,
            thumbs: &mut self.thumbs,
            title: &title,
            can_back,
            can_fwd,
        };
        f(&mut cx)
    }

    // Only visible tabs need frames. Retarget from the current position if the pointer moves again.
    fn animate_tabs(&mut self) {
        let now = Instant::now();
        let spring = self.theme.motion.feedback();
        let mut moving = false;
        for i in self.layout.first_tab..self.layout.first_tab + self.layout.tabs.len() {
            let tab = &mut self.tabs[i];
            let hot = matches!(self.hot, Hit::Tab(k) | Hit::TabClose(k) if k == i);
            for (value, on) in [(&mut tab.active, i == self.active_tab), (&mut tab.hover, hot)] {
                let target = if on { 1.0 } else { 0.0 };
                if value.target() != target { value.go(now, target, spring); }
                moving |= !value.settled(now);
            }
            moving |= !tab.reveal.settled(now);
        }
        // A closing tab may have left the visible strip.
        moving |= self.tabs.iter().any(|t| t.reveal.target() == 0.0);
        if self.tabs_animating != moving {
            self.tabs_animating = moving;
            unsafe {
                if moving { SetTimer(Some(self.hwnd), TAB_TIMER, 16, None); }
                else { let _ = KillTimer(Some(self.hwnd), TAB_TIMER); }
            }
        }
    }

    fn repaint_chrome(&mut self) {
        if self.size_dip.0 <= 0.0 || self.size_dip.1 <= 0.0 {
            return;
        }
        let (w, h, scale) = (self.size_dip.0, self.size_dip.1, self.scale);
        self.animate_tabs();
        let title = if self.options.full_path { self.cur_dir().display().to_string() } else { self.cur_tab().title.clone() };
        let can_back = self.cur_tab().can_back();
        let can_fwd = self.cur_tab().can_forward();
        let is_this_pc = is_this_pc(&self.cur_dir());
        let marquee = self.marquee_rect();
        let hwnd = self.hwnd.0 as isize;
        let _ = self.chrome_layer.paint(w, h, scale, |p| {
            let mut cx = PaintCtx {
                hwnd,
                theme: &self.theme,
                layout: &mut self.layout,
                tabs: &self.tabs,
                active_tab: self.active_tab,
                nav_items: &self.nav_items,
                folded_sections: self.folded_sections,
                entries: &self.entries,
                view: self.view,
                zoom: self.zoom,
                compact: self.compact,
                default_icons: self.default_icons,
                show_extensions: self.options.extensions,
                is_this_pc,
                is_loading: self.is_loading,
                is_searching: self.is_searching,
                search_query: &self.search_query,
                sort_col: self.sort_col,
                sort_asc: self.sort_asc,
                hot: &self.hot,
                pressed: &self.pressed,
                selected: &self.selected,
                cut_paths: &self.cut_paths,
                scroll_y: self.scroll_y,
                nav_scroll_y: self.nav_scroll_y,
                address_editing: self.address_editing,
                address_text: &self.address_text,
                address_caret: self.address_caret,
                rename_idx: self.rename_idx,
                rename_text: &self.rename_text,
                rename_caret: self.rename_caret,
                show_details: self.show_details,
                maximized: self.maximized,
                focused: self.focused,
                status_override: self.status_override.as_deref(),
                marquee,
                thumbs: &mut self.thumbs,
                title: &title,
                can_back,
                can_fwd,
            };
            paint::paint_chrome(p, &mut cx);
        });
    }

    fn repaint_nav(&mut self) {
        let sb = self.layout.sidebar;
        if sb.w <= 0.0 || sb.h <= 0.0 {
            return;
        }
        let total_h = nav_content_height(&self.nav_items).max(sb.h);
        let scale = self.scale;
        let title = if self.options.full_path { self.cur_dir().display().to_string() } else { self.cur_tab().title.clone() };
        let can_back = self.cur_tab().can_back();
        let can_fwd = self.cur_tab().can_forward();
        let is_this_pc = is_this_pc(&self.cur_dir());
        let hwnd = self.hwnd.0 as isize;
        let _ = self.nav_layer.paint(sb.w, total_h, scale, |p| {
            let mut cx = PaintCtx {
                hwnd,
                theme: &self.theme,
                layout: &mut self.layout,
                tabs: &self.tabs,
                active_tab: self.active_tab,
                nav_items: &self.nav_items,
                folded_sections: self.folded_sections,
                entries: &self.entries,
                view: self.view,
                zoom: self.zoom,
                compact: self.compact,
                default_icons: self.default_icons,
                show_extensions: self.options.extensions,
                is_this_pc,
                is_loading: self.is_loading,
                is_searching: self.is_searching,
                search_query: &self.search_query,
                sort_col: self.sort_col,
                sort_asc: self.sort_asc,
                hot: &self.hot,
                pressed: &self.pressed,
                selected: &self.selected,
                cut_paths: &self.cut_paths,
                scroll_y: self.scroll_y,
                nav_scroll_y: self.nav_scroll_y,
                address_editing: self.address_editing,
                address_text: &self.address_text,
                address_caret: self.address_caret,
                rename_idx: self.rename_idx,
                rename_text: &self.rename_text,
                rename_caret: self.rename_caret,
                show_details: self.show_details,
                maximized: self.maximized,
                focused: self.focused,
                status_override: None,
                marquee: None,
                thumbs: &mut self.thumbs,
                title: &title,
                can_back,
                can_fwd,
            };
            paint::paint_sidebar_local(p, &mut cx);
        });
        let _ = glide(&self.nav_scroller, 0.0, -(self.nav_scroll_y * scale).round(), None);
        self.update_thumb(&self.nav_thumb, sb, self.nav_scroll_y, total_h, None, false);
    }

    fn paint_list_strips(&mut self, force_repaint: bool) {
        let area = self.layout.content_rect;
        if area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let k = self.scale;
        let total = self.list_total_h().max(area.h);
        let tile = (STRIP_H * k).round() / k;
        let last = ((total / tile).ceil() as i32 - 1).max(0);
        let from = (((self.scroll_y - tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let to = (((self.scroll_y + area.h + tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let Ok(kids) = self.list_scroller.Children() else { return };

        let title = if self.options.full_path { self.cur_dir().display().to_string() } else { self.cur_tab().title.clone() };
        let can_back = self.cur_tab().can_back();
        let can_fwd = self.cur_tab().can_forward();
        let is_this_pc = is_this_pc(&self.cur_dir());
        let marquee = self.marquee_rect();
        let hwnd = self.hwnd.0 as isize;

        for i in from..=to {
            let exists = self.list_strips.contains_key(&i);
            if exists && !force_repaint {
                continue;
            }
            if !exists {
                if let Ok(l) = self.gfx.layer() {
                    self.list_strips.insert(i, l);
                } else {
                    continue;
                }
            }
            let sy = i as f32 * tile;
            let sh = (tile - 0.01 / k).min(total - sy).max(1.0);
            let l = &self.list_strips[&i];
            let _ = l.paint(area.w, sh, k, |p| {
                let mut cx = PaintCtx {
                    hwnd,
                    theme: &self.theme,
                    layout: &mut self.layout,
                    tabs: &self.tabs,
                    active_tab: self.active_tab,
                    nav_items: &self.nav_items,
                    folded_sections: self.folded_sections,
                    entries: &self.entries,
                    view: self.view,
                    zoom: self.zoom,
                    compact: self.compact,
                    default_icons: self.default_icons,
                    show_extensions: self.options.extensions,
                    is_this_pc,
                    is_loading: self.is_loading,
                    is_searching: self.is_searching,
                    search_query: &self.search_query,
                    sort_col: self.sort_col,
                    sort_asc: self.sort_asc,
                    hot: &self.hot,
                    pressed: &self.pressed,
                    selected: &self.selected,
                    cut_paths: &self.cut_paths,
                    scroll_y: self.scroll_y,
                    nav_scroll_y: self.nav_scroll_y,
                    address_editing: self.address_editing,
                    address_text: &self.address_text,
                    address_caret: self.address_caret,
                    rename_idx: self.rename_idx,
                    rename_text: &self.rename_text,
                    rename_caret: self.rename_caret,
                    show_details: self.show_details,
                    maximized: self.maximized,
                    focused: self.focused,
                    status_override: None,
                    marquee,
                    thumbs: &mut self.thumbs,
                    title: &title,
                    can_back,
                    can_fwd,
                };
                paint::paint_list_strip(p, &mut cx, sy, sh);
            });
            if !exists {
                let _ = l.visual.SetOffset(Vector3 { X: 0.0, Y: (sy * k).round(), Z: 0.0 });
                let _ = kids.InsertAtBottom(&l.visual);
            }
        }
        let slack = 2;
        self.list_strips.retain(|i, l| {
            let keep = (from - slack..=to + slack).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
    }

    fn repaint_list(&mut self) {
        self.paint_list_strips(true);
        let _ = glide(&self.list_scroller, 0.0, -(self.scroll_y * self.scale).round(), None);
        self.update_thumb(&self.list_thumb, self.layout.content_rect, self.scroll_y, self.list_total_h(), None, false);
    }

    fn repaint_all(&mut self) {
        self.repaint_chrome();
        self.repaint_nav();
        self.repaint_list();
    }

    fn clear_strips(&mut self) {
        if let Ok(kids) = self.list_scroller.Children() {
            for (_, l) in std::mem::take(&mut self.list_strips) {
                let _ = kids.Remove(&l.visual);
            }
        }
    }

    fn load_dir(&mut self, dir: PathBuf, record_history: bool) {
        self.rename_idx = None;
        self.jump.clear();
        self.last_click = None;
        self.address_editing = false;
        self.is_searching = false;
        self.search_query.clear();
        if record_history {
            self.cur_tab_mut().visit(dir.clone());
        } else {
            self.cur_tab_mut().dir = dir.clone();
            self.cur_tab_mut().title = crate::label(&dir);
            self.cur_tab_mut().color_label = crate::labels::color(&dir);
        }
        self.selected.clear();
        self.last_selected = None;
        self.scroll_y = 0.0;
        self.all_entries = read_directory(&dir, self.show_hidden, self.show_system);
        sort_entries(&mut self.all_entries, self.sort_col, self.sort_asc);
        self.entries = self.all_entries.clone();
        self.is_loading = false;
        self.clear_strips();
        self.update_window_title();
        self.rebuild_layout();
        self.repaint_all();
    }

    fn reload(&mut self) {
        let dir = self.cur_dir();
        let keep_sel = self.selected.clone();
        self.nav_items = build_nav_items(self.folded_sections);
        self.all_entries = read_directory(&dir, self.show_hidden, self.show_system);
        sort_entries(&mut self.all_entries, self.sort_col, self.sort_asc);
        self.apply_filter();
        self.selected = keep_sel.into_iter().filter(|p| self.entries.iter().any(|e| e.path == *p)).collect();
        self.clamp_scrolls(false);
        self.repaint_all();
    }

    fn apply_filter(&mut self) {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            self.entries = self.all_entries.clone();
            self.is_searching = false;
        } else {
            self.is_searching = true;
            self.entries = self.all_entries.iter().filter(|e| e.name.to_lowercase().contains(&q)).cloned().collect();
        }
    }

    fn update_window_title(&self) {
        let title = if self.options.full_path { self.cur_dir().display().to_string() } else { self.cur_tab().title.clone() };
        let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, windows::core::PCWSTR(wide.as_ptr()));
        }
    }

    fn start_zoom_timer(&mut self) {
        if !self.zoom_animating {
            self.zoom_animating = true;
            unsafe {
                SetTimer(Some(self.hwnd), ZOOM_TIMER, 16, None);
            }
        }
    }

    fn tick_zoom(&mut self) {
        let diff = self.zoom_target - self.zoom;
        if diff.abs() < 0.75 {
            self.zoom = self.zoom_target;
            self.zoom_animating = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), ZOOM_TIMER);
            }
        } else {
            self.zoom += diff * 0.35;
        }
        self.repaint_list();
    }

    fn marquee_rect(&self) -> Option<smooth_shapes::Rect> {
        let (a, b) = (self.marquee_start?, self.marquee_cur?);
        let (x, y) = (a.0.min(b.0), a.1.min(b.1));
        let (w, h) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        (w > 3.0 || h > 3.0).then_some(rect(x, y, w, h))
    }

    fn current_hit(&mut self, x: f32, y: f32) -> Hit {
        self.paint_all_ctx(|cx| paint::hit_test(cx, x, y))
    }

    fn handle_wheel(&mut self, delta: i32, ctrl: bool, client_x: f32, client_y: f32) {
        if !ctrl && (model::CAPTION_H..model::CAPTION_H + model::TAB_BAR_H).contains(&client_y) {
            let next = (self.active_tab as i32 - delta.signum()).clamp(0, self.tabs.len() as i32 - 1) as usize;
            if next != self.active_tab {
                self.active_tab = next;
                self.load_dir(self.cur_dir(), false);
            }
            return;
        }
        if ctrl {
            let sum = if self.wheel_rest_zoom.signum() == delta.signum() { self.wheel_rest_zoom + delta } else { delta };
            let steps = sum / 120;
            self.wheel_rest_zoom = sum % 120;
            if steps == 0 {
                return;
            }
            if self.view != ViewMode::Icons {
                if steps > 0 {
                    self.view = ViewMode::Icons;
                    self.zoom = ZOOM_STEPS[0];
                    self.zoom_target = ZOOM_STEPS[0];
                    self.clear_strips();
                    self.rebuild_layout();
                    self.repaint_all();
                }
                return;
            }
            match step_zoom(self.zoom_target, steps) {
                Some(next) => {
                    self.zoom_target = next;
                    self.start_zoom_timer();
                }
                None => {
                    self.view = ViewMode::Details;
                    self.zoom_animating = false;
                    unsafe { let _ = KillTimer(Some(self.hwnd), ZOOM_TIMER); }
                    self.clear_strips();
                    self.rebuild_layout();
                    self.clamp_scrolls(false);
                    self.repaint_all();
                }
            }
            return;
        }

        // Pure GPU-compositor spring scroll — ZERO CPU repaint per frame!
        let dy = -(delta as f32 / 120.0) * 116.0;
        if self.layout.sidebar.w > 0.0 && self.layout.sidebar.contains(client_x, client_y) {
            self.set_nav_scroll_y(self.nav_scroll_y + dy, true);
        } else {
            self.set_scroll_y(self.scroll_y + dy, true);
        }
    }

    fn go_back(&mut self) {
        if self.cur_tab().can_back() {
            let tab = self.cur_tab_mut();
            tab.hist_pos -= 1;
            let dir = tab.history[tab.hist_pos].clone();
            self.load_dir(dir, false);
        }
    }

    fn go_forward(&mut self) {
        if self.cur_tab().can_forward() {
            let tab = self.cur_tab_mut();
            tab.hist_pos += 1;
            let dir = tab.history[tab.hist_pos].clone();
            self.load_dir(dir, false);
        }
    }

    fn go_up(&mut self) {
        let dir = self.cur_dir();
        if is_this_pc(&dir) {
            return;
        }
        if let Some(parent) = dir.parent() {
            self.load_dir(parent.to_path_buf(), true);
        } else {
            self.load_dir(PathBuf::from(crate::THIS_PC), true);
        }
    }

    fn new_tab(&mut self, dir: PathBuf) {
        let mut tab = TabState::new(dir.clone());
        tab.reveal.set(0.0);
        tab.reveal.go(Instant::now(), 1.0, self.theme.motion.feedback());
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.load_dir(dir, false);
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() { return; }
        if self.tabs.len() > 1 && !self.theme.motion.reduced {
            self.tabs[idx].reveal.go(Instant::now(), 0.0, self.theme.motion.feedback());
            self.repaint_chrome();
        } else {
            self.remove_tab(idx);
        }
    }

    fn remove_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
            }
            return;
        }
        self.tabs.remove(idx);
        if idx != self.active_tab {
            if idx < self.active_tab { self.active_tab -= 1; }
            self.rebuild_layout();
            self.repaint_chrome();
            return;
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        let dir = self.cur_dir();
        self.load_dir(dir, false);
    }

    fn open_selected(&mut self) {
        let picked: Vec<FileEntry> = self.entries.iter().filter(|e| self.selected.contains(&e.path)).cloned().collect();
        if picked.len() == 1 && picked[0].is_dir {
            if self.options.new_window {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).args(["--files", "--new-window"]).arg(&picked[0].path).spawn();
                }
            } else { self.load_dir(picked[0].path.clone(), true); }
            return;
        }
        for e in picked {
            if e.is_dir {
                self.new_tab(e.path);
            } else {
                unsafe {
                    crate::actions::open_all(self.hwnd.0 as _, vec![(e.path, false)], false);
                }
            }
        }
    }

    fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected.iter().cloned().collect()
    }

    fn begin_rename(&mut self) {
        if self.selected.len() != 1 {
            return;
        }
        let p = self.selected.iter().next().unwrap().clone();
        if let Some(i) = self.entries.iter().position(|e| e.path == p) {
            if self.entries[i].is_drive {
                return;
            }
            self.rename_idx = Some(i);
            self.rename_text = self.entries[i].name.clone();
            self.rename_caret = self.rename_text.chars().count();
            self.repaint_list();
        }
    }

    fn commit_rename(&mut self) {
        let Some(idx) = self.rename_idx.take() else { return };
        let new_name = self.rename_text.trim().to_string();
        if let Some(entry) = self.entries.get(idx) {
            if !new_name.is_empty() && new_name != entry.name {
                if let Some(parent) = entry.path.parent() {
                    let target = parent.join(&new_name);
                    if fs::rename(&entry.path, &target).is_ok() {
                        self.selected.clear();
                        self.selected.insert(target);
                        self.reload();
                        return;
                    }
                }
            }
        }
        self.repaint_list();
    }

    fn run_menu_id(&mut self, id: u32, context_paths: &[PathBuf], anchor: (i32, i32)) {
        let dir = self.cur_dir();
        let here = match context_paths {
            [p] if p.is_dir() => p.clone(),
            _ => dir.clone(),
        };
        let h_sys = self.hwnd.0 as windows_sys::Win32::Foundation::HWND;
        match id {
            menus::ID_OPEN => {
                if context_paths.len() == 1 && context_paths[0].is_dir() {
                    if self.options.new_window {
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).args(["--files", "--new-window"]).arg(&context_paths[0]).spawn();
                        }
                    } else { self.load_dir(context_paths[0].clone(), true); }
                } else {
                    let list = context_paths.iter().map(|p| (p.clone(), p.is_dir())).collect();
                    unsafe { crate::actions::open_all(h_sys, list, false); }
                }
            }
            menus::ID_OPEN_TAB => {
                if let Some(p) = context_paths.first() {
                    self.new_tab(p.clone());
                }
            }
            menus::ID_OPEN_WITH => {
                if let Some(p) = context_paths.first() {
                    crate::openwith::open_with(h_sys, p);
                }
            }
            menus::ID_RUN_ADMIN | menus::ID_EDIT => {
                if let Some(p) = context_paths.first() {
                    let file: Vec<u16> = p.to_string_lossy().encode_utf16().chain([0]).collect();
                    let verb: Vec<u16> = (if id == menus::ID_RUN_ADMIN { "runas\0" } else { "edit\0" }).encode_utf16().collect();
                    unsafe {
                        let mut sei = windows_sys::Win32::UI::Shell::SHELLEXECUTEINFOW {
                            cbSize: size_of::<windows_sys::Win32::UI::Shell::SHELLEXECUTEINFOW>() as u32,
                            hwnd: h_sys,
                            lpVerb: verb.as_ptr(),
                            lpFile: file.as_ptr(),
                            nShow: 1,
                            ..std::mem::zeroed()
                        };
                        windows_sys::Win32::UI::Shell::ShellExecuteExW(&mut sei);
                    }
                }
            }
            menus::ID_OPEN_LOCATION => {
                if let Some(p) = context_paths.first() {
                    if let Some(tgt) = crate::menus::link_target(p) {
                        if let Some(parent) = tgt.parent() {
                            self.load_dir(parent.to_path_buf(), true);
                            self.selected.clear();
                            self.selected.insert(tgt);
                            self.repaint_all();
                        }
                    }
                }
            }
            menus::ID_CUT | menus::ID_COPY => {
                let paths = if context_paths.is_empty() { self.selected_paths() } else { context_paths.to_vec() };
                if !paths.is_empty() {
                    let is_cut = id == menus::ID_CUT;
                    if crate::sh::clip_set(h_sys, &paths, is_cut).is_ok() {
                        self.cut_paths = if is_cut { paths.into_iter().collect() } else { BTreeSet::new() };
                        self.repaint_list();
                    }
                }
            }
            menus::ID_PASTE => {
                let target = if context_paths.len() == 1 && context_paths[0].is_dir() { context_paths[0].clone() } else { dir };
                crate::actions::paste_here(h_sys, &target);
                self.cut_paths.clear();
                self.reload();
            }
            menus::ID_COPY_PATH => {
                let paths = if context_paths.is_empty() { vec![dir] } else { context_paths.to_vec() };
                let text = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\r\n");
                let _ = crate::sh::clip_text(h_sys, &text);
            }
            menus::ID_SHORTCUT => {
                if !context_paths.is_empty() {
                    let _ = crate::actions::make_shortcuts(h_sys, context_paths, &dir);
                    self.reload();
                }
            }
            menus::ID_SEND_DESKTOP => {
                if let Some(desk) = crate::sh::desktop_dirs().into_iter().next() {
                    let _ = crate::actions::make_shortcuts(h_sys, context_paths, &desk);
                }
            }
            menus::ID_RENAME => self.begin_rename(),
            menus::ID_DELETE | menus::ID_DELETE_PERM => {
                let paths = if context_paths.is_empty() { self.selected_paths() } else { context_paths.to_vec() };
                if !paths.is_empty() {
                    if id == menus::ID_DELETE_PERM {
                        crate::jobs::delete(h_sys as isize, paths);
                    } else {
                        crate::delete_in_background(h_sys, &paths);
                    }
                    self.reload();
                }
            }
            menus::ID_TERM_PS => crate::menus::open_ps(h_sys, &here),
            menus::ID_TERM_PS_ADMIN => crate::menus::open_admin(h_sys, &here, true),
            menus::ID_TERM_CMD => crate::menus::open_cmd(&here),
            menus::ID_TERM_CMD_ADMIN => crate::menus::open_admin(h_sys, &here, false),
            menus::ID_TERM_WT => crate::menus::open_term(h_sys, &here),
            menus::ID_TERM_SMOOTH => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--terminal").current_dir(&here).spawn();
                }
            }
            menus::ID_APP_VSCODE => if let Some(e) = menus::find_editor("vscode") { spawn_editor(e, &here); },
            menus::ID_APP_CURSOR => if let Some(e) = menus::find_editor("cursor") { spawn_editor(e, &here); },
            menus::ID_APP_WINDSURF => if let Some(e) = menus::find_editor("windsurf") { spawn_editor(e, &here); },
            menus::ID_APP_ZED => if let Some(e) = menus::find_editor("zed") { spawn_editor(e, &here); },
            menus::ID_APP_CHOOSE => {
                if let Some(exe) = unsafe { crate::openwith::pick_program(h_sys) } {
                    spawn_editor(exe, &here);
                }
            }
            menus::ID_APP_EXPLORER => { let _ = std::process::Command::new("explorer.exe").arg(&here).spawn(); }
            menus::ID_ZIP => {
                if !context_paths.is_empty() {
                    let base = context_paths[0].file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let dest = crate::jobs::free_name(&dir, &format!("{base}.zip"), false);
                    crate::jobs::zip(h_sys as isize, context_paths.to_vec(), dest);
                }
            }
            menus::ID_EXTRACT => {
                let items = context_paths.iter().map(|p| (p.clone(), dir.clone())).collect();
                let _ = crate::jobs::extract(h_sys as isize, items);
            }
            menus::ID_PIN => {
                if let Some(p) = context_paths.first() {
                    let _ = crate::ui::save_pin(p, crate::pins::Action::Pin);
                    self.nav_items = build_nav_items(self.folded_sections);
                    self.repaint_nav();
                }
            }
            menus::ID_UNPIN => {
                if let Some(p) = context_paths.first() {
                    let _ = crate::ui::save_pin(p, crate::pins::Action::Unpin);
                    self.nav_items = build_nav_items(self.folded_sections);
                    self.repaint_nav();
                }
            }
            menus::ID_CALC_SIZE => {
                if let Some(p) = context_paths.first() {
                    if let Some(name) = p.file_name().map(|n| n.to_string_lossy().into_owned()) {
                        let mtime = self.entries.iter().find(|e| &e.path == p).map(|e| e.modified).unwrap_or(0);
                        crate::folder_sizes(h_sys, dir, vec![(name, mtime)], None);
                    }
                }
            }
            menus::ID_CHECKSUM => {
                if let Some(p) = context_paths.first() {
                    crate::checksum::start(p.clone());
                }
            }
            menus::ID_PROPERTIES => {
                let paths = if context_paths.is_empty() { vec![dir] } else { context_paths.to_vec() };
                crate::actions::properties_many(h_sys, &paths);
            }
            menus::ID_MORE_SHELL => {
                let pt = windows_sys::Win32::Foundation::POINT { x: anchor.0, y: anchor.1 };
                let paths = if context_paths.is_empty() { vec![dir] } else { context_paths.to_vec() };
                let _ = crate::sh::show(h_sys, &paths, &[], Some(pt), true);
                self.reload();
            }
            menus::ID_REFRESH => self.reload(),
            menus::ID_NEW_FOLDER => {
                let dest = crate::jobs::free_name(&dir, "New folder", true);
                if fs::create_dir(&dest).is_ok() {
                    self.reload();
                    self.selected.clear();
                    self.selected.insert(dest);
                    self.begin_rename();
                }
            }
            menus::ID_NEW_TEXT => {
                let dest = crate::jobs::free_name(&dir, "New Text Document.txt", false);
                if fs::write(&dest, "").is_ok() {
                    self.reload();
                    self.selected.clear();
                    self.selected.insert(dest);
                    self.begin_rename();
                }
            }
            menus::ID_NEW_PS1 => {
                let dest = crate::jobs::free_name(&dir, "script.ps1", false);
                if fs::write(&dest, "").is_ok() {
                    self.reload();
                    self.selected.clear();
                    self.selected.insert(dest);
                    self.begin_rename();
                }
            }
            menus::ID_VIEW_DETAILS => {
                self.view = ViewMode::Details;
                self.clear_strips();
                self.rebuild_layout();
                self.repaint_all();
            }
            menus::ID_VIEW_LIST => {
                self.view = ViewMode::List;
                self.clear_strips();
                self.rebuild_layout();
                self.repaint_all();
            }
            menus::ID_VIEW_SMALL => self.set_icon_zoom(ZOOM_STEPS[0]),
            menus::ID_VIEW_MEDIUM => self.set_icon_zoom(ZOOM_STEPS[3]),
            menus::ID_VIEW_LARGE => self.set_icon_zoom(ZOOM_STEPS[5]),
            menus::ID_VIEW_XLARGE => self.set_icon_zoom(ZOOM_STEPS[7]),
            menus::ID_DEFAULT_ICONS => {
                self.default_icons = !self.default_icons;
                self.repaint_all();
            }
            menus::ID_COMPACT => {
                self.compact = !self.compact;
                self.clear_strips();
                self.clamp_scrolls(false);
                self.repaint_list();
            }
            menus::ID_SHOW_DETAILS => {
                self.show_details = !self.show_details;
                self.rebuild_layout();
                self.repaint_all();
            }
            menus::ID_HIDDEN => {
                self.show_hidden = !self.show_hidden;
                self.reload();
            }
            menus::ID_SYSTEM => {
                self.show_system = !self.show_system;
                self.reload();
            }
            menus::ID_SORT_NAME => self.set_sort(SortCol::Name),
            menus::ID_SORT_DATE => self.set_sort(SortCol::Modified),
            menus::ID_SORT_TYPE => self.set_sort(SortCol::Type),
            menus::ID_SORT_SIZE => self.set_sort(SortCol::Size),
            menus::ID_SORT_ASC => {
                self.sort_asc = true;
                sort_entries(&mut self.all_entries, self.sort_col, self.sort_asc);
                self.apply_filter();
                self.repaint_all();
            }
            menus::ID_SORT_DESC => {
                self.sort_asc = false;
                sort_entries(&mut self.all_entries, self.sort_col, self.sort_asc);
                self.apply_filter();
                self.repaint_all();
            }
            menus::ID_FULL_PATH | menus::ID_EXTENSIONS | menus::ID_NEW_WINDOW => {
                match id {
                    menus::ID_FULL_PATH => self.options.full_path = !self.options.full_path,
                    menus::ID_EXTENSIONS => self.options.extensions = !self.options.extensions,
                    _ => self.options.new_window = !self.options.new_window,
                }
                self.options.save();
                self.update_window_title();
                self.repaint_list();
            }
            menus::ID_SELECT_ALL => {
                self.selected = self.entries.iter().map(|e| e.path.clone()).collect();
                self.repaint_chrome();
                self.repaint_list();
            }

            _ => {}
        }
    }

    fn set_icon_zoom(&mut self, size: f32) {
        self.view = ViewMode::Icons;
        self.zoom_target = size;
        self.clear_strips();
        self.rebuild_layout();
        self.repaint_chrome();
        self.start_zoom_timer();
    }

    fn set_sort(&mut self, col: SortCol) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = true;
        }
        sort_entries(&mut self.all_entries, self.sort_col, self.sort_asc);
        self.apply_filter();
        self.repaint_chrome();
        self.repaint_list();
    }

    fn button_screen_rect(&self, r: smooth_shapes::Rect) -> (i32, i32, i32, i32) {
        let mut pt = POINT::default();
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut pt);
        }
        (
            pt.x + (r.x * self.scale).round() as i32,
            pt.y + (r.y * self.scale).round() as i32,
            pt.x + (r.right() * self.scale).round() as i32,
            pt.y + (r.bottom() * self.scale).round() as i32,
        )
    }

    fn show_context_menu(&mut self, screen_pt: (i32, i32), hit: Hit) {
        let owner = self.hwnd.0 as isize;
        match hit {
            Hit::Item(i) => {
                let Some(entry) = self.entries.get(i).cloned() else { return };
                if !self.selected.contains(&entry.path) {
                    self.selected.clear();
                    self.selected.insert(entry.path.clone());
                    self.last_selected = Some(i);
                    self.repaint_chrome();
                    self.repaint_list();
                }
                let paths = self.selected_paths();
                let single = paths.len() == 1;
                let single_dir = single && entry.is_dir;
                let single_file = single && !entry.is_dir;
                let ext = entry.path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                let is_exe = single_file && matches!(ext.as_str(), "exe" | "bat" | "cmd" | "msi");
                let is_link = single_file && matches!(ext.as_str(), "lnk" | "url");
                let is_archive = paths.iter().all(|p| p.is_file() && crate::jobs::is_archive(p));
                let is_pinned = single_dir && self.nav_items.iter().any(|n| n.pinned && n.path == entry.path);
                let items = menus::item_menu(single_dir, single_file, is_exe, is_archive, is_link, is_pinned, true);
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), screen_pt, None, items) {
                    self.run_menu_id(id, &paths, screen_pt);
                }
            }
            Hit::NavItem(i) => {
                let Some(nav) = self.nav_items.get(i).cloned() else { return };
                if nav.is_header {
                    return;
                }
                let items = menus::nav_menu(nav.path.is_absolute(), nav.pinned);
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), screen_pt, None, items) {
                    self.run_menu_id(id, &[nav.path], screen_pt);
                }
            }
            _ => {
                let items = menus::bg_menu(self.view, self.zoom_target, self.compact, self.default_icons, self.show_hidden, self.show_system, self.show_details, self.sort_col, self.sort_asc, true);
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), screen_pt, None, items) {
                    self.run_menu_id(id, &[], screen_pt);
                }
            }
        }
    }

    fn handle_click(&mut self, hit: Hit, x: f32, y: f32) {
        if self.rename_idx.is_some() && !matches!(hit, Hit::Item(i) if Some(i) == self.rename_idx) {
            self.commit_rename();
        }
        if self.address_editing && !matches!(hit, Hit::AddressBar) {
            self.address_editing = false;
        }
        let owner = self.hwnd.0 as isize;
        match hit {
            // PostMessageW avoids synchronous WM_SIZE re-entrancy while APP is borrowed!
            Hit::CaptionMin => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            },
            Hit::CaptionMax => unsafe {
                let cmd = if self.maximized { SC_RESTORE } else { SC_MAXIMIZE };
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
            },
            Hit::CaptionClose => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
            },
            Hit::Tab(i) => {
                if i < self.tabs.len() && i != self.active_tab {
                    self.active_tab = i;
                    let dir = self.cur_dir();
                    self.load_dir(dir, false);
                }
            }
            Hit::TabClose(i) => self.close_tab(i),
            Hit::NewTab => self.new_tab(self.cur_dir()),
            Hit::Back => self.go_back(),
            Hit::Forward => self.go_forward(),
            Hit::Up => self.go_up(),
            Hit::Refresh => self.reload(),
            Hit::NewBtn => {
                let ex = self.button_screen_rect(self.layout.new_btn);
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), (ex.0, ex.3), Some(ex), menus::new_submenu()) {
                    self.run_menu_id(id, &[], (ex.0, ex.3));
                }
            }
            Hit::CmdCut => self.run_menu_id(menus::ID_CUT, &[], (0, 0)),
            Hit::CmdCopy => self.run_menu_id(menus::ID_COPY, &[], (0, 0)),
            Hit::CmdPaste => self.run_menu_id(menus::ID_PASTE, &[], (0, 0)),
            Hit::CmdRename => self.run_menu_id(menus::ID_RENAME, &[], (0, 0)),
            Hit::CmdDelete => self.run_menu_id(menus::ID_DELETE, &[], (0, 0)),
            Hit::CmdTerminal => {
                let ex = self.button_screen_rect(self.layout.toolbar_terminal_rect());
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), (ex.0, ex.3), Some(ex), menus::terminal_submenu()) {
                    self.run_menu_id(id, &[], (ex.0, ex.3));
                }
            }
            Hit::SearchBtn => {
                self.address_editing = true;
                self.address_text = self.search_query.clone();
                self.address_caret = self.address_text.chars().count();
                self.repaint_chrome();
            }
            Hit::ViewBtn => {
                let ex = self.button_screen_rect(self.layout.view_btn);
                let items = menus::view_submenu(self.view, self.zoom_target, self.compact, self.default_icons, self.show_hidden, self.show_system, self.show_details);
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), (ex.0, ex.3), Some(ex), items) {
                    self.run_menu_id(id, &[], (ex.0, ex.3));
                }
            }
            Hit::DetailsBtn => {
                self.show_details = !self.show_details;
                self.rebuild_layout();
                self.repaint_all();
            }
            Hit::MoreBtn => {
                let ex = self.button_screen_rect(self.layout.more_btn);
                let items = menus::more_menu(self.view, self.zoom_target, self.compact, self.default_icons, self.show_hidden, self.show_system, self.show_details, self.sort_col, self.sort_asc, self.options);
                if let Some(id) = menus::show(&self.gfx, owner, &self.theme, self.walls.screens(), (ex.0, ex.3), Some(ex), items) {
                    self.run_menu_id(id, &[], (ex.0, ex.3));
                }
            }
            Hit::Crumb(i) => {
                if let Some((_, p, _)) = self.layout.crumbs.get(i).cloned() {
                    self.load_dir(p, true);
                }
            }
            Hit::AddressBar => {
                self.address_editing = true;
                let dir = self.cur_dir();
                self.address_text = if is_this_pc(&dir) { String::new() } else { dir.to_string_lossy().into_owned() };
                self.address_caret = self.address_text.chars().count();
                self.repaint_chrome();
            }
            Hit::NavItem(i) => {
                if let Some(nav) = self.nav_items.get(i).cloned() {
                    if nav.is_header {
                        if let Some(sec) = nav.section {
                            self.folded_sections ^= 1 << sec as u8;
                            self.nav_items = build_nav_items(self.folded_sections);
                            self.clamp_scrolls(false);
                            self.repaint_nav();
                        }
                    } else if crate::is_bin(&nav.path) {
                        if let Ok(exe) = std::env::current_exe() {
                            winrust_common::launch::executable_args(&exe, &["--files", "--bin"]);
                        }
                    } else {
                        self.load_dir(nav.path, true);
                    }
                }
            }
            Hit::HeaderCol(col) => self.set_sort(col),
            Hit::DetailsProps => {
                let paths = self.selected_paths();
                if !paths.is_empty() {
                    crate::actions::properties_many(self.hwnd.0 as _, &paths);
                }
            }
            Hit::Item(i) => {
                let Some(entry) = self.entries.get(i).cloned() else { return };
                let ctrl = key_down(VK_CONTROL.0);
                let shift = key_down(VK_SHIFT.0);
                let is_dbl = self.last_click.as_ref().is_some_and(|(t, h)| *h == Hit::Item(i) && t.elapsed() < Duration::from_millis(450));
                self.last_click = Some((Instant::now(), Hit::Item(i)));

                if is_dbl && !ctrl && !shift {
                    self.selected.clear();
                    self.selected.insert(entry.path.clone());
                    self.open_selected();
                    return;
                }
                if shift {
                    if let Some(anchor) = self.last_selected {
                        let (lo, hi) = (anchor.min(i), anchor.max(i));
                        self.selected.clear();
                        for e in &self.entries[lo..=hi.min(self.entries.len().saturating_sub(1))] {
                            self.selected.insert(e.path.clone());
                        }
                    }
                } else if ctrl {
                    if !self.selected.remove(&entry.path) {
                        self.selected.insert(entry.path);
                    }
                    self.last_selected = Some(i);
                } else {
                    self.selected.clear();
                    self.selected.insert(entry.path);
                    self.last_selected = Some(i);
                }
                self.repaint_chrome();
                self.repaint_list();
            }
            Hit::NavSplitter | Hit::DetailsSplitter => {
                self.drag_split = Some(hit);
                unsafe { SetCapture(self.hwnd); }
            }
            Hit::None => {
                if self.layout.content_rect.contains(x, y) {
                    if !key_down(VK_CONTROL.0) {
                        self.selected.clear();
                    }
                    self.marquee_start = Some((x, y));
                    self.marquee_cur = Some((x, y));
                    unsafe { SetCapture(self.hwnd); }
                    self.repaint_chrome();
                    self.repaint_list();
                }
            }
        }
    }

    fn update_query(&mut self) {
        self.selected.clear();
        self.last_selected = None;
        self.apply_filter();
        self.scroll_y = 0.0;
        self.repaint_chrome();
        self.repaint_list();
    }

    fn handle_key(&mut self, vk: u16, is_repeat: bool) {
        let ctrl = key_down(VK_CONTROL.0);
        let shift = key_down(VK_SHIFT.0);
        let alt = key_down(VK_MENU.0);

        if self.rename_idx.is_some() {
            match vk {
                x if x == VK_ESCAPE.0 => { self.rename_idx = None; self.repaint_list(); }
                x if x == VK_RETURN.0 => self.commit_rename(),
                x if x == VK_BACK.0 && self.rename_caret > 0 => {
                    let mut chars: Vec<char> = self.rename_text.chars().collect();
                    chars.remove(self.rename_caret - 1);
                    self.rename_text = chars.into_iter().collect();
                    self.rename_caret -= 1;
                    self.repaint_list();
                }
                x if x == VK_LEFT.0 => { self.rename_caret = self.rename_caret.saturating_sub(1); self.repaint_list(); }
                x if x == VK_RIGHT.0 => { self.rename_caret = (self.rename_caret + 1).min(self.rename_text.chars().count()); self.repaint_list(); }
                _ => {}
            }
            return;
        }

        if self.address_editing {
            match vk {
                x if x == VK_ESCAPE.0 => {
                    self.address_editing = false;
                    self.search_query.clear();
                    self.apply_filter();
                    self.repaint_all();
                }
                x if x == VK_RETURN.0 => {
                    let typed = self.address_text.trim().to_string();
                    self.address_editing = false;
                    let path = PathBuf::from(&typed);
                    if !typed.is_empty() && path.is_absolute() && path.is_dir() {
                        self.load_dir(path, true);
                    } else if typed.is_empty() {
                        self.search_query.clear();
                        self.apply_filter();
                        self.repaint_all();
                    } else {
                        self.search_query = typed;
                        self.apply_filter();
                        self.repaint_all();
                    }
                }
                x if x == VK_BACK.0 && self.address_caret > 0 => {
                    let mut chars: Vec<char> = self.address_text.chars().collect();
                    chars.remove(self.address_caret - 1);
                    self.address_text = chars.into_iter().collect();
                    self.address_caret -= 1;
                    self.repaint_chrome();
                }
                x if x == VK_LEFT.0 => { self.address_caret = self.address_caret.saturating_sub(1); self.repaint_chrome(); }
                x if x == VK_RIGHT.0 => { self.address_caret = (self.address_caret + 1).min(self.address_text.chars().count()); self.repaint_chrome(); }
                _ => {}
            }
            return;
        }

        if self.is_searching && !ctrl && !alt {
            if vk == VK_BACK.0 || vk == VK_ESCAPE.0 {
                if vk == VK_BACK.0 { self.search_query.pop(); } else { self.search_query.clear(); }
                return self.update_query();
            }
            if vk == VK_SPACE.0 { return; } // WM_CHAR inserts the space
        }
        if alt && vk == VK_LEFT.0 { return self.go_back(); }
        if alt && vk == VK_RIGHT.0 { return self.go_forward(); }
        if alt && vk == VK_UP.0 { return self.go_up(); }
        if alt && vk == VK_RETURN.0 {
            let paths = if self.selected.is_empty() { vec![self.cur_dir()] } else { self.selected_paths() };
            crate::actions::properties_many(self.hwnd.0 as _, &paths);
            return;
        }
        if ctrl {
            match vk as u8 {
                b'A' => { self.selected = self.entries.iter().map(|e| e.path.clone()).collect(); self.repaint_chrome(); self.repaint_list(); }
                b'C' => self.run_menu_id(menus::ID_COPY, &[], (0, 0)),
                b'X' => self.run_menu_id(menus::ID_CUT, &[], (0, 0)),
                b'V' => self.run_menu_id(menus::ID_PASTE, &[], (0, 0)),
                b'T' => self.new_tab(self.cur_dir()),
                b'W' => self.close_tab(self.active_tab),
                b'L' | b'F' => {
                    self.address_editing = true;
                    self.address_text = if vk as u8 == b'L' { self.cur_dir().to_string_lossy().into_owned() } else { self.search_query.clone() };
                    self.address_caret = self.address_text.chars().count();
                    self.repaint_chrome();
                }
                b'N' => self.run_menu_id(menus::ID_NEW_FOLDER, &[], (0, 0)),
                b'H' => { self.show_hidden = !self.show_hidden; self.reload(); }
                b'M' => {
                    self.view = if self.view == ViewMode::Icons { ViewMode::Details } else { ViewMode::Icons };
                    self.clear_strips();
                    self.rebuild_layout();
                    self.repaint_all();
                }
                x if x as u16 == VK_TAB.0 && self.tabs.len() > 1 => {
                    self.active_tab = (self.active_tab + if shift { self.tabs.len() - 1 } else { 1 }) % self.tabs.len();
                    let dir = self.cur_dir();
                    self.load_dir(dir, false);
                }
                _ => {}
            }
            return;
        }

        match vk {
            x if x == VK_RETURN.0 => self.open_selected(),
            x if x == VK_BACK.0 => self.go_up(),
            x if x == VK_F2.0 => self.begin_rename(),
            x if x == VK_F4.0 => {
                self.address_editing = true;
                self.address_text = self.cur_dir().to_string_lossy().into_owned();
                self.address_caret = self.address_text.chars().count();
                self.repaint_chrome();
            }
            x if x == VK_F5.0 => self.reload(),
            x if x == VK_DELETE.0 => self.run_menu_id(if shift { menus::ID_DELETE_PERM } else { menus::ID_DELETE }, &[], (0, 0)),
            x if x == VK_ESCAPE.0 => {
                if crate::look::open() {
                    crate::look::close();
                } else if !self.selected.is_empty() {
                    self.selected.clear();
                    self.repaint_chrome();
                    self.repaint_list();
                }
            }
            x if x == VK_SPACE.0 && !is_repeat => {
                if let Some(p) = self.selected.iter().next().cloned() {
                    crate::look::show(self.hwnd.0 as _, &p);
                }
            }
            x if x == VK_DOWN.0 || x == VK_UP.0 || x == VK_HOME.0 || x == VK_END.0 => {
                if self.entries.is_empty() {
                    return;
                }
                let idx = if vk == VK_HOME.0 {
                    0
                } else if vk == VK_END.0 {
                    self.entries.len() - 1
                } else {
                    let cur = self.last_selected.unwrap_or(0) as i32;
                    let step = if vk == VK_DOWN.0 { 1 } else { -1 };
                    (cur + step).clamp(0, self.entries.len() as i32 - 1) as usize
                };
                self.select_index(idx);
            }
            x if x == VK_PRIOR.0 || x == VK_NEXT.0 => {
                let page = (self.layout.content_rect.h * 0.85).max(120.0);
                let dy = if vk == VK_NEXT.0 { page } else { -page };
                self.set_scroll_y(self.scroll_y + dy, true);
            }
            _ => {}
        }
    }

    fn select_index(&mut self, idx: usize) {
        self.last_selected = Some(idx);
        self.selected.clear();
        let next_p = self.entries[idx].path.clone();
        self.selected.insert(next_p.clone());
        let area = self.layout.content_rect;
        let ir = model::item_rect_in_content(idx, area.w, area.h, self.view, self.zoom, self.compact, is_this_pc(&self.cur_dir()), self.entries.len());
        if ir.y < self.scroll_y {
            self.set_scroll_y(ir.y - 6.0, true);
        } else if ir.bottom() > self.scroll_y + area.h {
            self.set_scroll_y(ir.bottom() - area.h + 6.0, true);
        }
        self.repaint_chrome();
        self.repaint_list();
        if crate::look::open() {
            crate::look::close();
            crate::look::release();
            crate::look::show(self.hwnd.0 as _, &next_p);
        }
    }

    fn handle_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        if self.rename_idx.is_some() {
            if !matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                let mut chars: Vec<char> = self.rename_text.chars().collect();
                chars.insert(self.rename_caret, ch);
                self.rename_text = chars.into_iter().collect();
                self.rename_caret += 1;
                self.repaint_list();
            }
            return;
        }
        if self.address_editing {
            let mut chars: Vec<char> = self.address_text.chars().collect();
            chars.insert(self.address_caret, ch);
            self.address_text = chars.into_iter().collect();
            self.address_caret += 1;
            self.repaint_chrome();
            return;
        }
        if (key_down(VK_CONTROL.0) && !key_down(VK_MENU.0)) || crate::look::open() { return; }
        if self.is_searching || crate::finding::typing_filters() {
            if ch == ' ' && self.search_query.is_empty() { return; }
            self.search_query.push(ch);
            self.update_query();
        } else if ch != ' ' {
            let now = Instant::now();
            if self.last_jump.is_none_or(|t| now.duration_since(t) > Duration::from_secs(1)) {
                self.jump.clear();
            }
            self.last_jump = Some(now);
            self.jump.extend(ch.to_lowercase());
            if let Some(idx) = self.entries.iter().position(|e| e.name.to_lowercase().starts_with(&self.jump)) {
                self.select_index(idx);
            }
        }
    }
}

trait LayoutToolbarExt {
    fn toolbar_terminal_rect(&self) -> smooth_shapes::Rect;
}
impl LayoutToolbarExt for Layout {
    fn toolbar_terminal_rect(&self) -> smooth_shapes::Rect {
        self.cmds
            .iter()
            .find(|(h, ..)| *h == Hit::CmdTerminal)
            .map(|(_, _, r, _)| *r)
            .unwrap_or(self.more_btn)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let style_msg = STYLE_MSG.get();
    if style_msg != 0 && msg == style_msg {
        with_app(|a| a.apply_theme(true));
        return LRESULT(0);
    }
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETMINMAXINFO => {
            let info = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
            let dpi = unsafe { GetDpiForWindow(hwnd).max(96) } as i32;
            info.ptMinTrackSize.x = 400 * dpi / 96;
            info.ptMinTrackSize.y = 280 * dpi / 96;
            LRESULT(0)
        }
        WM_NCCALCSIZE if wp.0 != 0 => {
            let params = unsafe { &mut *(lp.0 as *mut NCCALCSIZE_PARAMS) };
            let client = params.rgrc[0];
            let top = client.top;
            let res = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            let maximized = unsafe { IsZoomed(hwnd).as_bool() };
            let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
            let edge = unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
            if maximized {
                params.rgrc[0].top = top + edge;
            } else {
                // The compositor owns the entire restored frame, including the resize edges.
                params.rgrc[0] = client;
            }
            let _ = res;
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let def = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            if def.0 != HTCLIENT as isize {
                return def;
            }
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
            let scale = unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 };
            let (x, y) = (pt.x as f32 / scale, pt.y as f32 / scale);
            let maximized = unsafe { IsZoomed(hwnd).as_bool() };
            let hit = with_app(|a| a.current_hit(x, y)).unwrap_or(Hit::None);
            let border = if maximized { 0.0 } else { 5.0 };
            let (w, h) = with_app(|a| a.size_dip).unwrap_or((800.0, 600.0));
            if !maximized {
                if y < border && x < border { return LRESULT(HTTOPLEFT as isize); }
                if y < border && x > w - border { return LRESULT(HTTOPRIGHT as isize); }
                if y < border && !matches!(hit, Hit::CaptionMin | Hit::CaptionMax | Hit::CaptionClose) { return LRESULT(HTTOP as isize); }
                if y > h - border && x < border { return LRESULT(HTBOTTOMLEFT as isize); }
                if y > h - border && x > w - border { return LRESULT(HTBOTTOMRIGHT as isize); }
                if y > h - border { return LRESULT(HTBOTTOM as isize); }
                if x < border { return LRESULT(HTLEFT as isize); }
                if x > w - border { return LRESULT(HTRIGHT as isize); }
            }
            if y < model::CAPTION_H {
                return match hit {
                    Hit::CaptionMin => LRESULT(HTMINBUTTON as isize),
                    Hit::CaptionMax => LRESULT(HTMAXBUTTON as isize),
                    Hit::CaptionClose => LRESULT(HTCLOSE as isize),
                    _ => LRESULT(HTCAPTION as isize),
                };
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCLBUTTONDOWN if matches!(wp.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) => LRESULT(0),
        WM_NCLBUTTONUP if matches!(wp.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) => {
            let cmd = match wp.0 as u32 {
                HTMINBUTTON => SC_MINIMIZE,
                HTMAXBUTTON => if unsafe { IsZoomed(hwnd).as_bool() } { SC_RESTORE } else { SC_MAXIMIZE },
                _ => SC_CLOSE,
            };
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_NCMOUSEMOVE => {
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
            with_app(|a| {
                let next = a.current_hit(pt.x as f32 / a.scale, pt.y as f32 / a.scale);
                if a.hot != next {
                    a.hot = next;
                    a.repaint_chrome();
                }
            });
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_NCMOUSELEAVE | crate::ui::WM_MOUSELEAVE => {
            with_app(|a| {
                if a.hot != Hit::None {
                    let prev = std::mem::replace(&mut a.hot, Hit::None);
                    match prev {
                        Hit::Item(_) => a.repaint_list(),
                        Hit::NavItem(_) => a.repaint_nav(),
                        _ => a.repaint_chrome(),
                    }
                }
            });
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lp.0 & 0xFFFF) as i32;
            let h = ((lp.0 >> 16) & 0xFFFF) as i32;
            let maximized = wp.0 as u32 == SIZE_MAXIMIZED;
            with_app(|a| {
                a.maximized = maximized;
                a.resize(w, h);
            });
            LRESULT(0)
        }
        WM_MOVE | WM_WINDOWPOSCHANGED => {
            with_app(|a| a.sync_wallpaper_offset());
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xFFFF) as u32;
            let r = unsafe { &*(lp.0 as *const RECT) };
            with_app(|a| {
                a.scale = dpi.max(96) as f32 / 96.0;
                a.apply_theme(false);
            });
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let focused = (wp.0 & 0xFFFF) != WA_INACTIVE as usize;
            with_app(|a| {
                a.focused = focused;
                a.repaint_chrome();
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mx = (lp.0 & 0xFFFF) as i16 as i32;
            let my = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            with_app(|a| {
                let (x, y) = (mx as f32 / a.scale, my as f32 / a.scale);
                if let Some(split) = a.drag_split.clone() {
                    match split {
                        Hit::NavSplitter => a.nav_w = x.clamp(NAV_MIN_W, NAV_MAX_W),
                        Hit::DetailsSplitter => a.details_w = (a.size_dip.0 - x).clamp(DETAILS_MIN_W, DETAILS_MAX_W),
                        _ => {}
                    }
                    a.clear_strips();
                    a.rebuild_layout();
                    a.repaint_all();
                    return;
                }
                if a.marquee_start.is_some() {
                    a.marquee_cur = Some((x, y));
                    if let Some(mr) = a.marquee_rect() {
                        let area = a.layout.content_rect;
                        let is_pc = is_this_pc(&a.cur_dir());
                        let count = a.entries.len();
                        a.selected.clear();
                        for (i, e) in a.entries.iter().enumerate() {
                            let ir = model::item_rect_in_content(i, area.w, area.h, a.view, a.zoom, a.compact, is_pc, count);
                            let sr = rect(area.x + ir.x, area.y + ir.y - a.scroll_y, ir.w, ir.h);
                            if sr.x < mr.right() && sr.right() > mr.x && sr.y < mr.bottom() && sr.bottom() > mr.y {
                                a.selected.insert(e.path.clone());
                            }
                        }
                    }
                    a.repaint_chrome();
                    a.repaint_list();
                    return;
                }
                let next = a.current_hit(x, y);
                if a.hot != next {
                    let prev = std::mem::replace(&mut a.hot, next.clone());
                    let is_list = |h: &Hit| matches!(h, Hit::Item(_));
                    let is_nav = |h: &Hit| matches!(h, Hit::NavItem(_));
                    if is_list(&prev) || is_list(&next) { a.repaint_list(); }
                    if is_nav(&prev) || is_nav(&next) { a.repaint_nav(); }
                    if (!is_list(&prev) && !is_nav(&prev)) || (!is_list(&next) && !is_nav(&next)) { a.repaint_chrome(); }
                }
                unsafe {
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let split = with_app(|a| matches!(a.hot, Hit::NavSplitter | Hit::DetailsSplitter) || a.drag_split.is_some()).unwrap_or(false);
            if split {
                unsafe { let _ = SetCursor(LoadCursorW(None, IDC_SIZEWE).ok()); }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_LBUTTONDOWN => {
            let mx = (lp.0 & 0xFFFF) as i16 as i32;
            let my = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            with_app(|a| {
                let (x, y) = (mx as f32 / a.scale, my as f32 / a.scale);
                let hit = a.current_hit(x, y);
                if matches!(hit, Hit::Tab(_)) { unsafe { let _ = SetCapture(hwnd); } }
                a.pressed = hit.clone();
                a.handle_click(hit, x, y);
                if matches!(a.pressed, Hit::Tab(_)) { a.repaint_chrome(); }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                if let Hit::Tab(from) = a.pressed {
                    a.pressed = Hit::None;
                    a.repaint_chrome();
                    unsafe { let _ = ReleaseCapture(); }
                    let x = (lp.0 as i16) as f32 / a.scale;
                    let y = ((lp.0 >> 16) as i16) as f32 / a.scale;
                    if from < a.tabs.len() && a.tabs.len() > 1 {
                        if !(0.0..a.size_dip.0).contains(&x) || !(-8.0..model::CAPTION_H + model::TAB_BAR_H + 24.0).contains(&y) {
                            if std::env::current_exe().is_ok_and(|exe| std::process::Command::new(exe)
                                .args(["--files", "--new-window"]).arg(&a.tabs[from].dir).spawn().is_ok()) {
                                a.remove_tab(from);
                            }
                        } else if let Some(slot) = a.layout.tabs.iter().position(|r| x >= r.x && x < r.right()) {
                            let to = a.layout.first_tab + slot;
                            if from != to {
                                let tab = a.tabs.remove(from);
                                a.tabs.insert(to, tab);
                                a.active_tab = to;
                                a.rebuild_layout();
                                a.repaint_chrome();
                            }
                        }
                    }
                    return;
                }
                if a.drag_split.take().is_some() || a.marquee_start.take().is_some() {
                    a.marquee_cur = None;
                    unsafe { let _ = ReleaseCapture(); }
                    a.repaint_chrome();
                    a.repaint_list();
                }
                if a.pressed != Hit::None {
                    a.pressed = Hit::None;
                    a.repaint_chrome();
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let mx = (lp.0 & 0xFFFF) as i16 as i32;
            let my = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            with_app(|a| {
                match a.current_hit(mx as f32 / a.scale, my as f32 / a.scale) {
                    Hit::Item(i) => if let Some(e) = a.entries.get(i).filter(|e| e.is_dir).cloned() { a.new_tab(e.path); },
                    Hit::NavItem(i) => if let Some(n) = a.nav_items.get(i).filter(|n| !n.is_header && n.path.is_absolute()).cloned() { a.new_tab(n.path); },
                    Hit::Tab(i) => a.close_tab(i),
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mx = (lp.0 & 0xFFFF) as i16 as i32;
            let my = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut sp = POINT { x: mx, y: my };
            unsafe { let _ = ClientToScreen(hwnd, &mut sp); }
            with_app(|a| {
                let hit = a.current_hit(mx as f32 / a.scale, my as f32 / a.scale);
                a.show_context_menu((sp.x, sp.y), hit);
            });
            LRESULT(0)
        }
        WM_XBUTTONDOWN => {
            let btn = (wp.0 >> 16) & 0xFFFF;
            with_app(|a| if btn == 1 { a.go_back(); } else if btn == 2 { a.go_forward(); });
            LRESULT(1)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let ctrl = (wp.0 & 0xFFFF) & 0x0008 != 0;
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
            with_app(|a| a.handle_wheel(delta, ctrl, pt.x as f32 / a.scale, pt.y as f32 / a.scale));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let is_repeat = (lp.0 & 0x4000_0000) != 0;
            with_app(|a| a.handle_key(wp.0 as u16, is_repeat));
            LRESULT(0)
        }
        WM_KEYUP => {
            if wp.0 as u16 == VK_SPACE.0 {
                crate::look::release();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wp.0 as u32) {
                with_app(|a| a.handle_char(ch));
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wp.0 as _);
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
            let mut dropped = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                let mut buf = vec![0u16; len as usize + 1];
                unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)); }
                dropped.push(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
            }
            unsafe { DragFinish(hdrop); }
            with_app(|a| {
                let dir = a.cur_dir();
                if !dropped.is_empty() && !is_this_pc(&dir) {
                    crate::jobs::copy(hwnd.0 as isize, dropped, dir, None);
                    a.reload();
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TAB_TIMER => {
            with_app(|a| {
                let now = Instant::now();
                if let Some(i) = a.tabs.iter().position(|t| t.reveal.target() == 0.0 && t.reveal.value(now) < 0.04) {
                    a.pressed = Hit::None;
                    a.remove_tab(i);
                } else {
                    a.repaint_chrome();
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == ZOOM_TIMER => {
            with_app(|a| a.tick_zoom());
            LRESULT(0)
        }
        WM_SMOOTH_THUMB => {
            with_app(|a| {
                if a.thumbs.drain() {
                    a.repaint_nav();
                    a.repaint_list();
                    a.repaint_chrome();
                }
            });
            LRESULT(0)
        }
        crate::wm::WM_DRIVES => {
            let news = unsafe { crate::wm::DRIVES.take(wp.0) };
            if crate::ui::drives_told(news) {
                with_app(|a| {
                    a.nav_items = build_nav_items(a.folded_sections);
                    if is_this_pc(&a.cur_dir()) { a.reload(); } else { a.repaint_nav(); }
                });
            }
            LRESULT(0)
        }
        crate::wm::WM_JOB => {
            let done = unsafe { crate::wm::JOB.take(wp.0) };
            let h = hwnd.0 as _;
            crate::actions::finish_job_transfer(h, done.err.is_none() && !crate::jobs::last_cancelled());
            if let Some(e) = done.err { crate::ask_box::message(h, &e, "Smooth Desktop", MB_ICONWARNING.0); }
            if let Some(seq) = done.cut { crate::actions::cut_arrived(seq); }
            crate::actions::drain_queued(h);
            with_app(|a| a.reload());
            LRESULT(0)
        }
        crate::wm::WM_SHELL_TRANSFER => {
            crate::actions::finish_shell_transfer(hwnd.0 as _, unsafe { crate::wm::SHELL_TRANSFER.take(wp.0) });
            with_app(|a| a.reload());
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DISPLAYCHANGE => {
            if msg == WM_DISPLAYCHANGE || wp.0 == SPI_SETDESKWALLPAPER.0 as usize {
                with_app(|a| a.walls = WallCache::default());
            }
            with_app(|a| a.apply_theme(true));
            LRESULT(0)
        }
        WM_COPYDATA => {
            let c = unsafe { &*(lp.0 as *const windows_sys::Win32::System::DataExchange::COPYDATASTRUCT) };
            if c.dwData == crate::TAB_MAGIC && !c.lpData.is_null() {
                let raw = unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) };
                let u16s: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                let s = String::from_utf16_lossy(&u16s);
                if let Some((dir, name)) = crate::parse_tab(s.strip_suffix('\0').unwrap_or(&s)) {
                    with_app(|a| {
                        a.new_tab(dir);
                        if let Some(n) = name {
                            let target = a.cur_dir().join(n);
                            a.selected.clear();
                            a.selected.insert(target);
                            a.repaint_all();
                        }
                    });
                    unsafe {
                        if IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); }
                        let _ = SetForegroundWindow(hwnd);
                    }
                    return LRESULT(1);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            with_app(|a| unsafe { let _ = KillTimer(Some(a.hwnd), ZOOM_TIMER); });
            crate::save_place(hwnd.0 as _);
            unsafe { PostQuitMessage(0); }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("RustExplorer"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

/// Launches the unified Smooth Desktop File Explorer browser window.
pub fn run_browser() {
    unsafe {
        let _ = RoInitialize(RO_INIT_SINGLETHREADED);
        let _ = CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let _ = OleInitialize(None);
    }
    let _queue = unsafe {
        windows::Win32::System::WinRT::CreateDispatcherQueueController(
            windows::Win32::System::WinRT::DispatcherQueueOptions {
                dwSize: size_of::<windows::Win32::System::WinRT::DispatcherQueueOptions>() as u32,
                threadType: windows::Win32::System::WinRT::DQTYPE_THREAD_CURRENT,
                apartmentType: windows::Win32::System::WinRT::DQTAT_COM_STA,
            },
        )
        .ok()
    };

    register_class();
    STYLE_MSG.set(winrust_common::style::msg());

    let p = winrust_common::place::centered(1180, 740);
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES,
            w!("RustExplorer"),
            w!("Files"),
            WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
            p.x,
            p.y,
            p.w,
            p.h,
            None,
            None,
            Some(GetModuleHandleW(None).unwrap_or_default().into()),
            None,
        )
    };
    let Ok(hwnd) = hwnd else { return };
    unsafe {
        DragAcceptFiles(hwnd, true);
        let round = DWMWCP_ROUND.0 as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        // Enable real blurred host backdrop behind this WS_EX_NOREDIRECTIONBITMAP window (matches shell/src/win.rs!).
        let host_on = 1i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &host_on as *const _ as _, 4);
        let policy = windows::Win32::Graphics::Dwm::DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_NCRENDERING_POLICY, &policy as *const _ as _, 4);
        let no_border = 0xFFFFFFFEu32;
        let _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        // Force immediate WM_NCCALCSIZE so the native white caption bar never appears on launch.
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }

    let Ok(gfx) = Gfx::new() else {
        unsafe { let _ = DestroyWindow(hwnd); }
        return;
    };
    let Ok(target) = (unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>().and_then(|i| i.CreateDesktopWindowTarget(hwnd, false)) }) else {
        unsafe { let _ = DestroyWindow(hwnd); }
        return;
    };
    let Ok(root) = gfx.compositor.CreateContainerVisual() else { return };
    let _ = target.SetRoot(&root);
    let Ok(glass) = Glass::new(&gfx, (p.w as f32, p.h as f32)) else { return };
    let Ok(chrome_layer) = gfx.layer() else { return };

    let c = &gfx.compositor;
    let Ok(nav_clip) = c.CreateContainerVisual() else { return };
    let _ = nav_clip.SetClip(&c.CreateInsetClip().unwrap());
    let Ok(nav_scroller) = c.CreateContainerVisual() else { return };
    let Ok(nav_layer) = gfx.layer() else { return };
    let Ok(nav_thumb) = c.CreateSpriteVisual() else { return };
    let _ = nav_thumb.SetOpacity(0.0);
    let _ = nav_scroller.Children().and_then(|k| k.InsertAtTop(&nav_layer.visual));
    let _ = nav_clip.Children().and_then(|k| k.InsertAtTop(&nav_scroller));
    let _ = nav_clip.Children().and_then(|k| k.InsertAtTop(&nav_thumb));

    let Ok(list_clip) = c.CreateContainerVisual() else { return };
    let _ = list_clip.SetClip(&c.CreateInsetClip().unwrap());
    let Ok(list_scroller) = c.CreateContainerVisual() else { return };
    let Ok(list_thumb) = c.CreateSpriteVisual() else { return };
    let _ = list_thumb.SetOpacity(0.0);
    let _ = list_clip.Children().and_then(|k| k.InsertAtTop(&list_scroller));
    let _ = list_clip.Children().and_then(|k| k.InsertAtTop(&list_thumb));

    let _ = glass.content.Children().and_then(|k| k.InsertAtTop(&chrome_layer.visual));
    let _ = glass.content.Children().and_then(|k| k.InsertAtTop(&nav_clip));
    let _ = glass.content.Children().and_then(|k| k.InsertAtTop(&list_clip));
    let _ = root.Children().and_then(|k| k.InsertAtTop(&glass.root));
    let _ = glass.show();

    let scale = unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 };
    let theme = SmoothTheme::load();
    let (start_dir, select) = crate::startup::start_target();
    let mut tabs = vec![TabState::new(start_dir.clone())];
    tabs[0].active.set(1.0);
    let nav_items = build_nav_items(0);
    let dummy_layout = Layout::compute(1180.0, 740.0, 1, 0, 228.0, true, 248.0, ViewMode::Details, false, false, true, &start_dir);

    let mut app = SmoothExplorer {
        hwnd,
        _target: target,
        _root: root,
        gfx,
        glass,
        chrome_layer,
        nav_clip,
        nav_scroller,
        nav_layer,
        nav_thumb,
        list_clip,
        list_scroller,
        list_strips: BTreeMap::new(),
        list_thumb,
        wall_layer: None,
        wall_screen_at: (0, 0),
        wall_screen_size: (1, 1),
        walls: WallCache::default(),
        theme,
        applied_mode: GlassMode::Solid,
        scale,
        size_px: (p.w, p.h),
        size_dip: (p.w as f32 / scale, p.h as f32 / scale),
        maximized: false,
        focused: true,
        tabs,
        active_tab: 0,
        nav_items,
        folded_sections: 0,
        entries: Vec::new(),
        all_entries: Vec::new(),
        view: ViewMode::Details,
        zoom: ZOOM_STEPS[3],
        zoom_target: ZOOM_STEPS[3],
        scroll_y: 0.0,
        nav_scroll_y: 0.0,
        compact: false,
        default_icons: true,
        options: ExplorerOptions::load(),
        show_hidden: false,
        show_system: false,
        show_details: true,
        nav_w: 228.0,
        details_w: 248.0,
        sort_col: SortCol::Name,
        sort_asc: true,
        is_loading: false,
        is_searching: false,
        search_query: String::new(),
        jump: String::new(),
        last_jump: None,
        hot: Hit::None,
        pressed: Hit::None,
        selected: BTreeSet::new(),
        last_selected: None,
        cut_paths: BTreeSet::new(),
        address_editing: false,
        address_text: String::new(),
        address_caret: 0,
        rename_idx: None,
        rename_text: String::new(),
        rename_caret: 0,
        drag_split: None,
        marquee_start: None,
        marquee_cur: None,
        last_click: None,
        layout: dummy_layout,
        thumbs: ThumbCache::new(),
        status_override: None,
        wheel_rest_zoom: 0,
        zoom_animating: false,
        tabs_animating: false,
    };

    app.apply_theme(false);
    crate::ui::ask(hwnd.0 as isize);
    let mut cr = RECT::default();
    unsafe { let _ = GetClientRect(hwnd, &mut cr); }
    app.resize(cr.right - cr.left, cr.bottom - cr.top);
    app.load_dir(start_dir, false);
    if let Some(name) = select { app.selected.insert(app.cur_dir().join(name)); app.repaint_all(); }
    APP.with(|c| *c.borrow_mut() = Some(app));

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    APP.with(|c| *c.borrow_mut() = None);
    crate::undo::wait_for_deletes();
}
