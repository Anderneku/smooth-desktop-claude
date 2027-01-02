//! Composited menus for the folder window.
use smooth_compose::gfx::Gfx;
use smooth_compose::glass::{Backdrop, Cast, Glass, GlassStyle, Shape};
use smooth_compose::painter::{Align, Bitmap, Painter, Shared, TextStyle};
use smooth_compose::parts::Frame;
use smooth_compose::play;
use smooth_motion::Motion;
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Once;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::ContainerVisual;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_END,
    VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;

// Shared Smooth Desktop menu design tokens (identical to shell/src/views/menu.rs).
pub const ROW: f32 = 34.0;
pub const GAP: f32 = 9.0;
pub const PAD: f32 = 7.0;
pub const INSET_X: f32 = 11.0;
pub const ICON_COL: f32 = 16.0;
pub const ICON_SIZE: f32 = 14.0;
pub const ICON_GAP: f32 = 12.0;
pub const FONT_SIZE: f32 = 13.0;
pub const SHORTCUT_SIZE: f32 = 12.0;
pub const CORNER_RADIUS: f32 = 16.0;
pub const HOVER_RADIUS: f32 = 11.0;
pub const MIN_TEXT_W: f32 = 120.0;
pub const MAX_TEXT_W: f32 = 320.0;
pub const EXTRA_W: f32 = 68.0;
pub const SUBMENU_CHEVRON: char = '\u{E76C}';
pub const CHECK_GLYPH: char = '\u{E73E}';
/// Leaves the icon slot empty.
pub const NONE: char = '\0';

/// One entry in a Smooth Desktop menu.
#[derive(Clone, Debug)]
pub enum MenuItem {
    Action {
        id: u32,
        glyph: char,
        label: String,
        shortcut: String,
        checked: bool,
        bad: bool,
        disabled: bool,
        submenu: Option<Vec<MenuItem>>,
    },
    Separator,
}

impl MenuItem {
    pub fn item(id: u32, glyph: char, label: impl Into<String>) -> Self {
        Self::Action { id, glyph, label: label.into(), shortcut: String::new(), checked: false, bad: false, disabled: false, submenu: None }
    }
    pub fn bad(id: u32, glyph: char, label: impl Into<String>) -> Self {
        Self::Action { id, glyph, label: label.into(), shortcut: String::new(), checked: false, bad: true, disabled: false, submenu: None }
    }
    pub fn shortcut(mut self, s: impl Into<String>) -> Self {
        if let Self::Action { shortcut, .. } = &mut self {
            *shortcut = s.into();
        }
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }
    pub fn disabled(mut self, off: bool) -> Self {
        if let Self::Action { disabled, .. } = &mut self {
            *disabled = off;
        }
        self
    }
    pub fn submenu(glyph: char, label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        Self::Action { id: 0, glyph, label: label.into(), shortcut: String::new(), checked: false, bad: false, disabled: false, submenu: Some(items) }
    }
    pub fn sep() -> Self {
        Self::Separator
    }
    pub fn is_clickable(&self) -> bool {
        matches!(self, Self::Action { disabled: false, .. })
    }
    pub fn has_submenu(&self) -> bool {
        matches!(self, Self::Action { submenu: Some(v), .. } if !v.is_empty())
    }
}

/// Measure a single row and total menu dimensions (in DIPs), matching Smooth Desktop's bar menus.
pub fn measure_menu(sh: &Shared, items: &[MenuItem]) -> (f32, f32) {
    let mut has_right = false;
    let mut w = MIN_TEXT_W;
    let mut h = PAD * 2.0;
    for item in items {
        match item {
            MenuItem::Separator => h += GAP,
            MenuItem::Action { label, shortcut, submenu, .. } => {
                let mut lw = sh.measure(label, FONT_SIZE, 400, None).0;
                if !shortcut.is_empty() {
                    lw += 24.0 + sh.measure(shortcut, SHORTCUT_SIZE, 400, None).0;
                    has_right = true;
                }
                if submenu.as_ref().is_some_and(|s| !s.is_empty()) {
                    has_right = true;
                }
                w = w.max(lw);
                h += ROW;
            }
        }
    }
    let extra = if has_right { EXTRA_W + 24.0 } else { EXTRA_W };
    ((w.min(MAX_TEXT_W + if has_right { 48.0 } else { 0.0 })).ceil() + extra, h)
}

/// Vertical rectangle (in menu DIPs) of item `index`.
pub fn row_rect(items: &[MenuItem], index: usize, width: f32) -> Option<Rect> {
    let mut y = PAD;
    for (i, item) in items.iter().enumerate() {
        let h = if matches!(item, MenuItem::Separator) { GAP } else { ROW };
        if i == index {
            return Some(rect(PAD, y, (width - PAD * 2.0).max(0.0), h));
        }
        y += h;
    }
    None
}

/// Draw a separator line inside row area `r` using Smooth Desktop's exact style.
pub fn draw_separator(p: &Painter, r: Rect, c: &Palette) {
    p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
}

/// Draw one menu row's icon, label, optional shortcut, and optional submenu chevron.
#[allow(clippy::too_many_arguments)]
pub fn draw_row(p: &Painter, r: Rect, c: &Palette, glyph: char, label: &str, shortcut: &str, checked: bool, bad: bool, disabled: bool, has_sub: bool, is_header: bool) {
    if is_header {
        p.text(label, r.inset(INSET_X, 0.0), TextStyle { size: FONT_SIZE, weight: 600, align: Align::Left, color: c.text, wrap: false });
        return;
    }
    let mut q = r.inset(INSET_X, 0.0);
    let fg = if disabled { c.faint } else if bad { c.bad } else { c.text };
    let icon_col = if disabled { c.faint } else if bad { c.bad } else if checked && glyph == NONE { c.accent } else { c.dim };
    let place = q.cut_left(ICON_COL);
    if checked && glyph == NONE {
        p.icon(CHECK_GLYPH, place, ICON_SIZE, icon_col);
    } else if glyph != NONE {
        p.icon(glyph, place, ICON_SIZE, icon_col);
    }
    q.cut_left(ICON_GAP);
    if has_sub {
        let chev = q.cut_right(16.0);
        p.icon(SUBMENU_CHEVRON, chev, 11.0, if disabled { c.faint } else { c.dim });
        q.cut_right(6.0);
    } else if checked && glyph != NONE {
        let chk = q.cut_right(16.0);
        p.icon(CHECK_GLYPH, chk, 12.0, if disabled { c.faint } else { c.accent });
        q.cut_right(6.0);
    }
    if !shortcut.is_empty() {
        let sw = p.measure(shortcut, SHORTCUT_SIZE, 400).ceil() + 2.0;
        let sr = q.cut_right(sw);
        p.text(shortcut, sr, TextStyle { size: SHORTCUT_SIZE, weight: 400, align: Align::Right, color: c.faint, wrap: false });
        q.cut_right(14.0);
    }
    p.text(label, q, TextStyle { size: FONT_SIZE, weight: 400, align: Align::Left, color: fg, wrap: false });
}

/// Paint an entire menu's rows into `p`.
pub fn paint_menu(p: &Painter, items: &[MenuItem], c: &Palette) {
    let mut a = p.area().inset(PAD, PAD);
    for item in items {
        match item {
            MenuItem::Separator => {
                let r = a.cut_top(GAP);
                draw_separator(p, r, c);
            }
            MenuItem::Action { glyph, label, shortcut, checked, bad, disabled, submenu, .. } => {
                let r = a.cut_top(ROW);
                let has_sub = submenu.as_ref().is_some_and(|s| !s.is_empty());
                draw_row(p, r, c, *glyph, label, shortcut, *checked, *bad, *disabled, has_sub, false);
            }
        }
    }
}

/// A monitor's blurred wallpaper image for `MenuBackdrop::Wallpaper`.
#[derive(Clone)]
pub struct MenuWall {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub bitmap: Rc<Bitmap>,
}

/// Backdrop mode for standalone Smooth Desktop popup menus.
#[derive(Clone)]
pub enum MenuBackdrop {
    Live,
    Wallpaper(Vec<MenuWall>),
    Solid,
}

/// Appearance and input options for `show_popup`.
pub struct MenuConfig<'a> {
    pub owner: isize,
    /// Anchor point in physical screen pixels.
    pub anchor: (i32, i32),
    /// Optional button rect `(left, top, right, bottom)` in screen pixels to open beside/below.
    pub exclude: Option<(i32, i32, i32, i32)>,
    pub palette: Palette,
    pub backdrop: MenuBackdrop,
    pub font_family: &'a str,
    pub locale: &'a str,
    pub motion: Motion,
}

const SUBMENU_TIMER: usize = 0x534D_01;
const DISMISS_TIMER: usize = 0x534D_02;
const SUBMENU_DELAY_MS: u32 = 160;
const SHADOW_PAD_DIP: f32 = 22.0;

struct PopupLevel {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    _wall_layer: Option<smooth_compose::gfx::Layer>,
    glass: Glass,
    hover: Frame,
    items: Vec<MenuItem>,
    size_dip: (f32, f32),
    /// Top-left of the glass capsule in physical screen pixels (excluding shadow pad).
    glass_pos: (i32, i32),
    /// Top-left of the transparent popup HWND in physical screen pixels.
    win_pos: (i32, i32),
    scale: f32,
    hot: Option<usize>,
    pending_sub: Option<usize>,
    open_sub: Option<usize>,
    leaving_at: Option<Instant>,
    blooms: Vec<(ContainerVisual, Instant)>,
}

impl PopupLevel {
    fn hit_item(&self, client_x: i32, client_y: i32) -> Option<usize> {
        let pad_px = SHADOW_PAD_DIP * self.scale;
        let x = (client_x as f32 - pad_px) / self.scale;
        let y = (client_y as f32 - pad_px) / self.scale;
        if x < PAD || x > self.size_dip.0 - PAD {
            return None;
        }
        let mut cy = PAD;
        for (i, item) in self.items.iter().enumerate() {
            let h = if matches!(item, MenuItem::Separator) { GAP } else { ROW };
            if y >= cy && y < cy + h {
                return item.is_clickable().then_some(i);
            }
            cy += h;
        }
        None
    }

    fn contains_screen_point(&self, sx: i32, sy: i32) -> bool {
        let (x0, y0) = self.glass_pos;
        let w = (self.size_dip.0 * self.scale).round() as i32;
        let h = (self.size_dip.1 * self.scale).round() as i32;
        sx >= x0 && sx < x0 + w && sy >= y0 && sy < y0 + h
    }

    fn item_screen_rect(&self, index: usize) -> Option<(i32, i32, i32, i32)> {
        let r = row_rect(&self.items, index, self.size_dip.0)?;
        let (x0, y0) = self.glass_pos;
        Some((
            x0 + (r.x * self.scale).round() as i32,
            y0 + (r.y * self.scale).round() as i32,
            x0 + (r.right() * self.scale).round() as i32,
            y0 + (r.bottom() * self.scale).round() as i32,
        ))
    }

    fn set_hot(&mut self, next: Option<usize>, motion: Motion) {
        if self.hot == next {
            return;
        }
        self.hot = next;
        let time = motion.content_in().mul_f32(0.55);
        let spring = motion.feedback();
        match next.and_then(|i| row_rect(&self.items, i, self.size_dip.0)) {
            Some(r) => {
                let pad_px = (SHADOW_PAD_DIP * self.scale).round();
                let target = rect(
                    pad_px + (r.x * self.scale).round(),
                    pad_px + (r.y * self.scale).round(),
                    (r.w * self.scale).round(),
                    (r.h * self.scale).round(),
                );
                let _ = self.hover.go(target, HOVER_RADIUS * self.scale, spring, time);
            }
            None => {
                let _ = self.hover.hide(time);
            }
        }
    }
}

struct MenuSession {
    gfx: Rc<Gfx>,
    owner: HWND,
    palette: Palette,
    backdrop: MenuBackdrop,
    motion: Motion,
    levels: Vec<PopupLevel>,
    result: Option<u32>,
    done: bool,
    closing: bool,
    captured: bool,
}

thread_local! {
    static ACTIVE: RefCell<Option<MenuSession>> = const { RefCell::new(None) };
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(menu_wndproc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("SmoothDesktopGlassMenu"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

fn monitor_work_and_scale(x: i32, y: i32) -> (RECT, f32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        let scale = if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            dx as f32 / 96.0
        } else {
            1.0
        };
        (work, scale)
    }
}

fn place_root(anchor: (i32, i32), exclude: Option<(i32, i32, i32, i32)>, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let mut x = anchor.0;
    let mut y = anchor.1;
    if let Some((el, et, er, eb)) = exclude {
        x = el;
        y = eb + 4;
        if x + w > work.right - 6 {
            x = (er - w).max(work.left + 6);
        }
        if y + h > work.bottom - 6 && et - 4 - h >= work.top + 6 {
            y = et - 4 - h;
        }
    } else {
        if x + w > work.right - 6 {
            x = (x - w).max(work.left + 6);
        }
        if y + h > work.bottom - 6 {
            y = (y - h).max(work.top + 6);
        }
    }
    (x.clamp(work.left + 4, (work.right - w - 4).max(work.left + 4)), y.clamp(work.top + 4, (work.bottom - h - 4).max(work.top + 4)))
}

fn place_submenu(parent_item: (i32, i32, i32, i32), w: i32, h: i32, work: RECT) -> (i32, i32) {
    let overlap = 4;
    let mut x = parent_item.2 - overlap;
    if x + w > work.right - 6 {
        x = (parent_item.0 - w + overlap).max(work.left + 6);
    }
    let y = (parent_item.1 - 7).clamp(work.top + 4, (work.bottom - h - 4).max(work.top + 4));
    (x, y)
}

fn make_backdrop(gfx: &Rc<Gfx>, backdrop: &MenuBackdrop, glass_pos: (i32, i32)) -> Result<(Backdrop, Option<(f32, f32, f32, f32)>, Option<smooth_compose::gfx::Layer>)> {
    match backdrop {
        MenuBackdrop::Live => Ok((Backdrop::Live, None, None)),
        MenuBackdrop::Solid => Ok((Backdrop::Solid, None, None)),
        MenuBackdrop::Wallpaper(walls) if !walls.is_empty() => {
            let (gx, gy) = glass_pos;
            let wall = walls
                .iter()
                .find(|w| gx >= w.at.0 && gy >= w.at.1 && gx < w.at.0 + w.size.0 && gy < w.at.1 + w.size.1)
                .unwrap_or(&walls[0]);
            let l = gfx.layer()?;
            let b = &wall.bitmap;
            l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
            l.stretch()?;
            let brush = l.brush().cast()?;
            // Position relative to the window's client origin (which is padded by shadow).
            let crop = ((wall.at.0 - gx) as f32, (wall.at.1 - gy) as f32, wall.size.0 as f32, wall.size.1 as f32);
            Ok((Backdrop::Wallpaper(brush), Some(crop), Some(l)))
        }
        MenuBackdrop::Wallpaper(_) => Ok((Backdrop::Solid, None, None)),
    }
}

fn create_level(
    gfx: &Rc<Gfx>,
    owner: HWND,
    palette: &Palette,
    menu_backdrop: &MenuBackdrop,
    motion: Motion,
    items: Vec<MenuItem>,
    anchor: (i32, i32),
    exclude: Option<(i32, i32, i32, i32)>,
    parent_item: Option<(i32, i32, i32, i32)>,
) -> Result<PopupLevel> {
    let (work, scale) = monitor_work_and_scale(anchor.0, anchor.1);
    let size_dip = measure_menu(&gfx.shared, &items);
    let gw = (size_dip.0 * scale).round() as i32;
    let gh = (size_dip.1 * scale).round() as i32;
    let pad_px = (SHADOW_PAD_DIP * scale).round() as i32;
    let glass_pos = match parent_item {
        Some(pr) => place_submenu(pr, gw, gh, work),
        None => place_root(anchor, exclude, gw, gh, work),
    };
    let win_pos = (glass_pos.0 - pad_px, glass_pos.1 - pad_px);
    let win_w = gw + pad_px * 2;
    let win_h = gh + pad_px * 2;

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("SmoothDesktopGlassMenu"),
            w!(""),
            WS_POPUP,
            win_pos.0,
            win_pos.1,
            win_w,
            win_h,
            Some(owner),
            None,
            Some(GetModuleHandleW(None).unwrap_or_default().into()),
            None,
        )?
    };
    unsafe {
        let off = 1i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
        let host_on = 1i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &host_on as *const _ as _, 4);
    }

    let target = unsafe { gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)? };
    let root = gfx.compositor.CreateContainerVisual()?;
    target.SetRoot(&root)?;

    let (backdrop, crop, wall_layer) = make_backdrop(gfx, menu_backdrop, win_pos)?;
    let style = GlassStyle::new(gfx, backdrop, scale, if palette.dark { 1.0 } else { 0.55 }, Default::default())?;
    let glass = Glass::new(gfx, (win_w as f32, win_h as f32))?;
    glass.cast(Cast::Menu, 1.0);
    glass.style(&style, palette, Duration::ZERO)?;
    if let Some((ox, oy, mw, mh)) = crop {
        glass.set_wallpaper_region(ox, oy, mw, mh)?;
    }
    let shape = Shape { rect: rect(pad_px as f32, pad_px as f32, gw as f32, gh as f32), radius: CORNER_RADIUS * scale };
    glass.move_to(shape, None)?;

    let hover = Frame::new(gfx, (win_w as f32, win_h as f32), 0.0, palette.glow)?;
    let layer = gfx.layer()?;
    layer.paint(size_dip.0, size_dip.1, scale, |p| paint_menu(p, &items, palette))?;
    layer.visual.SetOffset(windows_numerics::Vector3 { X: pad_px as f32, Y: pad_px as f32, Z: 0.0 })?;

    glass.content.Children()?.InsertAtTop(&hover.visual)?;
    glass.content.Children()?.InsertAtTop(&layer.visual)?;
    root.Children()?.InsertAtTop(&glass.root)?;

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let from = if parent_item.is_some() {
        (pad_px as f32, (pad_px + 20) as f32)
    } else {
        (pad_px as f32 + (gw as f32 * 0.5), pad_px as f32)
    };
    let _ = glass.pop_in(from, motion.popover());

    Ok(PopupLevel {
        hwnd,
        _target: target,
        _root: root,
        _wall_layer: wall_layer,
        glass,
        hover,
        items,
        size_dip,
        glass_pos,
        win_pos,
        scale,
        hot: None,
        pending_sub: None,
        open_sub: None,
        leaving_at: None,
        blooms: Vec::new(),
    })
}

fn destroy_level(mut level: PopupLevel) {
    unsafe {
        let _ = KillTimer(Some(level.hwnd), SUBMENU_TIMER);
        let _ = KillTimer(Some(level.hwnd), DISMISS_TIMER);
        let _ = DestroyWindow(level.hwnd);
    }
    level.blooms.clear();
}

fn close_from(s: &mut MenuSession, depth: usize) {
    while s.levels.len() > depth {
        if let Some(level) = s.levels.pop() {
            destroy_level(level);
        }
    }
    if let Some(parent) = s.levels.last_mut() {
        parent.open_sub = None;
        parent.pending_sub = None;
    }
}

fn open_submenu_at(s: &mut MenuSession, level_idx: usize, item_idx: usize) {
    if level_idx >= s.levels.len() {
        return;
    }
    if s.levels[level_idx].open_sub == Some(item_idx) && s.levels.len() > level_idx + 1 {
        return;
    }
    let sub_items = match s.levels[level_idx].items.get(item_idx) {
        Some(MenuItem::Action { submenu: Some(v), disabled: false, .. }) if !v.is_empty() => v.clone(),
        _ => return,
    };
    let Some(pr) = s.levels[level_idx].item_screen_rect(item_idx) else { return };
    close_from(s, level_idx + 1);
    if let Ok(sub) = create_level(&s.gfx, s.owner, &s.palette, &s.backdrop, s.motion, sub_items, (pr.2, pr.1), None, Some(pr)) {
        s.levels[level_idx].open_sub = Some(item_idx);
        s.levels.push(sub);
        // Keep mouse capture on root menu while user moves freely across cascade.
        if let Some(root) = s.levels.first() {
            unsafe {
                SetCapture(root.hwnd);
            }
            s.captured = true;
        }
    }
}

fn begin_close(s: &mut MenuSession, result: Option<u32>) {
    if s.closing {
        return;
    }
    s.result = result;
    s.closing = true;
    if s.captured {
        unsafe {
            let _ = ReleaseCapture();
        }
        s.captured = false;
    }
    let t = s.motion.popover().mul_f32(0.75);
    if t.is_zero() || s.levels.is_empty() {
        s.done = true;
        return;
    }
    for level in &mut s.levels {
        let _ = level.glass.pop_out(t);
        level.leaving_at = Some(Instant::now() + t);
    }
    if let Some(root) = s.levels.first() {
        unsafe {
            SetTimer(Some(root.hwnd), DISMISS_TIMER, (t.as_millis() as u32).max(16), None);
        }
    }
}

fn activate_item(s: &mut MenuSession, level_idx: usize, item_idx: usize, click_pt: Option<(f32, f32)>) {
    let Some(item) = s.levels.get(level_idx).and_then(|l| l.items.get(item_idx)).cloned() else { return };
    let MenuItem::Action { id, disabled: false, submenu, .. } = item else { return };
    if submenu.as_ref().is_some_and(|v| !v.is_empty()) {
        open_submenu_at(s, level_idx, item_idx);
        if let Some(sub) = s.levels.get_mut(level_idx + 1) {
            let first = sub.items.iter().position(MenuItem::is_clickable);
            sub.set_hot(first, s.motion);
        }
        return;
    }
    if let (Some(level), Some((cx, cy))) = (s.levels.get_mut(level_idx), click_pt) {
        if let Some(r) = row_rect(&level.items, item_idx, level.size_dip.0) {
            let pad = SHADOW_PAD_DIP * level.scale;
            let pr = rect(pad + r.x * level.scale, pad + r.y * level.scale, r.w * level.scale, r.h * level.scale);
            let light = s.palette.glow.alpha((s.palette.glow.a * 3.2).min(0.5));
            let bloom_time = s.motion.bloom();
            if !bloom_time.is_zero() {
                if let Ok(v) = play::bloom(&s.gfx, pr, HOVER_RADIUS * level.scale, (1.0, None), (cx, cy), light, bloom_time) {
                    let _ = level.glass.content.Children().and_then(|c| c.InsertAtTop(&v));
                    level.blooms.push((v, Instant::now() + bloom_time));
                }
            }
        }
    }
    begin_close(s, Some(id));
}

fn move_hot(s: &mut MenuSession, dir: i32) {
    let Some(level_idx) = s.levels.len().checked_sub(1) else { return };
    let len = s.levels[level_idx].items.len();
    if len == 0 {
        return;
    }
    let cur = s.levels[level_idx].hot;
    let next = if dir == i32::MIN {
        (0..len).find(|&i| s.levels[level_idx].items[i].is_clickable())
    } else if dir == i32::MAX {
        (0..len).rev().find(|&i| s.levels[level_idx].items[i].is_clickable())
    } else {
        let start = match cur {
            Some(c) => (c as i32 + dir).rem_euclid(len as i32) as usize,
            None => if dir > 0 { 0 } else { len - 1 },
        };
        (0..len).map(|step| (start as i32 + step as i32 * dir).rem_euclid(len as i32) as usize).find(|&i| s.levels[level_idx].items[i].is_clickable())
    };
    s.levels[level_idx].set_hot(next, s.motion);
}

fn level_at_screen(s: &MenuSession, sx: i32, sy: i32) -> Option<(usize, usize)> {
    for (li, level) in s.levels.iter().enumerate().rev() {
        if level.contains_screen_point(sx, sy) {
            let cx = sx - level.win_pos.0;
            let cy = sy - level.win_pos.1;
            if let Some(ii) = level.hit_item(cx, cy) {
                return Some((li, ii));
            }
            return Some((li, usize::MAX));
        }
    }
    None
}

unsafe extern "system" fn menu_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    let mut handled = false;
    let out = LRESULT(0);
    ACTIVE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else { return };
        let Some(s) = slot.as_mut() else { return };
        match msg {
            WM_MOUSEMOVE => {
                handled = true;
                if s.closing {
                    return;
                }
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let hit = level_at_screen(s, pt.x, pt.y);
                match hit {
                    Some((li, ii)) => {
                        let valid_item = (ii != usize::MAX).then_some(ii);
                        for idx in 0..s.levels.len() {
                            if idx == li {
                                s.levels[idx].set_hot(valid_item, s.motion);
                            } else if idx > li {
                                s.levels[idx].set_hot(None, s.motion);
                            }
                        }
                        if let Some(item_idx) = valid_item {
                            let wants_sub = s.levels[li].items.get(item_idx).is_some_and(MenuItem::has_submenu);
                            if wants_sub {
                                if s.levels[li].open_sub != Some(item_idx) && s.levels[li].pending_sub != Some(item_idx) {
                                    s.levels[li].pending_sub = Some(item_idx);
                                    unsafe {
                                        SetTimer(Some(s.levels[li].hwnd), SUBMENU_TIMER, SUBMENU_DELAY_MS, None);
                                    }
                                }
                            } else {
                                s.levels[li].pending_sub = None;
                                unsafe {
                                    let _ = KillTimer(Some(s.levels[li].hwnd), SUBMENU_TIMER);
                                }
                                if s.levels.len() > li + 1 {
                                    close_from(s, li + 1);
                                }
                            }
                        }
                    }
                    None => {
                        if let Some(last) = s.levels.last_mut() {
                            last.set_hot(None, s.motion);
                        }
                    }
                }
                unsafe {
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                handled = true;
                if s.closing {
                    return;
                }
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                match level_at_screen(s, pt.x, pt.y) {
                    Some((li, ii)) if ii != usize::MAX => {
                        let cx = (pt.x - s.levels[li].win_pos.0) as f32;
                        let cy = (pt.y - s.levels[li].win_pos.1) as f32;
                        activate_item(s, li, ii, Some((cx, cy)));
                    }
                    Some(_) => {}
                    None => begin_close(s, None),
                }
            }
            WM_KEYDOWN => {
                handled = true;
                if s.closing {
                    return;
                }
                match wp.0 as u16 {
                    x if x == VK_ESCAPE.0 => {
                        if s.levels.len() > 1 {
                            close_from(s, s.levels.len() - 1);
                        } else {
                            begin_close(s, None);
                        }
                    }
                    x if x == VK_UP.0 => move_hot(s, -1),
                    x if x == VK_DOWN.0 => move_hot(s, 1),
                    x if x == VK_HOME.0 => move_hot(s, i32::MIN),
                    x if x == VK_END.0 => move_hot(s, i32::MAX),
                    x if x == VK_LEFT.0 && s.levels.len() > 1 => close_from(s, s.levels.len() - 1),
                    x if x == VK_RIGHT.0 => {
                        if let Some(li) = s.levels.len().checked_sub(1) {
                            if let Some(ii) = s.levels[li].hot {
                                if s.levels[li].items.get(ii).is_some_and(MenuItem::has_submenu) {
                                    activate_item(s, li, ii, None);
                                }
                            }
                        }
                    }
                    x if x == VK_RETURN.0 || x == VK_SPACE.0 => {
                        if let Some(li) = s.levels.len().checked_sub(1) {
                            if let Some(ii) = s.levels[li].hot {
                                activate_item(s, li, ii, None);
                            }
                        }
                    }
                    _ => {}
                }
            }
            WM_CHAR => {
                handled = true;
                if s.closing {
                    return;
                }
                if let Some(ch) = char::from_u32(wp.0 as u32) {
                    if ch.is_alphanumeric() {
                        let lower = ch.to_ascii_lowercase();
                        if let Some(li) = s.levels.len().checked_sub(1) {
                            let start = s.levels[li].hot.map_or(0, |h| h + 1);
                            let len = s.levels[li].items.len();
                            let found = (0..len)
                                .map(|k| (start + k) % len)
                                .find(|&i| match &s.levels[li].items[i] {
                                    MenuItem::Action { label, disabled: false, .. } => {
                                        label.chars().next().is_some_and(|c| c.to_ascii_lowercase() == lower)
                                    }
                                    _ => false,
                                });
                            if let Some(i) = found {
                                s.levels[li].set_hot(Some(i), s.motion);
                            }
                        }
                    }
                }
            }
            WM_TIMER if wp.0 == SUBMENU_TIMER => {
                handled = true;
                unsafe {
                    let _ = KillTimer(Some(hwnd), SUBMENU_TIMER);
                }
                if let Some(li) = s.levels.iter().position(|l| l.hwnd == hwnd) {
                    if let Some(ii) = s.levels[li].pending_sub.take() {
                        if s.levels[li].hot == Some(ii) {
                            open_submenu_at(s, li, ii);
                        }
                    }
                }
            }
            WM_TIMER if wp.0 == DISMISS_TIMER => {
                handled = true;
                unsafe {
                    let _ = KillTimer(Some(hwnd), DISMISS_TIMER);
                }
                s.done = true;
            }
            WM_CAPTURECHANGED => {
                handled = true;
                let new_cap = HWND(lp.0 as _);
                let ours = s.levels.iter().any(|l| l.hwnd == new_cap);
                if !ours && !s.closing {
                    s.captured = false;
                    begin_close(s, None);
                }
            }
            WM_CANCELMODE | WM_ACTIVATEAPP => {
                handled = true;
                if !s.closing && (msg == WM_CANCELMODE || wp.0 == 0) {
                    begin_close(s, None);
                }
            }
            _ => {}
        }
    });
    if handled {
        out
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }
}

/// Show a modal Smooth Desktop glass popup menu (with cascading submenus, keyboard nav,
/// hover glide, click ripple, and live/wallpaper/solid backdrop support).
/// Returns the selected `MenuItem::Action::id`, or `None` if dismissed.
pub fn show_popup(gfx: &Rc<Gfx>, items: Vec<MenuItem>, cfg: MenuConfig<'_>) -> Option<u32> {
    if items.is_empty() {
        return None;
    }
    register_class();
    gfx.shared.set_family(cfg.font_family);
    gfx.shared.set_locale(cfg.locale);
    let owner = HWND(cfg.owner as _);
    let root = create_level(gfx, owner, &cfg.palette, &cfg.backdrop, cfg.motion, items, cfg.anchor, cfg.exclude, None).ok()?;
    let root_hwnd = root.hwnd;

    let session = MenuSession {
        gfx: gfx.clone(),
        owner,
        palette: cfg.palette,
        backdrop: cfg.backdrop,
        motion: cfg.motion,
        levels: vec![root],
        result: None,
        done: false,
        closing: false,
        captured: true,
    };
    ACTIVE.with(|c| *c.borrow_mut() = Some(session));
    unsafe {
        SetCapture(root_hwnd);
    }

    let mut msg = MSG::default();
    loop {
        let done = ACTIVE.with(|c| c.borrow().as_ref().is_none_or(|s| s.done));
        if done {
            break;
        }
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if !got.as_bool() {
            if got.0 == 0 {
                unsafe {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
            }
            break;
        }
        // Route keyboard messages straight to our menu proc while open so the owner stays untouched.
        if matches!(msg.message, WM_KEYDOWN | WM_CHAR | WM_SYSKEYDOWN) {
            unsafe {
                let _ = menu_wndproc(root_hwnd, msg.message, msg.wParam, msg.lParam);
            }
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let finished = ACTIVE.with(|c| c.borrow_mut().take());
    if let Some(mut s) = finished {
        if s.captured {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        close_from(&mut s, 0);
        s.result
    } else {
        None
    }
}
