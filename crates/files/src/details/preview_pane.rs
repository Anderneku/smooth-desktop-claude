//! Preview mode for the resizable right pane. Right-click the details button to switch.
use super::*;
use std::cell::{Cell, RefCell};
use crate::ui::sc;

pub(super) const SYNC: u32 = WM_APP + 0x382;
thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static CURRENT: RefCell<Option<Content>> = const { RefCell::new(None) };
}
struct Content {
    path: PathBuf,
    size: (i32, i32),
    text: Option<String>,
    viewer: Option<crate::look::document::Viewer>,
    player: Option<crate::look::player::Player>,
    video: HWND,
    picture: bool,
}
impl Drop for Content {
    fn drop(&mut self) {
        unsafe { if !self.video.is_null() { ShowWindow(self.video, SW_HIDE); } }
        // The player posts the window cleanup message after shutdown.
        self.player.take();
        self.viewer.take();
    }
}
pub(super) fn enabled() -> bool { ON.get() }
pub(super) fn set(on: bool) {
    ON.set(on);
    if !on { CURRENT.take(); }
}
unsafe fn rect(h: HWND) -> RECT {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    r
}
fn ext(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}
pub(super) unsafe fn sync(h: HWND) {
    if !enabled() || !super::enabled() { CURRENT.take(); return; }
    let info = snapshot::snapshot();
    let cr = rect(h);
    let size = (cr.right, cr.bottom);
    if size.0 < 40 || size.1 < 80 { return; }
    if CURRENT.with_borrow(|c| c.as_ref().is_some_and(|c| c.path == info.path && c.size == size)) { return; }
    CURRENT.take();
    if !info.can_props || !preview::local_file(&info.path) { return; }
    let e = ext(&info.path);
    let area = RECT { left: sc(12), top: sc(48), right: size.0 - sc(12), bottom: size.1 - sc(12) };
    let mut c = Content { path: info.path, size, text: None, viewer: None, player: None, video: ptr::null_mut(), picture: info.pic };
    if matches!(e.as_str(), "pdf" | "html" | "htm") {
        c.viewer = crate::look::document::Viewer::start(h, &c.path, smooth_shapes::geom::rect(area.left as f32, area.top as f32, (area.right-area.left) as f32, (area.bottom-area.top) as f32));
    } else if matches!(e.as_str(), "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "ts") {
        c.video = CreateWindowExW(0, w("Static").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE, area.left, area.top, area.right-area.left, (area.bottom-area.top).min(sc(240)), h, ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null());
        if !c.video.is_null() {
            SetWindowSubclass(c.video, Some(video_proc), 1, 0);
            c.player = Some(crate::look::player::Player::new(&c.path, c.video));
        }
    } else if !c.picture {
        use std::io::Read;
        c.text = std::fs::File::open(&c.path).ok().and_then(|f| {
            let mut bytes = Vec::new();
            f.take(65536).read_to_end(&mut bytes).ok()?;
            if bytes.contains(&0) { return None; }
            String::from_utf8(bytes).ok()
        });
    }
    CURRENT.set(Some(c));
}
unsafe extern "system" fn video_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if m == WM_APP + 0x381 { DestroyWindow(h); return 0; }
    DefSubclassProc(h, m, wp, lp)
}
pub(super) unsafe fn paint(dc: HDC, cr: RECT) {
    let bg = CreateSolidBrush(ui::pal().bg);
    FillRect(dc, &cr, bg);
    DeleteObject(bg);
    let info = snapshot::snapshot();
    ui::text(dc, &info.name, RECT { left: sc(12), top: sc(8), right: cr.right-sc(8), bottom: sc(42) }, ui::pal().text, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS);
    CURRENT.with_borrow(|current| {
        let Some(c) = current else { return };
        let area = RECT { left: sc(12), top: sc(48), right: cr.right-sc(12), bottom: cr.bottom-sc(12) };
        if c.picture {
            if let Shown::Image(b) = shown_preview(window(), &c.path, area.right.max(1), info.stamp) {
                let mut bm: BITMAP = std::mem::zeroed();
                GetObjectW(b as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
                if bm.bmWidth > 0 && bm.bmHeight > 0 {
                    let scale = ((area.right-area.left) as f64 / bm.bmWidth as f64).min((area.bottom-area.top) as f64 / bm.bmHeight as f64).min(1.0);
                    if scale > 0.0 {
                        let (w, h) = ((bm.bmWidth as f64*scale) as i32, (bm.bmHeight as f64*scale) as i32);
                        snapshot::paint_image(dc, b as HBITMAP, (cr.right-w)/2, area.top, w, h);
                    }
                }
            }
        } else if let Some(t) = &c.text {
            let mut r = area;
            DrawTextW(dc, w(t).as_ptr(), -1, &mut r, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX);
        } else if c.viewer.is_none() && c.player.is_none() {
            ui::text(dc, "Preview unavailable", area, ui::pal().dim, DT_LEFT | DT_TOP);
        }
    });
}
