//! Back and forward between the files in front, as a browser goes between pages: the mouse's Back
//! and Forward buttons bring the file that was in front before (or after) to the front again, so a
//! document read a moment ago is a click away without the group panel. A keyboard's Back and
//! Forward keys do the same, and so do a mouse's buttons on Android, which sends them as those
//! keys (as it does a phone's back gesture). Back closes a repository's list shown over the files
//! first ([`crate::github::back_to_files`]). A web page goes back
//! through its own pages first and passes the button on once it has none left that way
//! ([`crate::web_view::State::file_steps`]); so does a button pressed on its tab's tool bar
//! ([`crate::web_view::Order::Step`]).
//!
//! The history is of the open windows: one that has closed (its file closed, the group changed) is
//! passed over.

use egui::{Key, PointerButton};
use serde_json::json;

use crate::SheetApp;

/// The most files kept each way.
const KEPT: usize = 50;

/// The windows that were in front, nearest last.
#[derive(Default)]
pub struct History {
    back: Vec<u64>,
    forward: Vec<u64>,
    /// The window in front when last looked.
    front: Option<u64>,
}

/// Notes the window in front (each frame): a new one puts the one before it on the way back, and
/// clears the way forward, as a link followed in a browser does.
pub(crate) fn track(app: &mut SheetApp) {
    let now = app.session.active_window();
    let h = &mut app.history;
    if now == h.front {
        return;
    }
    if let Some(before) = h.front {
        keep(&mut h.back, before);
        h.forward.clear();
    }
    h.front = now;
}

/// The mouse's Back and Forward buttons anywhere in the window (or the Back and Forward keys), and
/// those a web page passed on. On a web tab's tool bar (its address line) they go to the page
/// first, as on the page itself.
pub(crate) fn input(app: &mut SheetApp, ctx: &egui::Context) {
    let (back, forward, pos) = ctx.input(|i| {
        // A key held down steps once, as a button does.
        let key = |k: Key| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, repeat: false, .. } if *key == k));
        (
            i.pointer.button_pressed(PointerButton::Extra1) || key(Key::BrowserBack),
            i.pointer.button_pressed(PointerButton::Extra2) || key(Key::BrowserForward),
            i.pointer.interact_pos(),
        )
    });
    let mut steps: Vec<bool> = std::mem::take(&mut app.web.file_steps);
    // A menu or the group panel floating over the tab is the app's, not the page's.
    let floating = pos.and_then(|p| ctx.layer_id_at(p)).is_some_and(|l| l.order != egui::Order::Background);
    for (pressed, way) in [(back, true), (forward, false)] {
        if !pressed {
            continue;
        }
        match crate::web_view::page_at(app, pos.filter(|_| !floating)) {
            Some(uid) => app.web.orders.push((uid, crate::web_view::Order::Step { back: way })),
            None => steps.push(way),
        }
    }
    let gesture = ends_gesture(ctx, back);
    for back in steps {
        // Back closes what shows over the files first: what holds it ([`hold_back`]: a
        // diagram's window drawn in the app's own, on a phone, or a document's list of headings
        // or the group panel a tap opened), a GitHub dialog, the repository's list.
        if back && (gesture || held(ctx) || crate::github::back_to_files(app)) {
            continue;
        }
        step(app, back);
    }
}

/// Where [`hold_back`] notes the frame it was last called in.
fn back_held_id() -> egui::Id {
    egui::Id::unique("monun.file_history.back_held")
}

/// Something shown over the files that Back closes, drawn by the app itself (a diagram's window
/// on a phone, which has no windows of the system's; a document's list of headings or the group
/// panel, opened by a tap), says so each frame it shows: Back is then left to it
/// ([`back_pressed`]), and goes back no file.
pub(crate) fn hold_back(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(back_held_id(), frame));
}

/// Whether something holds Back ([`hold_back`]), as of the frame before.
fn held(ctx: &egui::Context) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(back_held_id())).is_some_and(|f| f + 1 >= frame)
}

/// Whether Back is pressed this frame: the key (a phone's back) or the mouse's button.
pub(crate) fn back_pressed(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(Key::BrowserBack) || i.pointer.button_pressed(PointerButton::Extra1))
}

/// Where [`closed_by_press`] notes the press.
fn press_id() -> egui::Id {
    egui::Id::unique("monun.file_history.closed_by_press")
}

/// A press elsewhere closed something a tap had opened over the files. It may be the start of a
/// phone's back gesture: the app gets its touch at the screen's edge before the system takes it
/// over, never to be lifted here. The Back that ends the gesture was for what has closed, and goes
/// back no file ([`ends_gesture`]).
pub(crate) fn closed_by_press(ctx: &egui::Context) {
    if ctx.input(|i| i.pointer.any_down()) && !back_pressed(ctx) {
        ctx.data_mut(|d| d.insert_temp(press_id(), true));
    }
}

/// Whether a Back pressed now (`back`) ends the gesture whose press closed something
/// ([`closed_by_press`]). A finger lifted in the app since, or pressed again, was no such gesture.
fn ends_gesture(ctx: &egui::Context, back: bool) -> bool {
    let another = ctx.input(|i| i.pointer.any_released() || i.pointer.any_pressed());
    ctx.data_mut(|d| if another || back { d.remove_temp::<bool>(press_id()) } else { None }).unwrap_or(false) && !another
}

/// Brings the file before (`back`) or after the one in front to the front; whether there was one.
/// Not while a dialog or the File view is open.
pub fn step(app: &mut SheetApp, back: bool) -> bool {
    if app.dialog.is_some() || app.backstage.is_some() {
        return false;
    }
    track(app);
    let open: Vec<u64> = app.session.windows().iter().map(|w| w.id).collect();
    let now = app.session.active_window();
    loop {
        let h = &mut app.history;
        let from = if back { &mut h.back } else { &mut h.forward };
        let Some(w) = from.pop() else { return false };
        if !open.contains(&w) || Some(w) == now {
            continue;
        }
        match app.run("window.activate", json!({"window": w})) {
            Ok(_) => {
                let h = &mut app.history;
                if let Some(now) = now {
                    keep(if back { &mut h.forward } else { &mut h.back }, now);
                }
                h.front = app.session.active_window();
                app.follow_active_window();
                return true;
            }
            Err(e) => {
                app.alert(e);
                return false;
            }
        }
    }
}

/// Puts `w` at the near end of a way, once (a window in front twice in a row is one step).
fn keep(way: &mut Vec<u64>, w: u64) {
    if way.last() != Some(&w) {
        way.push(w);
    }
    if way.len() > KEPT {
        way.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_keeps_a_window_once_in_a_row_and_its_newest_ones() {
        let mut way = Vec::new();
        keep(&mut way, 1);
        keep(&mut way, 1);
        keep(&mut way, 2);
        assert_eq!(way, [1, 2]);
        for w in 0..100 {
            keep(&mut way, w);
        }
        assert_eq!(way.len(), KEPT);
        assert_eq!(way.last(), Some(&99));
    }
}
