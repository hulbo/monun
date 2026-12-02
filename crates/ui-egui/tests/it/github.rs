//! A GitHub repository's files read in the start page's place (the Android app's): listed by
//! folder, a file tapped copied to the device and opened read-only.

use std::io::{Read, Write};
use std::time::Duration;

use egui_kittest::kittest::{NodeT as _, Queryable as _};
use monun_engine::Session;
use monun_ui_egui::SheetApp;
use monun_ui_egui::github::{Settings, State};
use serde_json::json;

type H = egui_kittest::Harness<'static, SheetApp>;

/// The repository's list as GitHub's `git/trees` answers it.
const TREE: &str = r#"{"sha":"x","truncated":false,"tree":[
    {"path":"docs","type":"tree"},
    {"path":"docs/plan.md","type":"blob","size":18},
    {"path":"readme.txt","type":"blob","size":5}]}"#;

/// A server on this PC answering GitHub's API for one repository (its list and `docs/plan.md`;
/// anything else is not found); each request comes back whole.
fn github() -> (u16, std::sync::mpsc::Receiver<String>) {
    serve(vec![
        ("/repos/someone/notes/git/trees/main?recursive=1", TREE.as_bytes().to_vec()),
        ("/repos/someone/notes/contents/docs/plan.md?ref=main", b"# Plan\n\nStep one.\n".to_vec()),
    ])
}

/// A server on this PC answering GitHub's API with `routes` (a request line holding the first, the
/// second; anything else is not found), for a few requests; each request comes back whole.
fn serve(routes: Vec<(&'static str, Vec<u8>)>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..8 {
            let Ok((mut s, _)) = listener.accept() else { return };
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let mut got = Vec::new();
            let mut chunk = [0u8; 4096];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&chunk[..n]);
            }
            let request = String::from_utf8_lossy(&got).into_owned();
            let line = request.lines().next().unwrap_or_default().to_string();
            let (status, body): (&str, &[u8]) = match routes.iter().find(|(at, _)| line.contains(at)) {
                Some((_, body)) => ("200 OK", body),
                None => ("404 Not Found", br#"{"message":"Not Found"}"#),
            };
            let _ = tx.send(request);
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(body);
        }
    });
    (port, rx)
}

/// Steps the app until `done` holds (the server answers on a thread).
fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    for _ in 0..250 {
        h.run_steps(1);
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("never: {what}");
}

#[test]
fn a_repositorys_files_are_listed_and_one_opens_read_only() {
    let (port, got) = github();
    let cache = std::env::temp_dir().join(format!("monun-github-{}", std::process::id()));
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    // A server of the settings' own (as a GitHub Enterprise Server's would be).
    let api = format!("http://127.0.0.1:{port}");
    let settings = Settings { owner: "someone".into(), repo: "notes".into(), token: "secret-token".into(), api, ..Settings::default() };
    let st = State::new(settings, cache.clone());
    app.github = Some(st);
    let mut h = crate::common::builder().with_size(egui::vec2(420.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    // The start page lists the repository: folders first.
    until(&mut h, "the list", |h| h.query_by_label("docs").is_some());
    assert!(h.query_by_label("New Excel Workbook").is_none(), "the repository's files in the start page's place");
    assert!(h.query_by_label("readme.txt").is_some());
    let listing = got.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(listing.contains("authorization: Bearer secret-token") || listing.contains("Authorization: Bearer secret-token"), "{listing}");
    // Into the folder, and the file tapped opens: a copy on the device, read-only.
    h.get_by_label("docs").click();
    h.run_steps(3);
    assert!(h.query_by_label("readme.txt").is_none(), "the folder's files");
    h.get_by_label("plan.md").click();
    until(&mut h, "the file open", |h| h.state().session.active().is_some());
    h.run_steps(2);
    let d = h.state().session.active().unwrap();
    assert!(d.read_only && !d.is_dirty());
    let copy = cache.join("someone").join("notes").join("main").join("docs").join("plan.md");
    assert_eq!(d.path.as_deref(), Some(copy.to_string_lossy().as_ref()));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "# Plan\n\nStep one.\n");
    // Never saved: it is a copy to read.
    let saved = h.state_mut().run("file.save", json!({}));
    assert!(saved.is_err_and(|e| e.contains("copy opened to read")));
    // The title bar's way back to the repository's files, and from there back to the file.
    h.get_by_label("Repository files").click();
    h.run_steps(3);
    assert!(h.query_by_label("readme.txt").is_some() || h.query_by_label("plan.md").is_some(), "the files again");
    h.get_by_label("Back to the files").click();
    h.run_steps(3);
    assert!(h.query_by_label("Repository files").is_some(), "the file again");
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_repositorys_project_shows_its_groups_and_a_file_it_lacks_cant_be_picked() {
    // As 모눈 on a PC keeps a project in its working root's `.monun`: a group listing a file the
    // repository has, one it doesn't, and one on the PC's own disk.
    let project = br#"{"monun":1,"groups":[{"name":"Plans","files":["docs/plan.md","old/gone.xlsx","C:\\Work\\local.sql"]}]}"#;
    let tree = r#"{"sha":"x","truncated":false,"tree":[
        {"path":".monun","type":"tree"},
        {"path":".monun/Team.json","type":"blob","size":100},
        {"path":"docs","type":"tree"},
        {"path":"docs/plan.md","type":"blob","size":18}]}"#;
    let (port, got) = serve(vec![
        ("/repos/someone/notes/git/trees/main?recursive=1", tree.as_bytes().to_vec()),
        ("/repos/someone/notes/contents/.monun/Team.json?ref=main", project.to_vec()),
        ("/repos/someone/notes/contents/docs/plan.md?ref=main", b"# Plan\n\nStep one.\n".to_vec()),
    ]);
    let cache = std::env::temp_dir().join(format!("monun-github-project-{}", std::process::id()));
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    let api = format!("http://127.0.0.1:{port}");
    let settings = Settings { owner: "someone".into(), repo: "notes".into(), token: "t".into(), api, ..Settings::default() };
    app.github = Some(State::new(settings, cache.clone()));
    let mut h = crate::common::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    // The repository's project goes in use with the listing: its group shows in the group panel.
    until(&mut h, "the project", |h| h.state().ui.project.as_deref() == Some("Team"));
    assert_eq!(h.state().ui.group, "Plans");
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Group panel").click();
    h.run_steps(3);
    // The file the repository has can be picked; the one it lacks and the PC's can't.
    assert!(!h.get_by_label("plan.md").accesskit_node().is_disabled());
    for name in ["gone.xlsx", "local.sql"] {
        assert!(h.get_by_label(name).accesskit_node().is_disabled(), "{name} dimmed");
    }
    h.get_by_label("gone.xlsx").click();
    h.run_steps(4);
    assert!(h.state().message.is_none(), "nothing is said");
    assert!(h.state().session.active().is_none(), "nothing opens");
    // The file it has, tapped: fetched and opened to read; the group keeps all three.
    h.get_by_label("plan.md").click();
    until(&mut h, "the file open", |h| h.state().session.active().is_some());
    h.run_steps(3);
    let d = h.state().session.active().unwrap();
    assert!(d.read_only);
    assert_eq!(d.display_title(), "plan.md");
    let g = h.state().ui.groups.iter().find(|g| g.name == "Plans").unwrap();
    assert_eq!(g.files.len(), 3, "{:?}", g.files);
    assert!(h.get_by_label("gone.xlsx").accesskit_node().is_disabled(), "still listed, still dimmed");
    // Nothing was asked for the files the repository lacks, and its project was never rewritten.
    let asked: Vec<String> = got.try_iter().map(|r| r.lines().next().unwrap_or_default().to_string()).collect();
    assert!(!asked.iter().any(|l| l.contains("gone.xlsx") || l.contains("local.sql")), "{asked:?}");
    let kept = cache.join("someone").join("notes").join("main").join(".monun").join("Team.json");
    assert_eq!(std::fs::read(&kept).unwrap(), project.to_vec());
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_repository_not_found_says_so_and_the_settings_are_kept_on_connect() {
    let (port, _got) = github();
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    let mut st = State::new(Settings::default(), std::env::temp_dir().join("monun-github-none"));
    st.api = format!("http://127.0.0.1:{port}");
    app.github = Some(st);
    let mut h = crate::common::builder().with_size(egui::vec2(420.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    // No repository yet: the form asks for one.
    use egui::accesskit::Role;
    for (label, text, role) in [("Owner", "someone", Role::TextInput), ("Repository", "gone", Role::TextInput), ("Token", "t", Role::PasswordInput)] {
        h.get_by_role_and_label(role, label).focus();
        h.run_steps(1);
        h.get_by_role_and_label(role, label).type_text(text);
        h.run_steps(1);
    }
    h.get_by_label("Connect").click();
    h.run_steps(2);
    let st = h.state().github.as_ref().unwrap();
    assert!(st.changed, "the shell keeps them");
    assert_eq!((st.settings.owner.as_str(), st.settings.repo.as_str(), st.settings.token.as_str()), ("someone", "gone", "t"));
    until(&mut h, "the answer", |h| h.query_by_label_contains("Not found").is_some());
}

#[test]
fn a_word_or_hangul_copy_to_read_is_never_written() {
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    let out = std::env::temp_dir().join(format!("monun-github-copy-{}", std::process::id()));
    for kind in ["word", "hwp"] {
        app.run("file.new", json!({"document": true, "kind": kind, "prefix": "Document"})).unwrap();
        app.session.active_mut().unwrap().read_only = true;
        for id in ["file.save", "file.saveAs", "file.exportPdf", "file.print"] {
            let r = app.run(id, json!({"path": out.join(format!("x.{kind}")).to_string_lossy()}));
            assert!(r.as_ref().is_err_and(|e| e.contains("copy opened to read")), "{kind} {id}: {r:?}");
        }
        assert!(!app.session.active().unwrap().is_dirty(), "never asked to be saved");
    }
    assert!(!out.exists(), "nothing written");
}

#[test]
fn back_closes_the_list_shown_over_the_files_before_going_back_a_file() {
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    app.github = Some(State::new(Settings::default(), std::env::temp_dir().join("monun-github-back")));
    let mut h = crate::common::builder().with_size(egui::vec2(420.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    let title = |h: &H| h.state().session.active().map(|d| d.display_title()).unwrap_or_default();
    let browsing = |h: &H| h.state().github.as_ref().is_some_and(|g| g.browsing);
    let mut titles = Vec::new();
    for _ in 0..2 {
        h.state_mut().run("file.new", json!({"document": true})).unwrap();
        h.run_steps(2);
        titles.push(title(&h));
    }
    // A phone's back (the key Android sends for its gesture, and for a mouse's Back button).
    let back = |h: &mut H| {
        for pressed in [true, false] {
            let key = egui::Key::BrowserBack;
            h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
        }
        h.run_steps(3);
    };
    h.get_by_label("Repository files").click();
    h.run_steps(3);
    assert!(browsing(&h));
    // The list closes, the file stays.
    back(&mut h);
    assert!(!browsing(&h));
    assert_eq!(title(&h), titles[1]);
    assert!(h.query_by_label("Repository files").is_some(), "the file again");
    // Then back goes to the file before.
    back(&mut h);
    assert_eq!(title(&h), titles[0]);
}
