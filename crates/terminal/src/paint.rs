//! Drawing: the tabs and the grid of characters, into one picture that is copied to the window at once.
use crate::{App, Hot};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use winrust_common::style::{mix, pal, rgb, style};

/// The sixteen colours programs name, on dark and on light ground.
const DARK: [u32; 16] = [0x2e2e36, 0xf7768e, 0x6fd58a, 0xe6c06a, 0x7aa2f7, 0xbb9af7, 0x62cfe0, 0xc8c8d2, 0x6b6b7a, 0xff94a6, 0x8ef0a6, 0xffd98a, 0x9dbcff, 0xd2b8ff, 0x8ce8f5, 0xffffff];
const LIGHT: [u32; 16] = [0x1f1f24, 0xc4264a, 0x1c7c3c, 0x8a6200, 0x2458c4, 0x7b3fc0, 0x0b7285, 0x6b6b73, 0x55555e, 0xd83a5e, 0x23914a, 0xa37400, 0x2f6ae0, 0x8e50d8, 0x0f869c, 0x2a2a30];

/// `0xRRGGBB` as GDI wants it.
fn hex(c: u32) -> u32 {
    rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn color(c: vt100::Color, default: u32, bold: bool, light: bool) -> u32 {
    let named = if light { &LIGHT } else { &DARK };
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => rgb(r, g, b),
        vt100::Color::Idx(i) if i < 16 => hex(named[usize::from(if bold && i < 8 { i + 8 } else { i })]),
        vt100::Color::Idx(i) if i < 232 => {
            let step = |n: u8| if n == 0 { 0 } else { 55 + n * 40 };
            let i = i - 16;
            rgb(step(i / 36), step(i / 6 % 6), step(i % 6))
        }
        vt100::Color::Idx(i) => {
            let v = 8 + (i - 232) * 10;
            rgb(v, v, v)
        }
    }
}

/// What the terminal is written on: the dark theme's ground, taken further towards black.
pub fn ground() -> u32 {
    let p = pal();
    if style().light() { p.bg } else { mix(p.bg, 0, 0.45) }
}

unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    unsafe {
        SetBkColor(dc, c);
        ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, null(), 0, null());
    }
}

/// A smooth rounded rectangle.
unsafe fn round(dc: HDC, r: RECT, c: u32, radius: i32) {
    unsafe {
        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
            return fill(dc, r, c);
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let mut path: *mut GpPath = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let d = (radius * 2).min(r.right - r.left).min(r.bottom - r.top) as f32;
        let (x, y, w, h) = (r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut brush: *mut GpSolidFill = null_mut();
        let argb = 0xFF00_0000 | (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
        GdipCreateSolidFill(argb, &mut brush);
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
    }
}

unsafe fn label(dc: HDC, s: &str, mut r: RECT, font: HFONT, c: u32, how: u32) {
    unsafe {
        let text: Vec<u16> = s.encode_utf16().collect();
        SelectObject(dc, font);
        SetTextColor(dc, c);
        SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut r, how | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    }
}

/// Everything below the title bar; `dc` has its origin there.
pub unsafe fn draw(app: &App, h: HWND, dc: HDC, width: i32, height: i32) {
    unsafe {
        let p = pal();
        let light = style().light();
        let ground = ground();
        fill(dc, RECT { left: 0, top: 0, right: width, bottom: height }, ground);

        // tabs
        let l = app.layout(width);
        for (i, r) in l.tabs.iter().enumerate() {
            let on = i == app.active;
            let hot = app.hot == Hot::Tab(i) || app.hot == Hot::Close(i);
            if on || hot {
                round(dc, *r, if on { p.active } else { p.hover }, app.px(12));
            }
            let text = RECT { left: r.left + app.px(14), right: r.right - app.px(32), ..*r };
            label(dc, app.tabs[i].name, text, app.ui_font, if on { p.text } else { p.dim }, DT_LEFT);
            let x = l.closes[i];
            if app.hot == Hot::Close(i) {
                round(dc, x, mix(p.active, p.text, 0.14), app.px(8));
            }
            label(dc, "\u{E8BB}", x, app.small_icons, p.dim, DT_CENTER);
        }
        for (r, glyph, hot) in [(l.add, "\u{E710}", Hot::Add), (l.choose, "\u{E70D}", Hot::Choose)] {
            if app.hot == hot {
                round(dc, r, p.hover, app.px(10));
            }
            label(dc, glyph, r, app.icons, p.text, DT_CENTER);
        }

        // the grid
        let Some(tab) = app.tabs.get(app.active) else { return menu(app, dc, width, ground) };
        let screen = tab.parser.screen();
        let (rows, cols) = screen.size();
        let (ox, oy) = app.origin();
        let (cw, ch) = (app.cell.0, app.cell.1);
        SetBkMode(dc, TRANSPARENT as i32);
        for row in 0..rows {
            let y = oy + i32::from(row) * ch;
            if y >= height {
                break;
            }
            let mut col = 0;
            while col < cols {
                let look = |c: u16| {
                    let cell = screen.cell(row, c)?;
                    let mut fg = color(cell.fgcolor(), p.text, cell.bold(), light);
                    let mut bg = color(cell.bgcolor(), ground, false, light);
                    if cell.inverse() {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                    if cell.dim() {
                        fg = mix(fg, ground, 0.4);
                    }
                    if app.selected(row, c) {
                        bg = p.active;
                    }
                    Some((fg, bg, cell.bold(), cell.underline()))
                };
                let Some(now) = look(col) else { break };
                let start = col;
                // cells that look alike are written at once, each character on its own place in the grid
                let (mut text, mut steps): (Vec<u16>, Vec<i32>) = (vec![], vec![]);
                while col < cols && look(col) == Some(now) {
                    let Some(cell) = screen.cell(row, col) else { break };
                    if !cell.is_wide_continuation() {
                        let s = if cell.has_contents() { cell.contents() } else { " " };
                        let wide = if cell.is_wide() { 2 * cw } else { cw };
                        for (n, unit) in s.encode_utf16().enumerate() {
                            text.push(unit);
                            steps.push(if n == 0 { wide } else { 0 });
                        }
                    }
                    col += 1;
                }
                let (fg, bg, bold, underline) = now;
                let r = RECT { left: ox + i32::from(start) * cw, top: y, right: ox + i32::from(col) * cw, bottom: y + ch };
                if bg != ground {
                    fill(dc, r, bg);
                }
                SelectObject(dc, if bold { app.bold_font } else { app.font });
                SetTextColor(dc, fg);
                if !text.is_empty() {
                    ExtTextOutW(dc, r.left, y, 0, null(), text.as_ptr(), text.len() as u32, steps.as_ptr());
                }
                if underline {
                    fill(dc, RECT { top: r.bottom - app.px(1).max(1), ..r }, fg);
                }
                SetBkMode(dc, TRANSPARENT as i32);
            }
        }
        if !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            let (x, y) = (ox + i32::from(col) * cw, oy + i32::from(row) * ch);
            let focused = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == h;
            let bar = if focused { RECT { left: x, top: y, right: x + app.px(2).max(2), bottom: y + ch } } else { RECT { left: x, top: y + ch - app.px(2).max(2), right: x + cw, bottom: y + ch } };
            fill(dc, bar, p.accent);
        }
        menu(app, dc, width, ground);
    }
}

/// The list of shells, over everything, shaped like the menus of the bar.
unsafe fn menu(app: &App, dc: HDC, width: i32, ground: u32) {
    let Some(marked) = app.menu else { return };
    unsafe {
        let p = pal();
        let (panel, rows) = app.menu_rects(width);
        let inner = RECT { left: panel.left + 1, top: panel.top + 1, right: panel.right - 1, bottom: panel.bottom - 1 };
        round(dc, panel, mix(ground, p.text, 0.16), app.px(16));
        round(dc, inner, mix(ground, p.text, 0.07), app.px(16) - 1);
        for (i, (r, shell)) in rows.iter().zip(&app.shells).enumerate() {
            if i == marked {
                round(dc, *r, p.active, app.px(11));
            }
            let glyph = RECT { left: r.left + app.px(8), right: r.left + app.px(32), ..*r };
            label(dc, "\u{E756}", glyph, app.icons, p.dim, DT_CENTER);
            label(dc, shell.name, RECT { left: glyph.right + app.px(10), ..*r }, app.ui_font, p.text, DT_LEFT);
        }
    }
}
