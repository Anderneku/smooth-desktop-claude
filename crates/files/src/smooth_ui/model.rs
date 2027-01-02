//! Pure state, layout geometry, hit-testing, and sorting for the Smooth Desktop Explorer.
use crate::smooth_ui::icons;
use smooth_shapes::{rect, Rect};
use smooth_motion::Animated;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const CAPTION_H: f32 = 34.0;
pub const TAB_BAR_H: f32 = 38.0;
pub const TOOLBAR_H: f32 = 46.0;
pub const ADDRESS_ROW_H: f32 = 44.0;
pub const STATUS_H: f32 = 28.0;
pub const HEADER_H: f32 = 32.0;
pub const ROW_H: f32 = 38.0;
pub const ROW_H_COMPACT: f32 = 28.0;
pub const NAV_HEAD_H: f32 = 34.0;
pub const NAV_ROW_H: f32 = 36.0;
pub const NAV_DRIVE_H: f32 = 60.0;
pub const NAV_MIN_W: f32 = 160.0;
pub const NAV_MAX_W: f32 = 420.0;
pub const DETAILS_MIN_W: f32 = 200.0;
pub const DETAILS_MAX_W: f32 = 480.0;
pub const LIST_PAD: f32 = 10.0;

pub const ZOOM_STEPS: [f32; 8] = [44.0, 56.0, 72.0, 92.0, 116.0, 144.0, 180.0, 224.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Details,
    Icons,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavSection {
    Quick,
    Drives,
    Network,
}

#[derive(Clone, Debug)]
pub struct NavEntry {
    pub title: String,
    pub path: PathBuf,
    pub glyph: char,
    pub cap: Option<(u64, u64)>,
    pub section: Option<NavSection>,
    pub is_header: bool,
    pub pinned: bool,
    pub color_label: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub is_drive: bool,
    pub size: u64,
    pub modified: u64,
    pub file_type: String,
    pub drive_cap: Option<(u64, u64)>,
    pub hidden: bool,
}

#[derive(Clone, Debug)]
pub struct TabState {
    pub active: Animated,
    pub hover: Animated,
    pub reveal: Animated,
    pub dir: PathBuf,
    pub title: String,
    pub history: Vec<PathBuf>,
    pub hist_pos: usize,
    pub scroll_y: f32,
    pub selected: BTreeSet<PathBuf>,
    pub color_label: Option<u32>,
}

impl TabState {
    pub fn new(dir: PathBuf) -> Self {
        let title = crate::label(&dir);
        let color_label = crate::labels::color(&dir);
        Self { active: Animated::new(0.0), hover: Animated::new(0.0), reveal: Animated::new(1.0), history: vec![dir.clone()], hist_pos: 0, dir, title, scroll_y: 0.0, selected: BTreeSet::new(), color_label }
    }

    pub fn visit(&mut self, dir: PathBuf) {
        if self.dir == dir {
            return;
        }
        self.history.truncate(self.hist_pos + 1);
        self.history.push(dir.clone());
        self.hist_pos = self.history.len() - 1;
        self.dir = dir;
        self.title = crate::label(&self.dir);
        self.color_label = crate::labels::color(&self.dir);
        self.scroll_y = 0.0;
        self.selected.clear();
    }

    pub fn can_back(&self) -> bool {
        self.hist_pos > 0
    }

    pub fn can_forward(&self) -> bool {
        self.hist_pos + 1 < self.history.len()
    }
}

/// Interactive targets recorded during layout (for hit testing & hover frames).
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    None,
    CaptionMin,
    CaptionMax,
    CaptionClose,
    Tab(usize),
    TabClose(usize),
    NewTab,
    Back,
    Forward,
    Up,
    Refresh,
    NewBtn,
    CmdCut,
    CmdCopy,
    CmdPaste,
    CmdRename,
    CmdDelete,
    CmdTerminal,
    SearchBtn,
    ViewBtn,
    DetailsBtn,
    MoreBtn,
    AddressBar,
    Crumb(usize),
    NavSplitter,
    DetailsSplitter,
    NavItem(usize),
    HeaderCol(SortCol),
    Item(usize),
    DetailsProps,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub win: Rect,
    pub caption: Rect,
    pub cap_min: Rect,
    pub cap_max: Rect,
    pub cap_close: Rect,
    pub first_tab: usize,
    pub tabs: Vec<Rect>,
    pub tab_closes: Vec<Rect>,
    pub new_tab: Rect,
    pub back: Rect,
    pub fwd: Rect,
    pub up: Rect,
    pub refresh: Rect,
    pub new_btn: Rect,
    pub cmds: Vec<(Hit, char, Rect, &'static str)>,
    pub address: Rect,
    pub search_btn: Rect,
    pub view_btn: Rect,
    pub details_btn: Rect,
    pub more_btn: Rect,
    pub sidebar: Rect,
    pub nav_splitter: Rect,
    pub list_area: Rect,
    pub header_rect: Rect,
    pub col_widths: [f32; 4],
    pub content_rect: Rect,
    pub details_pane: Rect,
    pub details_splitter: Rect,
    pub details_props_btn: Rect,
    pub status: Rect,
    pub crumbs: Vec<(Rect, PathBuf, String)>,
}

impl Layout {
    pub fn compute(
        w: f32,
        h: f32,
        tab_count: usize,
        active_tab: usize,
        nav_w: f32,
        show_details: bool,
        details_w: f32,
        view: ViewMode,
        separate_address: bool,
        can_create: bool,
        is_this_pc: bool,
        dir: &Path,
    ) -> Self {
        let win = rect(0.0, 0.0, w, h);
        let caption = rect(0.0, 0.0, w, CAPTION_H);
        let btn_w = 46.0;
        let cap_close = rect(w - btn_w, 0.0, btn_w, CAPTION_H);
        let cap_max = rect(w - btn_w * 2.0, 0.0, btn_w, CAPTION_H);
        let cap_min = rect(w - btn_w * 3.0, 0.0, btn_w, CAPTION_H);

        let tab_strip = rect(0.0, CAPTION_H, w, TAB_BAR_H);
        let tab_pad = 12.0;
        let tab_gap = 6.0;
        let plus_w = 30.0;
        let avail_tabs = (w - tab_pad * 2.0 - plus_w - tab_gap).max(0.0);
        let visible = ((avail_tabs + tab_gap) / (96.0 + tab_gap)).floor().max(1.0) as usize;
        let n = tab_count.min(visible).max(1);
        let first_tab = active_tab.saturating_sub(n - 1);
        let tab_w = ((avail_tabs - tab_gap * (n.saturating_sub(1) as f32)) / n as f32).clamp(96.0, 224.0);
        let mut tabs = Vec::with_capacity(n);
        let mut tab_closes = Vec::with_capacity(n);
        let mut tx = tab_pad;
        for _ in 0..n {
            let tr = rect(tx, tab_strip.y + 4.0, tab_w, TAB_BAR_H - 8.0);
            let cr = if tab_count > 1 && tr.w >= 76.0 {
                rect(tr.right() - 24.0, tr.cy() - 10.0, 20.0, 20.0)
            } else {
                rect(0.0, 0.0, 0.0, 0.0)
            };
            tabs.push(tr);
            tab_closes.push(cr);
            tx += tab_w + tab_gap;
        }
        let new_tab = rect(tx.min(w - tab_pad - plus_w), tab_strip.y + 4.0, plus_w, TAB_BAR_H - 8.0);

        let toolbar = rect(0.0, tab_strip.bottom(), w, TOOLBAR_H);
        let bs = 34.0;
        let bgap = 4.0;
        let by = toolbar.y + (TOOLBAR_H - bs) / 2.0;
        let mut lx = 12.0;
        let mut take_l = |bw: f32| {
            let r = rect(lx, by, bw, bs);
            lx += bw + bgap;
            r
        };
        let back = take_l(bs);
        let fwd = take_l(bs);
        let up = take_l(bs);
        let refresh = take_l(bs);
        drop(take_l);
        let new_btn = if can_create && w > 520.0 {
            lx += 4.0;
            let r = rect(lx, by, 86.0, bs);
            lx += 86.0 + bgap;
            r
        } else {
            rect(0.0, 0.0, 0.0, 0.0)
        };

        let mut rx = w - 12.0;
        let mut take_r = || {
            rx -= bs;
            let r = rect(rx, by, bs, bs);
            rx -= bgap;
            r
        };
        let more_btn = take_r();
        let details_btn = take_r();
        let view_btn = take_r();
        let search_btn = take_r();

        let mut cmds = Vec::new();
        if !is_this_pc && w > 640.0 {
            lx += 6.0;
            let defs = [
                (Hit::CmdCut, icons::CUT, "Cut"),
                (Hit::CmdCopy, icons::COPY, "Copy"),
                (Hit::CmdPaste, icons::PASTE, "Paste"),
                (Hit::CmdRename, icons::RENAME, "Rename"),
                (Hit::CmdDelete, icons::DELETE, "Delete"),
                (Hit::CmdTerminal, icons::TERMINAL, "Terminal"),
            ];
            let limit = if separate_address { rx - 8.0 } else { rx - 220.0 };
            for (hit, g, tip) in defs {
                if lx + bs > limit {
                    break;
                }
                cmds.push((hit, g, rect(lx, by, bs, bs), tip));
                lx += bs + bgap;
            }
        }

        let (address, body_top) = if separate_address {
            let ay = toolbar.bottom();
            (rect(12.0, ay + 4.0, (w - 24.0).max(0.0), bs), ay + ADDRESS_ROW_H)
        } else {
            let left = lx + 6.0;
            (rect(left, by, (rx - 8.0 - left).max(0.0), bs), toolbar.bottom())
        };

        let body_h = (h - body_top - STATUS_H).max(0.0);
        let status = rect(0.0, h - STATUS_H, w, STATUS_H);

        let actual_nav_w = if w >= 660.0 { nav_w.clamp(NAV_MIN_W, (w * 0.42).clamp(NAV_MIN_W, NAV_MAX_W)) } else { 0.0 };
        let sidebar = rect(0.0, body_top, actual_nav_w, body_h);
        let nav_splitter = if actual_nav_w > 0.0 { rect(actual_nav_w - 3.0, body_top, 6.0, body_h) } else { rect(0.0, 0.0, 0.0, 0.0) };

        let actual_det_w = if show_details && w >= 820.0 { details_w.clamp(DETAILS_MIN_W, (w * 0.36).clamp(DETAILS_MIN_W, DETAILS_MAX_W)) } else { 0.0 };
        let details_pane = rect(w - actual_det_w, body_top, actual_det_w, body_h);
        let details_splitter = if actual_det_w > 0.0 { rect(details_pane.x - 3.0, body_top, 6.0, body_h) } else { rect(0.0, 0.0, 0.0, 0.0) };
        let details_props_btn = if actual_det_w > 0.0 {
            rect(details_pane.x + 16.0, details_pane.bottom() - 50.0, (actual_det_w - 32.0).max(0.0), 34.0)
        } else {
            rect(0.0, 0.0, 0.0, 0.0)
        };

        let list_x = sidebar.right() + if actual_nav_w > 0.0 { 1.0 } else { 0.0 };
        let list_w = (details_pane.x - list_x - if actual_det_w > 0.0 { 1.0 } else { 0.0 }).max(0.0);
        let list_area = rect(list_x, body_top, list_w, body_h);
        let header_h = if view == ViewMode::Details { HEADER_H } else { 0.0 };
        let header_rect = rect(list_area.x, list_area.y, list_area.w, header_h);
        let content_rect = rect(list_area.x, list_area.y + header_h, list_area.w, (list_area.h - header_h).max(0.0));

        // Proportional column widths guaranteed never to overflow list_area into details pane.
        let inner_w = (list_area.w - LIST_PAD * 2.0 - 12.0).max(120.0);
        let col_widths = if inner_w >= 620.0 {
            let (date_w, type_w, size_w) = (156.0, 128.0, 96.0);
            [(inner_w - date_w - type_w - size_w).max(140.0), date_w, type_w, size_w]
        } else if inner_w >= 460.0 {
            let (date_w, type_w, size_w) = (inner_w * 0.28, inner_w * 0.20, inner_w * 0.16);
            [inner_w - date_w - type_w - size_w, date_w, type_w, size_w]
        } else if inner_w >= 320.0 {
            let (date_w, size_w) = (inner_w * 0.34, inner_w * 0.20);
            [inner_w - date_w - size_w, date_w, 0.0, size_w]
        } else {
            [inner_w, 0.0, 0.0, 0.0]
        };

        let crumbs = build_crumbs(dir);

        Self {
            win,
            caption,
            cap_min,
            cap_max,
            cap_close,
            first_tab,
            tabs,
            tab_closes,
            new_tab,
            back,
            fwd,
            up,
            refresh,
            new_btn,
            cmds,
            address,
            search_btn,
            view_btn,
            details_btn,
            more_btn,
            sidebar,
            nav_splitter,
            list_area,
            header_rect,
            col_widths,
            content_rect,
            details_pane,
            details_splitter,
            details_props_btn,
            status,
            crumbs,
        }
    }
}

fn build_crumbs(dir: &Path) -> Vec<(Rect, PathBuf, String)> {
    if crate::no_folder(dir) {
        return vec![(rect(0.0, 0.0, 0.0, 0.0), dir.to_path_buf(), crate::label(dir))];
    }
    let mut acc = PathBuf::new();
    let mut out = Vec::new();
    for c in dir.components() {
        acc.push(c.as_os_str());
        match c {
            std::path::Component::RootDir => {}
            std::path::Component::Prefix(p) => {
                acc.push("\\");
                out.push((rect(0.0, 0.0, 0.0, 0.0), acc.clone(), p.as_os_str().to_string_lossy().into_owned()));
            }
            _ => {
                out.push((rect(0.0, 0.0, 0.0, 0.0), acc.clone(), c.as_os_str().to_string_lossy().into_owned()));
            }
        }
    }
    out
}

/// Grid cell metrics computed directly from continuous `zoom` DIP size.
#[derive(Clone, Copy, Debug)]
pub struct GridMetrics {
    pub cols: usize,
    pub cell_w: f32,
    pub cell_h: f32,
    pub gap_x: f32,
    pub gap_y: f32,
    pub pad_x: f32,
    pub pad_y: f32,
}

pub fn grid_metrics(area_w: f32, zoom: f32, compact: bool, is_drive_tiles: bool) -> GridMetrics {
    let icon_size = zoom.clamp(40.0, 224.0);
    let pad_x = LIST_PAD + 4.0;
    let pad_y = LIST_PAD;
    let gap_x = if compact { 6.0 } else { 10.0 };
    let gap_y = if compact { 6.0 } else { 10.0 };
    let avail = (area_w - pad_x * 2.0 - 10.0).max(120.0);
    if is_drive_tiles {
        let min_w = (icon_size + 190.0).max(260.0);
        let cols = (((avail + gap_x) / (min_w + gap_x)).floor() as usize).max(1);
        let cell_w = ((avail - gap_x * (cols.saturating_sub(1) as f32)) / cols as f32).min(380.0);
        let cell_h = icon_size.clamp(68.0, 96.0) + 24.0;
        return GridMetrics { cols, cell_w, cell_h, gap_x, gap_y, pad_x, pad_y };
    }
    let want_w = (icon_size + 32.0).max(96.0);
    let cols = (((avail + gap_x) / (want_w + gap_x)).floor() as usize).max(1);
    let cell_w = ((avail - gap_x * (cols.saturating_sub(1) as f32)) / cols as f32).min(want_w + 40.0);
    let cell_h = icon_size + 52.0; // generous room for 2 lines + card padding, never clips!
    GridMetrics { cols, cell_w, cell_h, gap_x, gap_y, pad_x, pad_y }
}

pub fn list_metrics(area_w: f32, area_h: f32, count: usize) -> (usize, f32, f32) {
    let row_h = 30.0;
    let col_w = 240.0;
    let cols = ((area_w - LIST_PAD * 2.0) / col_w).floor().max(1.0) as usize;
    let _rows_per_col = ((area_h - LIST_PAD * 2.0) / row_h).floor().max(1.0) as usize;
    let rows = count.div_ceil(cols);
    let total_h = LIST_PAD * 2.0 + rows as f32 * row_h;
    (cols, row_h, total_h)
}

pub fn item_rect_in_content(index: usize, content_w: f32, content_h: f32, view: ViewMode, zoom: f32, compact: bool, is_drive_tiles: bool, count: usize) -> Rect {
    match view {
        ViewMode::Details => {
            let rh = if compact { ROW_H_COMPACT } else { ROW_H };
            rect(LIST_PAD, 4.0 + index as f32 * rh, (content_w - LIST_PAD * 2.0 - 10.0).max(40.0), rh - 4.0)
        }
        ViewMode::Icons => {
            let gm = grid_metrics(content_w, zoom, compact, is_drive_tiles);
            let col = index % gm.cols;
            let row = index / gm.cols;
            rect(
                gm.pad_x + col as f32 * (gm.cell_w + gm.gap_x),
                gm.pad_y + row as f32 * (gm.cell_h + gm.gap_y),
                gm.cell_w,
                gm.cell_h,
            )
        }
        ViewMode::List => {
            let (cols, rh, _) = list_metrics(content_w, content_h, count);
            let col = index % cols;
            let row = index / cols;
            let cw = ((content_w - LIST_PAD * 2.0 - 10.0) / cols as f32).max(120.0);
            rect(LIST_PAD + col as f32 * cw, LIST_PAD + row as f32 * rh, cw - 6.0, rh - 2.0)
        }
    }
}

pub fn content_height(count: usize, content_w: f32, content_h: f32, view: ViewMode, zoom: f32, compact: bool, is_drive_tiles: bool) -> f32 {
    if count == 0 {
        return 0.0;
    }
    match view {
        ViewMode::Details => {
            let rh = if compact { ROW_H_COMPACT } else { ROW_H };
            8.0 + count as f32 * rh
        }
        ViewMode::Icons => {
            let gm = grid_metrics(content_w, zoom, compact, is_drive_tiles);
            let rows = count.div_ceil(gm.cols);
            gm.pad_y * 2.0 + rows as f32 * gm.cell_h + rows.saturating_sub(1) as f32 * gm.gap_y
        }
        ViewMode::List => list_metrics(content_w, content_h, count).2,
    }
}

pub fn nav_item_height(it: &NavEntry) -> f32 {
    if it.is_header {
        NAV_HEAD_H
    } else if it.cap.is_some() {
        NAV_DRIVE_H
    } else {
        NAV_ROW_H
    }
}

pub fn nav_content_height(items: &[NavEntry]) -> f32 {
    12.0 + items.iter().map(nav_item_height).sum::<f32>()
}

/// Smooth zoom step helper for Ctrl+wheel.
pub fn step_zoom(current: f32, steps: i32) -> Option<f32> {
    let nearest = ZOOM_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| ((*a - current).abs()).total_cmp(&(*b - current).abs()))
        .map(|(i, _)| i as i32)
        .unwrap_or(3);
    let next = nearest + steps;
    if next < 0 {
        None // signal to switch back to Details view
    } else {
        Some(ZOOM_STEPS[(next as usize).min(ZOOM_STEPS.len() - 1)])
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes == crate::SIZE_UNKNOWN {
        return String::new();
    }
    let b = bytes as f64;
    if b >= 1_099_511_627_776.0 {
        format!("{:.2} TB", b / 1_099_511_627_776.0)
    } else if b >= 1_073_741_824.0 {
        format!("{:.2} GB", b / 1_073_741_824.0)
    } else if b >= 1_048_576.0 {
        format!("{:.1} MB", b / 1_048_576.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_drive_free(free: u64, total: u64) -> String {
    let gb = |b: u64| b as f64 / 1_073_741_824.0;
    if total >= 1_099_511_627_776 {
        format!("{} free of {}", format_size(free), format_size(total))
    } else {
        format!("{:.0} GB free of {:.0} GB", gb(free), gb(total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_never_clips_label_height_at_any_zoom() {
        for z in ZOOM_STEPS {
            let gm = grid_metrics(900.0, z, false, false);
            assert!(gm.cell_h >= z.clamp(40.0, 224.0) + 50.0, "zoom {z}: cell_h {}", gm.cell_h);
            assert!(gm.cols >= 1 && gm.cell_w >= z.clamp(40.0, 224.0));
        }
    }

    #[test]
    fn step_zoom_switches_to_details_below_min() {
        assert_eq!(step_zoom(ZOOM_STEPS[0], -1), None);
        assert_eq!(step_zoom(ZOOM_STEPS[0], 1), Some(ZOOM_STEPS[1]));
        assert_eq!(step_zoom(*ZOOM_STEPS.last().unwrap(), 5), Some(*ZOOM_STEPS.last().unwrap()));
    }

    #[test]
    fn overflow_keeps_the_active_tab_and_add_button_in_reach() {
        for active in 0..25 {
            let l = Layout::compute(400.0, 500.0, 25, active, 200.0, false, 200.0, ViewMode::Details, true, true, false, Path::new("C:/"));
            assert!((l.first_tab..l.first_tab + l.tabs.len()).contains(&active));
            assert!(l.tabs.last().unwrap().right() < l.new_tab.x && l.new_tab.right() <= l.win.right());
            assert!(l.tabs.iter().all(|t| t.w >= 96.0 && t.h > 2.0));
        }
    }

    #[test]
    fn layout_keeps_sidebar_list_details_disjoint() {
        let l = Layout::compute(1280.0, 760.0, 2, 0, 240.0, true, 260.0, ViewMode::Details, false, true, false, Path::new(r"C:\Users"));
        assert!(l.sidebar.right() <= l.list_area.x);
        assert!(l.list_area.right() <= l.details_pane.x);
        assert!(l.content_rect.bottom() <= l.status.y);
        assert_eq!(l.tabs.len(), 2);
    }
}
