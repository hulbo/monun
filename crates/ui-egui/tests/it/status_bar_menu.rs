//! Right-clicking the status bar opens a menu that turns its selection statistics on and off.

use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::Queryable;
use monun_engine::Session;
use monun_ui_egui::SheetApp;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    for (cell, input) in [("A1", "4"), ("A2", "-1"), ("A3", "9")] {
        session.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }
    session.execute("selection.set", json!({"range": "A1:A3"})).unwrap();
    let mut h = crate::common::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        crate::common::app(session),
    );
    h.run_steps(4);
    h
}

fn right_click(h: &mut Harness, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.run_steps(1);
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(3);
}

#[test]
fn right_clicking_the_status_bar_turns_on_minimum() {
    let mut h = harness();
    assert!(h.query_by_label("Sum: 12").is_some(), "Sum is on by default");
    assert!(h.query_by_label("Minimum: -1").is_none(), "Minimum is off by default");
    // An empty stretch of the 26-point status bar, between the mode text and the statistics.
    right_click(&mut h, pos2(300.0, 787.0));
    h.get_by_label("Minimum").click();
    h.run_steps(4);
    assert!(h.state().session.prefs.status_bar.minimum);
    assert!(h.query_by_label("Minimum: -1").is_some(), "the status bar shows the minimum of the selection");
}

#[test]
fn right_clicking_the_status_bar_text_opens_the_menu() {
    for text in ["Sum: 12", "Ready"] {
        let mut h = harness();
        let pos = h.get_by_label(text).rect().center();
        right_click(&mut h, pos);
        assert!(h.query_by_label("Numerical Count").is_some(), "a right-click on {text:?} opens the statistics menu");
    }
}

#[test]
fn a_filter_applied_shows_how_many_records_show() {
    let mut session = Session::new();
    session.new_workbook();
    let rows = [("Kind", "Name"), ("a", "one"), ("b", "two"), ("a", "three"), ("c", "four")];
    for (i, (kind, name)) in rows.iter().enumerate() {
        session.execute("cell.set", json!({"cell": format!("A{}", i + 1), "input": kind})).unwrap();
        session.execute("cell.set", json!({"cell": format!("B{}", i + 1), "input": name})).unwrap();
    }
    session.execute("data.filter", json!({"range": "A1:B5"})).unwrap();
    let mut h = crate::common::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        crate::common::app(session),
    );
    h.run_steps(4);
    assert!(h.query_by_label_contains("records found").is_none(), "dropdowns alone filter nothing");
    h.state_mut().run("data.filterBy", json!({"column": "A", "values": ["a"]})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label("2 of 4 records found").is_some(), "the records the filter shows of those it has");
    // It stays while the filter does, wherever the selection goes.
    h.state_mut().run("selection.set", json!({"range": "D9"})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label("2 of 4 records found").is_some());
    h.state_mut().run("data.clearFilter", json!({})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label_contains("records found").is_none(), "gone with the criteria");
}
