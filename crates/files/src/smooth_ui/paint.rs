//! Direct2D painting and hit testing for the folder browser.
use crate::smooth_ui::icons;
use crate::smooth_ui::model::{
    self, item_rect_in_content, nav_item_height, FileEntry, Hit,
    Layout, NavEntry, SortCol, TabState, ViewMode,
};
use crate::smooth_ui::theme::{color_from_colorref, SmoothTheme};
use crate::smooth_ui::thumbs::ThumbCache;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_shapes::color::{rgb, Color, Palette};
use smooth_shapes::{rect, Rect};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn display_name(entry: &FileEntry, extensions: bool) -> &str {
    if extensions || entry.is_dir { return &entry.name; }
    std::path::Path::new(&entry.name).file_stem().and_then(|s| s.to_str()).unwrap_or(&entry.name)
}

pub struct PaintCtx<'a> {
    pub hwnd: isize,
    pub theme: &'a SmoothTheme,
    pub layout: &'a mut Layout,
    pub tabs: &'a [TabState],
    pub active_tab: usize,
    pub nav_items: &'a [NavEntry],
    pub folded_sections: u8,
    pub entries: &'a [FileEntry],
    pub view: ViewMode,
    pub zoom: f32,
    pub compact: bool,
    pub default_icons: bool,
    pub show_extensions: bool,
    pub is_this_pc: bool,
    pub is_loading: bool,
    pub is_searching: bool,
    pub search_query: &'a str,
    pub sort_col: SortCol,
    pub sort_asc: bool,
    pub hot: &'a Hit,
    pub pressed: &'a Hit,
    pub selected: &'a BTreeSet<PathBuf>,
    pub cut_paths: &'a BTreeSet<PathBuf>,
    pub scroll_y: f32,
    pub nav_scroll_y: f32,
    pub address_editing: bool,
    pub address_text: &'a str,
    pub address_caret: usize,
    pub rename_idx: Option<usize>,
    pub rename_text: &'a str,
    pub rename_caret: usize,
    pub show_details: bool,
    pub maximized: bool,
    pub focused: bool,
    pub status_override: Option<&'a str>,
    pub marquee: Option<Rect>,
    pub thumbs: &'a mut ThumbCache,
    pub title: &'a str,
    pub can_back: bool,
    pub can_fwd: bool,
}

fn txt(p: &Painter, s: &str, r: Rect, size: f32, weight: u16, color: Color, align: Align) {
    p.text(s, r, TextStyle { size, weight, align, color, wrap: false });
}

fn txt_wrap(p: &Painter, s: &str, r: Rect, size: f32, weight: u16, color: Color, align: Align) {
    p.text(s, r, TextStyle { size, weight, align, color, wrap: true });
}

/// Crisp Smooth-style vector folder (matches `docs/images/files.webp`, infinitely scalable on GPU!).
pub fn draw_folder_art(p: &Painter, r: Rect) {
    let w = r.w.min(r.h);
    let h = w * 0.80;
    let x = r.cx() - w * 0.5;
    let y = r.cy() - h * 0.46;
    let rad = (w * 0.08).max(2.0);
    // Back plate + tab.
    let tab_w = w * 0.40;
    let tab_h = h * 0.16;
    p.fill(rect(x, y, tab_w, tab_h + rad), rad, rgb(0xF5B731));
    p.fill(rect(x, y + tab_h * 0.55, w, h - tab_h * 0.55), rad, rgb(0xF3B02A));
    // Subtle inner sheet peek.
    let sheet_inset = w * 0.07;
    p.fill(rect(x + sheet_inset, y + h * 0.17, w - sheet_inset * 2.0, h * 0.25), (rad * 0.5).max(1.0), Color::WHITE.alpha(0.75));
    // Front bright flap gradient.
    let flap_y = y + h * 0.22;
    p.fill_gradient(
        rect(x, flap_y, w, y + h - flap_y),
        rad,
        &[(0.0, rgb(0xFFE07D)), (1.0, rgb(0xFBC344))],
        false,
    );
    // Subtle top sheen line on front flap.
    p.fill(rect(x + rad * 0.5, flap_y + 1.0, (w - rad).max(0.0), 1.0), 0.5, Color::WHITE.alpha(0.35));
}

/// Smooth Desktop sleek rounded pill progress bar for drive storage (replaces old WinRust flat grey bar!).
pub fn draw_drive_bar(p: &Painter, r: Rect, c: &Palette, free: u64, total: u64) {
    if total == 0 || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let rad = r.h * 0.5;
    let used = (1.0 - (free as f64 / total as f64)).clamp(0.0, 1.0) as f32;
    p.fill(r, rad, c.track);
    let fill_w = (r.w * used).max(r.h).min(r.w);
    let col = if used > 0.90 { c.bad } else { c.accent };
    p.fill(rect(r.x, r.y, fill_w, r.h), rad, col);
}

pub fn paint_chrome(p: &mut Painter, cx: &mut PaintCtx<'_>) {
    let c = cx.theme.palette;
    draw_caption(p, cx, &c);
    draw_tabs(p, cx, &c);
    draw_toolbar(p, cx, &c);
    draw_address_bar(p, cx, &c);

    // Subtle hairline separating top chrome from body.
    p.fill(rect(0.0, cx.layout.list_area.y - 1.0, cx.layout.win.w, 1.0), 0.0, c.line);

    if cx.layout.sidebar.w > 0.0 {
        let sx = cx.layout.sidebar.right();
        let split_col = if matches!(cx.hot, Hit::NavSplitter) || matches!(cx.pressed, Hit::NavSplitter) {
            c.accent.alpha(0.85)
        } else {
            c.line
        };
        p.fill(rect(sx, cx.layout.sidebar.y, 1.0, cx.layout.sidebar.h), 0.0, split_col);
    }

    draw_file_headers(p, cx, &c);

    if cx.layout.details_pane.w > 0.0 {
        let dx = cx.layout.details_pane.x - 1.0;
        let split_col = if matches!(cx.hot, Hit::DetailsSplitter) || matches!(cx.pressed, Hit::DetailsSplitter) {
            c.accent.alpha(0.85)
        } else {
            c.line
        };
        p.fill(rect(dx, cx.layout.details_pane.y, 1.0, cx.layout.details_pane.h), 0.0, split_col);
        draw_details_pane(p, cx, &c);
    }

    draw_status_bar(p, cx, &c);
}

/// Paints the sidebar content in local coordinates `(0, 0, sb.w, total_h)` for GPU-compositor scrolling.
pub fn paint_sidebar_local(p: &mut Painter, cx: &mut PaintCtx<'_>) {
    let c = cx.theme.palette;
    let sb = cx.layout.sidebar;
    if sb.w <= 0.0 {
        return;
    }
    let cur_dir = cx.tabs.get(cx.active_tab).map(|t| t.dir.as_path());
    let mut y = 6.0;
    for (i, it) in cx.nav_items.iter().enumerate() {
        let h = nav_item_height(it);
        let row = rect(8.0, y, (sb.w - 16.0).max(0.0), h);
        y += h;
        let hot = matches!(cx.hot, Hit::NavItem(k) if *k == i);
        if it.is_header {
            let hr = rect(row.x, row.bottom() - 28.0, row.w, 26.0);
            if hot {
                p.fill(hr, 8.0, c.glow);
            }
            let folded = it.section.is_some_and(|s| cx.folded_sections & (1 << s as u8) != 0);
            let mut q = hr.inset(10.0, 0.0);
            let chev = q.cut_right(16.0);
            p.icon_mid(if folded { icons::CHEV_RIGHT } else { icons::CHEV_DOWN }, chev, 9.5, if hot { c.text } else { c.faint });
            txt(p, &it.title, q, 11.5, 600, if hot { c.text } else { c.faint }, Align::Left);
            continue;
        }

        let active = cur_dir.is_some_and(|d| d == it.path.as_path());
        let card = row.inset(0.0, 2.0);
        if active {
            p.fill(card, 9.0, c.raised);
            p.fill(rect(card.x + 2.0, card.y + 9.0, 3.0, (card.h - 18.0).max(4.0)), 1.5, c.accent);
        } else if hot {
            p.fill(card, 9.0, c.glow);
        }

        let line = rect(card.x + 12.0, card.y, (card.w - 22.0).max(0.0), if it.cap.is_some() { 26.0 } else { card.h });
        let icon_r = rect(line.x, line.cy() - 9.0, 18.0, 18.0);
        let icon_col = if active { c.accent } else if let Some(col) = it.color_label { color_from_colorref(col) } else { c.dim };
        if cx.default_icons && it.path.is_absolute() && !crate::is_network(&it.path) {
            if let Some(bmp) = cx.thumbs.get_or_request(cx.hwnd, &it.path, &it.title, true, 0, 0, true) {
                p.image_fit(&bmp, icon_r, 1.0);
            } else {
                p.icon_mid(it.glyph, icon_r, 15.0, icon_col);
            }
        } else {
            p.icon_mid(it.glyph, icon_r, 15.0, icon_col);
        }

        let text_x = icon_r.right() + 10.0;
        let mut text_right = line.right();
        if it.pinned {
            p.icon_mid(icons::PIN, rect(text_right - 14.0, line.y, 14.0, line.h), 10.0, c.faint);
            text_right -= 18.0;
        }
        txt(p, &it.title, rect(text_x, line.y, (text_right - text_x).max(0.0), line.h), 13.0, if active { 600 } else { 400 }, if active || hot { c.text } else { c.dim }, Align::Left);

        if let Some((free, total)) = it.cap {
            let bar_r = rect(text_x, card.y + 28.0, (card.right() - text_x - 10.0).max(16.0), 5.0);
            draw_drive_bar(p, bar_r, &c, free, total);
            let free_s = model::format_drive_free(free, total);
            txt(p, &free_s, rect(text_x, bar_r.bottom() + 3.0, bar_r.w, 16.0), 11.0, 400, c.faint, Align::Left);
        }
    }
}

/// Paints a vertical strip `[strip_y, strip_y + strip_h)` of the file list in local strip coordinates.
pub fn paint_list_strip(p: &mut Painter, cx: &mut PaintCtx<'_>, strip_y: f32, strip_h: f32) {
    let c = cx.theme.palette;
    let area = cx.layout.content_rect;
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }

    if cx.entries.is_empty() {
        if strip_y > 0.0 {
            return;
        }
        let (glyph, title, sub) = if cx.is_loading {
            (icons::FOLDER, "Loading…", "Reading folder contents")
        } else if cx.is_searching {
            (icons::SEARCH, "Nothing found", "Try a different search term")
        } else {
            (icons::FOLDER, "This folder is empty", "Create a new item or drop files here")
        };
        let box_r = rect(0.0, 0.0, area.w, area.h).center((area.w - 48.0).max(120.0), 84.0);
        p.icon_mid(glyph, rect(box_r.x, box_r.y, box_r.w, 28.0), 24.0, c.faint);
        txt(p, title, rect(box_r.x, box_r.y + 34.0, box_r.w, 22.0), 14.0, 600, c.dim, Align::Center);
        txt(p, sub, rect(box_r.x, box_r.y + 56.0, box_r.w, 18.0), 12.0, 400, c.faint, Align::Center);
        return;
    }

    let count = cx.entries.len();
    let cw = cx.layout.col_widths;
    let win_top = strip_y - 24.0;
    let win_bot = strip_y + strip_h + 24.0;

    for (i, entry) in cx.entries.iter().enumerate() {
        let local_r = item_rect_in_content(i, area.w, area.h, cx.view, cx.zoom, cx.compact, cx.is_this_pc, count);
        if local_r.bottom() < win_top || local_r.y > win_bot {
            continue;
        }
        let r = rect(local_r.x, local_r.y - strip_y, local_r.w, local_r.h);
        let sel = cx.selected.contains(&entry.path);
        let hot = matches!(cx.hot, Hit::Item(k) if *k == i);
        let is_cut = cx.cut_paths.contains(&entry.path);
        let renaming = cx.rename_idx == Some(i);

        match cx.view {
            ViewMode::Details => draw_details_row(p, cx, &c, entry, r, cw, sel, hot, is_cut, renaming),
            ViewMode::Icons if cx.is_this_pc => draw_drive_tile(p, cx, &c, entry, r, sel, hot),
            ViewMode::Icons => draw_icon_tile(p, cx, &c, entry, r, sel, hot, is_cut, renaming),
            ViewMode::List => draw_list_item(p, cx, &c, entry, r, sel, hot, is_cut, renaming),
        }
    }

    if let Some(m) = cx.marquee {
        let lm = rect(m.x - area.x, m.y - area.y + cx.scroll_y - strip_y, m.w, m.h);
        p.fill(lm, 4.0, c.accent.alpha(0.14));
        p.stroke(lm, 4.0, 1.0, c.accent.alpha(0.55));
    }
}

fn draw_file_headers(p: &mut Painter, cx: &PaintCtx<'_>, c: &Palette) {
    let la = cx.layout.list_area;
    if la.w <= 0.0 || la.h <= 0.0 || cx.view != ViewMode::Details || cx.layout.header_rect.h <= 0.0 {
        return;
    }
    let hr = cx.layout.header_rect;
    let cw = cx.layout.col_widths;
    p.clip(la);
    let cols = [
        (SortCol::Name, "Name", cw[0]),
        (SortCol::Modified, if cx.is_this_pc { "Free space" } else { "Date modified" }, cw[1]),
        (SortCol::Type, "Type", cw[2]),
        (SortCol::Size, if cx.is_this_pc { "Total size" } else { "Size" }, cw[3]),
    ];
    let mut x = hr.x + model::LIST_PAD + 8.0;
    for (col, label, w) in cols {
        if w <= 0.0 {
            continue;
        }
        let cr = rect(x, hr.y, w, hr.h);
        let hot = matches!(cx.hot, Hit::HeaderCol(sc) if *sc == col);
        let sorted = !cx.is_this_pc && cx.sort_col == col;
        if hot {
            p.fill(cr.inset(2.0, 4.0), 6.0, c.glow);
        }
        let mut q = cr.inset(8.0, 0.0);
        if sorted {
            let chev = q.cut_right(14.0);
            p.icon_mid(if cx.sort_asc { icons::CHEV_UP } else { icons::CHEV_DOWN }, chev, 8.5, c.dim);
        }
        txt(p, label, q, 12.0, if sorted { 600 } else { 400 }, if sorted || hot { c.text } else { c.faint }, Align::Left);
        x += w;
    }
    p.fill(rect(hr.x + 10.0, hr.bottom() - 1.0, (hr.w - 20.0).max(0.0), 1.0), 0.0, c.line);
    p.unclip();
}

fn draw_caption(p: &Painter, cx: &PaintCtx<'_>, c: &Palette) {
    let r = cx.layout.caption;
    // Small Smooth folder accent icon + title.
    let icon_r = rect(r.x + 12.0, r.cy() - 8.0, 16.0, 16.0);
    draw_folder_art(p, icon_r);
    let title_col = if cx.focused { c.text } else { c.dim };
    txt(p, cx.title, rect(icon_r.right() + 8.0, r.y, (cx.layout.cap_min.x - icon_r.right() - 16.0).max(0.0), r.h), 12.5, 400, title_col, Align::Left);

    for (hit, glyph, br, is_close) in [
        (Hit::CaptionMin, icons::MINIMIZE, cx.layout.cap_min, false),
        (Hit::CaptionMax, if cx.maximized { icons::RESTORE } else { icons::MAXIMIZE }, cx.layout.cap_max, false),
        (Hit::CaptionClose, icons::CLOSE, cx.layout.cap_close, true),
    ] {
        let is_hot = *cx.hot == hit;
        let is_down = *cx.pressed == hit;
        if is_hot || is_down {
            let bg = if is_close {
                rgb(0xC42B1C).alpha(if is_down { 0.85 } else { 1.0 })
            } else if is_down {
                c.track
            } else {
                c.glow
            };
            p.fill(br, 0.0, bg);
        }
        let fg = if is_close && (is_hot || is_down) {
            Color::WHITE
        } else if is_hot {
            c.text
        } else {
            title_col
        };
        if is_close {
            p.cross(br.cx(), br.cy(), 4.5, 1.15, fg);
        } else {
            p.icon_mid(glyph, br, 10.0, fg);
        }
    }
}

fn draw_tabs(p: &mut Painter, cx: &PaintCtx<'_>, c: &Palette) {
    let now = std::time::Instant::now();
    let radius: f32 = if cx.theme.square { 0.0 } else { 10.0 };
    for (slot, tr) in cx.layout.tabs.iter().enumerate() {
        let i = cx.layout.first_tab + slot;
        let tab = &cx.tabs[i];
        let active = i == cx.active_tab;
        let is_hot = matches!(cx.hot, Hit::Tab(k) if *k == i) || matches!(cx.hot, Hit::TabClose(k) if *k == i);
        let on = tab.active.value(now).clamp(0.0, 1.0);
        let hot = tab.hover.value(now).clamp(0.0, 1.0);
        let shown = tab.reveal.value(now).clamp(0.0, 1.0);
        let face = rect(tr.x, tr.y, tr.w * shown, tr.h);
        if face.w <= 2.0 || face.h <= 2.0 { continue; }
        let radius = radius.min(face.w * 0.5);
        let pressed = matches!(cx.pressed, Hit::Tab(k) if *k == i);
        let fill = c.glow.alpha(c.glow.a * hot).mix(c.raised, on);
        if fill.a > 0.0 { p.fill(face, radius, fill.alpha(fill.a * shown)); }
        if pressed { p.fill(face, radius, c.accent.alpha(0.09)); }
        let edge = c.text.alpha(0.22).mix(c.line, on);
        p.stroke(face.inset(0.5, 0.5), (radius - 0.5).max(0.0), 1.0, edge.alpha(edge.a * shown));
        if shown < 1.0 { p.clip(face); }
        let mut inner = tr.inset(12.0, 0.0);
        if let Some(col_ref) = tab.color_label {
            let dot = inner.cut_left(14.0);
            p.circle(dot.cx(), dot.cy(), 4.0, color_from_colorref(col_ref));
            inner.cut_left(4.0);
        }
        let close_r = cx.layout.tab_closes[slot];
        if close_r.w > 0.0 {
            inner.w = (inner.w - 22.0).max(0.0);
        }
        let fg = if active { c.text } else if is_hot { c.text.alpha(0.9) } else { c.dim };
        txt(p, &tab.title, inner, 12.5, if active { 600 } else { 400 }, fg, Align::Left);
        if close_r.w > 0.0 && (active || is_hot) {
            let c_hot = matches!(cx.hot, Hit::TabClose(k) if *k == i);
            if c_hot {
                p.fill(close_r, 6.0, c.track);
            }
            p.cross(close_r.cx(), close_r.cy(), 3.8, 1.1, if c_hot { c.text } else { c.dim });
        }
        if shown < 1.0 { p.unclip(); }
    }
    let plus = cx.layout.new_tab;
    let p_hot = matches!(cx.hot, Hit::NewTab);
    if p_hot {
        p.fill(plus, 9.0, c.glow);
    }
    p.icon_mid(icons::ADD, plus, 12.5, if p_hot { c.text } else { c.dim });
}

fn draw_icon_btn(p: &Painter, r: Rect, glyph: char, c: &Palette, enabled: bool, active: bool, hot: bool, down: bool) {
    if r.w <= 0.0 {
        return;
    }
    let rad = 9.0;
    if active {
        p.fill(r, rad, c.accent.alpha(if hot { 0.28 } else { 0.20 }));
    } else if down {
        p.fill(r, rad, c.track);
    } else if hot && enabled {
        p.fill(r, rad, c.glow);
    }
    let fg = if !enabled {
        c.faint
    } else if active {
        c.accent
    } else if hot {
        c.text
    } else {
        c.dim
    };
    p.icon_mid(glyph, r, 14.5, fg);
}

fn draw_toolbar(p: &Painter, cx: &PaintCtx<'_>, c: &Palette) {
    let l = &*cx.layout;
    draw_icon_btn(p, l.back, icons::BACK, c, cx.can_back, false, *cx.hot == Hit::Back, *cx.pressed == Hit::Back);
    draw_icon_btn(p, l.fwd, icons::FORWARD, c, cx.can_fwd, false, *cx.hot == Hit::Forward, *cx.pressed == Hit::Forward);
    draw_icon_btn(p, l.up, icons::UP, c, true, false, *cx.hot == Hit::Up, *cx.pressed == Hit::Up);
    draw_icon_btn(p, l.refresh, icons::REFRESH, c, true, false, *cx.hot == Hit::Refresh, *cx.pressed == Hit::Refresh);

    if l.new_btn.w > 0.0 {
        let hot = *cx.hot == Hit::NewBtn;
        let down = *cx.pressed == Hit::NewBtn;
        if down {
            p.fill(l.new_btn, 9.0, c.track);
        } else if hot {
            p.fill(l.new_btn, 9.0, c.glow);
        } else {
            p.fill(l.new_btn, 9.0, c.well);
        }
        let mut q = l.new_btn.inset(10.0, 0.0);
        p.icon_mid(icons::ADD, q.cut_left(16.0), 13.0, c.text);
        q.cut_left(5.0);
        let chev = q.cut_right(14.0);
        p.icon_mid(icons::CHEV_DOWN, chev, 9.5, c.dim);
        txt(p, "New", q, 13.0, 400, c.text, Align::Left);
    }

    let has_sel = !cx.selected.is_empty();
    for (hit, glyph, br, _) in &l.cmds {
        let enabled = match hit {
            Hit::CmdCut | Hit::CmdCopy | Hit::CmdRename | Hit::CmdDelete => has_sel,
            _ => true,
        };
        draw_icon_btn(p, *br, *glyph, c, enabled, false, *cx.hot == *hit, *cx.pressed == *hit);
    }

    draw_icon_btn(p, l.search_btn, icons::SEARCH, c, true, cx.is_searching, *cx.hot == Hit::SearchBtn, *cx.pressed == Hit::SearchBtn);
    let view_glyph = if cx.view == ViewMode::Icons { icons::VIEW_GRID } else { icons::VIEW_DETAILS };
    draw_icon_btn(p, l.view_btn, view_glyph, c, true, false, *cx.hot == Hit::ViewBtn, *cx.pressed == Hit::ViewBtn);
    draw_icon_btn(p, l.details_btn, icons::INFO, c, true, cx.show_details, *cx.hot == Hit::DetailsBtn, *cx.pressed == Hit::DetailsBtn);
    draw_icon_btn(p, l.more_btn, icons::MORE, c, true, false, *cx.hot == Hit::MoreBtn, *cx.pressed == Hit::MoreBtn);
}

fn draw_address_bar(p: &mut Painter, cx: &mut PaintCtx<'_>, c: &Palette) {
    let r = cx.layout.address;
    if r.w <= 0.0 {
        return;
    }
    let bg = cx.theme.surface_pill(cx.address_editing);
    p.fill(r, 11.0, bg);
    if cx.address_editing {
        p.stroke(r, 11.0, 1.2, c.accent.alpha(0.75));
    } else {
        p.stroke(r, 11.0, 1.0, c.line);
    }
    let mut inner = r.inset(11.0, 0.0);
    let icon_g = if cx.address_editing || cx.is_searching { icons::SEARCH } else { icons::FOLDER_OPEN };
    p.icon_mid(icon_g, inner.cut_left(18.0), 14.0, if cx.address_editing { c.accent } else { c.dim });
    inner.cut_left(8.0);

    if cx.address_editing {
        p.clip(inner);
        let text = cx.address_text;
        let shown = if text.is_empty() { "Search or enter path…" } else { text };
        let fg = if text.is_empty() { c.faint } else { c.text };
        txt(p, shown, inner, 13.0, 400, fg, Align::Left);
        let prefix: String = text.chars().take(cx.address_caret).collect();
        let cx_off = p.measure(&prefix, 13.0, 400);
        p.fill(rect(inner.x + cx_off, inner.cy() - 8.5, 1.5, 17.0), 0.75, c.accent);
        p.unclip();
        return;
    }

    if cx.is_searching && !cx.search_query.is_empty() {
        let label = format!("Results for \u{201C}{}\u{201D}", cx.search_query);
        txt(p, &label, inner, 13.0, 400, c.accent, Align::Left);
        return;
    }

    // Measure breadcrumbs from the right so long paths drop leading segments cleanly.
    let chev_w = 16.0;
    let total = cx.layout.crumbs.len();
    let widths: Vec<f32> = cx.layout.crumbs.iter().map(|(_, _, s)| p.measure(s, 13.0, 400) + 14.0).collect();
    let mut first = 0;
    while first + 1 < total {
        let sum: f32 = widths[first..].iter().sum::<f32>() + chev_w * (total - first - 1) as f32;
        if sum <= inner.w {
            break;
        }
        first += 1;
    }
    let mut x = inner.x;
    for (i, (cr_rect, _, label)) in cx.layout.crumbs.iter_mut().enumerate() {
        if i < first {
            *cr_rect = rect(0.0, 0.0, 0.0, 0.0);
            continue;
        }
        let w = widths[i].min((inner.right() - x).max(0.0));
        let item_r = rect(x, r.y + 4.0, w, r.h - 8.0);
        *cr_rect = item_r;
        let is_last = i + 1 == total;
        let hot = matches!(cx.hot, Hit::Crumb(k) if *k == i);
        if hot {
            p.fill(item_r, 7.0, c.glow);
        }
        let fg = if is_last || hot { c.text } else { c.dim };
        txt(p, label, item_r.inset(7.0, 0.0), 13.0, if is_last { 500 } else { 400 }, fg, Align::Left);
        x += w;
        if !is_last && x + chev_w <= inner.right() {
            p.icon_mid(icons::CHEV_RIGHT, rect(x, r.y, chev_w, r.h), 9.5, c.faint);
            x += chev_w;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_details_row(
    p: &mut Painter,
    cx: &mut PaintCtx<'_>,
    c: &Palette,
    entry: &FileEntry,
    r: Rect,
    cw: [f32; 4],
    sel: bool,
    hot: bool,
    is_cut: bool,
    renaming: bool,
) {
    if sel {
        p.fill(r, 9.0, cx.theme.selection_bg(hot));
    } else if hot {
        p.fill(r, 9.0, c.glow);
    }
    let alpha = if is_cut { 0.45 } else { 1.0 };
    let mut x = r.x + 8.0;

    // Column 0: Icon + Name (or inline rename box)
    let icon_r = rect(x + 4.0, r.cy() - 10.0, 20.0, 20.0);
    if let Some(bmp) = cx.thumbs.get_or_request(cx.hwnd, &entry.path, &entry.name, entry.is_dir, entry.modified, entry.size, cx.default_icons) {
        if icons::wants_thumbnail(&entry.name, entry.is_dir) {
            p.image(&bmp, icon_r, 4.0, alpha);
        } else {
            p.image_fit(&bmp, icon_r, alpha);
        }
    } else if entry.is_drive {
        p.icon_mid(icons::DISK, icon_r, 15.0, if sel { c.accent } else { c.dim });
    } else if entry.is_dir {
        draw_folder_art(p, icon_r);
    } else {
        p.icon_mid(icons::file_glyph(&entry.name, false), icon_r, 14.5, c.dim.alpha(c.dim.a * alpha));
    }
    let name_r = rect(icon_r.right() + 10.0, r.y, (cw[0] - 42.0).max(20.0), r.h);
    if renaming {
        draw_inline_rename(p, name_r.inset(0.0, 3.0), cx.rename_text, cx.rename_caret, c);
    } else {
        let col = if entry.hidden { c.dim } else { c.text };
        txt(p, display_name(entry, cx.show_extensions), name_r, 13.0, 400, col.alpha(col.a * alpha), Align::Left);
    }
    x += cw[0];

    // Column 1: Date modified OR Drive usage bar
    if cw[1] > 0.0 {
        let col1 = rect(x + 8.0, r.y, (cw[1] - 16.0).max(0.0), r.h);
        if let Some((free, total)) = entry.drive_cap {
            let bar_w = (col1.w * 0.56).min(100.0).max(36.0);
            let bar_r = rect(col1.x, col1.cy() - 2.5, bar_w, 5.0);
            draw_drive_bar(p, bar_r, c, free, total);
            let free_short = model::format_size(free);
            txt(p, &free_short, rect(bar_r.right() + 8.0, col1.y, (col1.right() - bar_r.right() - 8.0).max(0.0), col1.h), 12.0, 400, c.dim, Align::Left);
        } else if entry.modified > 0 {
            let ds = crate::ui::friendly_date(entry.modified);
            txt(p, &ds, col1, 12.0, 400, c.dim, Align::Left);
        }
        x += cw[1];
    }

    // Column 2: Type
    if cw[2] > 0.0 {
        txt(p, &entry.file_type, rect(x + 8.0, r.y, (cw[2] - 16.0).max(0.0), r.h), 12.0, 400, c.dim, Align::Left);
        x += cw[2];
    }

    // Column 3: Size
    if cw[3] > 0.0 {
        let sz_text = if let Some((_, total)) = entry.drive_cap {
            model::format_size(total)
        } else if entry.is_dir && entry.size == crate::SIZE_UNKNOWN {
            String::new()
        } else {
            model::format_size(entry.size)
        };
        txt(p, &sz_text, rect(x + 8.0, r.y, (cw[3] - 16.0).max(0.0), r.h), 12.0, 400, c.dim, Align::Left);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_icon_tile(
    p: &mut Painter,
    cx: &mut PaintCtx<'_>,
    c: &Palette,
    entry: &FileEntry,
    r: Rect,
    sel: bool,
    hot: bool,
    is_cut: bool,
    renaming: bool,
) {
    if sel {
        p.fill(r, 12.0, cx.theme.selection_bg(hot));
    } else if hot {
        p.fill(r, 12.0, c.glow);
    }
    let alpha = if is_cut { 0.45 } else { 1.0 };
    let icon_size = (r.w - 20.0).min(cx.zoom).max(32.0);
    let pic_r = rect(r.cx() - icon_size * 0.5, r.y + 8.0, icon_size, icon_size);

    if let Some(bmp) = cx.thumbs.get_or_request(cx.hwnd, &entry.path, &entry.name, entry.is_dir, entry.modified, entry.size, cx.default_icons) {
        // Fit preserving aspect ratio with crisp rounded corners — ZERO stretching or ghosting!
        let k = (pic_r.w / bmp.w as f32).min(pic_r.h / bmp.h as f32);
        let fw = bmp.w as f32 * k;
        let fh = bmp.h as f32 * k;
        let draw_r = rect(pic_r.cx() - fw * 0.5, pic_r.bottom() - fh, fw, fh);
        if icons::wants_thumbnail(&entry.name, entry.is_dir) {
            p.image(&bmp, draw_r, 6.0, alpha);
        } else {
            p.image_fit(&bmp, draw_r, alpha);
        }
    } else if entry.is_dir {
        draw_folder_art(p, pic_r);
    } else {
        // Sleek Smooth rounded document tile with Fluent icon inside.
        let card = pic_r.center(icon_size * 0.78, icon_size * 0.88);
        p.fill(card, (icon_size * 0.12).clamp(6.0, 14.0), c.card);
        p.stroke(card, (icon_size * 0.12).clamp(6.0, 14.0), 1.0, c.line);
        p.icon_mid(icons::file_glyph(&entry.name, false), card, (icon_size * 0.36).clamp(16.0, 44.0), c.dim.alpha(c.dim.a * alpha));
    }

    // Subtle Smooth checkbox badge in top-left corner on hover or selection.
    if sel || hot {
        let chk = rect(r.x + 8.0, r.y + 8.0, 18.0, 18.0);
        p.fill(chk, 6.0, if sel { c.accent } else { c.well });
        if !sel {
            p.stroke(chk, 6.0, 1.0, c.dim.alpha(0.5));
        } else {
            p.icon_mid(icons::CHECK, chk, 10.5, c.on_accent);
        }
    }

    // Strictly bounded 2-line label inside card — NEVER clips or bleeds into neighbor row!
    let label_r = rect(r.x + 6.0, pic_r.bottom() + 6.0, (r.w - 12.0).max(0.0), (r.bottom() - pic_r.bottom() - 10.0).max(0.0));
    if renaming {
        draw_inline_rename(p, rect(label_r.x, label_r.y, label_r.w, 26.0), cx.rename_text, cx.rename_caret, c);
    } else {
        let col = if entry.hidden { c.dim } else { c.text };
        txt_wrap(p, display_name(entry, cx.show_extensions), label_r, 12.0, 400, col.alpha(col.a * alpha), Align::Center);
    }
}

fn draw_drive_tile(p: &Painter, cx: &mut PaintCtx<'_>, c: &Palette, entry: &FileEntry, r: Rect, sel: bool, hot: bool) {
    let bg = if sel { cx.theme.selection_bg(hot) } else if hot { c.raised } else { c.card };
    p.fill(r, 14.0, bg);
    p.stroke(r, 14.0, 1.0, if sel { c.accent.alpha(0.55) } else { c.line });

    let mut inner = r.inset(14.0, 12.0);
    let icon_box = inner.cut_left(44.0);
    let icon_r = rect(icon_box.x, icon_box.cy() - 18.0, 36.0, 36.0);
    if cx.default_icons {
        if let Some(bmp) = cx.thumbs.get_or_request(cx.hwnd, &entry.path, &entry.name, true, 0, 0, true) {
            p.image_fit(&bmp, icon_r, 1.0);
        } else {
            p.icon_mid(icons::DISK, icon_r, 28.0, if sel { c.accent } else { c.dim });
        }
    } else {
        p.icon_mid(icons::DISK, icon_r, 28.0, if sel { c.accent } else { c.dim });
    }
    inner.cut_left(8.0);

    let title_r = inner.cut_top(22.0);
    txt(p, &entry.name, title_r, 13.5, 600, c.text, Align::Left);
    if let Some((free, total)) = entry.drive_cap {
        inner.cut_top(6.0);
        let bar_r = inner.cut_top(7.0);
        draw_drive_bar(p, bar_r, c, free, total);
        inner.cut_top(6.0);
        let desc = model::format_drive_free(free, total);
        txt(p, &desc, inner.cut_top(18.0), 11.5, 400, c.dim, Align::Left);
    } else {
        inner.cut_top(4.0);
        txt(p, &entry.file_type, inner.cut_top(18.0), 12.0, 400, c.dim, Align::Left);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_list_item(
    p: &mut Painter,
    cx: &mut PaintCtx<'_>,
    c: &Palette,
    entry: &FileEntry,
    r: Rect,
    sel: bool,
    hot: bool,
    is_cut: bool,
    renaming: bool,
) {
    if sel {
        p.fill(r, 8.0, cx.theme.selection_bg(hot));
    } else if hot {
        p.fill(r, 8.0, c.glow);
    }
    let alpha = if is_cut { 0.45 } else { 1.0 };
    let icon_r = rect(r.x + 8.0, r.cy() - 9.0, 18.0, 18.0);
    if let Some(bmp) = cx.thumbs.get_or_request(cx.hwnd, &entry.path, &entry.name, entry.is_dir, entry.modified, entry.size, cx.default_icons) {
        if icons::wants_thumbnail(&entry.name, entry.is_dir) {
            p.image(&bmp, icon_r, 3.0, alpha);
        } else {
            p.image_fit(&bmp, icon_r, alpha);
        }
    } else if entry.is_dir {
        draw_folder_art(p, icon_r);
    } else {
        p.icon_mid(icons::file_glyph(&entry.name, false), icon_r, 14.0, c.dim.alpha(c.dim.a * alpha));
    }
    let name_r = rect(icon_r.right() + 8.0, r.y, (r.right() - icon_r.right() - 14.0).max(0.0), r.h);
    if renaming {
        draw_inline_rename(p, name_r.inset(0.0, 2.0), cx.rename_text, cx.rename_caret, c);
    } else {
        let col = if entry.hidden { c.dim } else { c.text };
        txt(p, display_name(entry, cx.show_extensions), name_r, 12.5, 400, col.alpha(col.a * alpha), Align::Left);
    }
}

fn draw_inline_rename(p: &mut Painter, r: Rect, text: &str, caret: usize, c: &Palette) {
    p.fill(r, 6.0, c.raised);
    p.stroke(r, 6.0, 1.2, c.accent);
    let inner = r.inset(6.0, 0.0);
    p.clip(inner);
    txt(p, text, inner, 12.5, 400, c.text, Align::Left);
    let prefix: String = text.chars().take(caret).collect();
    let cx_off = p.measure(&prefix, 12.5, 400);
    p.fill(rect(inner.x + cx_off, inner.cy() - 7.5, 1.5, 15.0), 0.75, c.accent);
    p.unclip();
}

fn draw_details_pane(p: &mut Painter, cx: &mut PaintCtx<'_>, c: &Palette) {
    let pane = cx.layout.details_pane;
    let mut a = pane.inset(16.0, 16.0);
    a.h = (a.h - 46.0).max(0.0); // room for Properties button

    let selected_entries: Vec<&FileEntry> = cx.entries.iter().filter(|e| cx.selected.contains(&e.path)).collect();
    match selected_entries.as_slice() {
        [] => {
            p.icon_mid(icons::INFO, a.center(32.0, 32.0).offset(0.0, -24.0), 26.0, c.faint);
            txt(p, "Select a file or folder", rect(a.x, a.cy() - 4.0, a.w, 22.0), 13.0, 400, c.faint, Align::Center);
        }
        [entry] => {
            let preview_h = (a.w * 0.65).clamp(90.0, 160.0);
            let preview_r = a.cut_top(preview_h);
            if let Some(bmp) = cx.thumbs.get_or_request(cx.hwnd, &entry.path, &entry.name, entry.is_dir, entry.modified, entry.size, cx.default_icons) {
                let k = (preview_r.w / bmp.w as f32).min(preview_r.h / bmp.h as f32);
                let fw = bmp.w as f32 * k;
                let fh = bmp.h as f32 * k;
                if icons::wants_thumbnail(&entry.name, entry.is_dir) {
                    p.image(&bmp, rect(preview_r.cx() - fw * 0.5, preview_r.cy() - fh * 0.5, fw, fh), 10.0, 1.0);
                } else {
                    p.image_fit(&bmp, preview_r.center(72.0, 72.0), 1.0);
                }
            } else if entry.is_drive {
                p.icon_mid(icons::DISK, preview_r.center(72.0, 72.0), 56.0, c.dim);
            } else if entry.is_dir {
                draw_folder_art(p, preview_r.center(88.0, 88.0));
            } else {
                let card = preview_r.center(82.0, 96.0);
                p.fill(card, 14.0, c.card);
                p.stroke(card, 14.0, 1.0, c.line);
                p.icon_mid(icons::file_glyph(&entry.name, false), card, 38.0, c.dim);
            }
            a.cut_top(14.0);
            let name_h = p.height(&entry.name, 15.0, 600, a.w).clamp(22.0, 48.0);
            txt_wrap(p, &entry.name, a.cut_top(name_h), 15.0, 600, c.text, Align::Left);
            a.cut_top(10.0);

            if let Some((free, total)) = entry.drive_cap {
                let bar_r = a.cut_top(7.0);
                draw_drive_bar(p, bar_r, c, free, total);
                a.cut_top(6.0);
                txt(p, &model::format_drive_free(free, total), a.cut_top(18.0), 11.5, 400, c.dim, Align::Left);
                a.cut_top(10.0);
            }

            let kv = |p: &Painter, a: &mut Rect, label: &str, value: &str| {
                if a.h < 36.0 {
                    return;
                }
                txt(p, label, a.cut_top(16.0), 11.5, 400, c.faint, Align::Left);
                txt(p, value, a.cut_top(20.0), 12.5, 400, c.text, Align::Left);
                a.cut_top(8.0);
            };
            kv(p, &mut a, "Type", &entry.file_type);
            if let Some((free, total)) = entry.drive_cap {
                kv(p, &mut a, "Capacity", &model::format_size(total));
                kv(p, &mut a, "Free space", &model::format_size(free));
            } else if !entry.is_dir && entry.size != crate::SIZE_UNKNOWN {
                kv(p, &mut a, "Size", &model::format_size(entry.size));
            }
            if entry.modified > 0 {
                kv(p, &mut a, "Date modified", &crate::ui::friendly_date(entry.modified));
            }
            if let Some(parent) = entry.path.parent() {
                kv(p, &mut a, "Location", &parent.to_string_lossy());
            }
        }
        many => {
            p.icon_mid(icons::FOLDER, a.cut_top(64.0).center(48.0, 48.0), 40.0, c.dim);
            a.cut_top(8.0);
            let title = format!("{} items selected", many.len());
            txt(p, &title, a.cut_top(24.0), 15.0, 600, c.text, Align::Center);
            let total_bytes: u64 = many.iter().filter(|e| !e.is_dir && e.size != crate::SIZE_UNKNOWN).map(|e| e.size).sum();
            if total_bytes > 0 {
                txt(p, &model::format_size(total_bytes), a.cut_top(20.0), 12.5, 400, c.dim, Align::Center);
            }
        }
    }

    // Smooth Desktop Properties pill button.
    let btn = cx.layout.details_props_btn;
    if btn.w > 0.0 && !selected_entries.is_empty() {
        let hot = *cx.hot == Hit::DetailsProps;
        let down = *cx.pressed == Hit::DetailsProps;
        p.fill(btn, 11.0, if down { c.raised } else if hot { c.track.mix(c.raised, 0.45) } else { c.track });
        txt(p, "Properties", btn, 13.0, 600, c.text, Align::Center);
    }
}

fn draw_status_bar(p: &Painter, cx: &PaintCtx<'_>, c: &Palette) {
    let s = cx.layout.status;
    p.fill(rect(0.0, s.y, s.w, 1.0), 0.0, c.line);
    let label = if let Some(msg) = cx.status_override {
        msg.to_string()
    } else {
        let n = cx.entries.len();
        let sel_count = cx.selected.len();
        if sel_count == 0 {
            format!("{n} item{}", if n == 1 { "" } else { "s" })
        } else {
            let bytes: u64 = cx.entries.iter().filter(|e| cx.selected.contains(&e.path) && !e.is_dir && e.size != crate::SIZE_UNKNOWN).map(|e| e.size).sum();
            if bytes > 0 {
                format!("{n} item{}  \u{00B7}  {sel_count} selected  \u{00B7}  {}", if n == 1 { "" } else { "s" }, model::format_size(bytes))
            } else {
                format!("{n} item{}  \u{00B7}  {sel_count} selected", if n == 1 { "" } else { "s" })
            }
        }
    };
    txt(p, &label, s.inset(14.0, 0.0), 11.5, 400, c.faint, Align::Left);
}

pub fn hit_test(cx: &PaintCtx<'_>, x: f32, y: f32) -> Hit {
    let l = &*cx.layout;
    if l.cap_close.contains(x, y) {
        return Hit::CaptionClose;
    }
    if l.cap_max.contains(x, y) {
        return Hit::CaptionMax;
    }
    if l.cap_min.contains(x, y) {
        return Hit::CaptionMin;
    }
    for (i, cr) in l.tab_closes.iter().enumerate() {
        if cr.w > 0.0 && cr.contains(x, y) {
            return Hit::TabClose(l.first_tab + i);
        }
    }
    for (i, tr) in l.tabs.iter().enumerate() {
        if tr.contains(x, y) {
            return Hit::Tab(l.first_tab + i);
        }
    }
    if l.new_tab.contains(x, y) {
        return Hit::NewTab;
    }
    if l.back.contains(x, y) {
        return Hit::Back;
    }
    if l.fwd.contains(x, y) {
        return Hit::Forward;
    }
    if l.up.contains(x, y) {
        return Hit::Up;
    }
    if l.refresh.contains(x, y) {
        return Hit::Refresh;
    }
    if l.new_btn.w > 0.0 && l.new_btn.contains(x, y) {
        return Hit::NewBtn;
    }
    for (h, _, br, _) in &l.cmds {
        if br.contains(x, y) {
            return h.clone();
        }
    }
    if l.search_btn.contains(x, y) {
        return Hit::SearchBtn;
    }
    if l.view_btn.contains(x, y) {
        return Hit::ViewBtn;
    }
    if l.details_btn.contains(x, y) {
        return Hit::DetailsBtn;
    }
    if l.more_btn.contains(x, y) {
        return Hit::MoreBtn;
    }
    if !cx.address_editing && !cx.is_searching {
        for (i, (cr, _, _)) in l.crumbs.iter().enumerate() {
            if cr.w > 0.0 && cr.contains(x, y) {
                return Hit::Crumb(i);
            }
        }
    }
    if l.address.contains(x, y) {
        return Hit::AddressBar;
    }
    if l.nav_splitter.w > 0.0 && l.nav_splitter.contains(x, y) {
        return Hit::NavSplitter;
    }
    if l.details_splitter.w > 0.0 && l.details_splitter.contains(x, y) {
        return Hit::DetailsSplitter;
    }
    if l.sidebar.w > 0.0 && l.sidebar.contains(x, y) {
        let mut cy = l.sidebar.y + 6.0 - cx.nav_scroll_y;
        for (i, it) in cx.nav_items.iter().enumerate() {
            let h = nav_item_height(it);
            if y >= cy && y < cy + h {
                return Hit::NavItem(i);
            }
            cy += h;
        }
        return Hit::None;
    }
    if l.details_pane.w > 0.0 && l.details_props_btn.contains(x, y) && !cx.selected.is_empty() {
        return Hit::DetailsProps;
    }
    if cx.view == ViewMode::Details && l.header_rect.h > 0.0 && l.header_rect.contains(x, y) {
        let cw = l.col_widths;
        let mut hx = l.header_rect.x + model::LIST_PAD + 8.0;
        for (col, w) in [(SortCol::Name, cw[0]), (SortCol::Modified, cw[1]), (SortCol::Type, cw[2]), (SortCol::Size, cw[3])] {
            if w <= 0.0 {
                continue;
            }
            if x >= hx && x < hx + w {
                return Hit::HeaderCol(col);
            }
            hx += w;
        }
    }
    if l.content_rect.contains(x, y) {
        let area = l.content_rect;
        let count = cx.entries.len();
        let lx = x - area.x;
        let ly = y - area.y + cx.scroll_y;
        for i in 0..count {
            let r = item_rect_in_content(i, area.w, area.h, cx.view, cx.zoom, cx.compact, cx.is_this_pc, count);
            if r.contains(lx, ly) {
                return Hit::Item(i);
            }
        }
    }
    Hit::None
}
