//! A GitHub repository's files read in the start page's place (the Android app's): listed by
//! folder, a file tapped copied to the device and opened, read-only on a phone's narrow screen; on
//! a wide window changed, saved and uploaded back as one commit (at once as it is saved), never
//! over a change made on GitHub since it was downloaded; the copies brought up to date as the app
//! starts and comes back to the front.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui_kittest::kittest::{NodeT as _, Queryable as _};
use monun_engine::Session;
use monun_ui_egui::SheetApp;
use monun_ui_egui::github::{Settings, State, blob_sha};
use serde_json::{Value, json};

type H = egui_kittest::Harness<'static, SheetApp>;

/// The repository's list as GitHub's `git/trees` answers it.
const TREE: &str = r#"{"sha":"x","truncated":false,"tree":[
    {"path":"docs","type":"tree"},
    {"path":"docs/plan.md","type":"blob","size":18},
    {"path":"letter.docx","type":"blob","size":9000},
    {"path":"readme.txt","type":"blob","size":5}]}"#;

/// `docs/plan.md` as it was first pushed.
const PLAN: &str = "# Plan\n\nStep one.\n";

/// A request the server got: its first line, its head and its body.
#[derive(Clone, Debug)]
struct Got {
    line: String,
    head: String,
    body: Vec<u8>,
}

impl Got {
    fn is(&self, method: &str, path: &str) -> bool {
        self.line.starts_with(&format!("{method} {path}"))
    }

    /// An upload's body.
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// A server on this PC answering GitHub's API as `answer` says; each request comes back whole.
fn serve(answer: impl Fn(&Got) -> (&'static str, Vec<u8>) + Send + 'static) -> (u16, std::sync::mpsc::Receiver<Got>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..24 {
            let Ok((mut s, _)) = listener.accept() else { return };
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let mut got = Vec::new();
            let mut chunk = [0u8; 65536];
            let end = loop {
                if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                    break at + 4;
                }
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break got.len();
                }
                got.extend_from_slice(&chunk[..n]);
            };
            let head = String::from_utf8_lossy(&got[..end]).into_owned();
            let length = head
                .lines()
                .find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok()))
                .unwrap_or(0usize);
            while got.len() < end + length {
                let n = s.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&chunk[..n]);
            }
            let request = Got { line: head.lines().next().unwrap_or_default().to_string(), body: got[end..].to_vec(), head };
            let (status, body) = answer(&request);
            let _ = tx.send(request);
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    (port, rx)
}

/// GitHub's answer to an upload of `got`: the blob it now has.
fn written(got: &Got) -> Vec<u8> {
    let content = got.json()["content"].as_str().and_then(monun_engine::io::base64_decode).unwrap_or_default();
    json!({"content": {"sha": blob_sha(&content)}, "commit": {"sha": "c0ffee"}}).to_string().into_bytes()
}

/// What `got` uploads, decoded.
fn uploaded(got: &Got) -> Vec<u8> {
    got.json()["content"].as_str().and_then(monun_engine::io::base64_decode).unwrap()
}

/// A repository of one owner's notes: its list, `docs/plan.md` (`plan` as GitHub has it), and an
/// upload of it answered by `put`.
fn notes(plan: Arc<Mutex<Vec<u8>>>, put: impl Fn(&Got) -> (&'static str, Vec<u8>) + Send + 'static) -> (u16, std::sync::mpsc::Receiver<Got>) {
    serve(move |got| {
        if got.is("GET", "/repos/someone/notes/git/trees/main?recursive=1") {
            ("200 OK", TREE.as_bytes().to_vec())
        } else if got.is("GET", "/repos/someone/notes/contents/docs/plan.md?ref=main") {
            ("200 OK", plan.lock().unwrap().clone())
        } else if got.is("PUT", "/repos/someone/notes/contents/docs/plan.md ") {
            put(got)
        } else {
            ("404 Not Found", br#"{"message":"Not Found"}"#.to_vec())
        }
    })
}

/// The app reading `someone/notes` from the server at `port`, its copies in `cache`, `wide` (as
/// Samsung DeX's window) or a phone's.
fn harness(port: u16, cache: &std::path::Path, wide: bool) -> H {
    let mut app = crate::common::app(Session::new());
    app.use_file_tabs();
    // A server of the settings' own (as a GitHub Enterprise Server's would be).
    let api = format!("http://127.0.0.1:{port}");
    let settings = Settings { owner: "someone".into(), repo: "notes".into(), token: "secret-token".into(), api, ..Settings::default() };
    let mut st = State::new(settings, cache.to_path_buf());
    st.editable = wide;
    app.github = Some(st);
    let size = if wide { egui::vec2(1200.0, 800.0) } else { egui::vec2(420.0, 800.0) };
    crate::common::builder().with_size(size).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    )
}

fn cache(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("monun-github-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Steps the app until `done` holds (the server answers on a thread).
fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    for _ in 0..600 {
        h.run_steps(1);
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("never: {what}");
}

/// Opens `docs/plan.md` from the list.
fn open_plan(h: &mut H) {
    until(h, "the list", |h| h.query_by_label("docs").is_some());
    h.get_by_label("docs").click();
    h.run_steps(3);
    h.get_by_label("plan.md").click();
    until(h, "the file open", |h| h.state().session.active().is_some_and(|d| d.display_title() == "plan.md"));
    h.run_steps(2);
}

/// The copy of `docs/plan.md` on the device.
fn plan_copy(cache: &std::path::Path) -> std::path::PathBuf {
    cache.join("someone").join("notes").join("main").join("docs").join("plan.md")
}

/// The text of the document in front.
fn text(h: &H) -> String {
    let d = h.state().session.active().unwrap();
    d.wb.sheet(d.wb.active_sheet()).and_then(|sh| sh.document.as_ref()).map(|doc| doc.text.clone()).unwrap_or_default()
}

/// Upload to GitHub, from the title bar, with the message it suggests.
fn upload(h: &mut H) {
    h.get_by_label("Upload to GitHub").click();
    h.run_steps(2);
    h.get_by_label("Upload").click();
    h.run_steps(3);
}

/// The requests the server got since last asked.
fn requests(got: &std::sync::mpsc::Receiver<Got>) -> Vec<Got> {
    std::thread::sleep(Duration::from_millis(50));
    got.try_iter().collect()
}

#[test]
fn a_repositorys_files_are_listed_and_one_opens_read_only_on_a_phone() {
    let cache = cache("phone");
    let (port, got) = notes(Arc::new(Mutex::new(PLAN.as_bytes().to_vec())), |_| ("500 Internal Server Error", vec![]));
    let mut h = harness(port, &cache, false);
    // The start page lists the repository: folders first.
    until(&mut h, "the list", |h| h.query_by_label("docs").is_some());
    assert!(h.query_by_label("New Excel Workbook").is_none(), "the repository's files in the start page's place");
    assert!(h.query_by_label("readme.txt").is_some());
    let listing = got.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        listing.head.contains("authorization: Bearer secret-token") || listing.head.contains("Authorization: Bearer secret-token"),
        "{listing:?}"
    );
    // Into the folder, and the file tapped opens: a copy on the device, read-only.
    h.get_by_label("docs").click();
    h.run_steps(3);
    assert!(h.query_by_label("readme.txt").is_none(), "the folder's files");
    h.get_by_label("plan.md").click();
    until(&mut h, "the file open", |h| h.state().session.active().is_some());
    h.run_steps(2);
    let d = h.state().session.active().unwrap();
    assert!(d.read_only && !d.is_dirty());
    // A Markdown file shows as wide as the page (its tables too) until set otherwise.
    assert!(d.wb.sheet(0).and_then(|sh| sh.document.as_ref()).is_some_and(|doc| doc.fit_width), "Fit Width");
    let copy = plan_copy(&cache);
    assert_eq!(d.path.as_deref(), Some(copy.to_string_lossy().as_ref()));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), PLAN);
    // Never saved nor uploaded on a phone's screen: it is a copy to read.
    let saved = h.state_mut().run("file.save", json!({}));
    assert!(saved.is_err_and(|e| e.contains("copy opened to read")));
    assert!(h.query_by_label("Upload to GitHub").is_none());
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
fn a_copy_changed_on_a_wide_window_is_uploaded_as_one_commit() {
    let cache = cache("upload");
    let (port, got) = notes(Arc::new(Mutex::new(PLAN.as_bytes().to_vec())), |got| ("200 OK", written(got)));
    let mut h = harness(port, &cache, true);
    open_plan(&mut h);
    assert!(!h.state().session.active().unwrap().read_only, "a wide window's copy may be changed");
    h.state_mut().run("doc.setText", json!({"text": "# Plan\n\nStep two.\n"})).unwrap();
    h.run_steps(2);
    assert!(h.state().session.active().unwrap().is_dirty());
    // The dialog suggests a message and saves what isn't saved before it sends.
    h.get_by_label("Upload to GitHub").click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("saved first").is_some());
    h.get_by_label("Upload").click();
    until(&mut h, "the upload", |h| !h.state().github.as_ref().unwrap().uploading());
    let copy = plan_copy(&cache);
    let saved = std::fs::read(&copy).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("Step two."));
    assert!(!h.state().session.active().unwrap().is_dirty(), "saved");
    let sent: Vec<Got> = requests(&got).into_iter().filter(|g| g.line.starts_with("PUT")).collect();
    assert_eq!(sent.len(), 1, "one commit");
    let put = &sent[0];
    assert!(put.head.to_lowercase().contains("authorization: bearer secret-token"), "{}", put.head);
    let body = put.json();
    assert_eq!(body["message"], "Update plan.md");
    assert_eq!(body["branch"], "main");
    // Over the blob that was downloaded (`git hash-object` of the first text).
    assert_eq!(body["sha"], "593e1d70e9661dda5e6d66d13a3ab6f876a522c7");
    assert_eq!(uploaded(put), saved);
    // The copy's origin moves on to what GitHub now has, and is kept for the next start.
    let path = copy.to_string_lossy().into_owned();
    assert_eq!(h.state().github.as_ref().unwrap().origin(&path).unwrap().sha, blob_sha(&saved));
    let again = State::new(Settings::default(), cache.clone());
    assert_eq!(again.origin(&path).unwrap().sha, blob_sha(&saved));
    // Nothing changed since: nothing is sent.
    upload(&mut h);
    until(&mut h, "nothing to upload", |h| h.query_by_label_contains("Nothing to upload").is_some());
    h.get_by_label("OK").click();
    h.run_steps(2);
    assert!(requests(&got).iter().all(|g| !g.line.starts_with("PUT")));
    // On a narrow window the copy is read-only again; wide, it may be changed again.
    h.state_mut().github.as_mut().unwrap().editable = false;
    h.run_steps(2);
    assert!(h.state().session.active().unwrap().read_only);
    h.state_mut().github.as_mut().unwrap().editable = true;
    h.run_steps(2);
    assert!(!h.state().session.active().unwrap().read_only);
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn an_upload_over_a_change_made_on_github_is_refused_and_the_file_may_be_downloaded_again() {
    let cache = cache("conflict");
    let plan = Arc::new(Mutex::new(PLAN.as_bytes().to_vec()));
    let theirs = "# Plan\n\nStep one, as changed on GitHub.\n";
    let on_github = plan.clone();
    // Someone changes the file on GitHub once it is downloaded: every upload over the first blob is refused.
    let (port, got) = notes(plan.clone(), move |_| {
        *on_github.lock().unwrap() = theirs.as_bytes().to_vec();
        ("409 Conflict", br#"{"message":"docs/plan.md does not match 593e1d70e9661dda5e6d66d13a3ab6f876a522c7"}"#.to_vec())
    });
    let mut h = harness(port, &cache, true);
    open_plan(&mut h);
    h.state_mut().run("doc.setText", json!({"text": "# Plan\n\nStep two, as changed here.\n"})).unwrap();
    h.run_steps(2);
    upload(&mut h);
    until(&mut h, "the refusal", |h| h.query_by_label_contains("changed on GitHub after").is_some());
    // The dialog, grown, is centred again a frame later: clicked where it settles.
    h.run_steps(3);
    // Kept: the copy stays as it is.
    h.get_by_label("Keep this copy").click();
    until(&mut h, "the dialog closed", |h| !h.state().github.as_ref().unwrap().uploading());
    assert!(text(&h).contains("as changed here"));
    let copy = plan_copy(&cache);
    assert!(std::fs::read_to_string(&copy).unwrap().contains("as changed here"));
    let _ = requests(&got);
    // Tapped again in the list, it isn't downloaded over the changes: asked first.
    h.get_by_label("Repository files").click();
    h.run_steps(3);
    h.get_by_label("plan.md").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("changes not uploaded").is_some());
    assert!(requests(&got).is_empty(), "nothing downloaded");
    h.get_by_label("Open this device's copy").click();
    h.run_steps(3);
    assert!(!h.state().github.as_ref().unwrap().browsing);
    assert!(text(&h).contains("as changed here"));
    // Refused again, then downloaded again: GitHub's version replaces the copy.
    upload(&mut h);
    until(&mut h, "the refusal", |h| h.query_by_label_contains("changed on GitHub after").is_some());
    // The dialog, grown, is centred again a frame later: clicked where it settles.
    h.run_steps(3);
    h.get_by_label("Download again").click();
    until(&mut h, "GitHub's version", |h| text(h).contains("as changed on GitHub"));
    h.run_steps(2);
    assert!(!h.state().github.as_ref().unwrap().uploading());
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), theirs);
    let d = h.state().session.active().unwrap();
    assert!(!d.read_only && !d.is_dirty());
    assert_eq!(h.state().github.as_ref().unwrap().origin(&copy.to_string_lossy()).unwrap().sha, blob_sha(theirs.as_bytes()));
    let _ = std::fs::remove_dir_all(&cache);
}

/// A .docx of one paragraph, made with WordCraft.
fn letter() -> Vec<u8> {
    let doc = wordcraft_engine::blank_document(&wordcraft_engine::Region::default());
    let mut s = wordcraft_engine::Session::new(doc);
    s.run("text.insert", &json!({"text": "Dear reader,", "raw": true})).unwrap();
    wordcraft_engine::io::save_bytes("letter.docx", &s.doc).unwrap()
}

#[test]
fn a_word_document_changed_on_a_wide_window_is_uploaded() {
    let cache = cache("word");
    let docx = letter();
    let original = docx.clone();
    let (port, got) = serve(move |got| {
        if got.is("GET", "/repos/someone/notes/git/trees/main?recursive=1") {
            ("200 OK", TREE.as_bytes().to_vec())
        } else if got.is("GET", "/repos/someone/notes/contents/letter.docx?ref=main") {
            ("200 OK", docx.clone())
        } else if got.is("PUT", "/repos/someone/notes/contents/letter.docx ") {
            ("200 OK", written(got))
        } else {
            ("404 Not Found", br#"{"message":"Not Found"}"#.to_vec())
        }
    });
    let mut h = harness(port, &cache, true);
    until(&mut h, "the list", |h| h.query_by_label("letter.docx").is_some());
    h.get_by_label("letter.docx").click();
    let inspect = |h: &H| monun_ui_egui::word_view::inspect(h.state());
    until(&mut h, "the pages", |h| inspect(h)["status"] == "ready" && !inspect(h)["onScreen"].as_array().is_none_or(Vec::is_empty));
    // Typed into in Edit mode, at the first page's end.
    h.get_by_label("Edit").click();
    h.run_steps(2);
    let v = inspect(&h);
    let (scale, slot) = (v["scale"].as_f64().unwrap() as f32, &v["onScreen"][0]);
    let at = egui::pos2(slot[1].as_f64().unwrap() as f32 + 300.0 * scale, slot[2].as_f64().unwrap() as f32 + 90.0 * scale);
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
    h.input_mut().events.push(egui::Event::Text(" Typed on a tablet.".into()));
    h.run_steps(2);
    assert!(h.state().session.active().unwrap().is_dirty());
    upload(&mut h);
    until(&mut h, "the upload", |h| !h.state().github.as_ref().unwrap().uploading());
    let put = requests(&got).into_iter().find(|g| g.line.starts_with("PUT")).expect("an upload");
    assert_eq!(put.json()["sha"], blob_sha(&original), "over the blob downloaded");
    assert_eq!(uploaded(&put), letter_on(&cache), "the copy as saved");
    let sent = wordcraft_engine::io::open_bytes("letter.docx", &uploaded(&put)).unwrap();
    assert!(sent.plain_text(wordcraft_engine::doc::StoryRef::Body).contains("Typed on a tablet."));
    let _ = std::fs::remove_dir_all(&cache);
}

/// The copy of `letter.docx` on the device.
fn letter_on(cache: &std::path::Path) -> Vec<u8> {
    std::fs::read(cache.join("someone").join("notes").join("main").join("letter.docx")).unwrap_or_default()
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
    let (port, got) = serve(move |got| {
        if got.is("GET", "/repos/someone/notes/git/trees/main?recursive=1") {
            ("200 OK", tree.as_bytes().to_vec())
        } else if got.is("GET", "/repos/someone/notes/contents/.monun/Team.json?ref=main") {
            ("200 OK", project.to_vec())
        } else if got.is("GET", "/repos/someone/notes/contents/docs/plan.md?ref=main") {
            ("200 OK", PLAN.as_bytes().to_vec())
        } else {
            ("404 Not Found", br#"{"message":"Not Found"}"#.to_vec())
        }
    });
    let cache = cache("project");
    // Room for the group panel, the copies read-only as on a phone's screen.
    let mut h = harness(port, &cache, true);
    h.state_mut().github.as_mut().unwrap().editable = false;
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
    // Listed by name all the same: the file opened doesn't move up.
    let at = |name: &str| h.get_by_label(name).rect().min.y;
    assert!(at("gone.xlsx") < at("local.sql") && at("local.sql") < at("plan.md"), "by name");
    // Nothing was asked for the files the repository lacks, and its project was never rewritten.
    let asked: Vec<String> = got.try_iter().map(|r| r.line).collect();
    assert!(!asked.iter().any(|l| l.contains("gone.xlsx") || l.contains("local.sql")), "{asked:?}");
    let kept = cache.join("someone").join("notes").join("main").join(".monun").join("Team.json");
    assert_eq!(std::fs::read(&kept).unwrap(), project.to_vec());
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_repository_not_found_says_so_and_the_settings_are_kept_on_connect() {
    let (port, _got) = notes(Arc::new(Mutex::new(Vec::new())), |_| ("500 Internal Server Error", vec![]));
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

/// The repository's list as GitHub's `git/trees` answers it, `docs/plan.md` named by the blob
/// GitHub has now (`plan`).
fn tree_of(plan: &[u8]) -> Vec<u8> {
    json!({"truncated": false, "tree": [
        {"path": "docs", "type": "tree"},
        {"path": "docs/plan.md", "type": "blob", "size": plan.len(), "sha": blob_sha(plan)},
        {"path": "readme.txt", "type": "blob", "size": 5, "sha": "5"},
    ]})
    .to_string()
    .into_bytes()
}

/// `someone/notes` with `docs/plan.md` as GitHub has it now (`plan`); while `failing`, a download
/// of it fails, slowly.
fn changing_notes(plan: Arc<Mutex<Vec<u8>>>, failing: Arc<std::sync::atomic::AtomicBool>) -> (u16, std::sync::mpsc::Receiver<Got>) {
    serve(move |got| {
        let now = plan.lock().unwrap().clone();
        if got.is("GET", "/repos/someone/notes/git/trees/main?recursive=1") {
            ("200 OK", tree_of(&now))
        } else if got.is("GET", "/repos/someone/notes/contents/docs/plan.md?ref=main") {
            if failing.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(400));
                ("500 Internal Server Error", br#"{"message":"Server Error"}"#.to_vec())
            } else {
                ("200 OK", now)
            }
        } else {
            ("404 Not Found", br#"{"message":"Not Found"}"#.to_vec())
        }
    })
}

/// The title bar's GitHub button, pressed: GitHub's window.
fn github_window(h: &mut H) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "GitHub").click();
    h.run_steps(3);
}

/// Clicks `label` in a dialog once it has settled where it shows (a dialog grown is centred again
/// a frame later).
fn press(h: &mut H, label: &str) {
    h.run_steps(3);
    h.get_by_label(label).click();
    h.run_steps(2);
}

#[test]
fn a_file_open_shows_how_it_stands_on_github_and_is_downloaded_again_from_there() {
    let cache = cache("pull");
    let plan = Arc::new(Mutex::new(PLAN.as_bytes().to_vec()));
    let failing = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (port, _got) = changing_notes(plan.clone(), failing.clone());
    // A phone's screen: the copy is read-only, and downloaded again all the same.
    let mut h = harness(port, &cache, false);
    open_plan(&mut h);
    github_window(&mut h);
    until(&mut h, "as GitHub has it", |h| h.query_by_label("Not changed since it was downloaded.").is_some());
    assert_eq!(h.query_all_by_label("just now").count(), 2, "downloaded and checked just now");
    assert!(h.query_by_label("No changes.").is_some());
    assert!(h.query_by_label("Upload to GitHub").is_none(), "nothing uploaded from a phone's screen");
    // Changed on GitHub: Check Again says so.
    let theirs = "# Plan\n\nStep one, changed on GitHub.\n";
    *plan.lock().unwrap() = theirs.as_bytes().to_vec();
    press(&mut h, "Check Again");
    until(&mut h, "changed on GitHub", |h| h.query_by_label("Changed on GitHub since it was downloaded.").is_some());
    // Downloaded again: GitHub's version open, a toast says so, the window closed.
    press(&mut h, "Download again");
    until(&mut h, "GitHub's version", |h| text(h).contains("changed on GitHub"));
    h.run_steps(2);
    assert!(!h.state().github.as_ref().unwrap().syncing());
    assert!(h.state().toast.as_ref().is_some_and(|(t, _)| t == "Downloaded plan.md from GitHub."), "{:?}", h.state().toast);
    let uid = h.state().session.active().unwrap().uid;
    // Nothing changed since: it stays open as it is.
    github_window(&mut h);
    press(&mut h, "Download again");
    until(&mut h, "said so", |h| h.state().toast.as_ref().is_some_and(|(t, _)| t == "plan.md is as GitHub has it."));
    assert_eq!(h.state().session.active().unwrap().uid, uid, "not opened again");
    // Failing: the window says why.
    failing.store(true, std::sync::atomic::Ordering::SeqCst);
    github_window(&mut h);
    press(&mut h, "Download again");
    until(&mut h, "the failure", |h| h.query_by_label_contains("GitHub answered 500").is_some());
    press(&mut h, "Close");
    // Its window closed while it fails (back, on a phone): a message over the file says why.
    github_window(&mut h);
    press(&mut h, "Download again");
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::Key {
            key: egui::Key::BrowserBack,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
    assert!(!h.state().github.as_ref().unwrap().syncing(), "back closed the window");
    until(&mut h, "the message", |h| h.state().message.as_ref().is_some_and(|(_, m)| m.contains("GitHub answered 500")));
    assert_eq!(h.state().session.active().unwrap().uid, uid, "the file stays: back closed only the window");
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn downloading_again_over_changes_not_uploaded_is_asked_first() {
    let cache = cache("pull-over");
    let plan = Arc::new(Mutex::new(PLAN.as_bytes().to_vec()));
    let (port, _got) = changing_notes(plan, Arc::default());
    let mut h = harness(port, &cache, true);
    open_plan(&mut h);
    h.state_mut().run("doc.setText", json!({"text": "# Plan\n\nStep two, here.\n"})).unwrap();
    h.run_steps(2);
    github_window(&mut h);
    until(&mut h, "the window", |h| h.query_by_label("Changes not uploaded to GitHub.").is_some());
    assert_eq!(h.query_all_by_label("Upload to GitHub").count(), 2, "uploaded from here too, on a wide window (and the title bar)");
    // Asked first: Cancel keeps the changes.
    press(&mut h, "Download again");
    assert!(h.query_by_label("Downloading it again replaces those changes.").is_some());
    press(&mut h, "Cancel");
    assert!(h.query_by_label("Not changed since it was downloaded.").is_some(), "back to how it stands");
    assert!(text(&h).contains("Step two, here."));
    // Said yes to: GitHub's version replaces them.
    press(&mut h, "Download again");
    press(&mut h, "Download from GitHub");
    until(&mut h, "GitHub's version", |h| text(h) == PLAN);
    assert!(!h.state().session.active().unwrap().is_dirty());
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn memos_on_a_copy_are_kept_on_the_device_and_listed_from_the_paragraph_on_a_phone() {
    use egui::accesskit::Role;
    let cache = cache("memos");
    let plan = || Arc::new(Mutex::new(PLAN.as_bytes().to_vec()));
    let (port, _got) = notes(plan(), |_| ("500 Internal Server Error", vec![]));
    // A phone's: it keeps no ui.json.
    let mut h = harness(port, &cache, false);
    assert!(h.state().services.save_ui.is_none());
    open_plan(&mut h);
    h.get_by_label("Step one.").click_secondary();
    h.run_steps(3);
    h.get_by_label("Add Memo").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::MultilineTextInput, "Memo").type_text("Check the dates");
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(3);
    // Kept beside the copies.
    let kept = std::fs::read_to_string(cache.join("memos.json")).unwrap();
    assert!(kept.contains("Check the dates"), "{kept}");
    // The app started again: the memo is back, its paragraph marked.
    let (port, _got) = notes(plan(), |_| ("500 Internal Server Error", vec![]));
    let mut again = harness(port, &cache, false);
    again.run_steps(2);
    assert_eq!(again.state().ui.memos.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["Check the dates"]);
    open_plan(&mut again);
    assert!(again.query_by_role_and_label(Role::Button, "Memo").is_some(), "the paragraph marked again");
    // The title bar has no room for the memo panel's button: the paragraph's menu shows the panel,
    // across the whole width.
    assert!(again.query_by_label("Comments").is_none(), "no button for it");
    again.get_by_label("Step one.").click_secondary();
    again.run_steps(3);
    again.get_by_label("Memo List").click();
    again.run_steps(3);
    assert!(again.state().session.comments_pane);
    let card = again.get_by_role_and_label(Role::Button, "Check the dates").rect();
    assert!(card.width() > 340.0, "across the 420-point window (a column: 300 at most): {card:?}");
    // Back closes it, the file staying.
    let uid = again.state().session.active().unwrap().uid;
    for pressed in [true, false] {
        again.input_mut().events.push(egui::Event::Key {
            key: egui::Key::BrowserBack,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    again.run_steps(2);
    assert!(!again.state().session.comments_pane, "back closed the panel");
    assert_eq!(again.state().session.active().unwrap().uid, uid);
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn copies_are_brought_up_to_date_from_github_as_the_app_starts_and_comes_back() {
    let cache = cache("refresh");
    let plan = Arc::new(Mutex::new(PLAN.as_bytes().to_vec()));
    let (port, _got) = changing_notes(plan.clone(), Arc::default());
    let mut h = harness(port, &cache, false);
    open_plan(&mut h);
    drop(h);
    // Changed here and never uploaded, and changed on GitHub meanwhile.
    let copy = plan_copy(&cache);
    std::fs::write(&copy, "# Plan\n\nChanged here.\n").unwrap();
    let theirs = "# Plan\n\nStep one, changed on GitHub.\n";
    *plan.lock().unwrap() = theirs.as_bytes().to_vec();
    // The app started again: GitHub's version replaces the copy, with nothing asked.
    let mut h = harness(port, &cache, false);
    until(&mut h, "GitHub's version", |_| std::fs::read_to_string(&copy).is_ok_and(|t| t == theirs));
    h.run_steps(2);
    assert!(h.state().toast.as_ref().is_some_and(|(t, _)| t == "Downloaded plan.md from GitHub."), "{:?}", h.state().toast);
    let path = copy.to_string_lossy().into_owned();
    assert_eq!(h.state().github.as_ref().unwrap().origin(&path).unwrap().sha, blob_sha(theirs.as_bytes()));
    // Opened, it is GitHub's: the copy has no changes of its own to ask about.
    open_plan(&mut h);
    assert_eq!(text(&h), theirs);
    // Changed on GitHub again while the app was away: as it comes back to the front, the file open
    // shows it.
    let again = "# Plan\n\nStep three.\n";
    *plan.lock().unwrap() = again.as_bytes().to_vec();
    // Nothing drawn for a while (as Android draws nothing in the background), then a frame.
    h.state_mut().github.as_mut().unwrap().away = 1;
    std::thread::sleep(Duration::from_millis(1100));
    until(&mut h, "shown as GitHub has it", |h| text(h) == again);
    let d = h.state().session.active().unwrap();
    assert!(d.read_only && !d.is_dirty(), "still a copy to read");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), again);
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_copy_saved_on_a_wide_window_is_uploaded_at_once() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let cache = cache("push");
    let refuse = Arc::new(AtomicBool::new(false));
    let no = refuse.clone();
    let (port, got) = notes(Arc::new(Mutex::new(PLAN.as_bytes().to_vec())), move |got| {
        if no.load(SeqCst) { ("409 Conflict", br#"{"message":"docs/plan.md does not match"}"#.to_vec()) } else { ("200 OK", written(got)) }
    });
    let mut h = harness(port, &cache, true);
    open_plan(&mut h);
    h.state_mut().run("doc.setText", json!({"text": "# Plan\n\nStep two.\n"})).unwrap();
    h.run_steps(2);
    let _ = requests(&got);
    // Saved: uploaded with nothing asked, a toast saying so.
    h.state_mut().run("file.save", json!({})).unwrap();
    h.run_steps(1);
    assert!(h.query_by_label("Commit message").is_none() && h.query_by_label("Uploading…").is_none(), "no dialog");
    until(&mut h, "the upload", |h| h.state().toast.as_ref().is_some_and(|(t, _)| t == "Uploaded plan.md to GitHub."));
    assert!(!h.state().github.as_ref().unwrap().uploading());
    let sent: Vec<Got> = requests(&got).into_iter().filter(|g| g.line.starts_with("PUT")).collect();
    assert_eq!(sent.len(), 1, "one commit");
    assert_eq!(sent[0].json()["message"], "Update plan.md");
    assert_eq!(sent[0].json()["sha"], blob_sha(PLAN.as_bytes()), "over the blob downloaded");
    let copy = plan_copy(&cache);
    let saved = std::fs::read(&copy).unwrap();
    assert_eq!(uploaded(&sent[0]), saved);
    assert_eq!(h.state().github.as_ref().unwrap().origin(&copy.to_string_lossy()).unwrap().sha, blob_sha(&saved));
    // Changed on GitHub since: GitHub refuses, and the dialog says so; kept, it isn't tried again.
    refuse.store(true, SeqCst);
    h.state_mut().run("doc.setText", json!({"text": "# Plan\n\nStep three.\n"})).unwrap();
    h.run_steps(2);
    h.state_mut().run("file.save", json!({})).unwrap();
    until(&mut h, "the refusal", |h| h.query_by_label_contains("changed on GitHub after").is_some());
    h.run_steps(3);
    h.get_by_label("Keep this copy").click();
    until(&mut h, "the dialog closed", |h| !h.state().github.as_ref().unwrap().uploading());
    h.run_steps(5);
    assert_eq!(requests(&got).iter().filter(|g| g.line.starts_with("PUT")).count(), 1, "tried once");
    assert!(std::fs::read_to_string(&copy).unwrap().contains("Step three."), "the copy kept");
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn the_app_lists_groups_and_files_in_a_fixed_order_and_keeps_it() {
    let (port, _got) = serve(|got| {
        if got.is("GET", "/repos/someone/notes/git/trees/main?recursive=1") {
            ("200 OK", TREE.as_bytes().to_vec())
        } else if got.is("GET", "/repos/someone/notes/contents/docs/plan.md?ref=main") {
            ("200 OK", PLAN.as_bytes().to_vec())
        } else if got.is("GET", "/repos/someone/notes/contents/readme.txt?ref=main") {
            ("200 OK", b"Hello".to_vec())
        } else {
            ("404 Not Found", br#"{"message":"Not Found"}"#.to_vec())
        }
    });
    let cache = cache("order");
    let mut h = harness(port, &cache, true);
    // readme.txt opened first, then plan.md: listed by name all the same.
    until(&mut h, "the list", |h| h.query_by_label("readme.txt").is_some());
    h.get_by_label("readme.txt").click();
    until(&mut h, "readme open", |h| h.state().session.active().is_some_and(|d| d.display_title() == "readme.txt"));
    h.run_steps(2);
    h.get_by_label("Repository files").click();
    h.run_steps(3);
    open_plan(&mut h);
    let listed = |h: &H| monun_ui_egui::groups::open_files_listed(h.state()).into_iter().map(|f| f.title).collect::<Vec<_>>();
    assert_eq!(listed(&h), ["plan.md", "readme.txt"]);
    // The Sort menu offers no order of one's own (a finger scrolling would drag a row), and says
    // nothing of dragging.
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Group panel").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sort Groups and Files").click();
    h.run_steps(2);
    assert_eq!(h.query_all_by_label("By name").count(), 2, "groups and files by name");
    assert!(h.query_by_label("Your own order").is_none());
    assert!(h.query_by_label_contains("drag a group").is_none());
    h.get_by_label("Most recently used first").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.group_order, monun_ui_egui::groups::GroupOrder::Recent);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sort Groups and Files").click();
    h.run_steps(2);
    h.get_by_label("By type").click();
    h.run_steps(3);
    assert_eq!(listed(&h), ["plan.md", "readme.txt"], ".md before .txt");
    // Kept in the app's storage for the next start.
    drop(h);
    let mut again = harness(port, &cache, true);
    again.run_steps(2);
    assert_eq!(again.state().ui.group_order, monun_ui_egui::groups::GroupOrder::Recent);
    assert_eq!(again.state().ui.file_order, monun_ui_egui::groups::FileOrder::Kind);
    assert_eq!(listed(&again), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_copy_whose_upload_failed_is_sent_again_as_the_app_comes_back_not_replaced() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let plan = Arc::new(Mutex::new(PLAN.as_bytes().to_vec()));
    let down = Arc::new(AtomicBool::new(true));
    let (on_github, no_network) = (plan.clone(), down.clone());
    // GitHub names the file by its blob: a copy saved here differs from it until it goes up.
    let (port, got) = serve(move |got| {
        let now = on_github.lock().unwrap().clone();
        if got.is("GET", "/repos/someone/notes/git/trees/main?recursive=1") {
            ("200 OK", tree_of(&now))
        } else if got.is("GET", "/repos/someone/notes/contents/docs/plan.md?ref=main") {
            ("200 OK", now)
        } else if got.is("PUT", "/repos/someone/notes/contents/docs/plan.md ") {
            if no_network.load(SeqCst) {
                ("503 Service Unavailable", br#"{"message":"Unavailable"}"#.to_vec())
            } else {
                *on_github.lock().unwrap() = uploaded(got);
                ("200 OK", written(got))
            }
        } else {
            ("404 Not Found", br#"{"message":"Not Found"}"#.to_vec())
        }
    });
    let cache = cache("unsent");
    let mut h = harness(port, &cache, true);
    open_plan(&mut h);
    let ours = "# Plan\n\nStep two, saved on the train.\n";
    h.state_mut().run("doc.setText", json!({"text": ours})).unwrap();
    h.run_steps(2);
    h.state_mut().run("file.save", json!({})).unwrap();
    until(&mut h, "the failure", |h| h.query_by_label_contains("503").is_some());
    press(&mut h, "OK");
    let _ = requests(&got);
    // Back after a while, the network back too: sent again, never replaced by GitHub's version.
    down.store(false, SeqCst);
    h.state_mut().github.as_mut().unwrap().away = 1;
    std::thread::sleep(Duration::from_millis(1100));
    until(&mut h, "sent again", |h| h.state().toast.as_ref().is_some_and(|(t, _)| t == "Uploaded plan.md to GitHub."));
    let asked = requests(&got);
    assert!(asked.iter().any(|g| g.line.starts_with("GET /repos/someone/notes/git/trees")), "GitHub read again");
    assert!(!asked.iter().any(|g| g.line.starts_with("GET /repos/someone/notes/contents/docs/plan.md")), "not downloaded over it");
    assert_eq!(asked.iter().filter(|g| g.line.starts_with("PUT")).count(), 1);
    assert_eq!(std::fs::read_to_string(plan_copy(&cache)).unwrap(), ours);
    assert_eq!(plan.lock().unwrap().as_slice(), ours.as_bytes(), "on GitHub now");
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn typing_saved_from_the_editor_is_uploaded() {
    let cache = cache("typed");
    let (port, got) = notes(Arc::new(Mutex::new(PLAN.as_bytes().to_vec())), |got| ("200 OK", written(got)));
    let mut h = harness(port, &cache, true);
    open_plan(&mut h);
    let _ = requests(&got);
    // Typing stays in the editor's draft and is saved as it goes to the workbook: the document
    // never shows changes not saved.
    let typed = "# Plan\n\nStep two, typed.\n";
    h.state_mut().doc_view.draft.as_mut().expect("the editor's draft").text = typed.to_string();
    h.state_mut().run("file.save", json!({})).unwrap();
    until(&mut h, "the upload", |h| h.state().toast.as_ref().is_some_and(|(t, _)| t == "Uploaded plan.md to GitHub."));
    let sent: Vec<Got> = requests(&got).into_iter().filter(|g| g.line.starts_with("PUT")).collect();
    assert_eq!(sent.len(), 1, "one commit");
    assert_eq!(uploaded(&sent[0]), typed.as_bytes());
    let _ = std::fs::remove_dir_all(&cache);
}
