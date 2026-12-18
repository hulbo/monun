//! A sequence diagram's rows and frames given the room they need. The renderer stacks the rows,
//! but:
//! - it counted a note written just before a frame (`Note …` then `opt …`) into the frame, whose
//!   top then rose to its parent's, the two titles over each other;
//! - it left a frame's title over a tall label of the frame's first message;
//! - it let an arrow to its own lane run into the next row (its number over the return arrow);
//! - it kept a label's height above every arrow, but an arrow to its own lane has its label beside
//!   the loop: a tall one left that much empty above it;
//! - where that label reached over the next arrow, it put the next arrow's label below its arrow
//!   or slid it along, where Mermaid keeps every label centred above its arrow;
//! - it drew `rect rgb(…)` as a frame tagged "rect" with the colour as its condition, where
//!   Mermaid fills its rows' background with the colour.
//!
//! Here the drawing is closed up where the renderer left more than a line between two rows, opened
//! up wherever two things meet (all below moved down), and each frame's top and bottom are set
//! round what the source puts in it; a `rect` becomes a coloured box behind it.

use mermaid_rs_renderer::Layout;
use mermaid_rs_renderer::ir::{Graph, SequenceFrame, SequenceFrameKind};
use mermaid_rs_renderer::layout::{DiagramData, SequenceBoxLayout, SequenceData};

/// Between two things that would otherwise meet.
const GAP: f32 = 6.0;
/// Between a frame's title and what is first in it.
const TITLE_GAP: f32 = 4.0;
/// Between the last of the drawing and the participants' boxes at its foot.
const FOOT_GAP: f32 = 16.0;
/// Round a label's text, as the renderer draws its background.
const LABEL_PAD: f32 = 3.0;
/// From an arrow up to the foot of its label's text. The renderer draws a box round a label (its
/// text with 2 round it) within 2.4 of the arrow, as over it; past that none, as Mermaid draws.
const LABEL_LIFT: f32 = 5.0;
/// The most room between a row and those above it, in lines (of the font's size): a little more
/// than the renderer's between two arrows with a line of label each.
const ROW_ROOM: f32 = 1.0;
/// A `rect`'s colour in the dark theme: a tint of it, as its colours are written for a light page.
const DARK_TINT: f32 = 0.18;
/// What a `rect`'s box is filled with until [`rect_fills`] writes its colour.
const RECT_MARK: &str = "monun-rect";

/// A box on the drawing: left, top, right, bottom.
type Rect = [f32; 4];

fn meet_across(a: &Rect, b: &Rect) -> bool {
    a[0] < b[2] && b[0] < a[2]
}

/// Where each note sits among the frames, from the source: inside a frame it is written in at
/// the frame's very start (the renderer can't tell it from one just before), or after a frame
/// that closed with no message since.
#[derive(Clone, Default)]
struct NotePlace {
    /// Frames (in the renderer's order, as they close) the note opens.
    opens: Vec<usize>,
    /// Frames the note comes just after.
    follows: Vec<usize>,
}

/// The notes' places, when the source reads as the renderer read it (as many messages, notes and
/// frames, at the same indexes); else `None`, and notes at a frame's start count as before it.
fn note_places(source: &str, graph: &Graph) -> Option<Vec<NotePlace>> {
    const FRAMES: [&str; 7] = ["alt", "opt", "loop", "par", "rect", "critical", "break"];
    const OTHER: [&str; 17] = [
        "sequencediagram",
        "participant",
        "actor",
        "activate",
        "deactivate",
        "autonumber",
        "title",
        "acctitle",
        "accdescr",
        "box",
        "else",
        "and",
        "option",
        "create",
        "destroy",
        "link",
        "links",
    ];
    let starts_with_word = |lower: &str, word: &str| lower == word || lower.strip_prefix(word).is_some_and(|rest| rest.starts_with(' '));
    let mut messages = 0usize;
    // Open frames: their order of opening and the message count they opened at.
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut opened = 0usize;
    // Frames closed, by order of opening, in the order they close, with the count they closed at.
    let mut closed: Vec<(usize, usize)> = Vec::new();
    let mut notes: Vec<(usize, Vec<usize>, Vec<usize>)> = Vec::new();
    for raw in source.lines() {
        let line = raw.trim();
        let lower = line.to_ascii_lowercase();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if FRAMES.iter().any(|w| starts_with_word(&lower, w)) {
            open.push((opened, messages));
            opened += 1;
        } else if lower == "end" {
            if let Some((ordinal, _)) = open.pop() {
                closed.push((ordinal, messages));
            }
        } else if lower.starts_with("note ") {
            let opens = open.iter().filter(|(_, at)| *at == messages).map(|(o, _)| *o).collect();
            let follows = closed.iter().filter(|(_, at)| *at == messages).map(|(o, _)| *o).collect();
            notes.push((messages, opens, follows));
        } else if OTHER.iter().any(|w| starts_with_word(&lower, w)) {
        } else if line.split(':').next().is_some_and(|head| ["->", "-x", "-)"].iter().any(|a| head.contains(a))) {
            messages += 1;
        }
    }
    // The renderer's frames are listed as they close: an ordinal of opening for each.
    let order: Vec<usize> = closed.iter().map(|(o, _)| *o).collect();
    let same = messages == graph.edges.len()
        && order.len() == graph.sequence_frames.len()
        && notes.len() == graph.sequence_notes.len()
        && notes.iter().zip(&graph.sequence_notes).all(|(n, g)| n.0 == g.index);
    if !same {
        return None;
    }
    let index_of = |ordinal: usize| order.iter().position(|&o| o == ordinal);
    Some(
        notes
            .into_iter()
            .map(|(_, opens, follows)| NotePlace {
                opens: opens.into_iter().filter_map(index_of).collect(),
                follows: follows.into_iter().filter_map(index_of).collect(),
            })
            .collect(),
    )
}

/// Gives the rows and frames of a laid-out sequence diagram the room they need, and its `rect`s
/// their colour behind it (a tint of it in the `dark` theme).
pub(super) fn tidy(source: &str, graph: &Graph, layout: &mut Layout, font_size: f32, dark: bool) {
    if !matches!(layout.diagram, DiagramData::Sequence(_)) {
        return;
    }
    let places = note_places(source, graph).unwrap_or_else(|| vec![NotePlace::default(); graph.sequence_notes.len()]);
    let badge = (font_size * 0.45).max(6.0);
    let frames = frame_order(graph, layout);
    labels_above(layout);
    // Closed up only where the frames are fitted after, which gives their titles room again.
    if frames.is_some() {
        close_rows(layout, badge, font_size);
    }
    open_rows(layout, badge, font_size);
    if let Some(frames) = frames {
        fit_frames(graph, &places, &frames, layout, badge, font_size);
    }
    clear_feet(layout, badge, font_size);
    rect_boxes(layout, dark);
}

/// The source's frame each of the renderer's draws, as it lists them (by first message, the outer
/// first); `None` when they don't match.
fn frame_order(graph: &Graph, layout: &Layout) -> Option<Vec<usize>> {
    let mut frames: Vec<usize> = (0..graph.sequence_frames.len()).collect();
    frames.sort_by(|&a, &b| {
        let (fa, fb) = (graph.sequence_frames.get(a), graph.sequence_frames.get(b));
        let key = |f: Option<&SequenceFrame>| f.map_or((0, std::cmp::Reverse(0)), |f| (f.start_idx, std::cmp::Reverse(f.end_idx)));
        key(fa).cmp(&key(fb))
    });
    frames.retain(|&f| graph.sequence_frames.get(f).is_some_and(|f| f.start_idx < f.end_idx && f.start_idx < graph.edges.len()));
    let drawn = match &layout.diagram {
        DiagramData::Sequence(seq) => seq.frames.len(),
        _ => 0,
    };
    (drawn == frames.len()).then_some(frames)
}

/// Each frame (the renderer's `d`th drawing the source's `frames[d]`) round what is in it.
fn fit_frames(graph: &Graph, places: &[NotePlace], frames: &[usize], layout: &mut Layout, badge: f32, font_size: f32) {
    // The innermost first, so a frame holding another sets its top above the other's title; of two
    // one after the other, the earlier, so the later clears the earlier's bottom as it ends up.
    let mut order: Vec<usize> = (0..frames.len()).collect();
    let ends = |d: usize| frames.get(d).and_then(|&f| graph.sequence_frames.get(f)).map_or((0, 0), |f| (f.end_idx, f.start_idx));
    order.sort_by_key(|&d| {
        let (end, start) = ends(d);
        (end, std::cmp::Reverse(start), std::cmp::Reverse(d))
    });
    for d in order {
        if let Some(frame) = frames.get(d).and_then(|&f| graph.sequence_frames.get(f)) {
            let source_index = frames.get(d).copied().unwrap_or(0);
            fit_frame(layout, graph, places, frames, d, frame, source_index, badge, font_size);
        }
    }
}

/// Each arrow between two lanes with its label centred just above it, as Mermaid draws it (and the
/// renderer does with nothing in the way). Where something was in the way, the label of an arrow
/// to its own lane above, the renderer slid the label along its arrow or put it below; here the
/// rows are opened up for it instead ([`open_rows`]).
fn labels_above(layout: &mut Layout) {
    for edge in &mut layout.edges {
        let (Some(label), Some(&(x0, y0)), Some(&(x1, _))) = (&edge.label, edge.points.first(), edge.points.last()) else {
            continue;
        };
        let level = edge.points.iter().all(|p| (p.1 - y0).abs() < 0.5);
        if level && (x1 - x0).abs() >= 1.0 {
            let anchor = ((x0 + x1) / 2.0, y0 - LABEL_LIFT - label.height / 2.0);
            edge.label_anchor = Some(anchor);
        }
    }
}

/// The bottom of the participants' boxes at the head (0 with none).
fn heads(layout: &Layout) -> f32 {
    layout.nodes.values().map(|n| n.y + n.height).fold(0.0, f32::max)
}

/// Moves each row up to [`ROW_ROOM`] below everything above it (the participants' boxes for the
/// first) where the renderer left more; frames get their titles' room back as they are fitted.
fn close_rows(layout: &mut Layout, badge: f32, font_size: f32) {
    let room = font_size * ROW_ROOM;
    let rows = rows(layout);
    let mut above = heads(layout);
    for (k, &row) in rows.iter().enumerate() {
        let here = row_boxes(layout, row, badge, font_size);
        if here.is_empty() {
            continue;
        }
        let excess = top(&here) - (above + room);
        if excess > 0.5 {
            shift_rows(layout, k, top(&here) - 0.5, -excess);
        }
        above = above.max(bottom(&row_boxes(layout, row, badge, font_size)));
    }
}

/// Each `rect` frame (fitted round its rows like the others) as a box of its colour behind the
/// drawing, with no line round it, tag or condition: Mermaid's highlight of those rows.
fn rect_boxes(layout: &mut Layout, dark: bool) {
    let DiagramData::Sequence(seq) = &mut layout.diagram else { return };
    let (rects, frames): (Vec<_>, Vec<_>) = std::mem::take(&mut seq.frames).into_iter().partition(|f| f.kind == SequenceFrameKind::Rect);
    seq.frames = frames;
    let fills = rects.into_iter().map(|f| {
        // The colour is its condition, which the renderer wrapped in brackets and maybe over lines.
        let written = f.section_labels.first().map(|l| l.text.lines.join(" ")).unwrap_or_default();
        let written = written.trim().trim_start_matches('[').trim_end_matches(']');
        let ([r, g, b], alpha) = crate::html::css_color(written).map_or(([0x94, 0xA3, 0xB8], 0.15), |rgb| (rgb, css_alpha(written)));
        let alpha = if dark { alpha * DARK_TINT } else { alpha };
        SequenceBoxLayout {
            x: f.x,
            y: f.y,
            width: f.width,
            height: f.height,
            label: None,
            color: Some(format!("{RECT_MARK}#{r:02x}{g:02x}{b:02x}/{alpha:.3}")),
        }
    });
    // Behind the participants' own boxes, whose lines then show over it.
    let own = std::mem::take(&mut seq.boxes);
    seq.boxes = fills.chain(own).collect();
}

/// A CSS colour's alpha, 0 to 1: `rgba(…, 0.5)`, `rgb(… / 50%)`, `#rrggbbaa`, `#rgba`; 1 when it
/// has none.
fn css_alpha(color: &str) -> f32 {
    let v = color.trim().to_ascii_lowercase();
    let number = |a: &str| match a.trim().strip_suffix('%') {
        Some(pc) => pc.trim().parse::<f32>().ok().map(|p| p / 100.0),
        None => a.trim().parse::<f32>().ok(),
    };
    let alpha = if let Some(hex) = v.strip_prefix('#') {
        let digits = |r: std::ops::Range<usize>| hex.get(r).and_then(|d| u8::from_str_radix(d, 16).ok()).map(f32::from);
        match hex.len() {
            4 => digits(3..4).map(|d| d / 15.0),
            8 => digits(6..8).map(|d| d / 255.0),
            _ => None,
        }
    } else {
        let args = v.split_once('(').and_then(|(_, a)| a.strip_suffix(')')).unwrap_or_default();
        match args.split_once('/') {
            Some((_, a)) => number(a),
            None => args.split(',').nth(3).and_then(number),
        }
    };
    alpha.filter(|a| a.is_finite()).map_or(1.0, |a| a.clamp(0.0, 1.0))
}

/// The SVG with each `rect`'s box ([`rect_boxes`]) filled with its colour and no line round it (the
/// renderer gave a participants' box a faint fill and a border).
pub(super) fn rect_fills(svg: &str) -> String {
    let key = format!("fill=\"{RECT_MARK}");
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find(&key) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let value = from.get(key.len()..).unwrap_or_default();
        let (Some(quote), Some(end)) = (value.find('"'), from.find("/>")) else {
            out.push_str(from);
            return out;
        };
        let fill = value.get(..quote).unwrap_or_default();
        let (color, alpha) = fill.split_once('/').unwrap_or((fill, "1"));
        out.push_str(&format!("fill=\"{color}\" fill-opacity=\"{alpha}\" stroke=\"none\"/>"));
        rest = from.get(end + 2..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// The participants' boxes at the foot below everything (an arrow to its own lane last of all
/// ran into them).
fn clear_feet(layout: &mut Layout, badge: f32, font_size: f32) {
    let DiagramData::Sequence(seq) = &layout.diagram else { return };
    let feet = seq.footboxes.iter().map(|f| f.y).fold(f32::MAX, f32::min);
    if feet == f32::MAX {
        return;
    }
    let mut lowest: Vec<Rect> = rows(layout).into_iter().flat_map(|row| row_boxes(layout, row, badge, font_size)).collect();
    if let DiagramData::Sequence(seq) = &layout.diagram {
        lowest.extend(seq.frames.iter().map(|f| [f.x, f.y, f.x + f.width, f.y + f.height]));
    }
    let dy = bottom(&lowest) + FOOT_GAP - feet;
    if lowest.is_empty() || dy <= 0.0 {
        return;
    }
    // Only the feet (and the lifelines down to them) move: what reaches below them stays.
    if let DiagramData::Sequence(seq) = &mut layout.diagram {
        for f in &mut seq.footboxes {
            f.y += dy;
        }
        for l in &mut seq.lifelines {
            if l.y2 >= feet - 0.5 {
                l.y2 += dy;
            }
        }
    }
    layout.height += dy;
}

/// The boxes of message `i`: its line (with its loop, for an arrow to its own lane), its label and
/// its number.
fn message_boxes(layout: &Layout, i: usize, badge: f32, font_size: f32) -> Vec<Rect> {
    let mut boxes = Vec::new();
    let Some(edge) = layout.edges.get(i) else { return boxes };
    let xs = edge.points.iter().map(|p| p.0);
    let ys = edge.points.iter().map(|p| p.1);
    let (x0, x1) = (xs.clone().fold(f32::MAX, f32::min), xs.fold(f32::MIN, f32::max));
    let (y0, y1) = (ys.clone().fold(f32::MAX, f32::min), ys.fold(f32::MIN, f32::max));
    if x0 <= x1 {
        boxes.push([x0, y0 - 1.0, x1, y1 + 1.0]);
    }
    if let Some(label) = &edge.label {
        let (x, y) = edge.label_anchor.unwrap_or_else(|| {
            let gap = (font_size * 0.25).clamp(3.0, 5.0);
            ((x0 + x1) / 2.0, y0 - gap - label.height / 2.0)
        });
        let (w, h) = (label.width / 2.0 + LABEL_PAD, label.height / 2.0 + LABEL_PAD);
        boxes.push([x - w, y - h, x + w, y + h]);
    }
    // Numbered (`autonumber`), each message has one, a little above its line.
    if let DiagramData::Sequence(seq) = &layout.diagram
        && seq.numbers.len() == layout.edges.len()
        && let Some(n) = seq.numbers.get(i)
    {
        boxes.push([n.x - badge, n.y - badge, n.x + badge, n.y + badge]);
    }
    boxes
}

fn note_box(seq: &SequenceData, j: usize) -> Option<Rect> {
    seq.notes.get(j).map(|n| [n.x, n.y, n.x + n.width, n.y + n.height])
}

fn top(boxes: &[Rect]) -> f32 {
    boxes.iter().map(|b| b[1]).fold(f32::MAX, f32::min)
}

fn bottom(boxes: &[Rect]) -> f32 {
    boxes.iter().map(|b| b[3]).fold(f32::MIN, f32::max)
}

/// What the renderer stacks, top to bottom: the notes before each message, then the message.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Note(usize),
    Message(usize),
}

fn rows(layout: &Layout) -> Vec<Row> {
    let DiagramData::Sequence(seq) = &layout.diagram else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..=layout.edges.len() {
        out.extend(seq.notes.iter().enumerate().filter(|(_, n)| n.index == i).map(|(j, _)| Row::Note(j)));
        if i < layout.edges.len() {
            out.push(Row::Message(i));
        }
    }
    out
}

fn row_boxes(layout: &Layout, row: Row, badge: f32, font_size: f32) -> Vec<Rect> {
    match (row, &layout.diagram) {
        (Row::Message(i), _) => message_boxes(layout, i, badge, font_size),
        (Row::Note(j), DiagramData::Sequence(seq)) => note_box(seq, j).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Moves each row down past any row above it that it meets.
fn open_rows(layout: &mut Layout, badge: f32, font_size: f32) {
    let rows = rows(layout);
    for (k, &row) in rows.iter().enumerate() {
        let here = row_boxes(layout, row, badge, font_size);
        let mut need = 0.0f32;
        for &above in rows.iter().take(k) {
            for a in row_boxes(layout, above, badge, font_size) {
                for b in here.iter().filter(|b| meet_across(&a, b)) {
                    need = need.max(a[3] + GAP - b[1]);
                }
            }
        }
        if need > 0.0 {
            push_down(layout, k, top(&here) - 0.5, need);
        }
    }
}

/// Where in [`rows`] the first row `wanted` is (given the row and, for a note, its index), or the
/// end.
fn first_row(layout: &Layout, wanted: impl Fn(Row, usize) -> bool) -> usize {
    let DiagramData::Sequence(seq) = &layout.diagram else { return usize::MAX };
    let rows = rows(layout);
    rows.iter()
        .position(|&row| {
            let index = match row {
                Row::Note(j) => seq.notes.get(j).map_or(0, |n| n.index),
                Row::Message(i) => i,
            };
            wanted(row, index)
        })
        .unwrap_or(rows.len())
}

/// Sets frame `d` (the renderer's `d`th, drawing the source's `frame`) round what is in it: its
/// title just above the first of it, clear of what comes before (the participants' boxes too); its
/// sections' titles clear of their messages; its bottom just below the last of it, and what comes
/// after clear of that. A `rect` has no title: as much room above what is in it as below.
#[allow(clippy::too_many_arguments)]
fn fit_frame(
    layout: &mut Layout,
    graph: &Graph,
    places: &[NotePlace],
    frames: &[usize],
    d: usize,
    frame: &SequenceFrame,
    source_index: usize,
    badge: f32,
    font_size: f32,
) {
    let (start, end) = (frame.start_idx, frame.end_idx);
    let rect = frame.kind == SequenceFrameKind::Rect;
    // Round what is in it, and between it and what is outside it.
    let pad = (font_size * 0.85).max(12.0);
    let clear = (font_size * 0.6).max(GAP);
    let inside_note = |j: usize, index: usize| {
        let place = places.get(j);
        (index > start && index < end)
            || (index == start && place.is_some_and(|p| p.opens.contains(&source_index)))
            || (index == end && index > start && !place.is_some_and(|p| p.follows.contains(&source_index)))
    };
    let before_note = |j: usize, index: usize| index < start || (index == start && !inside_note(j, index));
    // The frames inside this one, and those wholly before it.
    let inner: Vec<usize> = frames
        .iter()
        .enumerate()
        .filter(|&(e, &f)| {
            e != d
                && graph.sequence_frames.get(f).is_some_and(|g| {
                    g.start_idx >= start && g.end_idx <= end && (g.start_idx, std::cmp::Reverse(g.end_idx)) > (start, std::cmp::Reverse(end))
                })
        })
        .map(|(e, _)| e)
        .collect();
    let earlier: Vec<usize> = frames
        .iter()
        .enumerate()
        .filter(|&(_, &f)| graph.sequence_frames.get(f).is_some_and(|g| g.end_idx <= start && g.start_idx < start))
        .map(|(e, _)| e)
        .collect();
    let frame_rect = |layout: &Layout, e: usize| match &layout.diagram {
        DiagramData::Sequence(seq) => seq.frames.get(e).map(|f| [f.x, f.y, f.x + f.width, f.y + f.height]),
        _ => None,
    };
    let content = |layout: &Layout, from: usize, to: usize, with_inner: bool| -> Vec<Rect> {
        let mut boxes: Vec<Rect> = (from..to.min(layout.edges.len())).flat_map(|i| message_boxes(layout, i, badge, font_size)).collect();
        if let DiagramData::Sequence(seq) = &layout.diagram {
            for (j, n) in seq.notes.iter().enumerate() {
                // A note at a section's first index is stacked before its divider: the section before's.
                let here = (n.index > from && n.index <= to) || (n.index == from && from == start);
                if here && inside_note(j, n.index) {
                    boxes.extend(note_box(seq, j));
                }
            }
        }
        if with_inner {
            boxes.extend(inner.iter().filter_map(|&e| frame_rect(layout, e)));
        }
        boxes
    };
    let Some(here) = frame_rect(layout, d) else { return };
    // What comes before it, where it is across.
    let mut before: Vec<Rect> = (0..start.min(layout.edges.len())).flat_map(|i| message_boxes(layout, i, badge, font_size)).collect();
    if let DiagramData::Sequence(seq) = &layout.diagram {
        for (j, n) in seq.notes.iter().enumerate() {
            if before_note(j, n.index) {
                before.extend(note_box(seq, j));
            }
        }
    }
    before.extend(earlier.iter().filter_map(|&e| frame_rect(layout, e)));
    before.extend(layout.nodes.values().map(|n| [n.x, n.y, n.x + n.width, n.y + n.height]));
    before.retain(|b| meet_across(b, &here));
    let first = content(layout, start, end, true);
    if first.is_empty() {
        return;
    }
    // A condition taller than the tag (wrapped) hung above the frame's top: below it now.
    let conditioned = !rect && frame.sections.first().is_some_and(|s| s.label.is_some());
    if conditioned
        && let DiagramData::Sequence(seq) = &mut layout.diagram
        && let Some(f) = seq.frames.get_mut(d)
        && let Some(label) = f.section_labels.first_mut()
    {
        label.y = label.y.max(f.y + label.text.height / 2.0 + 2.0);
    }
    let title = if rect { pad - TITLE_GAP } else { title_height(layout, d, conditioned) };
    let mut want = top(&first) - title - TITLE_GAP;
    let floor = if before.is_empty() { f32::MIN } else { bottom(&before) + clear };
    if want < floor {
        let from = first_row(layout, |row, index| match row {
            Row::Message(i) => i >= start,
            Row::Note(j) => index > start || (index == start && inside_note(j, index)),
        });
        push_down(layout, from, top(&first) - 0.5, floor - want);
        want = floor;
    }
    move_top(layout, d, want, conditioned);
    // Each section after the first: its divider clear of the section before, its title clear of
    // its messages.
    for (k, pair) in frame.sections.windows(2).enumerate() {
        let [prev, section] = pair else { continue };
        let earlier_part = content(layout, prev.start_idx, prev.end_idx, false);
        // The section's rows: its messages, and the notes after its first.
        let from = first_row(layout, |row, index| match row {
            Row::Message(i) => i >= section.start_idx,
            Row::Note(_) => index > section.start_idx,
        });
        if let Some(divider) = divider(layout, d, k) {
            let need = if earlier_part.is_empty() { 0.0 } else { bottom(&earlier_part) + GAP - divider };
            if need > 0.0 {
                push_down(layout, from, divider - 0.5, need);
            }
        }
        let part = content(layout, section.start_idx, section.end_idx, false);
        // Only sections with a condition have a title: its place among those. A condition taller
        // than a line (wrapped) hung over the divider: below it now.
        let titled = section.label.is_some().then(|| frame.sections.iter().take(k + 1).filter(|s| s.label.is_some()).count());
        if let (Some(t), Some(line)) = (titled, divider(layout, d, k))
            && let DiagramData::Sequence(seq) = &mut layout.diagram
            && let Some(label) = seq.frames.get_mut(d).and_then(|f| f.section_labels.get_mut(t))
        {
            label.y = label.y.max(line + label.text.height / 2.0 + 3.0);
        }
        if let Some(label) = titled.and_then(|t| section_label(layout, d, t))
            && !part.is_empty()
        {
            let need = label[3] + TITLE_GAP - top(&part);
            if need > 0.0 {
                push_down(layout, from, top(&part) - 0.5, need);
            }
        }
    }
    // The bottom just below the last of it.
    let all = content(layout, start, end, true);
    widen(layout, d, &all, conditioned);
    if !all.is_empty()
        && let DiagramData::Sequence(seq) = &mut layout.diagram
        && let Some(f) = seq.frames.get_mut(d)
    {
        f.height = bottom(&all) + pad - f.y;
    }
    // All that comes after it (a note written just after it too) below its bottom, as its rows
    // are across the drawing.
    let Some(here) = frame_rect(layout, d) else { return };
    let from = first_row(layout, |row, index| match row {
        Row::Message(i) => i >= end,
        Row::Note(j) => index > end || (index == end && places.get(j).is_some_and(|p| p.follows.contains(&source_index))),
    });
    let after: Vec<Rect> = rows(layout).into_iter().skip(from).flat_map(|row| row_boxes(layout, row, badge, font_size)).collect();
    if !after.is_empty() && top(&after) < here[3] + clear {
        // From just below its bottom: it stays (the renderer may have drawn a note after it in it).
        push_down(layout, from, here[3] + 0.01, here[3] + clear - top(&after));
    }
}

/// Frame `d` as wide as what is in it (`inside`: its messages' labels, its notes), as Mermaid's
/// frames hold their text: a label reaching past the lanes it joins stuck out of the frame.
fn widen(layout: &mut Layout, d: usize, inside: &[Rect], conditioned: bool) {
    // Within the drawing, which the renderer made as wide as the labels.
    let left = (inside.iter().map(|b| b[0]).fold(f32::MAX, f32::min) - GAP).max(1.0);
    let right = (inside.iter().map(|b| b[2]).fold(f32::MIN, f32::max) + GAP).min(layout.width - 1.0);
    let DiagramData::Sequence(seq) = &mut layout.diagram else { return };
    let Some(f) = seq.frames.get_mut(d) else { return };
    if inside.is_empty() {
        return;
    }
    if left < f.x {
        let dl = f.x - left;
        f.x -= dl;
        f.width += dl;
        f.label_box.0 -= dl;
        f.label.x -= dl;
        if conditioned && let Some(first) = f.section_labels.first_mut() {
            first.x -= dl;
        }
    }
    if right > f.x + f.width {
        f.width = right - f.x;
    }
}

/// The height of frame `d`'s title row: its kind's tag, and its first section's condition if it
/// has one.
fn title_height(layout: &Layout, d: usize, conditioned: bool) -> f32 {
    let DiagramData::Sequence(seq) = &layout.diagram else { return 0.0 };
    let Some(f) = seq.frames.get(d) else { return 0.0 };
    let tag = f.label_box.1 + f.label_box.3;
    let condition = f.section_labels.first().filter(|_| conditioned).map_or(f32::MIN, |l| l.y + l.text.height / 2.0);
    tag.max(condition) - f.y
}

/// The divider before section `k + 1` of frame `d`.
fn divider(layout: &Layout, d: usize, k: usize) -> Option<f32> {
    let DiagramData::Sequence(seq) = &layout.diagram else { return None };
    seq.frames.get(d)?.dividers.get(k).copied()
}

/// The box of section `k`'s condition in frame `d`.
fn section_label(layout: &Layout, d: usize, k: usize) -> Option<Rect> {
    let DiagramData::Sequence(seq) = &layout.diagram else { return None };
    let l = seq.frames.get(d)?.section_labels.get(k)?;
    Some([l.x - l.text.width / 2.0, l.y - l.text.height / 2.0, l.x + l.text.width / 2.0, l.y + l.text.height / 2.0])
}

/// Moves frame `d`'s top (and its title: its tag, and its first section's condition when it has
/// one) to `y`, its bottom staying.
fn move_top(layout: &mut Layout, d: usize, y: f32, conditioned: bool) {
    let DiagramData::Sequence(seq) = &mut layout.diagram else { return };
    let Some(f) = seq.frames.get_mut(d) else { return };
    let delta = y - f.y;
    f.y += delta;
    f.height -= delta;
    f.label_box.1 += delta;
    f.label.y += delta;
    if conditioned && let Some(first) = f.section_labels.first_mut() {
        first.y += delta;
    }
}

/// Opens the drawing: the rows from the `from`th on (as [`rows`] lists them) move down by `dy`,
/// those before staying whatever their height (an arrow to its own lane reaches below its row's
/// line); the rest moves if it is below `y0`, and grows if it spans it (a frame, a lifeline, an
/// activation).
fn push_down(layout: &mut Layout, from: usize, y0: f32, dy: f32) {
    if dy > 0.0 {
        shift_rows(layout, from, y0, dy);
    }
}

/// As [`push_down`], `dy` up when it is less than 0: what spans `y0` shrinks (never to nothing).
fn shift_rows(layout: &mut Layout, from: usize, y0: f32, dy: f32) {
    if dy == 0.0 || !dy.is_finite() {
        return;
    }
    let shift = |y: &mut f32| {
        if *y >= y0 {
            *y += dy;
        }
    };
    let moving: Vec<Row> = rows(layout).into_iter().skip(from).collect();
    let numbered = matches!(&layout.diagram, DiagramData::Sequence(seq) if seq.numbers.len() == layout.edges.len());
    for row in &moving {
        match *row {
            Row::Message(i) => {
                if let Some(edge) = layout.edges.get_mut(i) {
                    for p in &mut edge.points {
                        p.1 += dy;
                    }
                    for anchor in [&mut edge.label_anchor, &mut edge.start_label_anchor, &mut edge.end_label_anchor].into_iter().flatten() {
                        anchor.1 += dy;
                    }
                }
                if numbered
                    && let DiagramData::Sequence(seq) = &mut layout.diagram
                    && let Some(n) = seq.numbers.get_mut(i)
                {
                    n.y += dy;
                }
            }
            Row::Note(j) => {
                if let DiagramData::Sequence(seq) = &mut layout.diagram
                    && let Some(n) = seq.notes.get_mut(j)
                {
                    n.y += dy;
                }
            }
        }
    }
    for node in layout.nodes.values_mut() {
        shift(&mut node.y);
    }
    if let DiagramData::Sequence(seq) = &mut layout.diagram {
        for f in &mut seq.frames {
            if f.y >= y0 {
                f.y += dy;
                f.label_box.1 += dy;
                f.label.y += dy;
            } else if f.y + f.height >= y0 {
                f.height = (f.height + dy).max(1.0);
            }
            for l in &mut f.section_labels {
                shift(&mut l.y);
            }
            for divider in &mut f.dividers {
                shift(divider);
            }
        }
        if !numbered {
            for n in &mut seq.numbers {
                shift(&mut n.y);
            }
        }
        for a in &mut seq.activations {
            if a.y >= y0 {
                a.y += dy;
            } else if a.y + a.height >= y0 {
                a.height = (a.height + dy).max(1.0);
            }
        }
        for b in &mut seq.boxes {
            if b.y >= y0 {
                b.y += dy;
            } else if b.y + b.height >= y0 {
                b.height = (b.height + dy).max(1.0);
            }
        }
        for l in &mut seq.lifelines {
            shift(&mut l.y1);
            shift(&mut l.y2);
        }
        for f in &mut seq.footboxes {
            shift(&mut f.y);
        }
    }
    layout.height += dy;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mermaid_rs_renderer::RenderOptions;

    /// The diagram laid out as it is drawn, with its frames, notes and numbers.
    fn laid(source: &str) -> (Layout, Graph) {
        let graph = mermaid_rs_renderer::parse_mermaid_strict(source).unwrap_or_else(|e| panic!("{e}")).graph;
        let (layout, _, _) = super::super::laid_out(source, &RenderOptions::default()).unwrap_or_else(|e| panic!("{e}"));
        (layout, graph)
    }

    fn seq(layout: &Layout) -> &SequenceData {
        match &layout.diagram {
            DiagramData::Sequence(seq) => seq,
            _ => panic!("not a sequence diagram"),
        }
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a[0] < b[2] - 0.5 && b[0] < a[2] - 0.5 && a[1] < b[3] - 0.5 && b[1] < a[3] - 0.5
    }

    /// The title row of each frame: its tag and its first condition.
    fn titles(layout: &Layout) -> Vec<Rect> {
        seq(layout)
            .frames
            .iter()
            .map(|f| {
                let (x, y, w, h) = f.label_box;
                let mut r = [x, y, x + w, y + h];
                if let Some(l) = f.section_labels.first() {
                    r = [
                        r[0].min(l.x - l.text.width / 2.0),
                        r[1].min(l.y - l.text.height / 2.0),
                        r[2].max(l.x + l.text.width / 2.0),
                        r[3].max(l.y + l.text.height / 2.0),
                    ];
                }
                r
            })
            .collect()
    }

    const NESTED: &str = "sequenceDiagram\n    autonumber\n    participant L as 연계 서버\n    participant C as 변환기\n    participant J as 주소 API\n    participant D as 자료\n    D-->>L: 송신 대상 목록\n    loop 기관별(A, B) 각각\n        L->>C: 행 만들기(dto, config)\n        Note over C: 전화번호 형식,<br/>기관별 필드 맞춤\n        opt B 인 경우\n            C->>J: 우편번호로 주소 조회\n            J-->>C: 시도/시군구\n        end\n        C-->>L: 변환된 행\n        L->>L: 파일 작성<br/>→ ZIP 압축\n        L->>D: 송신 결과\n        alt 성공\n            L->>D: 결과 갱신<br/>(TRSM_YN='Y',<br/>TRSM_YMD)\n        else 실패: 연결이 끊기거나 응답이 늦은 경우\n            L->>D: 실패 갱신\n        end\n    end\n    L->>L: 정리<br/>임시 파일 지우기";

    #[test]
    fn frame_titles_meet_nothing() {
        let (layout, _) = laid(NESTED);
        let s = seq(&layout);
        let titles = titles(&layout);
        assert_eq!(titles.len(), 3);
        // No two titles meet, and none meets a message or a note.
        for (i, a) in titles.iter().enumerate() {
            for b in titles.iter().skip(i + 1) {
                assert!(!overlap(a, b), "titles {a:?} and {b:?}");
            }
            for m in 0..layout.edges.len() {
                for b in message_boxes(&layout, m, 6.3, 14.0) {
                    assert!(!overlap(a, &b), "title {a:?} over message {m} {b:?}");
                }
            }
            for n in &s.notes {
                assert!(!overlap(a, &[n.x, n.y, n.x + n.width, n.y + n.height]), "title {a:?} over a note");
            }
        }
        // The note before `opt` is outside it, above it.
        let note = s.notes.first().map(|n| n.y + n.height).unwrap_or_default();
        let opt = s.frames.iter().find(|f| f.kind == mermaid_rs_renderer::ir::SequenceFrameKind::Opt).map(|f| f.y).unwrap_or_default();
        assert!(opt > note, "opt starts below the note before it");
        // A condition under its divider.
        let alt = s.frames.iter().find(|f| f.kind == mermaid_rs_renderer::ir::SequenceFrameKind::Alt);
        if let Some(alt) = alt
            && let (Some(&line), Some(l)) = (alt.dividers.first(), alt.section_labels.get(1))
        {
            assert!(l.y - l.text.height / 2.0 >= line, "else's condition below its divider");
        }
    }

    #[test]
    fn rows_meet_no_row_above_and_the_feet_stay_clear() {
        let (layout, _) = laid(NESTED);
        let rows = rows(&layout);
        let boxes: Vec<Vec<Rect>> = rows.iter().map(|&r| row_boxes(&layout, r, 6.3, 14.0)).collect();
        for (k, here) in boxes.iter().enumerate() {
            for above in boxes.iter().take(k) {
                for a in above {
                    for b in here {
                        assert!(!(meet_across(a, b) && a[3] > b[1] + 0.5), "row {k} {b:?} meets {a:?} above it");
                    }
                }
            }
        }
        let lowest = boxes.iter().flatten().map(|b| b[3]).fold(f32::MIN, f32::max);
        let feet = seq(&layout).footboxes.iter().map(|f| f.y).fold(f32::MAX, f32::min);
        assert!(feet >= lowest + GAP, "the last arrow to its own lane ends above the feet");
        // Each frame holds its own and stays in the drawing.
        for f in &seq(&layout).frames {
            assert!(f.x >= 0.0 && f.x + f.width <= layout.width && f.y + f.height <= feet, "frame inside");
        }
    }

    #[test]
    fn a_note_first_in_a_frame_is_in_it() {
        let (layout, graph) = laid("sequenceDiagram\n    A->>B: 시작\n    loop 매 분\n        Note over A: 확인\n        A->>B: 묻기\n    end");
        let places = note_places("sequenceDiagram\n    A->>B: 시작\n    loop 매 분\n        Note over A: 확인\n        A->>B: 묻기\n    end", &graph);
        assert!(places.is_some_and(|p| p.first().is_some_and(|n| n.opens == vec![0])));
        let s = seq(&layout);
        let (Some(note), Some(frame)) = (s.notes.first(), s.frames.first()) else { panic!("a note and a frame") };
        let title = titles(&layout).first().map_or(0.0, |t| t[3]);
        assert!(frame.y < note.y && title <= note.y, "the frame's title above the note in it");
        // The same note before the frame stays out of it.
        let (layout, _) = laid("sequenceDiagram\n    A->>B: 시작\n    Note over A: 확인\n    loop 매 분\n        A->>B: 묻기\n    end");
        let s = seq(&layout);
        let (Some(note), Some(frame)) = (s.notes.first(), s.frames.first()) else { panic!("a note and a frame") };
        assert!(frame.y > note.y + note.height, "the frame below the note before it");
    }

    /// Two highlighted stretches with an arrow between, arrows to their own lane with tall labels
    /// in them and a note after the second.
    const BAKERY: &str = "sequenceDiagram\n    participant 손님\n    participant 빵집\n    participant 농장\n    rect rgb(255, 244, 214)\n    손님->>손님: 장바구니 정리<br/>쿠폰 확인<br/>포장 고르기<br/>배달 시간 정하기\n    손님->>빵집: 주문\n    end\n    빵집->>농장: 밀가루 요청\n    rect rgba(200, 230, 255, 0.6)\n    농장->>농장: 창고 확인<br/>무게 달기<br/>포장하기\n    농장-->>빵집: 밀가루\n    end\n    Note over 빵집: 반죽 시작";

    fn rows_clear(layout: &Layout) {
        let boxes: Vec<Vec<Rect>> = rows(layout).iter().map(|&r| row_boxes(layout, r, 6.3, 14.0)).collect();
        for (k, here) in boxes.iter().enumerate() {
            for a in boxes.iter().take(k).flatten() {
                for b in here {
                    assert!(!(meet_across(a, b) && a[3] > b[1] + 0.5), "row {k} {b:?} meets {a:?} above it");
                }
            }
        }
    }

    #[test]
    fn a_rect_is_its_colour_behind_its_rows() {
        let (layout, _) = laid(BAKERY);
        let s = seq(&layout);
        assert!(s.frames.is_empty(), "no frame, tag or condition for a rect");
        let colours: Vec<&str> = s.boxes.iter().filter_map(|b| b.color.as_deref()).collect();
        assert_eq!(colours, ["monun-rect#fff4d6/1.000", "monun-rect#c8e6ff/0.600"]);
        let [first, second] = [&s.boxes[0], &s.boxes[1]].map(|b| [b.x, b.y, b.x + b.width, b.y + b.height]);
        // Each round its rows (within the drawing, a point in from its edge), below the participants'
        // boxes, the note after the second below it.
        let inside = |b: &Rect, r: &Rect| b[0] <= r[0] + 1.0 && b[1] <= r[1] && r[2] <= b[2] + 1.0 && r[3] <= b[3];
        for (rect, messages) in [(first, 0..2), (second, 3..5)] {
            for m in messages {
                for r in message_boxes(&layout, m, 6.3, 14.0) {
                    assert!(inside(&rect, &r), "message {m} {r:?} in {rect:?}");
                }
            }
        }
        assert!(first[1] >= heads(&layout), "below the participants");
        let note = s.notes.first().map_or(0.0, |n| n.y);
        assert!(note >= second[3], "the note after it below it");
        // The arrow between them just clear of both.
        let between = message_boxes(&layout, 2, 6.3, 14.0);
        let clear = 14.0 * 0.6;
        assert!((top(&between) - first[3] - clear).abs() < 1.0, "{} below the first", top(&between) - first[3]);
        assert!((second[1] - bottom(&between) - clear).abs() < 1.0, "{} above the second", second[1] - bottom(&between));
        rows_clear(&layout);
        // Drawn filled with its colour and no line, in the dark theme a tint of it.
        let svg = super::super::svg(BAKERY, false).unwrap_or_default();
        assert!(svg.contains("fill=\"#fff4d6\" fill-opacity=\"1.000\" stroke=\"none\""), "{svg}");
        assert!(svg.contains("fill=\"#c8e6ff\" fill-opacity=\"0.600\" stroke=\"none\""));
        assert!(!svg.contains(RECT_MARK) && !svg.contains(">rect<") && !svg.contains("rgb("), "no tag or condition");
        let dark = super::super::svg(BAKERY, true).unwrap_or_default();
        assert!(dark.contains("fill=\"#fff4d6\" fill-opacity=\"0.180\""), "a tint in the dark");
    }

    #[test]
    fn an_arrow_to_its_own_lane_leaves_no_room_for_its_label_above_it() {
        // Its label is beside its loop: the renderer still kept the label's height above it.
        let (layout, _) = laid("sequenceDiagram\n    A->>B: 보내기\n    B->>B: 하나<br/>둘<br/>셋<br/>넷<br/>다섯\n    B->>A: 받기");
        let [sent, own, back] = [0, 1, 2].map(|i| message_boxes(&layout, i, 6.3, 14.0));
        assert!(top(&own) - bottom(&sent) <= 14.0 * ROW_ROOM + 0.5, "{} between", top(&own) - bottom(&sent));
        assert!(top(&back) - bottom(&own) <= 14.0 * ROW_ROOM + 0.5);
        rows_clear(&layout);
        // Arrows with a line of label each keep the renderer's room.
        let (plain, _) = laid("sequenceDiagram\n    A->>B: 하나\n    B->>A: 둘");
        let graph =
            mermaid_rs_renderer::parse_mermaid_strict("sequenceDiagram\n    A->>B: 하나\n    B->>A: 둘").unwrap_or_else(|e| panic!("{e}")).graph;
        let options = RenderOptions::default();
        let mut raw = mermaid_rs_renderer::compute_layout(&graph, &options.theme, &options.layout);
        labels_above(&mut raw);
        let gap = |l: &Layout| top(&message_boxes(l, 1, 6.3, 14.0)) - bottom(&message_boxes(l, 0, 6.3, 14.0));
        assert!((gap(&plain) - gap(&raw)).abs() < 0.01, "{} and the renderer's {}", gap(&plain), gap(&raw));
    }

    /// Every arrow between two lanes has its label centred just above it.
    fn labels_over_arrows(layout: &Layout) {
        for (i, edge) in layout.edges.iter().enumerate() {
            let (Some(label), Some(&(x0, y0)), Some(&(x1, y1))) = (&edge.label, edge.points.first(), edge.points.last()) else {
                continue;
            };
            if (y1 - y0).abs() > 0.5 || (x1 - x0).abs() < 1.0 {
                continue;
            }
            let (x, y) = edge.label_anchor.unwrap_or_else(|| panic!("message {i} has no label place"));
            assert!((x - (x0 + x1) / 2.0).abs() < 0.5, "message {i}'s label at {x}, its arrow from {x0} to {x1}");
            // Clear of it by more than the renderer's 2.4 that would draw a box round the label.
            let foot = y + label.height / 2.0 + 2.0;
            assert!(y0 - foot > 2.4, "message {i}'s label at {y}, its arrow at {y0}");
            assert!(y0 - foot <= 6.0, "message {i}'s label {} above its arrow", y0 - y);
        }
    }

    #[test]
    fn a_label_stays_above_its_arrow_under_a_tall_one_beside_a_loop() {
        // The label beside the loop reaches over the next arrow: the renderer put that arrow's label
        // below it, and the reply's along it, past the rect.
        let source = "sequenceDiagram\n    participant 손님\n    participant 빵집\n    rect rgb(255, 244, 214)\n    손님->>손님: 장바구니 정리<br/>쿠폰 확인\n    손님->>빵집: 주문\n    end\n    빵집-->>손님: 영수증";
        let (layout, _) = laid(source);
        labels_over_arrows(&layout);
        rows_clear(&layout);
        // Below the loop's label, by no more than a line.
        let [own, order] = [0, 1].map(|i| message_boxes(&layout, i, 6.3, 14.0));
        assert!(top(&order) - bottom(&own) <= 14.0 * ROW_ROOM + 0.5, "{} between", top(&order) - bottom(&own));
        // The reply below the rect, its label too.
        let s = seq(&layout);
        let rect = s.boxes.first().map(|b| b.y + b.height).unwrap_or_else(|| panic!("no rect"));
        assert!(top(&message_boxes(&layout, 2, 6.3, 14.0)) >= rect);
        for source in [BAKERY, NESTED] {
            let (layout, _) = laid(source);
            labels_over_arrows(&layout);
            rows_clear(&layout);
        }
    }

    #[test]
    fn css_alphas() {
        assert_eq!(css_alpha("rgb(1, 2, 3)"), 1.0);
        assert_eq!(css_alpha("rgba(1, 2, 3, 0.25)"), 0.25);
        assert_eq!(css_alpha("rgb(1 2 3 / 40%)"), 0.4);
        assert_eq!(css_alpha("#11223380"), 128.0 / 255.0);
        assert_eq!(css_alpha("#123f"), 1.0);
        assert_eq!(css_alpha("rgba(1, 2, 3, 7)"), 1.0);
        assert_eq!(
            rect_fills("<rect fill=\"monun-rect#aabbcc/0.500\" fill-opacity=\"0.12\" stroke=\"#000\" stroke-width=\"1.2\"/>"),
            "<rect fill=\"#aabbcc\" fill-opacity=\"0.500\" stroke=\"none\"/>"
        );
    }

    #[test]
    fn a_source_read_otherwise_leaves_notes_before_frames() {
        let graph = mermaid_rs_renderer::parse_mermaid_strict("sequenceDiagram\n    A->>B: 하나\n    Note over A: 메모")
            .unwrap_or_else(|e| panic!("{e}"))
            .graph;
        assert!(note_places("sequenceDiagram\n    A->>B: 하나\n    A->>B: 둘\n    Note over A: 메모", &graph).is_none());
    }
}
