//! Typing into the selected cell through an input method (Korean above all), as in Excel: the
//! input method is on while the grid has the keyboard, and what it composes first opens the cell's
//! editor, where it goes on composing the same syllable.
//!
//! The grid tells the platform it takes text at the active cell ([`offer`]). Without that the
//! input method was off over the grid: Korean typed into a selected cell began with an English
//! letter ("gㅏㄴ글"), and only F2 or a double click gave Korean. A pre-edit the grid gets starts
//! the edit with what was committed before it and hands the pre-edit to the editor
//! ([`hand_over`]), which takes it as the input method's the first pass it has the keyboard
//! (`EditState::preedit`, `formula_bar::editor_widget`). Moving the keyboard to the editor would
//! end the composition (egui interrupts it on a focus change, and the platform then cancels or
//! commits the syllable), so [`Handover`] lifts the interruption from the pass that hands it over.

use egui::{ImeObservation, ImeTarget, Rect};

use super::Sheet;
use super::geo::Geo;
use crate::SheetApp;

/// The input method's owner while the grid has the keyboard (no editor open). A shell that drives
/// the input method itself (Android's) tells it from a text field's.
pub fn ime_owner() -> egui::Id {
    egui::Id::unique("monun.grid.typing")
}

/// Tells the platform, for this pass, whether the grid takes text: over the active cell, as in
/// Excel, but not while key tips show (their letters must come as letters).
pub(super) fn offer(app: &mut SheetApp, ctx: &egui::Context, layer: egui::LayerId, geo: &Geo, sh: &Sheet) {
    let active = app.session.active().map(|d| d.selection.active);
    let Some(active) = active.filter(|_| app.keytips.prefix().is_none()) else {
        absent(app, ctx);
        return;
    };
    let cell = match sh.merge_at(active) {
        Some(m) => geo.range_rect(sh, m),
        None => geo.cell_rect(sh, active),
    };
    publish(app, ctx, layer, geo.cells, geo.mirror_rect(cell));
}

/// Tells the platform, for this pass, that the grid takes text: `cell` is the active cell on the
/// screen, `area` the cells' (both in the grid's layer).
fn publish(app: &mut SheetApp, ctx: &egui::Context, layer: egui::LayerId, area: Rect, cell: Rect) {
    let viewport = ctx.viewport_id();
    let observation =
        ImeObservation::new(ctx.cumulative_frame_nr_for(viewport), ctx.cumulative_pass_nr_for(viewport), ImeTarget::new(ime_owner(), 0));
    let Some(update) = app.grid.ime.observe(viewport, Some(observation)) else { return };
    let to_global = ctx.layer_transform_to_global(layer).unwrap_or_default();
    ctx.output_mut(|o| {
        o.ime = Some(egui::output::IMEOutput {
            owner: update.owner,
            context_generation: update.context_generation,
            purpose: update.purpose,
            rect: to_global * area,
            cursor_rect: to_global * cell,
            should_interrupt_composition: false,
            reset_request: None,
            change_cause: update.change_cause,
            surrounding_text: update.surrounding_text,
        });
    });
}

/// The grid hasn't the keyboard this pass (an editor, a menu or a dialog has it): the next time it
/// has, the input method starts afresh.
pub(super) fn absent(app: &mut SheetApp, ctx: &egui::Context) {
    app.grid.ime.observe(ctx.viewport_id(), None);
}

/// Starts the active cell's edit with what the input method's events from `events` on type (see
/// [`typed`] and [`hand_over`]); whether they typed anything.
pub(super) fn take(app: &mut SheetApp, ctx: &egui::Context, events: &[egui::Event]) -> bool {
    let Some((committed, preedit)) = typed(events) else { return false };
    hand_over(app, ctx, committed, preedit);
    true
}

/// What the input method's events from `events` leave typed, from the first of them on: the text
/// committed, then the syllable still composed. `None` when they type nothing. A new line, a tab
/// or another control character typed is no cell's text.
fn typed(events: &[egui::Event]) -> Option<(String, String)> {
    let mut committed = String::new();
    let mut preedit = String::new();
    for event in events {
        match event {
            egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                committed.extend(text.chars().filter(|c| !c.is_control()));
                preedit.clear();
            }
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => preedit = text.chars().filter(|c| !c.is_control()).collect(),
            _ => {}
        }
    }
    (!committed.is_empty() || !preedit.is_empty()).then_some((committed, preedit))
}

/// Opens the active cell's editor with `committed` typed, and gives it `preedit` to go on
/// composing (see the module's notes).
fn hand_over(app: &mut SheetApp, ctx: &egui::Context, committed: String, preedit: String) {
    app.begin_edit(Some(committed), false);
    let Some(ed) = app.editor.as_mut() else { return };
    ed.caret = ed.text.chars().count();
    if !preedit.is_empty() {
        ed.preedit = Some(preedit);
    }
    ctx.add_plugin(Handover::default());
    ctx.with_plugin(|handover: &mut Handover| handover.armed = true);
}

/// Keeps the input method going as the grid hands what it typed to the cell's editor: egui marks
/// the platform output of the pass whose focus moved to the editor as interrupting it, and the
/// platform would then end the composition (and Android's keyboards restart, dropping the keys
/// typed meanwhile). Registered by `SheetApp::setup_context_for_language` ahead of a shell's own
/// plugins, which then see the output as the platform will (and by [`hand_over`] when it wasn't).
#[derive(Default)]
pub struct Handover {
    armed: bool,
}

impl egui::Plugin for Handover {
    fn debug_name(&self) -> &'static str {
        "monun.grid_typing_handover"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if std::mem::take(&mut self.armed)
            && let Some(ime) = output.platform_output.ime.as_mut()
            && ime.reset_request.is_none()
        {
            ime.should_interrupt_composition = false;
        }
    }
}
