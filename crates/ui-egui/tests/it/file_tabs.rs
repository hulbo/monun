//! The desktop app's window of files (`SheetApp::file_tabs`): a start page while no file is open,
//! the group panel listing the files (no tabs at the bottom), and a workbook's sheet tabs below it.

use egui_kittest::kittest::Queryable as _;
use monun_engine::Session;
use monun_ui_egui::SheetApp;
use serde_json::json;

fn harness(session: Session) -> egui_kittest::Harness<'static, SheetApp> {
    let mut app = crate::common::app(session);
    app.use_file_tabs();
    // As the app starts: the group panel lists the files.
    app.ui.group_panel = true;
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

/// The files the group panel lists, top to bottom, as it names them.
fn listed(h: &egui_kittest::Harness<'static, SheetApp>) -> Vec<String> {
    monun_ui_egui::groups::open_files_listed(h.state())
        .into_iter()
        .map(|f| if f.dirty { format!("{} (unsaved changes)", f.title) } else { f.title })
        .collect()
}

#[test]
fn it_starts_on_the_start_page_rather_than_a_blank_workbook() {
    let h = harness(Session::new());
    assert!(h.state().session.documents().is_empty(), "no Book1 is made");
    assert!(h.query_by_label("New Excel Workbook").is_some(), "the start page offers a new workbook");
    assert!(h.query_by_label("New Markdown Document").is_some(), "and a new Markdown file");
    assert!(h.query_by_label("AutoSave").is_none(), "with no file there is nothing to save");
    assert!(h.query_by_label("Paste").is_none(), "nor a ribbon");
}

#[test]
fn new_files_are_listed_in_the_group_panel_and_a_click_switches_between_them() {
    let mut h = harness(Session::new());
    h.get_by_label("New Markdown Document").click();
    h.run_steps(4);
    let d = h.state().session.active().expect("a Markdown file");
    assert!(d.is_text_file(), "one document and nothing else");
    assert_eq!(d.display_title(), "Doc1.md");
    assert_eq!(listed(&h), ["Doc1.md"]);
    assert!(h.query_by_label("Doc1.md").is_some(), "in the group panel, never saved as it is");
    assert!(h.query_by_role(egui::accesskit::Role::Tab).is_none(), "no file tabs");
    assert!(h.query_by_label("All sheets").is_none(), "a Markdown file has no sheet tabs");

    // The group panel's +: a new workbook, after the Markdown file.
    h.get_by_label("New File or Group").click();
    h.run_steps(3);
    h.get_by_label("New Excel Workbook").click();
    h.run_steps(4);
    assert_eq!(listed(&h), ["Doc1.md", "Book1"]);
    assert!(!h.state().session.active().unwrap().is_text_file(), "the new workbook is in front");
    assert!(h.query_by_label("All sheets").is_some(), "its sheet tabs show below it, as in Excel");
    assert!(h.query_by_label("New document (Markdown)").is_none(), "a workbook adds sheets only");

    h.get_by_label("Doc1.md").click();
    h.run_steps(4);
    assert!(h.state().session.active().unwrap().is_text_file(), "a click on a file in the panel shows it");
    // The title bar names the file in front, and lists the others.
    h.get_by_label("Open files").click();
    h.run_steps(3);
    // The list's row, under the title bar (above the panel's).
    h.get_all_by_label("Book1").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().click();
    h.run_steps(4);
    assert!(!h.state().session.active().unwrap().is_text_file());
}

#[test]
fn the_sheet_tabs_add_and_switch_sheets() {
    let mut s = Session::new();
    s.new_workbook();
    let mut h = harness(s);
    let sheets = |h: &egui_kittest::Harness<'static, SheetApp>| h.state().session.active().map_or(0, |d| d.wb.sheets.len());
    assert_eq!(sheets(&h), 1);
    h.get_by_label("New sheet (⇧F11)").click();
    h.run_steps(4);
    assert_eq!(sheets(&h), 2, "New sheet after the tabs adds one");
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 1, "and shows it");
    h.get_by_label("All sheets").click();
    h.run_steps(4);
    h.get_by_label("Sheet1").click();
    h.run_steps(4);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 0, "a sheet's row in All Sheets shows that sheet");
}

#[test]
fn a_sheet_right_clicked_in_the_all_sheets_list_opens_its_tab_menu() {
    let mut s = Session::new();
    s.new_workbook();
    for _ in 0..2 {
        s.run("home.insertSheet", json!({})).expect("a sheet");
    }
    let mut h = harness(s);
    let names = |h: &egui_kittest::Harness<'static, SheetApp>| {
        h.state().session.active().map(|d| d.wb.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>()).unwrap_or_default()
    };
    assert_eq!(names(&h), ["Sheet1", "Sheet2", "Sheet3"]);
    // Right-click a sheet that isn't shown: it is shown, as Excel shows a right-clicked tab, and its
    // menu opens; Delete deletes it.
    h.get_by_label("All sheets").click();
    h.run_steps(4);
    h.get_by_label("Sheet1").click_secondary();
    h.run_steps(4);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 0, "the right-clicked sheet is shown");
    assert!(h.query_by_label("Sheet2").is_none(), "the list closed for the menu");
    assert_eq!(h.state().grid.tab_menu.map(|m| m.0), Some(0), "its tab menu is open");
    // D is Delete: an empty sheet goes at once.
    h.key_press(egui::Key::D);
    h.run_steps(4);
    assert_eq!(names(&h), ["Sheet2", "Sheet3"], "Delete deleted the sheet right-clicked");
    // A sheet with something on it is deleted after asking, as Excel asks.
    h.get_by_label("All sheets").click();
    h.run_steps(4);
    h.get_by_label("Sheet3").click_secondary();
    h.run_steps(4);
    h.state_mut().session.run("cell.set", json!({"cell": "A1", "input": "1"})).expect("a value");
    h.key_press(egui::Key::D);
    h.run_steps(4);
    assert!(h.query_all_by_label("Cancel").next().is_some(), "asked first");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(names(&h), ["Sheet2", "Sheet3"], "Escape keeps it");
    // R is Rename: the name field in its tab.
    h.get_by_label("All sheets").click();
    h.run_steps(4);
    h.get_by_label("Sheet3").click_secondary();
    h.run_steps(4);
    h.key_press(egui::Key::R);
    h.run_steps(4);
    let field = h.get_by_label("Sheet Name");
    field.focus();
    h.run_steps(2);
    h.get_by_label("Sheet Name").type_text("x");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(names(&h), ["Sheet2", "Sheet3x"], "Rename renamed it");
}

#[test]
fn closing_the_last_file_goes_back_to_the_start_page() {
    let mut s = Session::new();
    s.new_workbook();
    let mut h = harness(s);
    h.get_by_label("Close File").click();
    h.run_steps(4);
    assert!(h.state().session.documents().is_empty(), "the untouched workbook closes at once");
    assert!(h.query_by_label("New Excel Workbook").is_some(), "and the start page is back");
}

#[test]
fn closing_a_file_with_unsaved_changes_asks_first() {
    let mut s = Session::new();
    s.new_markdown("Doc");
    s.run("doc.setText", json!({"text": "# Notes"})).unwrap();
    let mut h = harness(s);
    assert!(h.query_by_label("Doc1.md (unsaved changes)").is_some(), "the panel says it has unsaved changes");
    // The unsaved dot gives way to the close button under the pointer.
    h.get_by_label("Doc1.md (unsaved changes)").hover();
    h.run_steps(2);
    h.get_by_label("Close File").click();
    h.run_steps(4);
    assert_eq!(h.state().session.documents().len(), 1, "the file stays open until the question is answered");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveChanges"));
}

#[test]
fn close_others_keeps_the_file_clicked() {
    let mut s = Session::new();
    s.new_workbook();
    s.new_markdown("Doc");
    s.new_workbook();
    let mut h = harness(s);
    assert_eq!(listed(&h), ["Book1", "Doc1.md", "Book2"]);
    h.get_by_label("Doc1.md").click_secondary();
    h.run_steps(3);
    h.get_by_label("Close Others").click();
    h.run_steps(4);
    assert_eq!(listed(&h), ["Doc1.md"]);
    assert!(h.state().session.active().unwrap().is_text_file());
}

#[test]
fn a_workbook_takes_sheets_only() {
    let mut s = Session::new();
    s.new_workbook();
    let mut h = harness(s);
    let refused = h.state_mut().run("doc.insert", json!({})).expect_err("no document tab in a workbook");
    assert!(refused.contains("sheets only"), "{refused}");
    assert!(h.state_mut().run("home.insertSheet", json!({})).is_ok(), "a sheet goes in as in Excel");
    h.state_mut().ui.ribbon_tab = "Insert".into();
    h.run_steps(3);
    assert!(h.query_by_label("Text Box").is_some(), "the Insert tab shows");
    assert!(h.query_by_label("Document").is_none(), "without its Document button");
}

#[test]
fn a_markdown_file_keeps_its_one_document() {
    let mut s = Session::new();
    s.new_markdown("Doc");
    s.run("doc.setText", json!({"text": "Total {{=1+2}}"})).unwrap();
    let mut h = harness(s);
    for (id, params) in [("home.insertSheet", json!({})), ("doc.insert", json!({})), ("sheet.move", json!({"sheet": 0, "to": 1, "copy": true}))] {
        let refused = h.state_mut().run(id, params).expect_err(id);
        assert!(refused.contains("Markdown or text file holds its text only"), "{id}: {refused}");
    }
    let d = h.state().session.active().unwrap();
    assert!(d.is_text_file());
    assert_eq!(monun_engine::docs::field_value(&d.wb, "=1+2").as_deref(), Ok("{{=1+2}}"), "a field reads as written: there are no cells");
    // How the file shows is not part of its .md text, so it stays as saved.
    let saved = h.state_mut().run("file.saveAs", json!({"path": std::env::temp_dir().join("monun-file-tabs-test.md").to_string_lossy()}));
    assert!(saved.is_ok(), "{saved:?}");
    assert!(!h.state().session.active().unwrap().is_dirty());
    h.state_mut().run("doc.view", json!({"mode": "view"})).unwrap();
    assert!(!h.state().session.active().unwrap().is_dirty(), "View mode leaves the file as saved");
    h.state_mut().run("doc.view", json!({"mode": "edit"})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Bold (Ctrl+B)").is_some() || h.query_by_label("B").is_some(), "the formatting buttons show");
    assert!(h.query_by_label("Cell value").is_none(), "but not Cell value: there are no cells");
    let _ = std::fs::remove_file(std::env::temp_dir().join("monun-file-tabs-test.md"));
}

fn key(h: &mut egui_kittest::Harness<'static, SheetApp>, key: egui::Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
    }
    h.run_steps(3);
}

fn active_title(h: &egui_kittest::Harness<'static, SheetApp>) -> String {
    h.state().session.active().map(|d| d.display_title()).unwrap_or_default()
}

#[test]
fn ctrl_tab_goes_round_the_files_and_ctrl_f4_closes_one() {
    let mut s = Session::new();
    s.new_workbook();
    s.new_markdown("Doc");
    s.new_workbook();
    let mut h = harness(s);
    let ctrl = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    assert_eq!(active_title(&h), "Book2");
    key(&mut h, egui::Key::Tab, ctrl);
    assert_eq!(active_title(&h), "Book1", "Ctrl+Tab goes on, round the end");
    key(&mut h, egui::Key::Tab, ctrl);
    assert_eq!(active_title(&h), "Doc1.md");
    key(&mut h, egui::Key::Tab, ctrl | egui::Modifiers::SHIFT);
    assert_eq!(active_title(&h), "Book1", "Ctrl+Shift+Tab goes back");
    key(&mut h, egui::Key::F4, ctrl);
    assert_eq!(listed(&h), ["Doc1.md", "Book2"], "Ctrl+F4 closes the file in front");
}

#[test]
fn a_file_dragged_along_the_others_in_the_group_panel_moves_there() {
    let mut s = Session::new();
    s.new_workbook();
    s.new_markdown("Doc");
    s.new_workbook();
    let mut h = harness(s);
    assert_eq!(listed(&h), ["Book1", "Doc1.md", "Book2"]);
    let from = h.get_by_label("Book1").rect().center();
    let to = h.get_by_label("Book2").rect().center_bottom() + egui::vec2(0.0, -3.0);
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(1);
    for i in 1..=8 {
        h.input_mut().events.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
        h.run_steps(1);
    }
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    assert_eq!(listed(&h), ["Doc1.md", "Book2", "Book1"], "Book1 goes where it was dropped");
}

#[test]
fn sql_and_text_files_show_their_text_as_code_editors_do() {
    use monun_engine::docs::TextKind;
    let mut h = harness(Session::new());
    assert!(h.query_by_label("New SQL File").is_some() && h.query_by_label("New Text File").is_some(), "the start page offers both");
    h.get_by_label("New SQL File").click();
    h.run_steps(4);
    let d = h.state().session.active().expect("a SQL file");
    assert_eq!((d.display_title(), d.text_kind()), ("Query1.sql".to_owned(), Some(TextKind::Sql)));
    assert_eq!(listed(&h), ["Query1.sql"]);
    assert!(h.query_by_label("SQL").is_some() && h.query_by_label("LF").is_some(), "the tool bar says what it is and how it saves");
    assert!(h.query_by_label("Side by Side").is_none() && h.query_by_label("Contents").is_none(), "its text only, no document");
    // An empty file opens ready to type: Enter keeps the indentation, Tab indents.
    h.input_mut().events.push(egui::Event::Text("SELECT *\n  FROM t".into()));
    h.run_steps(3);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    key(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
    h.input_mut().events.push(egui::Event::Text("WHERE".into()));
    h.run_steps(3);
    assert_eq!(h.state().doc_view.draft.as_ref().unwrap().text, "SELECT *\n  FROM t\n      WHERE");

    // The group panel's +: a plain text file.
    h.get_by_label("New File or Group").click();
    h.run_steps(3);
    h.get_by_label("New Text File").click();
    h.run_steps(4);
    assert_eq!(listed(&h), ["Query1.sql (unsaved changes)", "Text1.txt"]);
    assert_eq!(h.state().session.active().unwrap().text_kind(), Some(TextKind::Plain));
    assert!(h.query_by_label("Plain Text").is_some());

    // A file with Windows line breaks says so, and saves them.
    let path = std::env::temp_dir().join(format!("monun-file-tabs-{}.sql", std::process::id()));
    std::fs::write(&path, "select 1\r\n").unwrap();
    h.state_mut().run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label("CRLF").is_some());
    h.state_mut().run("doc.setText", json!({"text": "select 2\n"})).unwrap();
    h.state_mut().run("file.save", json!({})).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"select 2\r\n");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_markdown_file_opens_again_as_it_was_shown() {
    let path = std::env::temp_dir().join(format!("monun-doc-view-{}.md", std::process::id()));
    std::fs::write(&path, "# Notes\n").unwrap();
    let path = path.to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": path})).unwrap();
    assert!(fit_width(&h), "a Markdown file not shown yet shows as wide as the page");
    h.state_mut().run("doc.view", json!({"mode": "edit", "fitWidth": false})).unwrap();
    h.state_mut().run("view.zoom", json!({"percent": 130})).unwrap();
    h.run_steps(3);
    assert!(!h.state().session.active().unwrap().is_dirty(), "how it shows leaves the file as saved");
    h.state_mut().run("file.close", json!({})).unwrap();
    h.run_steps(3);
    h.state_mut().run("file.open", json!({"path": path})).unwrap();
    h.run_steps(3);
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    let doc = sh.document.as_ref().unwrap();
    assert_eq!(doc.mode.map(|m| m.name()), Some("edit"), "the mode it had");
    assert!(!doc.fit_width, "Fit Width as it was: turned off");
    assert_eq!(sh.zoom, 130, "and the zoom");
    assert!(!d.is_dirty());
    let _ = std::fs::remove_file(&path);
}

fn fit_width(h: &egui_kittest::Harness<'static, SheetApp>) -> bool {
    let d = h.state().session.active().unwrap();
    d.wb.active().and_then(|sh| sh.document.as_ref()).is_some_and(|doc| doc.fit_width)
}

#[test]
fn markdown_shows_with_fit_width_kept_off_before_it_was_the_default() {
    let path = std::env::temp_dir().join(format!("monun-doc-fit-{}.md", std::process::id()));
    std::fs::write(
        &path,
        "# Notes

| a | b |
|---|---|
| 1 | 2 |
",
    )
    .unwrap();
    let path = path.to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    // Remembered by an older 모눈, when Fit Width off was every Markdown file's default.
    let older = monun_ui_egui::DocViewMemory { path: path.clone(), mode: "view".into(), zoom: 100, ..Default::default() };
    h.state_mut().ui.doc_views.push(older);
    h.state_mut().run("file.open", json!({"path": path})).unwrap();
    h.run_steps(3);
    assert!(fit_width(&h), "Fit Width on");
    let d = h.state().session.active().unwrap();
    assert_eq!(d.wb.active().unwrap().document.as_ref().unwrap().mode.map(|m| m.name()), Some("view"), "the rest as it was");
    assert!(!d.is_dirty());
    // A new Markdown document too, and nothing else.
    h.state_mut().run("file.new", json!({"document": true})).unwrap();
    assert!(fit_width(&h), "a new Markdown document");
    h.state_mut().run("file.new", json!({"document": true, "kind": "sql"})).unwrap();
    assert!(!fit_width(&h), "an SQL file has no tables to widen");
    let _ = std::fs::remove_file(&path);
}

/// A 1×1 PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

#[test]
fn a_markdown_files_pictures_are_files_beside_it() {
    let dir = std::env::temp_dir().join(format!("monun-md-pictures-{}", std::process::id()));
    let _ = std::fs::create_dir_all(dir.join("copy"));
    let md = dir.join("notes.md");
    std::fs::write(&md, "# Notes\n").unwrap();
    let md = md.to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": md})).unwrap();
    let r = h.state_mut().run("doc.picture", json!({"base64": PNG, "name": "screen shot"})).unwrap();
    let link = r["link"].as_str().unwrap().to_string();
    assert_eq!(link, "notes.assets/screen-shot.png", "beside the file, in a folder named after it");
    h.state_mut().run("doc.setText", json!({"text": format!("# Notes\n\n![screen shot]({link})\n")})).unwrap();
    h.state_mut().run("doc.view", json!({"mode": "view"})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Image, "screen shot").is_some(), "the picture shows");

    h.state_mut().run("file.save", json!({})).unwrap();
    assert!(dir.join("notes.assets").join("screen-shot.png").exists(), "saving writes the picture beside the .md");
    assert!(std::fs::read_to_string(&md).unwrap().contains("](notes.assets/screen-shot.png)"), "and the .md links to it");

    let copy = dir.join("copy").join("other.md").to_string_lossy().into_owned();
    h.state_mut().run("file.saveAs", json!({"path": copy})).unwrap();
    assert!(dir.join("copy").join("notes.assets").join("screen-shot.png").exists(), "a Save As elsewhere takes its pictures along");

    h.state_mut().run("file.close", json!({"force": true, "document": true})).unwrap();
    h.state_mut().run("file.open", json!({"path": md})).unwrap();
    h.run_steps(4);
    let sh = h.state().session.active().unwrap().wb.active().unwrap().clone();
    assert_eq!(sh.images.len(), 1, "opening reads the pictures beside it");
    assert_eq!(sh.document.as_ref().unwrap().files[0].0, link);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Image, "screen shot").is_some(), "and shows them");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_memo_goes_on_a_paragraph_of_a_markdown_file_and_follows_it() {
    use egui::accesskit::Role;
    let path = std::env::temp_dir().join(format!("monun-memos-{}.md", std::process::id()));
    std::fs::write(&path, "# Plan\n\nFirst paragraph.\n\nSecond paragraph.\n").unwrap();
    let path = path.to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": path})).unwrap();
    h.run_steps(4);
    // View mode: a right click on the paragraph, Add Memo. A window of its own opens, the memo
    // panel doesn't: a box to write in, Save and Cancel, nothing else.
    h.get_by_label("Second paragraph.").click_secondary();
    h.run_steps(3);
    h.get_by_label("Add Memo").click();
    h.run_steps(3);
    assert!(!h.state().session.comments_pane, "the memo panel stays shut");
    assert!(h.query_by_label("New Memo").is_some(), "the memo window opens");
    assert_eq!(h.query_all_by_label_contains("Second paragraph.").count(), 1, "the paragraph isn't quoted in it");
    assert!(h.query_by_label("Delete").is_none() && h.query_by_label("Cancel").is_some());
    h.get_by_role_and_label(Role::MultilineTextInput, "Memo").type_text("Check the totals");
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(3);
    assert!(h.query_by_label("New Memo").is_none(), "Save closes it");
    let memos = h.state().ui.memos.clone();
    assert_eq!(memos.len(), 1);
    assert_eq!(
        (memos[0].path.as_str(), memos[0].line, memos[0].quote.as_str(), memos[0].text.as_str()),
        (path.as_str(), 4, "Second paragraph.", "Check the totals")
    );
    assert!(!h.state().session.comments_pane);
    // The paragraph is marked; the pointer on the mark shows the memo above it, clear of the line.
    let mark = h.get_by_role_and_label(Role::Button, "Memo").rect();
    assert!(h.query_by_label("Check the totals").is_none());
    h.input_mut().events.push(egui::Event::PointerMoved(mark.center()));
    h.run_steps(3);
    let shown = h.get_by_label("Check the totals").rect();
    assert!(shown.bottom() < mark.center().y, "above the pointer: {shown:?} over {mark:?}");
    // A click on it opens it to change.
    h.get_by_role_and_label(Role::Button, "Memo").click();
    h.run_steps(3);
    assert!(h.query_by_label("Edit Memo").is_some());
    h.get_by_role_and_label(Role::MultilineTextInput, "Memo").type_text(" twice");
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.memos[0].text, "Check the totals twice");
    assert!(h.query_by_label("Edit Memo").is_none());
    // Cancel (and Esc) leave it as it was.
    h.get_by_role_and_label(Role::Button, "Memo").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::MultilineTextInput, "Memo").type_text(" not kept");
    h.run_steps(2);
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(h.query_by_label("Edit Memo").is_none() && h.state().memos.draft.is_none());
    assert_eq!(h.state().ui.memos[0].text, "Check the totals twice");
    // Ctrl+Enter keeps one too.
    h.get_by_label("First paragraph.").click_secondary();
    h.run_steps(3);
    h.get_by_label("Add Memo").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::MultilineTextInput, "Memo").type_text("Source?");
    h.run_steps(2);
    key(&mut h, egui::Key::Enter, egui::Modifiers::COMMAND);
    assert_eq!(h.state().ui.memos.len(), 2);
    assert!(h.state().memos.draft.is_none());
    h.state_mut().ui.memos.retain(|m| m.text != "Source?");
    h.run_steps(2);
    // Lines written above: the memo stays on its paragraph, and the .md is untouched by it.
    h.state_mut().run("doc.setText", json!({"text": "# Plan\n\nNew line.\n\nFirst paragraph.\n\nSecond paragraph.\n"})).unwrap();
    h.run_steps(4);
    assert_eq!(h.state().ui.memos[0].line, 6);
    assert!(!std::fs::read_to_string(&path).unwrap().contains("Check the totals"));
    // Its window's Delete asks once more.
    h.get_by_role_and_label(Role::Button, "Memo").click();
    h.run_steps(3);
    h.get_by_label("Delete").click();
    h.run_steps(2);
    assert_eq!(h.state().ui.memos.len(), 1);
    assert!(h.query_by_label("Delete this memo?").is_some());
    h.get_by_label("Delete").click();
    h.run_steps(2);
    assert!(h.state().ui.memos.is_empty());
    assert!(h.query_by_label("Edit Memo").is_none());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn an_unsaved_markdown_file_waits_for_a_save_before_memos() {
    let mut h = harness(Session::new());
    h.state_mut().run("file.new", json!({"document": true})).unwrap();
    h.state_mut().run("doc.setText", json!({"text": "Some text.\n"})).unwrap();
    h.state_mut().run("doc.view", json!({"mode": "view"})).unwrap();
    h.run_steps(4);
    h.get_by_label("Some text.").click_secondary();
    h.run_steps(3);
    let item = h.get_by_label("Add Memo");
    use egui_kittest::kittest::NodeT as _;
    assert!(item.accesskit_node().is_disabled(), "greyed until the file has a path");
}

#[test]
fn a_markdown_file_opens_again_where_it_was_being_read() {
    let path = std::env::temp_dir().join(format!("monun-doc-line-{}.md", std::process::id()));
    let text: String = (0..300).map(|i| format!("Paragraph {i} of the plan.\n\n")).collect();
    std::fs::write(&path, text).unwrap();
    let path = path.to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": path})).unwrap();
    h.run_steps(4);
    // Scroll well down, then close the file.
    let over = h.get_by_label("Paragraph 3 of the plan.").rect().center();
    for _ in 0..12 {
        h.input_mut().events.push(egui::Event::PointerMoved(over));
        h.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Wheel,
            delta: egui::vec2(0.0, -400.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        });
        h.run_steps(2);
    }
    h.run_steps(4);
    let uid = h.state().session.active().unwrap().uid;
    let read = monun_ui_egui::doc_view::top_line(h.state(), (uid, 0)).unwrap();
    assert!(read > 20, "scrolled down to line {read}");
    h.state_mut().run("file.close", json!({})).unwrap();
    h.run_steps(3);
    let kept = h.state().ui.doc_views.iter().find(|v| v.path == path).map(|v| v.line);
    assert_eq!(kept, Some(read), "closing keeps the line it was read at");
    // Opened again: there, not at the top.
    h.state_mut().run("file.open", json!({"path": path})).unwrap();
    h.run_steps(8);
    let uid = h.state().session.active().unwrap().uid;
    let shown = monun_ui_egui::doc_view::top_line(h.state(), (uid, 0)).unwrap();
    assert!(shown.abs_diff(read) <= 4, "opens at line {shown}, was read at {read}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_markdown_file_changed_by_another_program_shows_as_it_is_now() {
    let path = std::env::temp_dir().join(format!("monun-reload-{}.md", std::process::id()));
    std::fs::write(&path, "# Before\n\nOld paragraph.\n").unwrap();
    let path_s = path.to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": path_s})).unwrap();
    h.run_steps(4);
    assert!(h.query_by_label("Old paragraph.").is_some());
    // Another program writes it: with nothing changed here, it is read again.
    std::fs::write(&path, "# After\n\nNew paragraph from elsewhere.\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    h.run_steps(4);
    assert!(h.query_by_label("New paragraph from elsewhere.").is_some(), "the change shows");
    assert!(!h.state().session.active().unwrap().is_dirty());
    // With a change made here, it asks first.
    h.state_mut().run("doc.setText", json!({"text": "# Mine\n"})).unwrap();
    std::fs::write(&path, "# Theirs\n\nTheir paragraph.\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    h.run_steps(4);
    assert!(h.query_by_label("Their paragraph.").is_none(), "nothing is lost without asking");
    h.get_by_label("Reload").click();
    h.run_steps(4);
    assert!(h.query_by_label("Their paragraph.").is_some());
    assert!(!h.state().session.active().unwrap().is_dirty());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_markdown_file_changed_elsewhere_is_shown_as_it_is_now_and_said_so() {
    let path = std::env::temp_dir().join(format!("monun-changed-{}.md", std::process::id()));
    std::fs::write(&path, "# Plan\n\nFirst paragraph.\n").unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    h.run_steps(4);
    std::fs::write(&path, "# Plan\n\nChanged by another program.\n").unwrap();
    // Open files are looked at about every second.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    h.run_steps(3);
    assert!(h.query_by_label("Changed by another program.").is_some(), "shown as it is now");
    let note = format!("“{name}” was changed elsewhere and is shown as it is now.");
    assert!(h.query_by_label(&note).is_some(), "and said so, over the document");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_tucked_group_panel_slides_out_under_the_pointer_and_its_pin_keeps_it() {
    use egui::accesskit::Role;
    let mut s = Session::new();
    s.new_workbook();
    s.new_markdown("Doc");
    let mut h = harness(s);
    let move_to = |h: &mut egui_kittest::Harness<'static, SheetApp>, at: egui::Pos2| {
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        // Long enough for the panel to go back once the pointer has left it.
        h.run_steps(40);
    };
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_some(), "the panel lists the files");
    let column = h.get_by_role(Role::Heading).rect();
    h.get_by_label("Hide to the Side").click();
    move_to(&mut h, egui::pos2(300.0, 400.0));
    assert!(h.state().ui.group_tucked);
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_none(), "tucked, its files are out of sight");
    // A handle just inside the right edge, over the files (they take the panel's room).
    let handle = h.get_by_role_and_label(Role::Button, "Groups").rect();
    assert!(
        handle.width() <= 24.0 && (1185.0..1199.0).contains(&handle.right()) && (50.0..90.0).contains(&handle.height()),
        "a handle just inside the right edge: {handle:?}"
    );
    // Under the pointer the panel slides out over the files from the edge, and stays while the
    // pointer is on it.
    move_to(&mut h, handle.center());
    let row = h.get_by_role_and_label(Role::Button, "Book1").rect();
    assert!(row.left() > 800.0 && row.right() > 1150.0, "slid out at the right edge: {row:?}");
    move_to(&mut h, row.center());
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_some(), "stays while the pointer is on it");
    // A click on a file there shows it, and the panel stays while the pointer does (its row, not
    // its tooltip).
    h.get_by_role_and_label(Role::Button, "Book1").click();
    h.run_steps(3);
    assert!(!h.state().session.active().unwrap().is_text_file(), "the file clicked shows");
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_some());
    // As tall as what it holds, not as the files: below its files the pointer is off it, and it
    // goes back a moment later.
    move_to(&mut h, egui::pos2(row.center().x, 700.0));
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_none(), "gone back into its edge");
    assert!(h.query_by_role_and_label(Role::Button, "Groups").is_some(), "the handle again");
    // Its pin keeps it shown, in its column as it was. (The handle is a little way down the files,
    // the workbook's now.)
    let handle = h.get_by_role_and_label(Role::Button, "Groups").rect();
    move_to(&mut h, handle.center());
    h.get_by_label("Keep the Panel Shown").click();
    move_to(&mut h, egui::pos2(300.0, 400.0));
    assert!(!h.state().ui.group_tucked);
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_some(), "pinned, it stays with the pointer away");
    assert!(h.query_by_role_and_label(Role::Button, "Groups").is_none(), "and no handle");
    assert!((h.get_by_role(Role::Heading).rect().left() - column.left()).abs() < 1.0, "in its column, as it was");
    // Tucked as a layer, pinned again it is a layer.
    h.state_mut().ui.side_layer = true;
    h.run_steps(3);
    h.get_by_label("Hide to the Side").click();
    move_to(&mut h, egui::pos2(300.0, 400.0));
    let handle = h.get_by_role_and_label(Role::Button, "Groups").rect();
    move_to(&mut h, handle.center());
    h.get_by_label("Keep the Panel Shown").click();
    move_to(&mut h, egui::pos2(300.0, 400.0));
    assert!(h.state().ui.side_layer && !h.state().ui.group_tucked);
    assert!(h.query_by_role_and_label(Role::Button, "Book1").is_some());
}

#[test]
fn in_a_narrow_window_the_title_bar_keeps_the_group_and_the_tabs_wait_in_a_list() {
    let narrow = |width: f32| {
        let mut s = Session::new();
        s.new_workbook();
        let mut app = crate::common::app(s);
        app.use_file_tabs();
        let mut h = crate::common::builder().with_size(egui::vec2(width, 700.0)).build_ui_state(
            |ui, app: &mut SheetApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        h
    };
    // Wide: every tab shows.
    let h = narrow(1600.0);
    assert!(h.query_by_label("More tabs").is_none());
    // Narrow: the file, group and project keep their place; the quick commands end before them, and
    // the tabs with no room wait in the list.
    let mut h = narrow(1000.0);
    let more = h.get_by_label("More commands").rect();
    let group = h.get_by_label("Group: Default group").rect();
    assert!(more.right() < group.left(), "the quick commands end before the group button: {more:?} {group:?}");
    assert!(h.query_by_label("Open files").is_some(), "the file in front shows");
    h.get_by_label("More tabs").click();
    h.run_steps(3);
    h.get_by_label("Automate").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.ribbon_tab, "Automate", "a tab picked from the list shows its commands");
    assert!(h.query_by_label("More tabs").is_some(), "the active tab shows in the bar, the others wait");
}

/// The title of the file in front.
fn front_title(h: &egui_kittest::Harness<'static, SheetApp>) -> String {
    let s = &h.state().session;
    s.active_window().and_then(|w| s.window_title(w)).unwrap_or_default()
}

/// Presses and lets go of the mouse's Back (`Extra1`) or Forward (`Extra2`) button over the window.
fn mouse_button(h: &mut egui_kittest::Harness<'static, SheetApp>, button: egui::PointerButton) {
    let pos = egui::pos2(500.0, 400.0);
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers: egui::Modifiers::NONE });
    h.input_mut().events.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
}

#[test]
fn the_mouse_back_and_forward_buttons_go_between_the_files_that_were_in_front() {
    use egui::PointerButton::{Extra1 as Back, Extra2 as Forward};
    let mut h = harness(Session::new());
    let mut titles = Vec::new();
    for _ in 0..3 {
        h.state_mut().run("file.new", json!({"document": true})).unwrap();
        h.run_steps(2);
        titles.push(front_title(&h));
    }
    let [a, b, c] = [titles[0].clone(), titles[1].clone(), titles[2].clone()];
    mouse_button(&mut h, Back);
    assert_eq!(front_title(&h), b);
    mouse_button(&mut h, Back);
    assert_eq!(front_title(&h), a);
    // Nothing before the first: it stays.
    mouse_button(&mut h, Back);
    assert_eq!(front_title(&h), a);
    mouse_button(&mut h, Forward);
    assert_eq!(front_title(&h), b);
    // Bringing another file forward (here from the group panel) clears the way forward.
    h.get_by_label(&c).click();
    h.run_steps(3);
    assert_eq!(front_title(&h), c);
    mouse_button(&mut h, Forward);
    assert_eq!(front_title(&h), c);
    mouse_button(&mut h, Back);
    assert_eq!(front_title(&h), b);
    // A file closed is passed over: closing B, the way back is A.
    h.state_mut().run("file.close", json!({"document": true})).unwrap();
    h.run_steps(3);
    assert_ne!(front_title(&h), b);
    mouse_button(&mut h, Back);
    assert_eq!(front_title(&h), a);
}

/// Presses and lets go of a key, `held` presses repeated while it is down.
fn key_press(h: &mut egui_kittest::Harness<'static, SheetApp>, key: egui::Key, held: usize) {
    let event = |pressed, repeat| egui::Event::Key { key, physical_key: None, pressed, repeat, modifiers: egui::Modifiers::NONE };
    h.input_mut().events.push(event(true, false));
    for _ in 0..held {
        h.input_mut().events.push(event(true, true));
    }
    h.input_mut().events.push(event(false, false));
    h.run_steps(3);
}

/// One finger, as egui-winit sends it: a touch the system takes over (`Cancel`) is never let go.
fn touch(h: &mut egui_kittest::Harness<'static, SheetApp>, phase: egui::TouchPhase, pos: egui::Pos2) {
    use egui::{Event, Modifiers, PointerButton::Primary, TouchPhase};
    let button = |pressed| Event::PointerButton { pos, button: Primary, pressed, modifiers: Modifiers::NONE };
    let ev = &mut h.input_mut().events;
    ev.push(Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos, force: None });
    match phase {
        TouchPhase::Start => ev.extend([Event::PointerMoved(pos), button(true)]),
        TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
        TouchPhase::End => ev.extend([button(false), Event::PointerGone]),
        TouchPhase::Cancel => ev.push(Event::PointerGone),
    }
    h.run_steps(2);
}

fn tap(h: &mut egui_kittest::Harness<'static, SheetApp>, pos: egui::Pos2) {
    touch(h, egui::TouchPhase::Start, pos);
    touch(h, egui::TouchPhase::End, pos);
    h.run_steps(3);
}

/// A phone's back gesture: a swipe from the screen's left edge, whose touch the app gets until the
/// system takes it over, then Back as the finger is lifted.
fn back_gesture(h: &mut egui_kittest::Harness<'static, SheetApp>) {
    touch(h, egui::TouchPhase::Start, egui::pos2(0.5, 600.0));
    touch(h, egui::TouchPhase::Move, egui::pos2(12.0, 600.0));
    touch(h, egui::TouchPhase::Cancel, egui::pos2(30.0, 600.0));
    key_press(h, egui::Key::BrowserBack, 0);
}

/// Two documents open, the second in front with two headings; their titles.
fn two_documents() -> (egui_kittest::Harness<'static, SheetApp>, [String; 2]) {
    let mut h = harness(Session::new());
    let titles = [(); 2].map(|()| {
        h.state_mut().run("file.new", json!({"document": true})).unwrap();
        h.run_steps(2);
        front_title(&h)
    });
    h.state_mut().run("doc.setText", json!({"text": "# First\n\ntext\n\n## Second\n\nmore\n"})).unwrap();
    h.run_steps(3);
    (h, titles)
}

#[test]
fn back_closes_a_tapped_list_of_headings_before_it_goes_to_the_file_before() {
    let (mut h, titles) = two_documents();
    let listed = |h: &egui_kittest::Harness<'static, SheetApp>| h.query_by_role_and_label(egui::accesskit::Role::Link, "Second").is_some();
    let bars = h.get_by_label("Contents").rect().center();
    // Back from a button, then from the edge gesture, whose touch closes the list first.
    for back in [|h: &mut _| key_press(h, egui::Key::BrowserBack, 0), back_gesture] {
        tap(&mut h, bars);
        assert!(listed(&h), "a tap opens it, and it stays");
        back(&mut h);
        assert!(!listed(&h), "closed by back");
        assert_eq!(front_title(&h), titles[1], "the same file still");
    }
    // Closed by a tap elsewhere, the next back is the files'.
    tap(&mut h, bars);
    tap(&mut h, egui::pos2(500.0, 600.0));
    assert!(!listed(&h), "closed by the tap");
    back_gesture(&mut h);
    assert_eq!(front_title(&h), titles[0], "back goes to the file before");
}

#[test]
fn a_finger_gets_taller_rows_in_the_list_of_headings_than_a_mouse() {
    let (mut h, _) = two_documents();
    let row = |h: &egui_kittest::Harness<'static, SheetApp>| {
        h.query_by_role_and_label(egui::accesskit::Role::Link, "Second").map(|n| n.rect().height().round())
    };
    let bars = h.get_by_label("Contents").rect().center();
    h.input_mut().events.push(egui::Event::PointerMoved(bars));
    h.run_steps(10);
    assert_eq!(row(&h), Some(24.0), "under the pointer");
    h.input_mut().events.push(egui::Event::PointerGone);
    h.run_steps(40);
    assert_eq!(row(&h), None, "gone with the pointer");
    tap(&mut h, bars);
    assert_eq!(row(&h), Some(36.0), "at a tap");
}

#[test]
fn back_tucks_a_group_panel_a_finger_took_out_before_it_goes_to_the_file_before() {
    let (mut h, titles) = two_documents();
    h.state_mut().ui.group_tucked = true;
    h.run_steps(3);
    // The panel's handle shows while it is tucked.
    let handle =
        |h: &egui_kittest::Harness<'static, SheetApp>| h.query_by_role_and_label(egui::accesskit::Role::Button, "Groups").map(|n| n.rect().center());
    for back in [|h: &mut _| key_press(h, egui::Key::BrowserBack, 0), back_gesture] {
        let at = handle(&h).expect("tucked");
        tap(&mut h, at);
        assert!(handle(&h).is_none(), "a tap on the handle takes it out");
        back(&mut h);
        assert!(handle(&h).is_some(), "tucked by back");
        assert_eq!(front_title(&h), titles[1], "the same file still");
    }
    back_gesture(&mut h);
    assert_eq!(front_title(&h), titles[0], "then back goes to the file before");
}

#[test]
fn the_back_and_forward_keys_go_between_the_files_as_the_buttons_do() {
    // A keyboard's Back and Forward keys, and on Android a mouse's buttons and the back gesture.
    use egui::Key::{BrowserBack as Back, BrowserForward as Forward};
    let mut h = harness(Session::new());
    let mut titles = Vec::new();
    for _ in 0..3 {
        h.state_mut().run("file.new", json!({"document": true})).unwrap();
        h.run_steps(2);
        titles.push(front_title(&h));
    }
    key_press(&mut h, Back, 0);
    assert_eq!(front_title(&h), titles[1]);
    // Held down, it steps once.
    key_press(&mut h, Back, 5);
    assert_eq!(front_title(&h), titles[0]);
    key_press(&mut h, Forward, 0);
    assert_eq!(front_title(&h), titles[1]);
    key_press(&mut h, Forward, 0);
    assert_eq!(front_title(&h), titles[2]);
}

#[test]
fn a_web_page_with_no_page_left_passes_the_back_button_to_the_files() {
    let mut h = harness(Session::new());
    for _ in 0..2 {
        h.state_mut().run("file.new", json!({"document": true})).unwrap();
        h.run_steps(2);
    }
    let second = front_title(&h);
    h.state_mut().run("file.new", json!({"document": true})).unwrap();
    h.run_steps(2);
    // What the desktop app's page reports.
    h.state_mut().web.file_steps.push(true);
    h.run_steps(2);
    assert_eq!(front_title(&h), second);
    assert!(h.state().web.file_steps.is_empty());
}

#[test]
fn a_paragraph_links_to_another_file_in_the_margin_and_back_comes_back() {
    use egui::accesskit::Role;
    let dir = std::env::temp_dir().join(format!("monun-doc-links-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("guide.md"), "# Guide\n\nCall the order API.\n\nCheck the totals.\n").unwrap();
    std::fs::write(dir.join("orders.http"), "GET https://x.test/orders\n").unwrap();
    let (md, http) = (dir.join("guide.md").to_string_lossy().into_owned(), dir.join("orders.http").to_string_lossy().into_owned());
    let mut h = harness(Session::new());
    h.state_mut().run("file.open", json!({"path": http})).unwrap();
    h.state_mut().run("file.open", json!({"path": md})).unwrap();
    h.run_steps(4);
    // A right click on the paragraph, Link to File…: the group's other files to pick from.
    h.get_by_label("Call the order API.").click_secondary();
    h.run_steps(3);
    h.get_by_label("Link to File…").click();
    h.run_steps(3);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("linkFile"));
    assert!(h.query_by_role_and_label(Role::ListItem, "guide.md").is_none(), "not the file itself");
    h.get_by_role_and_label(Role::ListItem, "orders.http").click();
    h.run_steps(2);
    h.get_all_by_label("OK").last().unwrap().click();
    h.run_steps(3);
    let memos = h.state().ui.memos.clone();
    assert_eq!(memos.len(), 1);
    assert_eq!((memos[0].line, memos[0].link.as_str(), memos[0].text.as_str()), (2, http.as_str(), ""));
    assert!(!std::fs::read_to_string(&md).unwrap().contains("orders"), "the .md stays as it was");
    // In the margin left of the page, beside its paragraph: a click opens the file.
    let link = h.get_by_role_and_label(Role::Link, "orders.http").rect();
    let paragraph = h.get_by_label("Call the order API.").rect();
    assert!(link.right() < paragraph.left() && (link.top() - paragraph.top()).abs() < 4.0, "{link:?} beside {paragraph:?}");
    h.get_by_role_and_label(Role::Link, "orders.http").click();
    h.run_steps(4);
    assert_eq!(h.state().session.active().unwrap().display_title(), "orders.http");
    // The mouse's Back button comes back to the document.
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: egui::pos2(600.0, 400.0),
            button: egui::PointerButton::Extra1,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().display_title(), "guide.md");
    // Its right-click menu takes it away.
    h.get_by_role_and_label(Role::Link, "orders.http").click_secondary();
    h.run_steps(2);
    h.get_by_label("Remove Link").click();
    h.run_steps(3);
    assert!(h.state().ui.memos.is_empty());
    assert!(h.query_by_role_and_label(Role::Link, "orders.http").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_phones_title_bar_keeps_what_a_small_screen_needs() {
    let made = |width: f32| {
        let mut session = Session::new();
        session.execute("file.new", json!({})).unwrap();
        let mut app = crate::common::app(session);
        app.use_file_tabs();
        app.ui.group_panel = true;
        let mut h = crate::common::builder().with_size(egui::vec2(width, 800.0)).build_ui_state(
            |ui, app: &mut SheetApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(4);
        h
    };
    let pc = made(1200.0);
    for label in ["Undo list", "Dark Mode", "Comments", "Ribbon", "Undo", "Redo", "Search commands"] {
        assert!(pc.query_by_label(label).is_some(), "a PC's window has {label}");
    }
    // A phone's: the undo list, the theme switch, the memos' button, Save and the ribbon's
    // collapse button step aside, and the commands to read and move about stay in view.
    let phone = made(420.0);
    for label in ["Undo list", "Dark Mode", "Comments", "Ribbon"] {
        assert!(phone.query_by_label(label).is_none(), "a phone's title bar leaves out {label}");
    }
    for label in ["Undo", "Redo", "Search commands", "More commands"] {
        let node = phone.get_by_label(label);
        assert!(node.rect().right() <= 420.0 && node.rect().left() >= 0.0, "{label} shows whole: {:?}", node.rect());
    }
}
