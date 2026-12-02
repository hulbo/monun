//! A text field's long-press menu on a touch screen: Paste and Select All, then Cut, Copy and
//! Paste for the selection (a phone without a keyboard pastes this way).

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, TouchDeviceId, TouchId, TouchPhase};
use egui_kittest::kittest::Queryable as _;
use monun_engine::Session;
use monun_ui_egui::SheetApp;
use monun_ui_egui::github::{Settings, State};

type H = egui_kittest::Harness<'static, SheetApp>;

/// One finger, as egui-winit sends it: a touch event and the pointer events it stands for.
fn touch(h: &mut H, phase: TouchPhase, pos: egui::Pos2) {
    let ev = &mut h.input_mut().events;
    ev.push(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None });
    match phase {
        TouchPhase::Start => {
            ev.push(Event::PointerMoved(pos));
            ev.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        }
        TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
        TouchPhase::End | TouchPhase::Cancel => {
            ev.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
            ev.push(Event::PointerGone);
        }
    }
}

/// A finger held on `pos` past a click's length (each step is a quarter of a second), then lifted.
fn long_press(h: &mut H, pos: egui::Pos2) {
    touch(h, TouchPhase::Start, pos);
    h.run_steps(5);
    touch(h, TouchPhase::End, pos);
    h.run_steps(2);
}

/// A finger's tap on `pos`.
fn tap(h: &mut H, pos: egui::Pos2) {
    touch(h, TouchPhase::Start, pos);
    h.step();
    touch(h, TouchPhase::End, pos);
    h.run_steps(3);
}

fn owner(h: &H) -> String {
    h.get_by_role_and_label(Role::TextInput, "Owner").value().unwrap_or_default()
}

/// What the next few frames copy.
fn copied(h: &mut H) -> Vec<String> {
    let mut all = Vec::new();
    for _ in 0..4 {
        h.step();
        let commands = &h.output().platform_output.commands;
        all.extend(commands.iter().filter_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }));
    }
    all
}

#[test]
fn a_long_press_on_a_field_pastes_and_selects_all_to_cut_or_copy() {
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    // The GitHub form of a phone's first start: no repository yet.
    app.github = Some(State::new(Settings::default(), std::env::temp_dir().join("monun-field-menu")));
    app.services.paste_text = Some(Box::new(|| Some("sample-owner".into())));
    let mut h = crate::common::builder().with_size(egui::vec2(420.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    let field = h.get_by_role_and_label(Role::TextInput, "Owner").rect().center();
    // A tap alone shows no menu.
    tap(&mut h, field);
    assert!(h.query_by_label("Paste").is_none());
    long_press(&mut h, field);
    assert!(h.query_by_label("Select All").is_some(), "the menu");
    h.get_by_label("Paste").click();
    h.run_steps(3);
    assert_eq!(owner(&h), "sample-owner");
    assert!(h.query_by_label("Paste").is_none(), "the menu closes once chosen");
    // Select All, then Copy: the field's text goes to the clipboard and stays.
    long_press(&mut h, field);
    h.get_by_label("Select All").click();
    h.run_steps(3);
    assert!(h.query_by_label("Copy").is_some(), "what to do with the selection");
    h.get_by_label("Copy").click();
    assert_eq!(copied(&mut h), ["sample-owner"]);
    assert_eq!(owner(&h), "sample-owner");
    // Select All, then Cut: copied and gone.
    long_press(&mut h, field);
    h.get_by_label("Select All").click();
    h.run_steps(3);
    h.get_by_label("Cut").click();
    assert_eq!(copied(&mut h), ["sample-owner"]);
    assert_eq!(owner(&h), "");
    // A tap elsewhere closes the menu unchosen.
    long_press(&mut h, field);
    assert!(h.query_by_label("Select All").is_some());
    tap(&mut h, egui::pos2(200.0, 700.0));
    assert!(h.query_by_label("Select All").is_none());
}
