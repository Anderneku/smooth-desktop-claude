//! Acrylic behind the bars of a folder window. DWM shows its blur through the parts of the window that the frame is
//! extended into, wherever a pixel's alpha says so. The file list lies outside those parts and stays solid.
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetPropW, RemovePropW, SetPropW};

/// How much of a background colour stays over the blur, of 255.
const KEPT: u32 = 176;
const MARK: [u16; 12] = [b'S' as u16, b'm' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'h' as u16, b'F' as u16, b'r' as u16, b'o' as u16, b's' as u16, b't' as u16, 0];

/// Whether the top-level window `h` has glass now.
pub fn on(h: HWND) -> bool { unsafe { !GetPropW(h, MARK.as_ptr()).is_null() } }

/// Gives `h` glass on its left, top and bottom, this many pixels deep. Does nothing where the bar has no glass,
/// or before Windows 11 22H2, which has no such backdrop.
pub fn frame(h: HWND, left: i32, top: i32, bottom: i32) {
    let wanted = crate::home::look().is_some_and(|l| l.glass);
    if !wanted && !on(h) { return; }
    unsafe {
        let kind: i32 = if wanted { 3 } else { 1 }; // acrylic, or none
        let done = DwmSetWindowAttribute(h, 38, &kind as *const _ as _, 4) >= 0;
        let glass = wanted && done;
        let m = if glass { MARGINS { cxLeftWidth: left, cxRightWidth: 0, cyTopHeight: top, cyBottomHeight: bottom } } else { std::mem::zeroed() };
        DwmExtendFrameIntoClientArea(h, &m);
        if glass { SetPropW(h, MARK.as_ptr(), 1 as _); } else { RemovePropW(h, MARK.as_ptr()); }
    }
}

const KEPT_MARK: [u16; 11] = [b'S' as u16, b'm' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'h' as u16, b'K' as u16, b'e' as u16, b'p' as u16, b't' as u16, 0];

/// How much of its background colours `h` keeps over the blur, of 255.
pub fn kept(h: HWND) -> u32 {
    match unsafe { GetPropW(h, KEPT_MARK.as_ptr()) } as usize {
        0 => KEPT,
        n => n.min(255) as u32,
    }
}

/// A window that is read for long wants less of what is behind it.
pub fn set_kept(h: HWND, kept: u8) {
    unsafe { SetPropW(h, KEPT_MARK.as_ptr(), usize::from(kept) as _) };
}

/// Makes pixels of the `through` colours (COLORREF) translucent and all others opaque, as premultiplied BGRA.
/// GDI leaves alpha at zero, so every pixel has to be set.
pub fn alpha(pixels: &mut [u32], through: &[u32], kept: u32) {
    let bgra = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    for p in pixels {
        let rgb = *p & 0x00FF_FFFF;
        *p = if through.iter().any(|&c| bgra(c) == rgb) {
            let part = |s: u32| ((rgb >> s & 0xFF) * kept / 255) << s;
            kept << 24 | part(16) | part(8) | part(0)
        } else {
            0xFF00_0000 | rgb
        };
    }
}

/// `alpha` for what is already drawn in `r` of `dc`.
///
/// # Safety
/// `dc` is a valid DC.
pub unsafe fn retouch(dc: HDC, r: RECT, through: &[u32]) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 { return; }
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = null_mut();
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bmp.is_null() {
            let old = SelectObject(mem, bmp as HGDIOBJ);
            BitBlt(mem, 0, 0, w, h, dc, r.left, r.top, SRCCOPY);
            GdiFlush();
            alpha(std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize), through, KEPT);
            BitBlt(dc, r.left, r.top, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
        }
        DeleteDC(mem);
    }
}
