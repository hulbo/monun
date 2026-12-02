//! The window's title names the file in front, whichever way it came forward: the group panel (in
//! its column or slid out of the window's edge, a file in a folder's folder too), the title bar's
//! list of open files, the mouse's Back and Forward buttons, a file opened or closed.

use std::cell::RefCell;
use std::rc::Rc;

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use monun_engine::Session;
use monun_ui_egui::SheetApp;
use monun_ui_egui::group_folders::Folder;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// The window as the desktop app starts it (file tabs, the group panel) with `open` open, and its
/// title as the system has it: the last one the app gave, taken from every pass.
fn harness(open: &[String]) -> (Harness, Rc<RefCell<String>>) {
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    app.ui.group_panel = true;
    for p in open {
        app.run("file.open", json!({"path": p})).unwrap();
    }
    let title = Rc::new(RefCell::new(String::new()));
    let given = Rc::clone(&title);
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        move |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
            let last = ctx.viewport(|v| {
                v.commands.iter().rev().find_map(|c| match c {
                    egui::ViewportCommand::Title(t) => Some(t.clone()),
                    _ => None,
                })
            });
            if let Some(t) = last {
                *given.borrow_mut() = t;
            }
        },
        app,
    );
    h.run_steps(4);
    (h, title)
}

/// The name of the file in front, as the title bar's file button shows it.
fn front(h: &Harness) -> String {
    let s = &h.state().session;
    s.active_window().and_then(|w| s.window_title(w)).unwrap_or_default()
}

/// Clicks the group panel's row of the file `name`.
fn pick(h: &mut Harness, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run_steps(3);
}

/// Presses and lets go of the mouse's Back (`Extra1`) or Forward (`Extra2`) button over the file.
fn mouse_button(h: &mut Harness, button: egui::PointerButton) {
    let pos = egui::pos2(500.0, 400.0);
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers: egui::Modifiers::NONE });
    h.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
}

#[test]
fn the_window_title_follows_the_file_in_front_however_it_came_forward() {
    use egui::PointerButton::{Extra1 as Back, Extra2 as Forward};
    let dir = std::env::temp_dir().join(format!("monun-window-title-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let names = ["plan.md", "agenda.md", "todo.md"];
    for name in names {
        std::fs::write(dir.join(name), format!("# {name}\n")).unwrap();
    }
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let (mut h, title) = harness(&names.map(path));
    // The plan in a folder of the group, the agenda in a folder within it, the to-do list at the top.
    {
        let g = &mut h.state_mut().ui.groups[0];
        g.folders = vec![
            Folder { id: 1, name: "Project".into(), ..Default::default() },
            Folder { id: 2, name: "Minutes".into(), parent: Some(1), ..Default::default() },
        ];
        g.placed.insert(path("plan.md"), 1);
        g.placed.insert(path("agenda.md"), 2);
    }
    h.run_steps(3);
    let shown = |h: &Harness| (front(h), title.borrow().clone());
    assert_eq!(shown(&h), ("todo.md".into(), "todo.md".into()), "the file opened last is in front, and named");

    // From the group panel: each file once, then back to one that was in front before.
    for name in ["agenda.md", "plan.md", "agenda.md", "todo.md", "plan.md"] {
        pick(&mut h, name);
        assert_eq!(shown(&h), (name.into(), name.into()), "picked in the group panel");
    }

    // The title bar's list of open files (its row is above the panel's).
    h.get_by_label("Open files").click();
    h.run_steps(3);
    h.get_all_by_label("agenda.md").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().click();
    h.run_steps(3);
    assert_eq!(shown(&h), ("agenda.md".into(), "agenda.md".into()), "picked in the title bar's list");

    // The mouse's Back and Forward buttons.
    mouse_button(&mut h, Back);
    assert_eq!(shown(&h), ("plan.md".into(), "plan.md".into()), "Back");
    mouse_button(&mut h, Back);
    assert_eq!(shown(&h), ("todo.md".into(), "todo.md".into()), "Back again");
    mouse_button(&mut h, Forward);
    assert_eq!(shown(&h), ("plan.md".into(), "plan.md".into()), "Forward");

    // The panel tucked into the window's edge: picked from it as it slides out.
    h.state_mut().ui.group_tucked = true;
    h.run_steps(3);
    let handle = h.get_by_role_and_label(Role::Button, "Groups").rect().center();
    h.input_mut().events.push(egui::Event::PointerMoved(handle));
    h.run_steps(10);
    let row = h.get_by_role_and_label(Role::Button, "agenda.md").rect().center();
    h.input_mut().events.push(egui::Event::PointerMoved(row));
    h.run_steps(3);
    pick(&mut h, "agenda.md");
    assert_eq!(shown(&h), ("agenda.md".into(), "agenda.md".into()), "picked in the slid-out panel");
    h.state_mut().ui.group_tucked = false;
    h.run_steps(3);

    // A file closed: the one that comes forward is named. Opened again, it is.
    h.state_mut().run("file.close", json!({"document": true})).unwrap();
    h.run_steps(3);
    let now = front(&h);
    assert_ne!(now, "agenda.md");
    assert_eq!(shown(&h), (now.clone(), now), "after a file closed");
    h.state_mut().run("file.open", json!({"path": path("agenda.md")})).unwrap();
    h.run_steps(3);
    assert_eq!(shown(&h), ("agenda.md".into(), "agenda.md".into()), "a file opened");
    pick(&mut h, "todo.md");
    assert_eq!(shown(&h), ("todo.md".into(), "todo.md".into()));

    // Every file closed: the start page, under the app's name.
    for _ in names {
        h.state_mut().run("file.close", json!({"document": true})).unwrap();
        h.run_steps(3);
    }
    assert_eq!(shown(&h), (String::new(), "Monun".into()), "the start page");
    let _ = std::fs::remove_dir_all(&dir);
}
