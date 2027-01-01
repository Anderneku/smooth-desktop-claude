//! The file list and its header on glass. The list paints itself into a picture, the glass is let through the ground
//! of that picture, and the picture goes to the screen at once. It runs before everything else on the list, so nothing
//! reaches the screen half done; lists on glass therefore do not slide, they jump.
use super::*;
use winrust_common::frost;

/// Whether the window of `list` has glass.
pub(crate) unsafe fn on(list: HWND) -> bool {
    !desk() && frost::on(GetAncestor(list, GA_ROOT))
}

/// Runs after everything else and keeps the pointer's moves from the list itself. Windows would fade its own hover in and
/// out, painting straight to the screen, which leaves grey rows on glass. The rows draw their own hover.
pub(crate) unsafe extern "system" fn quiet(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    const WM_MOUSEHOVER: u32 = 0x02A1;
    // with a button held it is a drag, which the list has to see
    let pressed = wp & 0x13 != 0;
    if matches!(m, WM_MOUSEMOVE | WM_MOUSEHOVER) && !pressed && winrust_common::home::look().is_some() {
        return 0;
    }
    DefSubclassProc(h, m, wp, lp)
}

pub(crate) unsafe extern "system" fn sub(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if !on(h) {
        if m == WM_PAINT { double_buffer(h, true); }
        return DefSubclassProc(h, m, wp, lp);
    }
    match m {
        WM_ERASEBKGND => 1,
        WM_PAINT if wp == 0 => {
            double_buffer(h, false);
            paint(h);
            0
        }
        // The list scrolls by sliding what is on the screen, glass and all, and only then draws what is new: the
        // wallpaper would be seen to jump. So it scrolls unseen, and the whole of it is drawn once, in place.
        WM_MOUSEWHEEL | WM_VSCROLL | WM_HSCROLL | LVM_SCROLL | LVM_ENSUREVISIBLE => still(h, m, wp, lp),
        // the arrows, Page Up and Down, Home and End
        WM_KEYDOWN if (0x21..=0x28).contains(&wp) => still(h, m, wp, lp),
        _ => {
            let done = DefSubclassProc(h, m, wp, lp);
            // window messages only: asking the list is a message too
            if m < WM_USER { forget_hot(h); }
            done
        }
    }
}

/// After scrolling, and on timers of its own, the list marks the row under the pointer by itself and paints that mark
/// straight to the screen, past the glass. The mark is taken back at once and the list drawn again; the rows show
/// their own hover.
unsafe fn forget_hot(h: HWND) {
    // a header has neither
    if SendMessageW(h, LVM_GETHEADER, 0, 0) != 0 && SendMessageW(h, LVM_GETHOTITEM, 0, 0) != -1 {
        SendMessageW(h, LVM_SETHOTITEM, usize::MAX, 0);
        InvalidateRect(h, ptr::null(), 0);
    }
}

unsafe fn still(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // turning drawing back on would show a list that was hidden
    if IsWindowVisible(h) == 0 {
        return DefSubclassProc(h, m, wp, lp);
    }
    SendMessageW(h, WM_SETREDRAW, 0, 0);
    let done = DefSubclassProc(h, m, wp, lp);
    // while it still cannot draw, so that no mark of its own shows
    if SendMessageW(h, LVM_GETHOTITEM, 0, 0) != -1 {
        SendMessageW(h, LVM_SETHOTITEM, usize::MAX, 0);
    }
    SendMessageW(h, WM_SETREDRAW, 1, 0);
    // the scroll bar too, and the headings when it went sideways
    windows_sys::Win32::Graphics::Gdi::RedrawWindow(h, ptr::null(), ptr::null_mut(), windows_sys::Win32::Graphics::Gdi::RDW_INVALIDATE | windows_sys::Win32::Graphics::Gdi::RDW_FRAME | windows_sys::Win32::Graphics::Gdi::RDW_ALLCHILDREN | windows_sys::Win32::Graphics::Gdi::RDW_UPDATENOW);
    done
}

/// With its own double buffer the list fades selections and hovers in by painting straight to the screen, past the
/// glass. On glass the picture here is the buffer. (The header has no such style and ignores the question.)
unsafe fn double_buffer(h: HWND, wanted: bool) {
    if SendMessageW(h, LVM_GETHEADER, 0, 0) == 0 { return; }
    let has = SendMessageW(h, LVM_GETEXTENDEDLISTVIEWSTYLE, 0, 0) as u32 & LVS_EX_DOUBLEBUFFER != 0;
    if has != wanted {
        SendMessageW(h, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_DOUBLEBUFFER as usize, if wanted { LVS_EX_DOUBLEBUFFER as isize } else { 0 });
    }
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let window = BeginPaint(h, &mut ps);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    if r.right > 0 && r.bottom > 0 {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (r.right, -r.bottom);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let mut bits = ptr::null_mut();
        let dc = CreateCompatibleDC(window);
        let picture = CreateDIBSection(window, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if !picture.is_null() {
            let old = SelectObject(dc, picture as HGDIOBJ);
            fill_rect_solid(dc, &r, listbg());
            SendMessageW(h, WM_PRINTCLIENT, dc as usize, 0x4 /* PRF_CLIENT */);
            GdiFlush();
            let at = frost::origin(h);
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (r.right * r.bottom) as usize);
            frost::alpha_upright(pixels, &[listbg(), pal().bg], frost::kept(GetAncestor(h, GA_ROOT)), (at.0, at.1, r.right), r.bottom);
            let header = SendMessageW(h, LVM_GETHEADER, 0, 0) as HWND;
            if !header.is_null() && IsWindowVisible(header) != 0 {
                let mut hr: RECT = std::mem::zeroed();
                GetWindowRect(header, &mut hr);
                let from = frost::origin(h);
                ExcludeClipRect(window, hr.left - from.0, hr.top - from.1, hr.right - from.0, hr.bottom - from.1);
            }
            BitBlt(window, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(picture as HGDIOBJ);
        }
        DeleteDC(dc);
    }
    EndPaint(h, &ps);
}
