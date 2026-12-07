//! Typing into the selected cell through an input method, as in Excel: the grid takes text, and
//! the first syllable composed opens the cell's editor, which goes on composing it.
use egui::{Context, Event, ImeEvent, Key, Modifiers, RawInput, Rect, pos2, vec2};
use monun_engine::Session;
use monun_ui_egui::{SheetApp, grid, theme};
use serde_json::json;

fn frame(ctx: &Context, app: &mut SheetApp, events: Vec<Event>) -> egui::FullOutput {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))), events, ..Default::default() };
    let mut output = ctx.run_ui(raw, |ui| {
        let ctx = ui.ctx().clone();
        app.logic(&ctx);
        app.ui(ui);
    });
    output.textures_delta.clear();
    output
}

fn preedit(text: &str) -> Event {
    Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None })
}

fn commit(text: &str) -> Event {
    Event::Ime(ImeEvent::Commit(text.into()))
}

fn enter() -> Event {
    Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// An app with a new workbook, A1 selected and the grid holding the keyboard.
fn ready() -> (Context, SheetApp) {
    let ctx = Context::default();
    theme::apply(&ctx, false);
    let mut session = Session::new();
    session.new_workbook();
    let mut app = crate::common::app(session);
    for _ in 0..4 {
        frame(&ctx, &mut app, vec![]);
    }
    (ctx, app)
}

fn value(app: &mut SheetApp, a1: &str) -> serde_json::Value {
    app.session.execute("cell.get", json!({"cell": a1})).unwrap()["value"].clone()
}

#[test]
fn the_grid_takes_text_while_a_cell_is_selected() {
    let (ctx, mut app) = ready();
    let ime = frame(&ctx, &mut app, vec![]).platform_output.ime.expect("the input method is on over the grid");
    assert_eq!(ime.owner, grid::ime_owner());
    assert!(ime.cursor_rect.width() > 0.0 && ime.cursor_rect.height() > 0.0, "the candidates go by the active cell");
}

#[test]
fn korean_typed_into_a_selected_cell_composes_in_its_editor() {
    let (ctx, mut app) = ready();
    let out = frame(&ctx, &mut app, vec![preedit("ㅎ")]);
    assert!(app.editor.is_some(), "the first syllable composed opens the cell's editor");
    let ime = out.platform_output.ime.expect("the input method stays on");
    assert!(!ime.should_interrupt_composition, "handing the syllable over doesn't end its composition");
    let out = frame(&ctx, &mut app, vec![]);
    assert_eq!(app.editor.as_ref().unwrap().text, "ㅎ", "the editor goes on composing it");
    let ime = out.platform_output.ime.expect("the editor takes text");
    assert_ne!(ime.owner, grid::ime_owner());
    assert!(!ime.should_interrupt_composition);
    for events in [vec![preedit("하")], vec![preedit("한")], vec![commit("한"), preedit("ㄱ")], vec![preedit("그")], vec![preedit("글")]] {
        frame(&ctx, &mut app, events);
    }
    assert_eq!(app.editor.as_ref().unwrap().text, "한글");
    frame(&ctx, &mut app, vec![commit("글"), enter()]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.editor.is_none());
    assert_eq!(value(&mut app, "A1"), json!("한글"));
    let ime = frame(&ctx, &mut app, vec![]).platform_output.ime.expect("the grid takes text again");
    assert_eq!(ime.owner, grid::ime_owner());
}

#[test]
fn syllables_composed_within_one_frame_open_the_editor_with_the_last() {
    let (ctx, mut app) = ready();
    frame(&ctx, &mut app, vec![preedit("ㅎ"), preedit("하"), commit("하"), preedit("ㄴ")]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.editor.as_ref().unwrap().text, "하ㄴ", "committed text first, then the syllable still composed");
}

#[test]
fn text_committed_by_an_input_method_starts_the_edit_as_typing_does() {
    // Android's keyboards commit each English letter rather than send it as a key.
    let (ctx, mut app) = ready();
    let ime = frame(&ctx, &mut app, vec![commit("a")]).platform_output.ime.expect("the input method stays on");
    assert!(!ime.should_interrupt_composition, "the keyboard goes on as it was, not restarted");
    frame(&ctx, &mut app, vec![commit("b")]);
    frame(&ctx, &mut app, vec![enter()]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(value(&mut app, "A1"), json!("ab"));
}
