//! The wallpaper as a layer of its own: a window that holds still right behind a see-through one, showing the blurred
//! wallpaper of the place. What scrolls in front of it cannot take it along, which is how the panels of the bar do it.
use super::{Screen, pictures};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static WANTED: AtomicBool = AtomicBool::new(false);
const PROP: [u16; 13] = [b'S' as u16, b'm' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'h' as u16, b'B' as u16, b'e' as u16, b'h' as u16, b'i' as u16, b'n' as u16, b'd' as u16, 0];

/// For a program whose windows scroll by sliding their pixels: they get the wallpaper behind, not painted in.
pub fn use_layer() {
    WANTED.store(true, Relaxed);
}

pub(super) fn layered() -> bool {
    WANTED.load(Relaxed)
}

/// Puts the layer of `h` where `h` is now, right behind it; makes it or takes it away as the glass asks. To be called
/// whenever `h` moves, changes size, comes forward, is shown or hidden.
pub fn follow(h: HWND) {
    if !layered() {
        return;
    }
    unsafe {
        let mut back = GetPropW(h, PROP.as_ptr()) as HWND;
        if !(super::on(h) && super::pictured()) {
            drop_layer(h);
            return;
        }
        if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            if !back.is_null() {
                ShowWindow(back, SW_HIDE);
            }
            return;
        }
        if back.is_null() {
            back = make();
            if back.is_null() {
                return;
            }
            SetPropW(h, PROP.as_ptr(), back as _);
        }
        // what is seen of the window: without the unseen borders it is resized by
        let mut r: RECT = std::mem::zeroed();
        if DwmGetWindowAttribute(h, 9, &mut r as *mut _ as _, size_of::<RECT>() as u32) < 0 {
            GetWindowRect(h, &mut r);
        }
        // square when the window is, so that no corner shows through
        let corners: i32 = if IsZoomed(h) != 0 { 1 } else { 2 };
        DwmSetWindowAttribute(back, 33, &corners as *const _ as _, 4);
        SetWindowPos(back, h, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(back, null(), 0);
        UpdateWindow(back);
    }
}

/// Takes the layer of `h` away, as when `h` closes.
pub fn drop_layer(h: HWND) {
    unsafe {
        let back = RemovePropW(h, PROP.as_ptr()) as HWND;
        if !back.is_null() {
            DestroyWindow(back);
        }
    }
}

unsafe fn make() -> HWND {
    let class: Vec<u16> = "SmoothBackdrop\0".encode_utf16().collect();
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc); // fails harmlessly the second time
        // no button anywhere, never in front, no clicks
        let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null());
        if !w.is_null() {
            let off: i32 = 1;
            DwmSetWindowAttribute(w, 3, &off as *const _ as _, 4); // no animation of its own
        }
        w
    }
}

unsafe fn draw(dc: HDC, from: (i32, i32), screens: &[Screen]) {
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        for s in screens {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: s.w as i32, biHeight: -(s.h as i32), biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            StretchDIBits(dc, s.at.0 - from.0, s.at.1 - from.1, s.size.0, s.size.1, 0, 0, s.w as i32, s.h as i32, s.bgra.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY);
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(h, &mut ps);
                if let Some(screens) = pictures() {
                    draw(dc, super::origin(h), &screens);
                }
                EndPaint(h, &ps);
                0
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}
