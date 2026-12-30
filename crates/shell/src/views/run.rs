//! Run, in place of the window of Windows: one line to type, and what was typed before.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;

const W: f32 = 440.0;
const PAD: f32 = 18.0;
const HEAD: f32 = 52.0;
const FIELD: f32 = 44.0;
const ROW: f32 = 36.0;
const BUTTON: f32 = 36.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.cfg.search.ran.len() as f32;
    let earlier = if n > 0.0 { 30.0 + n * ROW } else { 0.0 };
    (W.min(ctx.w - 24.0), PAD + HEAD + FIELD + earlier + 14.0 + BUTTON + PAD)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(HEAD);
    ui.text(tr("Run"), head.cut_top(24.0), 17.0, 600, c.text);
    ui.text(tr("Open a program, folder, file or address"), head.cut_top(20.0), 12.5, 400, c.dim);
    ui.field(a.cut_top(FIELD), Field::Run, tr("Open"), Some(g::PROMPT), 14.0);
    if !st.cfg.search.ran.is_empty() {
        ui.text(tr("Recent"), a.cut_top(30.0).inset(6.0, 0.0), 12.5, 600, c.dim);
        for line in &st.cfg.search.ran {
            let r = a.cut_top(ROW);
            ui.spot(r, line, 12.0, Act::RunLine(line.clone(), false));
            let mut inner = r.inset(10.0, 0.0);
            ui.p.icon(g::CLOCK, inner.cut_left(18.0), 14.0, c.dim);
            inner.cut_left(10.0);
            ui.text(line, inner, 13.5, 400, c.text);
        }
    }
    a.cut_top(14.0);
    let mut foot = a.cut_top(BUTTON);
    let typed = st.draft(Field::Run).trim().to_string();
    let w = ui.p.measure(tr("Open"), 13.0, 600) + 44.0;
    ui.button(foot.cut_right(w), None, tr("Open"), Kind::Primary, Act::RunLine(typed.clone(), false));
    foot.cut_right(8.0);
    let w = ui.p.measure(tr("Run as administrator"), 13.0, 600) + 52.0;
    ui.button(foot.cut_right(w), Some(g::SHIELD), tr("Run as administrator"), Kind::Quiet, Act::RunLine(typed, true));
}
