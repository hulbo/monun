//! Document tabs: the new-document button beside +, View and Edit, typing that reaches the
//! workbook, task boxes, links to cells, and the shortcuts a document keeps.

use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use monun_engine::Session;
use serde_json::json;

use crate::common::Harness;
use crate::support::{blank_harness, blank_session, harness};

fn press(h: &mut Harness, key: Key, modifiers: Modifiers) {
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
    h.run_steps(3);
}

fn doc_text(h: &Harness, sheet: usize) -> String {
    h.state().session.active().unwrap().wb.sheet(sheet).unwrap().document.as_ref().unwrap().text.clone()
}

/// A workbook with a document tab after Sheet1, active.
fn with_document(text: &str) -> Harness {
    let mut s: Session = blank_session();
    s.run("doc.insert", json!({"name": "Notes", "text": text})).unwrap();
    harness(s, 4)
}

#[test]
fn the_document_button_adds_a_document_ready_to_type() {
    let mut h = blank_harness(4);
    h.get_by_label("New document (Markdown)").click();
    h.run_steps(4);
    let sheet = h.state().session.active().unwrap().wb.active().unwrap().clone();
    assert!(sheet.is_document());
    assert_eq!(sheet.name, "Doc1");
    // An empty document opens in Edit mode with the editor focused.
    h.input_mut().events.push(Event::Text("# Notes".into()));
    h.run_steps(3);
    assert_eq!(h.state().doc_view.draft.as_ref().unwrap().text, "# Notes");
    // Going to another sheet writes what was typed into the workbook first.
    press(&mut h, Key::PageUp, Modifiers::COMMAND);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 0);
    assert_eq!(doc_text(&h, 1), "# Notes");
    assert!(h.state().session.active().unwrap().is_dirty());
}

#[test]
fn view_mode_ticks_task_boxes_and_undo_takes_it_back() {
    let mut h = with_document("# Plan\n\n- [ ] buy AAA\n");
    // A document with text opens in View mode, rendered.
    assert!(h.query_by_label("Plan").is_some());
    h.get_by_label("task").click();
    h.run_steps(3);
    assert_eq!(doc_text(&h, 1), "# Plan\n\n- [x] buy AAA\n");
    press(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(doc_text(&h, 1), "# Plan\n\n- [ ] buy AAA\n");
}

#[test]
fn a_link_to_a_cell_goes_there() {
    let mut h = with_document("[go to the total](#Sheet1!B2)\n");
    h.get_by_label("go to the total").click();
    h.run_steps(4);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.wb.active_sheet(), 0);
    assert_eq!(d.selection.active.a1(), "B2");
}

#[test]
fn side_by_side_shows_the_text_beside_the_document() {
    let mut h = with_document("# Plan\n");
    h.get_by_label("Side by Side").click();
    h.run_steps(4);
    // The editor took focus: typing goes in at the caret, and the preview follows.
    press(&mut h, Key::End, Modifiers::COMMAND);
    h.input_mut().events.push(Event::Text("\n- one".into()));
    h.run_steps(3);
    press(&mut h, Key::Enter, Modifiers::NONE);
    assert_eq!(h.state().doc_view.draft.as_ref().unwrap().text, "# Plan\n\n- one\n- ", "Enter continues the list");
    assert!(h.query_by_label("one").is_some(), "the preview shows the list beside the editor");
    // Back in View mode the draft is in the workbook.
    h.get_by_label("View").click();
    h.run_steps(3);
    assert_eq!(doc_text(&h, 1), "# Plan\n\n- one\n- ");
}

/// Steps the app until `label` shows, giving the worker thread that draws diagrams time.
#[cfg(feature = "diagrams")]
fn wait_for(h: &mut Harness, label: &str) -> bool {
    for _ in 0..100 {
        h.run_steps(1);
        if h.query_by_label(label).is_some() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    false
}

#[cfg(feature = "diagrams")]
#[test]
fn mermaid_blocks_show_as_diagrams_and_errors_as_messages() {
    let mut h = with_document("```mermaid\nflowchart TD\n  A[start] --> B[end]\n```\n");
    assert!(wait_for(&mut h, "Diagram"), "the flowchart is drawn");
    // A click on the diagram opens nothing: the button above it at its right opens its own window,
    // the whole diagram fitted in it.
    h.get_by_label("Diagram").click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("Diagram").count(), 1, "a click on the diagram opens nothing");
    let (diagram, button) = (h.get_by_label("Diagram").rect(), h.get_by_label("Open in its own window").rect());
    assert!(button.bottom() <= diagram.top() + 0.5 && (button.right() - diagram.right()).abs() < 1.0, "{button:?} above {diagram:?} at its right");
    h.get_by_label("Open in its own window").click();
    h.run_steps(3);
    assert!(h.query_all_by_label("Diagram").count() >= 2, "the diagram's window opened");
    use egui_kittest::kittest::NodeT as _;
    let fit = h.get_by_label("Fit to Window");
    assert!(fit.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True), "fitted at first");
    // Zoomed in, it no longer fits; Ctrl+0 fits it again; Esc closes the window.
    h.get_by_label("+").click();
    h.run_steps(3);
    assert!(h.get_by_label("Fit to Window").accesskit_node().toggled() != Some(egui::accesskit::Toggled::True));
    press(&mut h, Key::Num0, Modifiers::COMMAND);
    assert!(h.get_by_label("Fit to Window").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
    press(&mut h, Key::Escape, Modifiers::NONE);
    assert!(h.query_by_label("Fit to Window").is_none(), "Esc closes it");

    let mut h = with_document("```mermaid\nnot a diagram\n```\n");
    assert!(wait_for(&mut h, "This diagram has an error:"));
}

#[cfg(feature = "diagrams")]
#[test]
fn a_diagram_window_drawn_in_the_apps_own_closes_from_its_tool_bar_and_by_back() {
    // As on a phone: no windows of the system's, the diagram's window drawn in the app's own,
    // without a close button of the system's.
    let mut h = with_document(
        "```mermaid
flowchart TD
  A[start] --> B[end]
```
",
    );
    assert!(h.ctx.embed_viewports(), "the harness draws other windows in its own, as a phone does");
    assert!(wait_for(&mut h, "Diagram"));
    let open = |h: &mut Harness| {
        h.get_by_label("Open in its own window").click();
        h.run_steps(3);
        assert!(h.query_by_label("Fit to Window").is_some(), "the diagram's window opened");
    };
    open(&mut h);
    h.get_by_label("Close").click();
    h.run_steps(3);
    assert!(h.query_by_label("Fit to Window").is_none(), "closed from its tool bar");
    // Back closes it too.
    open(&mut h);
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::Key { key: Key::BrowserBack, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
    }
    h.run_steps(3);
    assert!(h.query_by_label("Fit to Window").is_none(), "closed by back");
}

#[cfg(feature = "diagrams")]
#[test]
fn a_right_click_on_a_diagram_saves_it_as_a_picture() {
    use egui_kittest::kittest::NodeT as _;
    use std::sync::{Arc, Mutex};
    let dir = std::env::temp_dir().join(format!("monun-diagram-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = with_document("```mermaid\nflowchart TD\n  A[start] --> B[end]\n```\n");
    // The picker offers the name; the test answers with a file of the type it wants next.
    let offered = Arc::new(Mutex::new(Vec::<String>::new()));
    let answer = Arc::new(Mutex::new(dir.join("flow.png")));
    let (o, a) = (offered.clone(), answer.clone());
    h.state_mut().services.pick_save = Some(Box::new(move |name: &str| {
        o.lock().unwrap().push(name.to_string());
        Some(a.lock().unwrap().to_string_lossy().into_owned())
    }));
    assert!(wait_for(&mut h, "Diagram"), "the flowchart is drawn");
    let shown = h.get_by_label("Diagram").rect();
    h.get_by_label("Diagram").click_secondary();
    h.run_steps(3);
    h.get_by_label("Save as Picture…").click();
    h.run_steps(3);
    assert_eq!(*offered.lock().unwrap(), ["Diagram.png"]);
    // A PNG at twice its own size (shown at 100% here).
    let png = image::open(dir.join("flow.png")).unwrap();
    assert!((png.width() as f32 - shown.width() * 2.0).abs() <= 4.0, "{} px for {shown:?}", png.width());
    assert!(png.to_rgba8().pixels().all(|p| p.0[3] == 255), "on its background");

    // In its own window too; a name ending in .svg saves its SVG.
    *answer.lock().unwrap() = dir.join("flow.svg");
    h.get_by_label("Open in its own window").click();
    h.run_steps(3);
    let window = h.get_all_by_label("Diagram").filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Image).find(|n| n.rect() != shown);
    window.expect("the window's diagram").click_secondary();
    h.run_steps(3);
    h.get_by_label("Save as Picture…").click();
    h.run_steps(3);
    let svg = std::fs::read_to_string(dir.join("flow.svg")).unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("start"), "{svg:.80}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "diagrams")]
#[test]
fn fit_width_centres_a_diagram_at_its_own_size() {
    let mut h = with_document("```mermaid\nflowchart TD\n  A[start] --> B[end]\n```\n");
    assert!(wait_for(&mut h, "Diagram"), "the flowchart is drawn");
    let before = h.get_by_label("Diagram").rect();
    h.get_by_label("Fit Width").click();
    for _ in 0..10 {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // A narrow flowchart isn't blown up to the page's width: it keeps its size, in the middle.
    let after = h.get_by_label("Diagram").rect();
    assert!((after.width() - before.width()).abs() < 1.0, "it keeps its size: {before:?} → {after:?}");
    assert!(after.left() > before.left() + 50.0, "it moves to the middle: {before:?} → {after:?}");
}

#[test]
fn view_text_selects_with_a_drag_and_copies() {
    let mut h = with_document("# Plan\n\nFirst paragraph here.\n\nSecond paragraph here.\n");
    let first = h.get_by_label("First paragraph here.").rect();
    let second = h.get_by_label("Second paragraph here.").rect();
    // A drag from the first paragraph's start into the second selects across them.
    let (from, to) = (first.left_center() + egui::vec2(1.0, 0.0), second.center());
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.input_mut().events.extend([Event::PointerMoved(from), button(from, true)]);
    h.step();
    for i in 1..=8 {
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
        h.step();
    }
    h.input_mut().events.push(button(to, false));
    h.run_steps(2);
    h.input_mut().events.push(Event::Copy);
    h.run_steps(1);
    let copied: String = h
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    assert!(copied.starts_with("First paragraph here.") && copied.contains("Second"), "copied {copied:?}");
}

#[test]
fn a_code_block_copies_its_code_with_its_button() {
    let code = "SELECT ID, NAME
  FROM T -- a very long line that wraps in a narrow window and still copies as one line
 WHERE ID = 1;";
    let mut h = with_document(&format!(
        "Query:

```sql
{code}
```
"
    ));
    h.run_steps(2);
    // The code's text is as written (in the language's colours).
    assert!(h.query_by_label_contains("SELECT ID, NAME").is_some());
    h.get_by_label("Copy code").click();
    h.run_steps(1);
    let copied: Vec<String> = h
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, [code.to_string()]);
    h.run_steps(1);
    assert!(h.query_by_label("Copied").is_some(), "it says it copied");
}

#[test]
fn fields_show_cell_values_and_follow_them() {
    let mut s = blank_session();
    s.run("cell.set", json!({"cell": "A1", "input": "30000"})).unwrap();
    s.run("home.numberFormat", json!({"range": "A1", "code": "#,##0"})).unwrap();
    s.run("doc.insert", json!({"name": "Notes", "text": "Total {{Sheet1!A1}} and {{=Sheet1!A1*2}}, {{Nowhere!A1}}\n"})).unwrap();
    let mut h = harness(s, 4);
    // A reference shows as its cell does; a formula in General; a bad reference as its error.
    assert!(h.query_by_label("Total 30,000 and 60000, #REF!").is_some());
    h.state_mut().run("cell.set", json!({"cell": "Sheet1!A1", "input": "10"})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("Total 10 and 20, #REF!").is_some(), "the fields follow the sheet");
}

#[test]
fn find_counts_matches_and_replace_all_is_one_step() {
    let mut h = with_document("# Plan\n\nbuy AAA, then AAA again\n");
    press(&mut h, Key::F, Modifiers::COMMAND);
    h.input_mut().events.push(Event::Text("aaa".into()));
    h.run_steps(3);
    assert!(h.query_by_label("1/2").is_some(), "two matches, the first current");
    press(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.query_by_label("2/2").is_some(), "Enter goes to the next");
    // Ctrl+H adds the replacement.
    press(&mut h, Key::H, Modifiers::COMMAND);
    h.get_by_label("Replace All").click();
    h.run_steps(3);
    // An empty replacement removes them.
    assert_eq!(doc_text(&h, 1), "# Plan\n\nbuy , then  again\n");
    h.get_by_label("Close (Esc)").click();
    h.run_steps(3);
    press(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(doc_text(&h, 1), "# Plan\n\nbuy AAA, then AAA again\n", "one undo takes back every replacement");
}

fn point(h: &mut Harness, at: egui::Pos2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(6);
}

/// A heading's row in the card the bars at the document's edge open into.
fn heading_row<'a>(h: &'a Harness, title: &'a str) -> Option<egui::Rect> {
    h.query_by_role_and_label(egui::accesskit::Role::Link, title).map(|n| n.rect())
}

/// The first heading's text in the rendered document of that name.
fn heading_text(h: &Harness, title: &str) -> Option<egui::Rect> {
    h.query_by_role_and_label(egui::accesskit::Role::Label, title).map(|n| n.rect())
}

#[test]
fn the_headings_bars_open_under_the_pointer_and_go_to_a_heading() {
    let part = |n: usize| format!("## Part {n}\n\n{}", "Some text to read.\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n".repeat(12));
    let text = format!("# Bakery\n\n{}", (1..=6).map(part).collect::<String>());
    let mut h = with_document(&text);
    h.run_steps(4);
    let bars = h.get_by_label("Contents").rect();
    assert!(heading_row(&h, "Part 5").is_none(), "only the bars until the pointer comes");
    point(&mut h, bars.center());
    let row = heading_row(&h, "Part 5").expect("the card lists the headings");
    assert!(row.left() < bars.right() && row.width() > 150.0, "over the bars, wide enough to read");
    // A click goes there at once, however far: the heading comes to the top of the view.
    let click = |h: &mut Harness, at: egui::Pos2| {
        point(h, at);
        for pressed in [true, false] {
            h.input_mut().events.push(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run_steps(1);
        }
        h.run_steps(8);
    };
    click(&mut h, row.center());
    let top = heading_text(&h, "Part 5").expect("in view").top();
    assert!((bars.top() - 30.0..bars.top() + 40.0).contains(&top), "Part 5 is at {top}, the document's top near {}", bars.top());
    // The card stays while the pointer is on it, for another; it goes once the pointer leaves.
    let row = heading_row(&h, "Part 2").expect("still open");
    click(&mut h, row.center());
    assert!((bars.top() - 30.0..bars.top() + 40.0).contains(&heading_text(&h, "Part 2").expect("in view").top()));
    point(&mut h, egui::pos2(900.0, 500.0));
    h.run_steps(10);
    assert!(heading_row(&h, "Part 2").is_none(), "gone with the pointer");
}

#[test]
fn a_document_with_one_heading_or_none_has_no_bars() {
    for text in ["# Plan\n\ntext\n", "text only\n"] {
        let h = with_document(text);
        assert!(h.query_by_label("Contents").is_none(), "{text:?}");
    }
}

#[test]
fn the_headings_bars_start_below_the_tucked_group_panels_handle() {
    let mut h = with_document("# First\n\ntext\n\n## Second\n\nmore\n");
    let bars = h.get_by_label("Contents").rect();
    let app = h.state_mut();
    app.file_tabs = true;
    app.ui.group_panel = true;
    app.ui.group_tucked = true;
    app.ui.side_left = true;
    h.run_steps(4);
    let handle = h.get_by_role_and_label(egui::accesskit::Role::Button, "Groups").rect();
    let moved = h.get_by_label("Contents").rect();
    assert!(handle.left() < bars.right(), "it stands on the bars' side");
    assert!(moved.top() > handle.bottom(), "{moved:?} below {handle:?}");
}

#[test]
fn a_heading_picked_while_editing_takes_the_caret_there() {
    let mut h = with_document("# First\n\ntext\n\n## Second\n\nmore\n");
    h.get_by_label("Edit").click();
    h.run_steps(3);
    // A click (a tap has no pointer to keep the card open with) opens the card until a pick.
    h.get_by_label("Contents").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Link, "Second").click();
    h.run_steps(4);
    h.input_mut().events.push(Event::Text("Z".into()));
    h.run_steps(3);
    assert_eq!(h.state().doc_view.draft.as_ref().unwrap().text, "# First\n\ntext\n\nZ## Second\n\nmore\n", "the caret went to the heading's line");
}

#[test]
fn pictures_go_into_the_document_and_show_in_it() {
    // A 40 × 20 PNG to pick.
    let dir = std::env::temp_dir().join(format!("monun-doc-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chart.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([30, 120, 200, 255])).save(&path).unwrap();
    let picked = path.to_str().unwrap().to_owned();
    let services = monun_ui_egui::Services { pick_picture: Some(Box::new(move || Some(picked.clone()))), ..Default::default() };
    let mut s = blank_session();
    s.run("doc.insert", json!({"name": "Notes", "text": "# Plan\n"})).unwrap();
    let mut app = monun_ui_egui::SheetApp::new(s, services);
    app = crate::common::prepare(app);
    let mut h = crate::support::app_harness(app, 4);
    h.get_by_label("Side by Side").click();
    h.run_steps(3);
    press(&mut h, Key::End, Modifiers::COMMAND);
    h.get_by_label("Picture").click();
    h.run_steps(4);
    let text = h.state().doc_view.draft.as_ref().unwrap().text.clone();
    let d = h.state().session.active().unwrap();
    let image = d.wb.sheet(1).unwrap().images.first().expect("the picture is on the document tab").clone();
    assert_eq!(text, format!("# Plan\n\n![chart](image:{})", image.id), "a paragraph of its own");
    assert_eq!(image.anchor.cell.a1(), "C3", "beside the picture's line, right of the text");
    // The rendered document shows the picture.
    assert!(h.query_by_label("chart").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_document_tab_has_no_ribbon() {
    let mut h = with_document("# Plan\n");
    assert!(h.query_by_label("File").is_some(), "File stays");
    assert!(h.query_by_label("Ribbon").is_none(), "no button to show the ribbon");
    assert!(h.query_by_label("Paste").is_none(), "no ribbon commands");
    // Ctrl+F1 there leaves the sheets' ribbon as it was.
    press(&mut h, Key::F1, Modifiers::COMMAND);
    assert!(!h.state().ui.ribbon_collapsed);
    // Back on a sheet the ribbon is there again.
    press(&mut h, Key::PageUp, Modifiers::COMMAND);
    assert!(h.query_by_label("Ribbon").is_some());
    assert!(h.query_by_label("Paste").is_some());
}

#[test]
fn tables_centre_their_header_and_wrap_to_the_width() {
    let long = vec!["word"; 80].join(" ");
    let mut h = with_document(&format!("| No | Detail |\n|---|---|\n| X1 | {long} |\n| X2 | short detail text |\n"));
    h.run_steps(2);
    let head = h.get_by_label("Detail").rect();
    let wrapped = h.get_by_label(&long).rect();
    let short = h.get_by_label("short detail text").rect();
    assert!(wrapped.right() < 1200.0, "the long cell fits the window: {wrapped:?}");
    assert!(wrapped.height() > 2.5 * short.height(), "its text wraps: {wrapped:?}");
    // The header is in the middle of its column; the body starts at its left.
    assert!((head.center().x - wrapped.center().x).abs() < 30.0, "{head:?} over {wrapped:?}");
    assert!(head.left() > short.left() + 100.0, "{head:?} vs {short:?}");
    assert!((short.left() - wrapped.left()).abs() < 1.0);
}

#[test]
fn html_in_the_text_shows_as_github_shows_it() {
    let mut h = with_document(
        "| Step | Work |\n|---|---|\n| 2 Move | insert<br>kept as <u>they are</u> |\n\n<!-- a note -->\n\n<details>\n<summary>More</summary>\n\nBody text\n\n</details>\n",
    );
    h.run_steps(2);
    // `<br>` breaks the cell's line; the tags don't show.
    let cell = h.get_by_label("insert\nkept as they are").rect();
    let one = h.get_by_label("2 Move").rect();
    assert!(cell.height() > 1.8 * one.height(), "two lines: {cell:?} vs {one:?}");
    for tag in ["<br>", "<u>", "a note", "<details>", "<summary>"] {
        assert!(h.query_by_label_contains(tag).is_none(), "{tag} shows");
    }
    assert!(h.query_by_label("More").is_some());
    assert!(h.query_by_label("Body text").is_some());
}

fn paste_picture(h: &mut Harness) {
    let image = egui::ColorImage::filled([40, 20], egui::Color32::from_rgb(30, 120, 200));
    h.input_mut().events.push(Event::PasteImage(std::sync::Arc::new(image)));
    h.run_steps(4);
}

#[test]
fn a_pasted_picture_goes_in_at_the_caret() {
    let mut h = with_document("# Plan\n\nfirst line\nsecond line\n");
    h.get_by_label("Side by Side").click();
    h.run_steps(4);
    // The caret starts at the end; put it after "first line".
    for _ in 0..2 {
        press(&mut h, Key::ArrowUp, Modifiers::NONE);
    }
    press(&mut h, Key::End, Modifiers::NONE);
    paste_picture(&mut h);
    let d = h.state().session.active().unwrap();
    let image = d.wb.sheet(1).unwrap().images.first().expect("the picture is on the document tab").clone();
    assert_eq!(image.anchor.width.round(), 40.0);
    assert!(image.data.starts_with(&[0x89, b'P', b'N', b'G']), "kept as PNG");
    let text = h.state().doc_view.draft.as_ref().unwrap().text.clone();
    assert_eq!(text, format!("# Plan\n\nfirst line\n\n![Picture {0}](image:{0})\n\nsecond line\n", image.id));
    assert_eq!(image.anchor.cell.a1(), "C5", "beside the picture's line");
    // The rendered document shows it.
    assert!(h.query_by_label(&format!("Picture {}", image.id)).is_some());
}

#[test]
fn a_picture_pasted_in_view_mode_goes_at_the_end() {
    let mut h = with_document("# Plan\n\ntext");
    paste_picture(&mut h);
    let d = h.state().session.active().unwrap();
    let id = d.wb.sheet(1).unwrap().images.first().expect("the picture is on the document tab").id;
    assert_eq!(h.state().doc_view.draft.as_ref().unwrap().text, format!("# Plan\n\ntext\n\n![Picture {id}](image:{id})"));
}

#[test]
fn a_new_document_stays_in_edit_mode_once_its_text_is_in() {
    let mut h = blank_harness(4);
    h.get_by_label("New document (Markdown)").click();
    h.run_steps(4);
    h.input_mut().events.push(Event::Paste("# Notes\n\n- one".into()));
    h.run_steps(3);
    // The draft reaches the workbook after a pause in typing; the document then has text, and
    // still shows the editor it was opened with.
    std::thread::sleep(std::time::Duration::from_millis(1600));
    h.run_steps(3);
    assert_eq!(doc_text(&h, 1), "# Notes\n\n- one");
    assert!(h.query_by_label("Document text").is_some(), "still in Edit mode");
}

#[test]
fn fit_width_widens_tables_to_the_page() {
    let mut h = with_document("| A | B |\n|---|---|\n| 1 | 2 |\n");
    let before = h.get_by_label("B").rect();
    h.get_by_label("Fit Width").click();
    h.run_steps(3);
    let d = h.state().session.active().unwrap();
    assert!(d.wb.sheet(1).unwrap().document.as_ref().unwrap().fit_width, "the document keeps it");
    let after = h.get_by_label("B").rect();
    assert!(after.center().x > before.center().x + 200.0, "the last column reaches the page's edge: {before:?} → {after:?}");
    // Off again, the table is as wide as its cells.
    h.get_by_label("Fit Width").click();
    h.run_steps(3);
    assert!((h.get_by_label("B").rect().center().x - before.center().x).abs() < 1.0);
}

#[test]
fn each_document_keeps_its_own_mode_and_fit_width_in_its_file() {
    use monun_engine::model::DocMode;
    let mut s: Session = blank_session();
    s.run("doc.insert", json!({"name": "One", "text": "# One\n"})).unwrap();
    s.run("doc.insert", json!({"name": "Two", "text": "# Two\n"})).unwrap();
    let mut h = harness(s, 4);
    let undo = h.state().session.active().unwrap().undo.len();
    let sheet = |h: &Harness| h.state().session.active().unwrap().wb.active().unwrap().name.clone();
    assert_eq!(sheet(&h), "Two");
    // Two: side by side, with Fit Width.
    h.get_by_label("Side by Side").click();
    h.run_steps(3);
    h.get_by_label("Fit Width").click();
    h.run_steps(3);
    // One: its text alone.
    press(&mut h, Key::PageUp, Modifiers::COMMAND);
    assert_eq!(sheet(&h), "One");
    assert!(h.query_by_label("One").is_some(), "a document with text opens to read");
    h.get_by_label("Edit").click();
    h.run_steps(3);
    assert!(h.query_by_label("Document text").is_some() && h.query_by_label("One").is_none(), "only the text shows");
    // Each tab comes back as it was left.
    press(&mut h, Key::PageDown, Modifiers::COMMAND);
    assert!(h.query_by_label("Document text").is_some() && h.query_by_label("Two").is_some(), "Two is side by side again");
    press(&mut h, Key::PageUp, Modifiers::COMMAND);
    assert!(h.query_by_label("One").is_none());
    // The choices are the workbook's: it has changed, with nothing to undo, and its file keeps them.
    let d = h.state().session.active().unwrap();
    assert!(d.is_dirty());
    assert_eq!(d.undo.len(), undo, "switching modes leaves Undo for the text");
    let bytes = monun_engine::io::save_bytes(&d.wb, "book.xlsx").unwrap();
    let (wb, _) = monun_engine::io::open_bytes("book.xlsx", &bytes).unwrap();
    let doc = |n: &str| wb.sheets.iter().find(|s| s.name == n).and_then(|s| s.document.clone()).unwrap();
    assert_eq!((doc("One").mode, doc("One").fit_width), (Some(DocMode::Edit), false));
    assert_eq!((doc("Two").mode, doc("Two").fit_width), (Some(DocMode::Split), true));
}

/// A Ctrl+wheel turn at `at`, `dy` notches (+ in), and the frames its glide takes.
fn ctrl_wheel(h: &mut Harness, at: egui::Pos2, dy: f32) {
    h.input_mut().events.push(Event::PointerMoved(at));
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::CTRL | Modifiers::COMMAND,
    });
    h.run_steps(40);
}

#[test]
fn ctrl_and_the_wheel_zoom_a_document_a_step_a_notch() {
    let text: String = (0..200).map(|i| format!("Line {i}\n\n")).collect();
    let mut h = with_document(&text);
    let zoom = |h: &Harness| h.state().session.active().unwrap().wb.active().unwrap().zoom;
    let at = h.get_by_label("Line 1").rect().center();
    assert_eq!(zoom(&h), 100);
    // The grid's steps: 100 → 120, and back out past 100 to 85.
    ctrl_wheel(&mut h, at, 1.0);
    assert_eq!(zoom(&h), 120);
    ctrl_wheel(&mut h, at, -1.0);
    ctrl_wheel(&mut h, at, -1.0);
    assert_eq!(zoom(&h), 85);
    // In Edit mode too, and the text stays there to type into.
    h.get_by_label("Edit").click();
    h.run_steps(3);
    ctrl_wheel(&mut h, at, 1.0);
    assert_eq!(zoom(&h), 100);
    assert!(h.query_by_label("Document text").is_some());
    // The zoom is the document tab's own: Sheet1 keeps 100%, and its grid zooms the same way.
    assert_eq!(h.state().session.active().unwrap().wb.sheet(0).unwrap().zoom, 100);
    press(&mut h, Key::PageUp, Modifiers::COMMAND);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 0, "on Sheet1");
    let grid = h.state().grid.rect.unwrap().center();
    ctrl_wheel(&mut h, grid, 1.0);
    assert_eq!(h.state().session.active().unwrap().wb.sheet(0).unwrap().zoom, 120);
    assert_eq!(h.state().session.active().unwrap().wb.sheet(1).unwrap().zoom, 100);
}

#[test]
fn ctrl_home_and_ctrl_end_go_to_the_top_and_bottom_in_view_mode() {
    let paragraphs: String = (1..=80).map(|n| format!("paragraph {n}\n\n")).collect();
    let mut h = with_document(&format!("# First heading\n\n{paragraphs}# Last heading\n"));
    let screen = h.ctx.content_rect();
    // A block out of view isn't drawn at all.
    let shown =
        |h: &Harness, label: &str| h.query_by_label(label).is_some_and(|n| n.rect().top() >= screen.top() && n.rect().bottom() <= screen.bottom());
    assert!(shown(&h, "First heading") && !shown(&h, "Last heading"), "View mode, at the top");
    press(&mut h, Key::End, Modifiers::COMMAND);
    h.run_steps(2);
    assert!(shown(&h, "Last heading") && !shown(&h, "First heading"), "at the bottom");
    press(&mut h, Key::Home, Modifiers::COMMAND);
    h.run_steps(2);
    assert!(shown(&h, "First heading") && !shown(&h, "Last heading"), "back at the top");
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 1, "still the document");
}
