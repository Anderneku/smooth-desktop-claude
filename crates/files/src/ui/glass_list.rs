//! The file list and its header on glass. The list paints itself into a picture, the glass is let through the ground
//! of that picture, and the picture goes to the screen at once. It runs before everything else on the list, so nothing
//! reaches the screen half done; lists on glass therefore do not slide, they jump.
use super::*;
use winrust_common::frost;

/// Whether the window of `list` has glass.
pub(crate) unsafe fn on(list: HWND) -> bool {
    !desk() && frost::on(GetAncestor(list, GA_ROOT))
}

pub(crate) unsafe extern "system" fn sub(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if !on(h) {
        return DefSubclassProc(h, m, wp, lp);
    }
    match m {
        WM_ERASEBKGND => 1,
        WM_PAINT if wp == 0 => {
            paint(h);
            0
        }
        // what is scrolled by moving pixels would take the old glass along
        WM_MOUSEWHEEL | WM_VSCROLL | WM_HSCROLL | LVM_SCROLL => {
            let done = DefSubclassProc(h, m, wp, lp);
            InvalidateRect(h, ptr::null(), 0);
            done
        }
        _ => DefSubclassProc(h, m, wp, lp),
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
            frost::alpha(pixels, &[listbg(), pal().bg], frost::kept(GetAncestor(h, GA_ROOT)), (at.0, at.1, r.right));
            BitBlt(window, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(picture as HGDIOBJ);
        }
        DeleteDC(dc);
    }
    EndPaint(h, &ps);
}
