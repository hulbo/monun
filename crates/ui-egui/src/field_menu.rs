//! A text field's menu on a touch screen, as a phone's fields have: a long press on a field (where
//! a mouse would right-click) shows Paste and Select All, and with everything selected Cut, Copy
//! and Paste. A phone without a keyboard pastes this way (a token into the GitHub form).
//!
//! A choice reaches the field as the keyboard's would (Ctrl+A, egui's `Cut`, `Copy` and `Paste`),
//! given to egui's input as the next frame begins (`before_ui`), with the field given back the
//! focus the tap on the menu took. egui counts the long press as a click on the field, which
//! leaves its caret where the finger was: a paste goes there.

use egui::text_edit::TextEditState;
use egui::{Event, Id, Key, Modifiers, Order, Pos2, Rect, vec2};

use crate::SheetApp;
use crate::theme;

/// The menu open over a field.
pub struct Menu {
    field: Id,
    /// Where the finger was.
    at: Pos2,
    /// The field's text is all selected (Select All was chosen): Cut, Copy and Paste.
    selected: bool,
    /// Where the menu was drawn (a press elsewhere closes it).
    rect: Option<Rect>,
}

/// What a tap on the menu asks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Paste,
    SelectAll,
    Cut,
    Copy,
}

/// Gives the field what the menu's last choice asked, before the frame's widgets read the input.
pub(crate) fn before_ui(app: &mut SheetApp, ctx: &egui::Context) {
    if !app.field_events.is_empty() {
        let events = std::mem::take(&mut app.field_events);
        ctx.input_mut(|i| i.events.extend(events));
    }
}

/// Opens the menu on a long press on a text field, and shows it while it is open.
pub(crate) fn show(app: &mut SheetApp, ctx: &egui::Context) {
    if let Some(field) = ctx.interaction_snapshot(|s| s.long_touched)
        && TextEditState::load(ctx, field).is_some()
        && let Some(at) = ctx.input(|i| i.pointer.interact_pos())
    {
        app.field_menu = Some(Menu { field, at, selected: false, rect: None });
    }
    let Some(menu) = &app.field_menu else { return };
    let (field, at, selected) = (menu.field, menu.at, menu.selected);
    // A press elsewhere, Escape, or the field gone closes it.
    let pressed_elsewhere =
        ctx.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !menu.rect.is_some_and(|r| r.contains(p))));
    if pressed_elsewhere || ctx.input(|i| i.key_pressed(Key::Escape)) || ctx.read_response(field).is_none() {
        app.field_menu = None;
        return;
    }
    let lang = app.ui.language;
    let choices: &[Choice] = if selected { &[Choice::Cut, Choice::Copy, Choice::Paste] } else { &[Choice::Paste, Choice::SelectAll] };
    let mut chosen = None;
    let shown = egui::Area::new(Id::unique("monun.field_menu"))
        .order(Order::Foreground)
        .constrain(true)
        // Above the finger, so it doesn't cover the menu.
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(at - vec2(0.0, 28.0))
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for &choice in choices {
                        let label = match choice {
                            Choice::Paste => "Paste",
                            Choice::SelectAll => "Select All",
                            Choice::Cut => "Cut",
                            Choice::Copy => "Copy",
                        };
                        let text = egui::RichText::new(lang.tr(label)).font(theme::ui_font(15.0));
                        if ui.add(egui::Button::new(text).frame(false).min_size(vec2(64.0, 40.0))).clicked() {
                            chosen = Some(choice);
                        }
                    }
                });
            });
        });
    if let Some(menu) = app.field_menu.as_mut() {
        menu.rect = Some(shown.response.rect);
    }
    let Some(choice) = chosen else { return };
    // The field had the focus until the tap on the menu; it gets it back for what was chosen.
    let all = Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
    let events = match choice {
        Choice::Paste => {
            let Some(text) = app.system_clipboard_text() else {
                app.field_menu = None;
                return;
            };
            // With everything selected, the paste replaces it.
            if selected { vec![all, Event::Paste(text)] } else { vec![Event::Paste(text)] }
        }
        Choice::SelectAll => vec![all],
        Choice::Cut => vec![all, Event::Cut],
        Choice::Copy => vec![all, Event::Copy],
    };
    app.field_events = events;
    ctx.memory_mut(|m| m.request_focus(field));
    ctx.request_repaint();
    // Select All leaves the menu open for what to do with the selection.
    app.field_menu = (choice == Choice::SelectAll).then_some(Menu { field, at, selected: true, rect: None });
}
