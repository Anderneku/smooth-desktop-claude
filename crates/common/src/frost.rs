//! Glass for the bars of a folder window and for the terminal, after the glass of the bar.
//! *Wallpaper*: the blurred picture the bar has made of each screen is painted behind the window's own colour.
//! *Live*: DWM's blur of what is behind the window, wherever a pixel's alpha says so.
//! *Solid*: neither.
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetPropW, RemovePropW, SetPropW};

/// How much of a background colour stays over the blur, of 255.
const KEPT: u32 = 176;
const MARK: [u16; 12] = [b'S' as u16, b'm' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'h' as u16, b'F' as u16, b'r' as u16, b'o' as u16, b's' as u16, b't' as u16, 0];

/// The file the bar leaves its pictures in, in the folder of `home`, while its glass is made of the wallpaper.
pub const PICTURES: &str = "frost.bin";

mod backdrop;
pub use backdrop::{drop_layer, follow, use_layer};

/// A screen and its blurred wallpaper, as BGRA.
pub struct Screen {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

pub fn pack(screens: &[Screen]) -> Vec<u8> {
    let mut v = (screens.len() as u32).to_le_bytes().to_vec();
    for s in screens {
        for n in [s.at.0, s.at.1, s.size.0, s.size.1, s.w as i32, s.h as i32] {
            v.extend(n.to_le_bytes());
        }
        v.extend(&s.bgra);
    }
    v
}

/// `None` for anything that is not whole.
pub fn unpack(mut v: &[u8]) -> Option<Vec<Screen>> {
    let number = |v: &mut &[u8]| {
        let (a, rest) = v.split_first_chunk::<4>()?;
        *v = rest;
        Some(i32::from_le_bytes(*a))
    };
    let n = number(&mut v)?;
    let mut all = vec![];
    for _ in 0..n.clamp(0, 16) {
        let [x, y, mw, mh, w, h] = [number(&mut v)?, number(&mut v)?, number(&mut v)?, number(&mut v)?, number(&mut v)?, number(&mut v)?];
        if mw <= 0 || mh <= 0 || !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
            return None;
        }
        let bytes = w as usize * h as usize * 4;
        all.push(Screen { at: (x, y), size: (mw, mh), w: w as u32, h: h as u32, bgra: v.get(..bytes)?.to_vec() });
        v = &v[bytes..];
    }
    (!all.is_empty()).then_some(all)
}

type Kept = Option<(SystemTime, Arc<Vec<Screen>>)>;

/// The pictures there are now. Read again only when the file has changed.
fn pictures() -> Option<Arc<Vec<Screen>>> {
    static READ: Mutex<Kept> = Mutex::new(None);
    let path = crate::home::dir()?.join(PICTURES);
    let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if read.as_ref().is_none_or(|r| r.0 != changed) {
        *read = unpack(&std::fs::read(&path).ok()?).map(|s| (changed, Arc::new(s)));
    }
    read.as_ref().map(|r| r.1.clone())
}

/// Whether the glass is made of pictures, so that a window that moves has to be painted again.
pub fn pictured() -> bool {
    crate::home::look().is_some_and(|l| l.glass) && pictures().is_some()
}

/// Where the client area of `h` begins on the desktop.
pub fn origin(h: HWND) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { ClientToScreen(h, &mut p) };
    (p.x, p.y)
}

/// The wallpaper behind a point of the desktop, smoothed between the pixels of the small picture.
fn behind(screens: &[Screen], x: i32, y: i32) -> u32 {
    let inside = |s: &&Screen| x >= s.at.0 && y >= s.at.1 && x < s.at.0 + s.size.0 && y < s.at.1 + s.size.1;
    let s = screens.iter().find(inside).unwrap_or(&screens[0]);
    // in 256ths of a pixel of the picture
    let place = |v: i32, from: i32, size: i32, n: u32| ((i64::from(v - from) * i64::from(n) * 256 / i64::from(size)) - 128).clamp(0, i64::from(n - 1) * 256) as u32;
    let (fx, fy) = (place(x, s.at.0, s.size.0, s.w), place(y, s.at.1, s.size.1, s.h));
    let at = |x: u32, y: u32, c: usize| u32::from(s.bgra[(y.min(s.h - 1) * s.w + x.min(s.w - 1)) as usize * 4 + c]);
    let (x0, y0, tx, ty) = (fx >> 8, fy >> 8, fx & 255, fy & 255);
    (0..3).fold(0, |out, c| {
        let top = at(x0, y0, c) * (256 - tx) + at(x0 + 1, y0, c) * tx;
        let bottom = at(x0, y0 + 1, c) * (256 - tx) + at(x0 + 1, y0 + 1, c) * tx;
        out | ((top * (256 - ty) + bottom * ty) >> 16) << (c * 8)
    })
}

/// Whether the top-level window `h` has glass now.
pub fn on(h: HWND) -> bool { unsafe { !GetPropW(h, MARK.as_ptr()).is_null() } }

/// Gives the whole of `h` glass, or takes it off, as the bar's glass is now. Live is the blur of DWM behind the
/// window, which stays when the window is not the active one; wallpaper needs nothing of DWM.
pub fn frame(h: HWND) {
    let wanted = crate::home::look().is_some_and(|l| l.glass);
    if !wanted && !on(h) {
        return;
    }
    // with the wallpaper on a layer behind, the window is as see-through as when live
    let live = wanted && (pictures().is_none() || backdrop::layered());
    let blurred = unsafe { crate::style::set_glass(h, crate::style::pal().bg, live.then_some(1)) };
    unsafe {
        if wanted && (blurred || !live) {
            SetPropW(h, MARK.as_ptr(), 1 as _);
        } else {
            RemovePropW(h, MARK.as_ptr());
        }
    }
    follow(h);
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

/// Lets the glass through pixels of the `through` colours (COLORREF) and makes all others opaque, as premultiplied
/// BGRA. GDI leaves alpha at zero, so every pixel has to be set. `place`: where the first pixel is on the desktop, and
/// how many there are in a row.
pub fn alpha(pixels: &mut [u32], through: &[u32], kept: u32, place: (i32, i32, i32)) {
    composite(pixels, through, kept, place, None);
}

/// `alpha` for a list that scrolls: the wallpaper changes from left to right only, so that pixels moved up or down,
/// by whatever moves them, look the same where they land. `height`: of the list.
pub fn alpha_upright(pixels: &mut [u32], through: &[u32], kept: u32, place: (i32, i32, i32), height: i32) {
    let (x, y, width) = place;
    let columns = pictures().filter(|_| !backdrop::layered()).map(|screens| upright(&screens, x, y, width, height));
    composite(pixels, through, kept, place, columns.as_deref());
}

/// For each column the mean of the wallpaper over the height, from evenly spread places.
fn upright(screens: &[Screen], x: i32, y: i32, width: i32, height: i32) -> Vec<u32> {
    const PLACES: i32 = 16;
    (0..width.max(1))
        .map(|i| {
            let seen = (0..PLACES).map(|n| behind(screens, x + i, y + height.max(1) * (2 * n + 1) / (2 * PLACES)));
            let sum = seen.fold([0u32; 3], |s, c| [s[0] + (c & 255), s[1] + (c >> 8 & 255), s[2] + (c >> 16 & 255)]);
            let mean = |v: u32| v / PLACES as u32;
            mean(sum[0]) | mean(sum[1]) << 8 | mean(sum[2]) << 16
        })
        .collect()
}

fn composite(pixels: &mut [u32], through: &[u32], kept: u32, place: (i32, i32, i32), columns: Option<&[u32]>) {
    let bgra = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    let pictures = pictures();
    let wallpaper = pictures.is_some();
    // on a layer behind, it is not painted into the window as well
    let pictures = pictures.filter(|_| !backdrop::layered());
    // a picture is opaque and calm, so more of it may show than of the desktop itself
    let kept = kept.saturating_sub(if wallpaper { 24 } else { 36 });
    let (x, y, width) = place;
    let width = width.max(1) as usize;
    for (i, p) in pixels.iter_mut().enumerate() {
        let rgb = *p & 0x00FF_FFFF;
        if !through.iter().any(|&c| bgra(c) == rgb) {
            *p = 0xFF00_0000 | rgb;
            continue;
        }
        let part = |s: u32| ((rgb >> s & 0xFF) * kept / 255) << s;
        let own = part(16) | part(8) | part(0);
        *p = match &pictures {
            Some(screens) => {
                let wall = match columns {
                    Some(c) => c[i % width],
                    None => behind(screens, x + (i % width) as i32, y + (i / width) as i32),
                };
                let rest = |s: u32| ((wall >> s & 0xFF) * (255 - kept) / 255) << s;
                0xFF00_0000 | (own + (rest(16) | rest(8) | rest(0)))
            }
            None => kept << 24 | own,
        };
    }
}

/// `alpha` for what is already drawn in `r` of `dc`.
///
/// # Safety
/// `dc` is a valid DC.
pub unsafe fn retouch(dc: HDC, r: RECT, through: &[u32], origin: (i32, i32)) {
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
            alpha(std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize), through, KEPT, (origin.0 + r.left, origin.1 + r.top, w));
            BitBlt(dc, r.left, r.top, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
        }
        DeleteDC(mem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_survive_the_file_and_are_found_by_place() {
        let screen = |x, c: u8| Screen { at: (x, 0), size: (16, 16), w: 2, h: 2, bgra: [c, c, c, 255].repeat(4) };
        let read = unpack(&pack(&[screen(0, 10), screen(16, 200)])).unwrap();
        assert_eq!((behind(&read, 3, 3), behind(&read, 20, 3)), (0x0A0A0A, 0xC8C8C8));
        assert!(unpack(&pack(&[screen(0, 1)])[..20]).is_none() && unpack(&[]).is_none());
    }
}
