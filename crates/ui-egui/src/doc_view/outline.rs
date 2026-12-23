//! A Markdown document's headings as short bars down its left edge, one per heading: longer for a
//! section, shorter for what is under it, the one being read in the accent. Under the pointer (or
//! at a tap) the bars open into a card of the headings' titles over the document; a click on one
//! goes there.

use std::sync::Arc;

use egui::{Area, Color32, Context, CursorIcon, Event, Frame, Id, Key, Modifiers, Order, Rect, Sense, Ui, pos2, vec2};
use monun_markdown::Block;

use super::{Mode, State};
use crate::SheetApp;
use crate::clock::now_ms;
use crate::theme::{self, Tokens};

/// A document's key: its workbook and sheet.
type Doc = (u64, usize);

/// The room the bars take along the document's left edge, which its text keeps clear of.
pub(super) const ROOM: f32 = 34.0;
/// From the document's edge to the bars, and from its top to the first.
const LEFT: f32 = 10.0;
const TOP: f32 = 18.0;
/// From one bar to the next, and the closest they come before the deepest headings' are left out.
const PITCH: f32 = 8.0;
const PITCH_MIN: f32 = 5.0;
/// How long the pointer rests on the bars before the card opens, so one only passing over them (to
/// a panel beside the document) doesn't open it; and how long it stays once the pointer has left
/// (seconds).
const DWELL: f64 = 0.08;
const LINGER: f64 = 0.25;
/// The card: its width, a row's height (under a mouse, and in a card a finger opened), the room
/// around the rows.
const CARD_W: f32 = 264.0;
const ROW: f32 = 24.0;
const ROW_TOUCH: f32 = 36.0;
const PAD: f32 = 6.0;
/// How often a heading gone to is scrolled to again: blocks not seen yet have an estimated height,
/// so the first scroll lands near it.
const SETTLE: u8 = 4;
/// How long the editor's own scroll to a heading takes at most (seconds).
const GLIDE: f64 = 0.4;
/// While typing goes on in Edit mode, which has no other use for them, the headings are read again
/// only once it has paused this long (milliseconds).
const PAUSE_MS: f64 = 300.0;

/// A heading of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Heading {
    /// How deep it is under the document's sections (0), in steps the document uses.
    step: usize,
    title: String,
    line: usize,
}

/// The bars' state.
#[derive(Default)]
pub(super) struct Outline {
    read: Option<Read>,
    /// Since when the pointer has rested on the bars.
    over: Option<f64>,
    /// The card, while it is open.
    card: Option<Card>,
    went: Option<Went>,
}

/// The headings last read, and the document and blocks they are from.
struct Read {
    doc: Doc,
    blocks: Arc<Vec<Block>>,
    list: Arc<Vec<Heading>>,
}

struct Card {
    doc: Doc,
    /// When the pointer was last on it.
    since: f64,
    /// Opened by a tap, which leaves no pointer behind: it stays until a press elsewhere, a pick or
    /// Back.
    tapped: bool,
    /// Its rows' height: a finger that opened it gets taller ones, not to hit the next.
    row: f32,
    /// Not drawn yet: its list starts with the heading being read in sight.
    fresh: bool,
}

/// The heading last gone to, which counts as the one being read until the document is scrolled:
/// near the document's end it can't come to the top.
struct Went {
    doc: Doc,
    line: usize,
    /// Scrolls to it so far, and until when they go on.
    scrolls: u8,
    until: f64,
    /// The first line in view once there.
    top: Option<usize>,
}

impl Went {
    fn settling(&self, now: f64) -> bool {
        self.scrolls < SETTLE || now < self.until
    }
}

/// The document's headings.
pub(super) fn headings(state: &mut State, mode: Mode) -> Arc<Vec<Heading>> {
    let Some(draft) = &state.draft else { return Arc::default() };
    let doc = (draft.uid, draft.sheet);
    let last = state.outline.read.as_ref().filter(|r| r.doc == doc);
    if let Some(last) = last
        && mode == Mode::Edit
        && draft.changed_at.is_some_and(|at| now_ms() - at < PAUSE_MS)
    {
        return last.list.clone();
    }
    let blocks = super::parsed(&mut state.parsed, &draft.text);
    if let Some(last) = last.filter(|r| Arc::ptr_eq(&r.blocks, &blocks)) {
        return last.list.clone();
    }
    let list = Arc::new(read(&blocks));
    state.outline.read = Some(Read { doc, blocks, list: list.clone() });
    list
}

/// Every heading of `blocks` (in lists and quotes too).
fn read(blocks: &[Block]) -> Vec<Heading> {
    fn walk(out: &mut Vec<(u8, String, usize)>, blocks: &[Block]) {
        for b in blocks {
            match b {
                Block::Heading { level, text, line } => out.push((*level, text.iter().map(|s| s.text.as_str()).collect(), *line)),
                Block::List { items, .. } => items.iter().for_each(|i| walk(out, &i.blocks)),
                Block::Quote { blocks, .. } => walk(out, blocks),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(&mut found, blocks);
    // The steps are the levels the document uses: `##` then `####` is one step down. A single
    // heading above the rest is the document's title, and stands level with its sections.
    let mut levels: Vec<u8> = found.iter().map(|(level, ..)| *level).collect();
    levels.sort_unstable();
    let titled = matches!(levels.as_slice(), [first, second, ..] if first != second);
    levels.dedup();
    let step_of = |level: u8| levels.iter().position(|l| *l == level).unwrap_or(0).saturating_sub(usize::from(titled));
    found.into_iter().map(|(level, title, line)| Heading { step: step_of(level), title: title.trim().to_owned(), line }).collect()
}

/// Whether the bars show: one heading is nothing to choose from.
pub(super) fn shown(list: &[Heading]) -> bool {
    list.len() > 1
}

/// Before the document `doc` is drawn: keeps scrolling it to the heading gone to until it is there,
/// or the user scrolls. Whether it does.
pub(super) fn settle(state: &mut State, ctx: &Context, doc: Doc) -> bool {
    let Some(went) = state.outline.went.as_mut() else { return false };
    let (now, scrolled) = ctx.input(|i| (i.time, i.events.iter().any(|e| matches!(e, Event::MouseWheel { .. }))));
    if went.doc == doc && !went.settling(now) {
        return false;
    }
    if went.doc != doc || scrolled {
        state.outline.went = None;
        return false;
    }
    went.scrolls = went.scrolls.saturating_add(1);
    state.scroll_to = Some(went.line);
    ctx.request_repaint();
    true
}

/// The heading being read: the last one at or above the first line in view, or the one gone to
/// while the document stays there.
fn reading(state: &mut State, doc: Doc, list: &[Heading], now: f64) -> Option<usize> {
    let top = state.top.filter(|(d, _)| *d == doc).map_or(0, |(_, line)| line);
    let mut line = top;
    if let Some(went) = state.outline.went.as_mut().filter(|w| w.doc == doc) {
        if went.settling(now) || *went.top.get_or_insert(top) == top {
            line = went.line;
        } else {
            state.outline.went = None;
        }
    }
    list.iter().rposition(|h| h.line <= line)
}

/// The headings that get a bar in `height` and how far apart: all of them, or without the deepest
/// steps where they would stand too close.
fn bars(list: &[Heading], height: f32) -> (Vec<usize>, f32) {
    let deepest = list.iter().map(|h| h.step).max().unwrap_or(0);
    for step in (0..=deepest).rev() {
        let kept: Vec<usize> = list.iter().enumerate().filter(|(_, h)| h.step <= step).map(|(i, _)| i).collect();
        let room = height / kept.len().max(1) as f32;
        if room >= PITCH_MIN || step == 0 {
            return (kept, room.min(PITCH));
        }
    }
    (Vec::new(), PITCH)
}

/// How a heading's bar shows: read already, being read, still to come.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Before,
    Here,
    After,
}

impl Place {
    fn of(i: usize, here: Option<usize>) -> Place {
        match here {
            Some(at) if i == at => Place::Here,
            Some(at) if i < at => Place::Before,
            _ => Place::After,
        }
    }
}

/// A heading's bar, from `x` around `y`: shorter by its step, longer and in the accent when it is
/// the one being read.
fn bar(ui: &Ui, t: &Tokens, (x, y): (f32, f32), step: usize, place: Place) {
    let (inset, width) = match step {
        0 => (0.0, 14.0),
        1 => (3.0, 9.0),
        _ => (5.0, 5.0),
    };
    let (width, thick, ink): (f32, f32, Color32) = match place {
        Place::Here => (width + 4.0, 3.0, t.accent),
        Place::Before => (width, 2.0, t.text_dim),
        Place::After => (width, 2.0, t.text_dim.gamma_multiply(0.6)),
    };
    let rect = Rect::from_min_size(pos2(x + inset, y - thick / 2.0), vec2(width, thick));
    ui.painter().rect_filled(rect, 1.0, ink);
}

/// The bars over the document drawn in `area`, and their card while it is open. A heading picked in
/// it is gone to from the next frame on.
pub(super) fn show(app: &mut SheetApp, ui: &mut Ui, (doc, mode): (Doc, Mode), area: Rect, list: &[Heading], t: &Tokens) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let name = app.ui.language.tr("Contents");
    let here = reading(&mut app.doc_view, doc, list, now);
    // Below the tucked group panel's handle, where it stands on this side.
    let strip = Rect::from_min_max(area.min, pos2(area.left() + ROOM, area.bottom()));
    let from = app.group_handle.filter(|h| h.intersects(strip)).map_or(area.top(), |h| h.bottom()) + TOP;
    let (kept, pitch) = bars(list, area.bottom() - TOP - from);
    let last = from + kept.len().saturating_sub(1) as f32 * pitch;
    let zone = Rect::from_min_max(pos2(area.left(), from - 8.0), pos2(area.left() + ROOM - 4.0, last + 8.0)).intersect(area);
    if !zone.is_positive() {
        return;
    }
    // Of the bars left, the last one at or above the heading being read stands for it.
    let marked = here.and_then(|at| kept.iter().copied().rfind(|i| *i <= at));
    for (k, i) in kept.iter().enumerate() {
        let Some(heading) = list.get(*i) else { continue };
        bar(ui, t, (area.left() + LEFT, from + k as f32 * pitch), heading.step, Place::of(*i, marked));
    }
    let resp = ui.interact(zone, ui.scope_id().with("monun.doc_outline_bars"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }

    let state = &mut app.doc_view.outline;
    state.card.take_if(|c| c.doc != doc);
    if state.card.is_none() {
        let rested = if resp.hovered() && !ctx.input(|i| i.pointer.any_down()) {
            let left = DWELL - (now - *state.over.get_or_insert(now));
            if left > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
            left <= 0.0
        } else {
            state.over = None;
            false
        };
        if !rested && !resp.clicked() {
            return;
        }
        let finger = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Touch { .. })));
        state.card = Some(Card { doc, since: now, tapped: resp.clicked(), row: if finger { ROW_TOUCH } else { ROW }, fresh: true });
        state.over = None;
    }
    let Some(card) = state.card.as_mut() else { return };
    let first = std::mem::take(&mut card.fresh);
    let (rect, picked) = titles(&ctx, t, (doc, first, card.row), (area, zone.top()), list, here);

    let pointer = ctx.pointer_hover_pos();
    let on = pointer.is_some_and(|p| rect.contains(p) || zone.contains(p));
    let (down, pressed) = ctx.input(|i| (i.pointer.any_down(), i.pointer.any_pressed()));
    let away = pressed && !on && !first;
    // A phone's Back closes a card a tap opened, as it does what else shows over the files.
    let back = card.tapped && crate::file_history::back_pressed(&ctx);
    if away || back || (picked.is_some() && card.tapped) || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.card = None;
        if away {
            crate::file_history::closed_by_press(&ctx);
        }
    } else if on || down || (card.tapped && pointer.is_none()) {
        card.since = now;
    } else if now - card.since > LINGER {
        state.card = None;
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(LINGER));
    }
    if state.card.as_ref().is_some_and(|c| c.tapped) {
        crate::file_history::hold_back(&ctx);
    }

    if let Some(line) = picked.and_then(|i| list.get(i)).map(|h| h.line) {
        let until = if mode == Mode::View { now } else { now + GLIDE };
        app.doc_view.outline.went = Some(Went { doc, line, scrolls: 0, until, top: None });
        app.doc_view.scroll_to = Some(line);
        if mode != Mode::View {
            app.doc_view.goto_line = Some(line);
            app.doc_view.focus_editor = true;
        }
        ctx.request_repaint();
    }
}

/// The card of the headings' titles over the document in `area`, its top at `top`: each with its
/// bar, indented by its step, cut where it is longer than the card (the whole title under the
/// pointer), in a row of `height`. Opening (`first`) it shows the heading being read (`here`).
/// Returns where it is and the heading clicked.
fn titles(
    ctx: &Context,
    t: &Tokens,
    (doc, first, height): (Doc, bool, f32),
    (area, top): (Rect, f32),
    list: &[Heading],
    here: Option<usize>,
) -> (Rect, Option<usize>) {
    let at = pos2(area.left() + 4.0, top);
    let width = CARD_W.min(area.width() - 12.0).max(80.0);
    let room = (area.bottom() - 8.0 - top - 2.0 * PAD).max(3.0 * height);
    let all = list.len() as f32 * height;
    let mut picked = None;
    let shadow = ctx.global_style().visuals.popup_shadow;
    let card = Area::new(Id::unique("monun.doc_outline_card")).order(Order::Middle).fixed_pos(at).constrain(false).show(ctx, |ui| {
        ui.set_max_width(width);
        ui.set_max_height(room + 2.0 * PAD);
        let frame = Frame::new().fill(t.menu_bg).stroke(egui::Stroke::new(1.0, t.ribbon_border)).corner_radius(8.0).shadow(shadow).inner_margin(PAD);
        frame.show(ui, |ui| {
            ui.set_width(width - 2.0 * PAD);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut scroll = egui::ScrollArea::vertical().id_salt(("monun.doc_outline_titles", doc)).max_height(room).auto_shrink([false, true]);
            if first {
                let middle = here.map_or(0.0, |i| (i as f32 + 0.5) * height - room / 2.0);
                scroll = scroll.vertical_scroll_offset(middle.min(all - room).max(0.0));
            }
            // Rows of one height, so only those in view are laid out.
            scroll.show_rows(ui, height, list.len(), |ui, rows| {
                for i in rows {
                    let Some(heading) = list.get(i) else { continue };
                    if row(ui, t, height, heading, Place::of(i, here)) {
                        picked = Some(i);
                    }
                }
            });
        });
    });
    (card.response.rect, picked)
}

/// One of the card's rows, of `height`. Whether it was clicked.
fn row(ui: &mut Ui, t: &Tokens, height: f32, heading: &Heading, place: Place) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &heading.title));
    if resp.hovered() {
        ui.painter().rect_filled(rect, 5.0, t.hover);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    bar(ui, t, (rect.left() + 4.0, rect.center().y), heading.step, place);
    let x = rect.left() + 32.0 + heading.step.min(4) as f32 * 12.0;
    let mut job = egui::text::LayoutJob::simple_singleline(heading.title.clone(), theme::ui_font(13.0), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - 6.0 - x).max(10.0));
    let title = ui.painter().layout_job(job);
    let cut = title.elided;
    ui.painter().galley(pos2(x, rect.center().y - title.size().y / 2.0), title, t.text);
    if cut {
        // Above its row, clear of the next ones.
        let mut tip = egui::Tooltip::for_enabled(&resp);
        tip.popup = tip.popup.align(egui::RectAlign::TOP_START);
        tip.show(|ui| ui.label(&heading.title));
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(text: &str) -> Vec<(usize, String, usize)> {
        read(&monun_markdown::parse(text)).into_iter().map(|h| (h.step, h.title, h.line)).collect()
    }

    #[test]
    fn the_title_stands_level_with_the_sections() {
        let text = "# Bakery\n\n## Bread\n\n### Rye\n\n## Cakes\n";
        assert_eq!(steps(text), [(0, "Bakery".into(), 0), (0, "Bread".into(), 2), (1, "Rye".into(), 4), (0, "Cakes".into(), 6)]);
        // Several at the top are sections themselves.
        assert_eq!(steps("# Bread\n\n## Rye\n\n# Cakes\n").iter().map(|(s, ..)| *s).collect::<Vec<_>>(), [0, 1, 0]);
    }

    #[test]
    fn a_level_left_out_is_no_step() {
        assert_eq!(steps("## Bread\n\n#### Rye\n\n## Cakes\n").iter().map(|(s, ..)| *s).collect::<Vec<_>>(), [0, 1, 0]);
        // In a quote and a list too.
        assert_eq!(steps("# A\n\n# B\n\n> ## C\n").len(), 3);
    }

    #[test]
    fn many_headings_leave_the_deepest_out_then_stand_closer() {
        let heading = |step| Heading { step, title: String::new(), line: 0 };
        let list: Vec<Heading> = (0..100).map(|i| heading(usize::from(i % 5 != 0))).collect();
        assert_eq!(bars(&list, 1000.0), ((0..100).collect(), PITCH), "room for all");
        assert_eq!(bars(&list, 600.0), ((0..100).collect(), 6.0), "all, a little closer");
        assert_eq!(bars(&list, 300.0), ((0..100).step_by(5).collect(), PITCH), "the sections alone");
        let (kept, pitch) = bars(&list, 50.0);
        assert_eq!((kept.len(), pitch), (20, 2.5), "never none");
    }
}
