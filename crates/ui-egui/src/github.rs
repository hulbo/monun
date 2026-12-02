//! A GitHub repository's files to read (the Android app's, `SheetApp::github`): its folders listed
//! in the start page's place, a file tapped copied to the device and opened read-only
//! ([`monun_engine::DocState::read_only`]). Nothing is ever sent back: the token needs no more
//! than Contents: read on the one repository.
//!
//! A repository that is a working root folder of 모눈's on a PC keeps its projects in `.monun`
//! ([`crate::projects`]): they are fetched with the listing into the folder standing for the
//! repository's top ([`copy_root`]), which becomes the working root, so the group panel shows
//! their groups. They are only read here ([`repo_project`]): a group's files open one by one as
//! they are tapped, and one the repository doesn't have (a file on a PC's disk) is listed dimmed
//! and can't be picked, with no message and nothing taken out of the group.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{RichText, Sense, Stroke, Ui, pos2, vec2};
use monun_engine::docs::TextKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};
use crate::widgets::icon_button;

/// GitHub's REST API.
pub const API: &str = "https://api.github.com";

/// The largest file opened: what GitHub's contents API serves.
const FILE_MAX: u64 = 100 * 1024 * 1024;

/// The largest listing read (a repository of some 100,000 files).
const TREE_MAX: u64 = 50 * 1024 * 1024;

/// The longest a listing or a file may take (read only where the `github` feature fetches).
#[cfg(feature = "github")]
const TIMEOUT: Duration = Duration::from_secs(90);

/// How many files a search lists.
const FOUND_MAX: usize = 200;

/// The repository read and the token it is read with, kept on the device (by the app's shell).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub owner: String,
    pub repo: String,
    /// The branch (or tag) read; `main` when empty.
    pub branch: String,
    pub token: String,
    /// Another API than github.com's: a GitHub Enterprise Server's (`https://host/api/v3`), or a
    /// server on a PC to try the app with. Set in the settings' file only.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub api: String,
}

impl Settings {
    /// The branch read.
    pub fn branch(&self) -> &str {
        match self.branch.trim() {
            "" => "main",
            b => b,
        }
    }

    /// Whether it names a repository.
    pub fn ready(&self) -> bool {
        !self.owner.trim().is_empty() && !self.repo.trim().is_empty()
    }
}

/// A file or folder of the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// From the repository's top, `/` between folders.
    pub path: String,
    pub dir: bool,
    pub size: u64,
}

impl Entry {
    /// Its name, without the folders it is in.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Why something couldn't be read: a sentence the page translates, `{detail}` in it replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fail {
    pub sentence: &'static str,
    pub detail: String,
}

impl Fail {
    fn new(sentence: &'static str, detail: impl Into<String>) -> Fail {
        Fail { sentence, detail: detail.into() }
    }

    /// As the page shows it, in `lang`.
    pub fn text(&self, lang: crate::i18n::Language) -> String {
        lang.tr(self.sentence).replace("{detail}", &self.detail)
    }
}

/// What a thread brings back.
type Slot<T> = Arc<Mutex<Option<Result<T, Fail>>>>;

/// A file fetched: its path in the repository and its contents.
type Fetched = (String, Vec<u8>);

/// What is being fetched: the listing, or one file (its path).
enum Job {
    Tree(Slot<(Vec<Entry>, bool)>),
    File(String, Slot<Vec<u8>>),
}

/// The browser: where it reads from, what it has listed, what it is fetching.
pub struct State {
    pub settings: Settings,
    /// Where opened files are copied to (the app's own storage).
    pub cache: PathBuf,
    /// GitHub's API, or a test's server.
    pub api: String,
    /// It shows over the open files (it shows anyway while none is open).
    pub browsing: bool,
    /// The settings changed: the shell keeps them, then clears this.
    pub changed: bool,
    /// The settings' form shows, with what is typed in it.
    editing: bool,
    draft: Settings,
    /// The listing, and whether GitHub cut it short.
    tree: Option<Vec<Entry>>,
    truncated: bool,
    /// The folder shown (`""`: the top), and what is typed to find a file by its name.
    folder: String,
    find: String,
    job: Option<Job>,
    /// The repository's projects being fetched: their paths and contents.
    projects_job: Option<Slot<Vec<Fetched>>>,
    /// The repository's projects were taken in once this run: one goes in use by itself only the
    /// first time ([`take_projects`]).
    projects_seen: bool,
    error: Option<Fail>,
}

impl State {
    /// The browser of the repository `settings` name, its copies in `cache`.
    pub fn new(settings: Settings, cache: PathBuf) -> State {
        let api = match settings.api.trim() {
            "" => API.to_string(),
            other => other.to_string(),
        };
        State {
            editing: !settings.ready(),
            draft: settings.clone(),
            settings,
            cache,
            api,
            browsing: false,
            changed: false,
            tree: None,
            truncated: false,
            folder: String::new(),
            find: String::new(),
            job: None,
            projects_job: None,
            projects_seen: false,
            error: None,
        }
    }

    /// Whether a listing or a file is on its way.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Reads the repository's list of files again, on a thread.
    fn list(&mut self, ctx: &egui::Context) {
        let slot: Slot<(Vec<Entry>, bool)> = Arc::default();
        let (url, token) = (tree_url(&self.api, &self.settings), self.settings.token.clone());
        let fetch = move || get(&url, &token, "application/vnd.github+json", TREE_MAX).and_then(|body| parse_tree(&body));
        self.error = spawn(slot.clone(), ctx.clone(), fetch).err();
        if self.error.is_none() {
            self.job = Some(Job::Tree(slot));
        }
    }

    /// Fetches the file `path`, on a thread.
    fn fetch(&mut self, path: &str, ctx: &egui::Context) {
        let slot: Slot<Vec<u8>> = Arc::default();
        let (url, token) = (file_url(&self.api, &self.settings, path), self.settings.token.clone());
        let fetch = move || get(&url, &token, "application/vnd.github.raw+json", FILE_MAX);
        self.error = spawn(slot.clone(), ctx.clone(), fetch).err();
        if self.error.is_none() {
            self.job = Some(Job::File(path.to_string(), slot));
        }
    }

    /// Fetches the repository's projects (their `paths`), on a thread.
    fn fetch_projects(&mut self, paths: Vec<String>, ctx: &egui::Context) {
        let slot: Slot<Vec<Fetched>> = Arc::default();
        let (api, settings) = (self.api.clone(), self.settings.clone());
        let fetch = move || {
            paths
                .into_iter()
                .map(|p| get(&file_url(&api, &settings, &p), &settings.token, "application/vnd.github.raw+json", FILE_MAX).map(|body| (p, body)))
                .collect::<Result<Vec<_>, Fail>>()
        };
        match spawn(slot.clone(), ctx.clone(), fetch) {
            Ok(()) => self.projects_job = Some(slot),
            Err(e) => self.error = Some(e),
        }
    }
}

/// Runs `fetch` on a thread of its own, its result put in `slot`, then repaints.
fn spawn<T: Send + 'static>(slot: Slot<T>, ctx: egui::Context, fetch: impl FnOnce() -> Result<T, Fail> + Send + 'static) -> Result<(), Fail> {
    std::thread::Builder::new()
        .name("monun-github".into())
        .spawn(move || {
            let result = fetch();
            if let Ok(mut s) = slot.lock() {
                *s = Some(result);
            }
            ctx.request_repaint();
        })
        .map(|_| ())
        .map_err(|e| Fail::new("No answer from GitHub ({detail}).", e.to_string()))
}

/// What a finished thread left in `slot`, if it has.
fn taken<T>(slot: &Slot<T>) -> Option<Result<T, Fail>> {
    slot.lock().ok().and_then(|mut s| s.take())
}

/// Percent-encodes `s` for a path segment or a query value: all but unreserved characters.
fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The repository's whole list of files (`git/trees` of the branch, recursive).
pub fn tree_url(api: &str, s: &Settings) -> String {
    format!("{}/repos/{}/{}/git/trees/{}?recursive=1", api.trim_end_matches('/'), enc(s.owner.trim()), enc(s.repo.trim()), enc(s.branch()))
}

/// One file's content, as it is (`contents`, read raw).
pub fn file_url(api: &str, s: &Settings, path: &str) -> String {
    let path: Vec<String> = path.split('/').map(enc).collect();
    format!("{}/repos/{}/{}/contents/{}?ref={}", api.trim_end_matches('/'), enc(s.owner.trim()), enc(s.repo.trim()), path.join("/"), enc(s.branch()))
}

/// The files and folders of a `git/trees` answer, and whether GitHub cut it short.
pub fn parse_tree(body: &[u8]) -> Result<(Vec<Entry>, bool), Fail> {
    let j: Json = serde_json::from_slice(body).map_err(|e| Fail::new("GitHub's list couldn't be read ({detail}).", e.to_string()))?;
    let items = j.get("tree").and_then(Json::as_array).ok_or_else(|| Fail::new("GitHub's list couldn't be read ({detail}).", "no tree"))?;
    let entries = items
        .iter()
        .filter_map(|t| {
            let path = t.get("path")?.as_str()?.to_string();
            let dir = match t.get("type")?.as_str()? {
                "tree" => true,
                "blob" => false,
                // A submodule is another repository.
                _ => return None,
            };
            Some(Entry { path, dir, size: t.get("size").and_then(Json::as_u64).unwrap_or(0) })
        })
        .collect();
    Ok((entries, j.get("truncated").and_then(Json::as_bool).unwrap_or(false)))
}

/// What is right in `folder` (`""`: the top): folders first, then files, each by name.
pub fn listing<'a>(tree: &'a [Entry], folder: &str) -> Vec<&'a Entry> {
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    let mut v: Vec<&Entry> =
        tree.iter().filter(|e| e.path.strip_prefix(prefix.as_str()).is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))).collect();
    v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| crate::groups::natural_cmp(a.name(), b.name())));
    v
}

/// The files whose path holds `find` (regardless of case), by path; at most [`FOUND_MAX`].
pub fn found<'a>(tree: &'a [Entry], find: &str) -> Vec<&'a Entry> {
    let find = find.trim().to_lowercase();
    let mut v: Vec<&Entry> = tree.iter().filter(|e| !e.dir && e.path.to_lowercase().contains(&find)).collect();
    v.sort_by(|a, b| crate::groups::natural_cmp(&a.path, &b.path));
    v.truncate(FOUND_MAX);
    v
}

/// The folder under `cache` standing for the top of the repository `s` names (its branch's): its
/// files' copies go in it at their places ([`copy_path`]), and its projects in its `.monun`, so it
/// is the working root a project's files are found under ([`crate::projects::resolve`]).
pub fn copy_root(cache: &Path, s: &Settings) -> PathBuf {
    let flat = |p: &str| p.trim().replace(['/', '\\', ':'], "_");
    cache.join(flat(&s.owner)).join(flat(&s.repo)).join(flat(s.branch()))
}

/// Where the copy of `path` goes under `cache`: a folder of its repository and branch, then the
/// path's own folders. `None` for a name a device's files can't take.
pub fn copy_path(cache: &Path, s: &Settings, path: &str) -> Option<PathBuf> {
    let safe = |p: &str| !p.is_empty() && p != "." && p != ".." && !p.contains(['\\', ':', '\0']);
    let mut out = copy_root(cache, s);
    for seg in path.split('/') {
        if !safe(seg) {
            return None;
        }
        out.push(seg);
    }
    Some(out)
}

/// GETs `url` with `token` (when there is one), what GitHub answers within `limit` bytes.
#[cfg(feature = "github")]
fn get(url: &str, token: &str, accept: &str, limit: u64) -> Result<Vec<u8>, Fail> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // Android has no certificate store rustls reads without Java: the ones built in (Mozilla's).
    let roots = if cfg!(target_os = "android") { RootCerts::WebPki } else { RootCerts::PlatformVerifier };
    let tls = TlsConfig::builder().provider(TlsProvider::Rustls).root_certs(roots).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("Monun/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut req = agent.get(url).header("Accept", accept).header("X-GitHub-Api-Version", "2022-11-28");
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    let mut answer = req.call().map_err(|e| Fail::new("No answer from GitHub ({detail}).", e.to_string()))?;
    let status = answer.status().as_u16();
    let body = match answer.body_mut().with_config().limit(limit).read_to_vec() {
        Ok(b) => b,
        Err(ureq::Error::BodyExceedsLimit(_)) => return Err(Fail::new("The file is larger than 100 MB.", "")),
        Err(e) => return Err(Fail::new("No answer from GitHub ({detail}).", e.to_string())),
    };
    match status {
        200..=299 => Ok(body),
        401 => Err(Fail::new("GitHub refused the token: check it and when it expires.", "")),
        404 => Err(Fail::new("Not found: check the owner, repository and branch, and that the token may read the repository.", "")),
        _ => {
            let said = serde_json::from_slice::<Json>(&body).ok().and_then(|j| j.get("message").and_then(Json::as_str).map(str::to_string));
            Err(Fail::new("GitHub answered {detail}.", format!("{status} {}", said.unwrap_or_default()).trim_end().to_string()))
        }
    }
}

/// Without the `github` feature nothing is read.
#[cfg(not(feature = "github"))]
fn get(_url: &str, _token: &str, _accept: &str, _limit: u64) -> Result<Vec<u8>, Fail> {
    Err(Fail::new("This build reads no repository.", ""))
}

/// The repository's projects in `tree`: the files right in its `.monun` folder named `*.json`, as
/// 모눈 on a PC keeps a working root's projects ([`crate::projects::list`]).
fn project_files(tree: &[Entry]) -> Vec<String> {
    let prefix = format!("{}/", crate::projects::FOLDER);
    tree.iter()
        .filter(|e| {
            !e.dir
                && e.path.strip_prefix(prefix.as_str()).is_some_and(|name| {
                    // As a PC writes them (`<name>.json`), so a project is read by its name here too.
                    !name.contains('/') && name.len() > ".json".len() && name.ends_with(".json")
                })
        })
        .map(|e| e.path.clone())
        .collect()
}

/// What a finished job brings.
enum Done {
    Tree(Result<(Vec<Entry>, bool), Fail>),
    File(String, Result<Vec<u8>, Fail>),
}

/// Takes what a finished job brought: the listing kept (and the repository's projects fetched with
/// it), a file opened, the projects taken in.
fn poll(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(st) = app.github.as_mut() else { return };
    if let Some(done) = st.projects_job.as_ref().and_then(taken) {
        st.projects_job = None;
        match done {
            Ok(files) => take_projects(app, &files),
            Err(e) => st.error = Some(e),
        }
    }
    let Some(st) = app.github.as_mut() else { return };
    let done = match &st.job {
        Some(Job::Tree(s)) => taken(s).map(Done::Tree),
        Some(Job::File(path, s)) => taken(s).map(|r| Done::File(path.clone(), r)),
        None => None,
    };
    let Some(done) = done else {
        if st.job.is_some() || st.projects_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        return;
    };
    st.job = None;
    match done {
        Done::Tree(Ok((tree, cut))) => {
            // The folder shown stays, if it still is one.
            if !st.folder.is_empty() && !tree.iter().any(|e| e.dir && e.path == st.folder) {
                st.folder.clear();
            }
            let projects = project_files(&tree);
            st.tree = Some(tree);
            st.truncated = cut;
            if projects.is_empty() {
                take_projects(app, &[]);
            } else {
                st.fetch_projects(projects, ctx);
            }
        }
        Done::Tree(Err(e)) | Done::File(_, Err(e)) => st.error = Some(e),
        Done::File(path, Ok(bytes)) => open_copy(app, &path, &bytes),
    }
}

/// Takes in the repository's projects (`files`: their paths and contents). They are kept in the
/// `.monun` folder of the folder standing for the repository's top ([`copy_root`]), those it no
/// longer has gone, and that folder becomes the working root. The project in use is read again
/// (one the repository no longer has gives way to its first project, or This PC's groups); the
/// first time, with no file open, the repository's first project goes in use, so its groups show.
fn take_projects(app: &mut SheetApp, files: &[(String, Vec<u8>)]) {
    let Some(st) = app.github.as_mut() else { return };
    let first_time = !std::mem::replace(&mut st.projects_seen, true);
    let root = copy_root(&st.cache, &st.settings);
    let dir = root.join(crate::projects::FOLDER);
    let names: Vec<&str> = files.iter().filter_map(|(p, _)| p.rsplit('/').next()).collect();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".json") && !names.contains(&name.as_str()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    for (name, (_, bytes)) in names.iter().zip(files) {
        if let Err(e) = crate::projects::write_whole(&dir.join(name), &String::from_utf8_lossy(bytes)) {
            st.error = Some(Fail::new("The copy couldn't be written ({detail}).", e));
            return;
        }
    }
    let root = root.to_string_lossy().into_owned();
    let projects = crate::projects::list(&root);
    let same_root = app.project_loaded.as_ref().is_some_and(|l| l.root == root);
    app.ui.root = Some(root);
    match app.ui.project.clone() {
        Some(p) if same_root && projects.contains(&p) => crate::projects::at_start(app),
        Some(_) => crate::groups::switch(app, crate::groups::Target::Project(projects.first().cloned())),
        None if first_time && app.session.documents().is_empty() => {
            if let Some(first) = projects.first() {
                crate::groups::switch(app, crate::groups::Target::Project(Some(first.clone())));
            }
        }
        None => {}
    }
}

/// Whether the groups in use are a repository's project's ([`take_projects`]): read here, never
/// changed.
pub(crate) fn repo_project(app: &SheetApp) -> bool {
    app.github.is_some() && app.ui.project.is_some()
}

/// The repository's path of the file `path` as a project of it names it (its copy's place under
/// [`copy_root`]), when the repository has that file (when GitHub listed only part of it, any file
/// under its top might be there).
fn repo_path(app: &SheetApp, path: &str) -> Option<String> {
    let st = app.github.as_ref()?;
    let rel = Path::new(path).strip_prefix(copy_root(&st.cache, &st.settings)).ok()?;
    let parts = rel.components().map(|c| if let Component::Normal(s) = c { s.to_str() } else { None }).collect::<Option<Vec<&str>>>()?;
    let rel = parts.join("/");
    let tree = st.tree.as_ref()?;
    let there = tree.iter().any(|e| !e.dir && e.path == rel) || (st.truncated && !rel.is_empty());
    there.then_some(rel)
}

/// Whether the file `path` of a repository's project can be opened here: a file of the repository.
/// One on a PC's disk, or one the repository doesn't have, can't.
pub(crate) fn available(app: &SheetApp, path: &str) -> bool {
    repo_path(app, path).is_some()
}

/// Opens the file `path` of a repository's project (its row tapped in the group panel): fetched,
/// then opened as a copy to read. One the repository doesn't have does nothing.
pub(crate) fn open_listed(app: &mut SheetApp, path: &str, ctx: &egui::Context) {
    let Some(rel) = repo_path(app, path) else { return };
    let lang = app.ui.language;
    if let Some(st) = app.github.as_mut() {
        st.fetch(&rel, ctx);
    }
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    app.toast = Some((lang.tr("Opening {name}…").replace("{name}", name), crate::now_ms()));
}

/// Each frame: what the threads brought is taken in (a file asked for from the group panel comes
/// while the page isn't shown), and every copy open is read-only however it was opened (a group's
/// files opened again with it).
pub(crate) fn tick(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(cache) = app.github.as_ref().map(|st| st.cache.clone()) else { return };
    poll(app, ctx);
    let copies: Vec<u64> = app
        .session
        .documents()
        .iter()
        .filter(|d| !d.read_only && d.path.as_deref().is_some_and(|p| Path::new(p).starts_with(&cache)))
        .map(|d| d.uid)
        .collect();
    for uid in copies {
        if let Some(d) = app.session.document_mut(uid) {
            d.read_only = true;
        }
    }
}

/// Copies the file `path` (its `bytes`) to the device and opens the copy read-only, in place of
/// an older copy of it open.
fn open_copy(app: &mut SheetApp, path: &str, bytes: &[u8]) {
    let Some(st) = app.github.as_mut() else { return };
    let Some(copy) = copy_path(&st.cache, &st.settings, path) else {
        st.error = Some(Fail::new("This file's name can't be kept on the device.", ""));
        return;
    };
    let written = copy.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&copy, bytes));
    if let Err(e) = written {
        st.error = Some(Fail::new("The copy couldn't be written ({detail}).", e.to_string()));
        return;
    }
    let copy = copy.to_string_lossy().into_owned();
    let older: Vec<u64> = app.session.documents().iter().filter(|d| d.path.as_deref() == Some(copy.as_str())).map(|d| d.uid).collect();
    let windows: Vec<u64> = app.session.windows().iter().filter(|w| older.contains(&w.doc_uid)).map(|w| w.id).collect();
    for w in windows {
        let _ = app.run("window.close", json!({"window": w, "force": true}));
    }
    app.open_path(&copy);
    if let Some(d) = app.session.active_mut().filter(|d| d.path.as_deref() == Some(copy.as_str())) {
        d.read_only = true;
    }
    if let Some(st) = app.github.as_mut() {
        st.browsing = false;
    }
}

/// Back, pressed while the files are listed over the open files: the list closes, as a phone's
/// back closes what was opened over the page. Whether it did.
pub(crate) fn back_to_files(app: &mut SheetApp) -> bool {
    let files_open = app.session.active().is_some();
    match app.github.as_mut() {
        Some(st) if st.browsing && files_open => {
            st.browsing = false;
            true
        }
        _ => false,
    }
}

/// The icon of a file called `name`: a workbook's (CSV too), or its kind of document's.
fn file_icon(name: &str) -> Icon {
    use monun_engine::io::FileKind;
    match FileKind::from_path(name) {
        Some(FileKind::Xlsx | FileKind::Xls | FileKind::Xlsb | FileKind::Ods | FileKind::Csv | FileKind::Tsv) => crate::file_tabs::file_icon(None),
        _ => crate::file_tabs::file_icon(Some(TextKind::of_name(name))),
    }
}

/// A size as a person reads it.
fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// What a tap on the page asked for, done once it is drawn.
enum Act {
    Open(String),
    Folder(String),
    List,
}

/// The browser, in the start page's place: the settings while there are none (or asked for),
/// else the folder's files, a file opened by a tap.
pub fn page(app: &mut SheetApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    poll(app, &ctx);
    let lang = app.ui.language;
    let t = Tokens::get(&ctx);
    let files_open = app.session.active().is_some();
    let Some(st) = app.github.as_mut() else { return };
    // The first look at a repository named.
    if st.tree.is_none() && st.job.is_none() && st.error.is_none() && st.settings.ready() && !st.editing {
        st.list(&ctx);
    }
    let mut act: Option<Act> = None;
    egui::ScrollArea::vertical().id_salt("monun.github").show(ui, |ui| {
        let width = (ui.available_width() - 32.0).max(200.0);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(width);
                header(ui, st, &t, files_open, &mut act);
                ui.add_space(10.0);
                if st.editing {
                    form(ui, st, (lang, &t), &mut act);
                } else {
                    files(ui, st, (lang, &t), width, &mut act);
                }
            });
        });
        ui.add_space(24.0);
    });
    match act {
        Some(Act::Open(path)) => st.fetch(&path, &ctx),
        Some(Act::Folder(folder)) => {
            st.folder = folder;
            st.find.clear();
        }
        Some(Act::List) => st.list(&ctx),
        None => {}
    }
}

/// The page's top: its title, the repository read, Read Again, the settings, and (while files
/// are open) the way back to them.
fn header(ui: &mut Ui, st: &mut State, t: &Tokens, files_open: bool, act: &mut Option<Act>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("GitHub").font(theme::ui_bold(22.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if files_open && icon_button(ui, Icon::Close, t.text_dim, "Back to the files", vec2(36.0, 36.0)).clicked() {
                st.browsing = false;
            }
            if icon_button(ui, Icon::Settings, t.text_dim, "Repository and token", vec2(36.0, 36.0)).clicked() {
                st.editing = !st.editing;
                st.draft = st.settings.clone();
            }
            if st.settings.ready() && !st.editing && icon_button(ui, Icon::Reload, t.text_dim, "Read the list again", vec2(36.0, 36.0)).clicked() {
                *act = Some(Act::List);
            }
        });
    });
    if st.settings.ready() {
        let named = format!("{}/{} · {}", st.settings.owner.trim(), st.settings.repo.trim(), st.settings.branch());
        ui.label(RichText::new(named).font(theme::ui_font(13.0)).color(t.text_dim));
    }
}

/// The settings' form: the repository, its branch and the token.
fn form(ui: &mut Ui, st: &mut State, (lang, t): (crate::i18n::Language, &Tokens), act: &mut Option<Act>) {
    let field = |ui: &mut Ui, label: &str, text: &mut String, hint: &str, secret: bool| {
        ui.label(RichText::new(label).font(theme::ui_font(13.0)).color(t.text_dim));
        let edit = egui::TextEdit::singleline(text).hint_text(hint).password(secret).desired_width(f32::INFINITY).font(theme::ui_font(15.0));
        ui.add(edit).accessible_name(label);
        ui.add_space(8.0);
    };
    field(ui, lang.tr("Owner"), &mut st.draft.owner, lang.tr("user or organization"), false);
    field(ui, lang.tr("Repository"), &mut st.draft.repo, "", false);
    field(ui, lang.tr("Branch"), &mut st.draft.branch, "main", false);
    field(ui, lang.tr("Token"), &mut st.draft.token, "github_pat_…", true);
    let note = lang.tr(
        "A fine-grained token that may only read this repository's contents (Contents: Read-only). It is kept on this device; nothing is ever written to the repository.",
    );
    ui.label(RichText::new(note).font(theme::ui_font(12.5)).color(t.text_dim));
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let connect =
            ui.add_enabled(st.draft.ready(), egui::Button::new(RichText::new(lang.tr("Connect")).color(t.on_accent).strong()).fill(t.accent));
        if connect.clicked() {
            let moved = st.draft.owner.trim() != st.settings.owner.trim()
                || st.draft.repo.trim() != st.settings.repo.trim()
                || st.draft.branch() != st.settings.branch();
            st.settings = st.draft.clone();
            st.changed = true;
            st.editing = false;
            st.error = None;
            if moved {
                st.tree = None;
                st.folder.clear();
                st.find.clear();
            }
            *act = Some(Act::List);
        }
        if st.settings.ready() && ui.button(lang.tr("Cancel")).clicked() {
            st.editing = false;
            st.draft = st.settings.clone();
        }
    });
}

/// The folder's files (or, with something typed to find, the files whose path holds it), the way
/// up, and what is going on.
fn files(ui: &mut Ui, st: &mut State, (lang, t): (crate::i18n::Language, &Tokens), width: f32, act: &mut Option<Act>) {
    let find =
        egui::TextEdit::singleline(&mut st.find).hint_text(lang.tr("Find a file by name")).desired_width(f32::INFINITY).font(theme::ui_font(15.0));
    ui.add(find).accessible_name(lang.tr("Find a file by name"));
    ui.add_space(8.0);
    if let Some(Job::File(path, _)) = &st.job {
        let name = path.rsplit('/').next().unwrap_or(path);
        busy(ui, &lang.tr("Opening {name}…").replace("{name}", name), t);
    } else if matches!(st.job, Some(Job::Tree(_))) {
        busy(ui, lang.tr("Reading the list of files…"), t);
    } else if st.projects_job.is_some() {
        busy(ui, lang.tr("Reading the projects…"), t);
    }
    if let Some(e) = &st.error {
        ui.label(RichText::new(e.text(lang)).font(theme::ui_font(13.0)).color(t.danger));
        ui.add_space(6.0);
    }
    let Some(tree) = &st.tree else { return };
    let finding = !st.find.trim().is_empty();
    if !finding {
        crumbs(ui, &st.settings.repo, &st.folder, t, act);
    }
    let rows = if finding { found(tree, &st.find) } else { listing(tree, &st.folder) };
    if !finding && !st.folder.is_empty() {
        let up = st.folder.rsplit_once('/').map_or(String::new(), |(up, _)| up.to_string());
        if row(ui, (Icon::Back, "..", ""), width, t).clicked() {
            *act = Some(Act::Folder(up));
        }
    }
    for e in &rows {
        let (icon, aside) = if e.dir { (Icon::Folder, String::new()) } else { (file_icon(e.name()), size_text(e.size)) };
        let name = if finding { e.path.as_str() } else { e.name() };
        if row(ui, (icon, name, &aside), width, t).clicked() {
            *act = Some(if e.dir { Act::Folder(e.path.clone()) } else { Act::Open(e.path.clone()) });
        }
    }
    if rows.is_empty() {
        let none = if finding { lang.tr("No file's name holds that.") } else { lang.tr("This folder is empty.") };
        ui.label(RichText::new(none).font(theme::ui_font(13.0)).color(t.text_dim));
    }
    if st.truncated {
        ui.add_space(6.0);
        let cut = lang.tr("GitHub listed only part of this repository: it holds too many files.");
        ui.label(RichText::new(cut).font(theme::ui_font(12.5)).color(t.warning));
    }
}

/// A spinner and what it waits for.
fn busy(ui: &mut Ui, text: &str, t: &Tokens) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(RichText::new(text).font(theme::ui_font(13.0)).color(t.text_dim));
    });
    ui.add_space(6.0);
}

/// Where the folder shown is: the repository, then each folder on the way, each a way back to it.
fn crumbs(ui: &mut Ui, repo: &str, folder: &str, t: &Tokens, act: &mut Option<Act>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut link = |ui: &mut Ui, text: &str, to: String, last: bool| {
            let rich = RichText::new(text).font(theme::ui_font(14.0)).color(if last { t.text } else { t.accent_text });
            if ui.add(egui::Label::new(rich).sense(Sense::click())).clicked() && !last {
                *act = Some(Act::Folder(to));
            }
        };
        link(ui, repo.trim(), String::new(), folder.is_empty());
        let mut so_far = String::new();
        let parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
        for (i, part) in parts.iter().enumerate() {
            ui.label(RichText::new("/").font(theme::ui_font(14.0)).color(t.text_dim));
            if !so_far.is_empty() {
                so_far.push('/');
            }
            so_far.push_str(part);
            link(ui, part, so_far.clone(), i + 1 == parts.len());
        }
    });
    ui.add_space(4.0);
}

/// A file or folder of the list: its icon, its name, and its size at the right; tall enough for a
/// finger.
fn row(ui: &mut Ui, (icon, name, aside): (Icon, &str, &str), width: f32, t: &Tokens) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 6.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, t.hover);
    }
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, t.ribbon_border.gamma_multiply(0.5)));
    let i = egui::Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(20.0, 20.0));
    icons::paint(ui.painter(), i, icon, t.accent);
    let font = theme::ui_font(14.5);
    let aside_w = if aside.is_empty() {
        0.0
    } else {
        let g = ui.painter().layout_no_wrap(aside.to_string(), theme::ui_font(12.0), t.text_dim);
        let w = g.size().x;
        ui.painter().galley(pos2(r.right() - 8.0 - w, r.center().y - g.size().y / 2.0), g, t.text_dim);
        w + 16.0
    };
    let room = (r.width() - 44.0 - aside_w).max(40.0);
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), font, t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(i.right() + 12.0, r.center().y - g.size().y / 2.0), g, t.text);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings { owner: "someone".into(), repo: "notes".into(), token: "t".into(), ..Settings::default() }
    }

    #[test]
    fn the_api_is_asked_by_paths_encoded() {
        let s = settings();
        assert_eq!(tree_url("https://api.github.com/", &s), "https://api.github.com/repos/someone/notes/git/trees/main?recursive=1");
        assert_eq!(
            file_url("https://api.github.com", &s, "회의/1월 메모.md"),
            "https://api.github.com/repos/someone/notes/contents/%ED%9A%8C%EC%9D%98/1%EC%9B%94%20%EB%A9%94%EB%AA%A8.md?ref=main"
        );
    }

    #[test]
    fn a_tree_lists_folders_first_then_files_by_name() {
        let body = br#"{"sha":"x","truncated":false,"tree":[
            {"path":"b.md","type":"blob","size":10},
            {"path":"docs","type":"tree"},
            {"path":"docs/a10.xlsx","type":"blob","size":2048},
            {"path":"docs/a9.xlsx","type":"blob","size":1},
            {"path":"lib","type":"commit"},
            {"path":"a.sql","type":"blob","size":3}]}"#;
        let (tree, cut) = parse_tree(body).unwrap_or_default();
        assert!(!cut);
        assert_eq!(tree.len(), 5, "a submodule isn't listed");
        let top: Vec<&str> = listing(&tree, "").iter().map(|e| e.name()).collect();
        assert_eq!(top, ["docs", "a.sql", "b.md"]);
        let docs: Vec<&str> = listing(&tree, "docs").iter().map(|e| e.name()).collect();
        assert_eq!(docs, ["a9.xlsx", "a10.xlsx"], "numbers by value");
        let hits: Vec<&str> = found(&tree, "A1").iter().map(|e| e.path.as_str()).collect();
        assert_eq!(hits, ["docs/a10.xlsx"]);
        assert!(parse_tree(b"not json").is_err());
    }

    #[test]
    fn a_copy_goes_under_its_repository_and_never_out_of_it() {
        let cache = Path::new("cache");
        let s = Settings { branch: "feature/x".into(), ..settings() };
        assert_eq!(copy_path(cache, &s, "docs/a.md"), Some(cache.join("someone").join("notes").join("feature_x").join("docs").join("a.md")));
        assert_eq!(copy_path(cache, &s, "../a.md"), None);
        assert_eq!(copy_path(cache, &s, "docs//a.md"), None);
        assert_eq!(copy_path(cache, &s, "c:\\a.md"), None);
    }

    #[test]
    fn a_projects_file_is_found_where_its_copy_goes() {
        let cache = Path::new("cache");
        let s = settings();
        let root = copy_root(cache, &s).to_string_lossy().into_owned();
        let resolved = crate::projects::resolve(&root, "docs/a.md");
        assert_eq!(Some(PathBuf::from(resolved)), copy_path(cache, &s, "docs/a.md"));
    }

    #[test]
    fn the_projects_are_the_json_files_right_in_the_monun_folder() {
        let e = |path: &str, dir: bool| Entry { path: path.into(), dir, size: 0 };
        let tree = [
            e(".monun", true),
            e(".monun/Plans.json", false),
            e(".monun/Other.JSON", false),
            e(".monun/memos", true),
            e(".monun/memos/memos.json", false),
            e(".monun/.json", false),
            e(".monun/notes.txt", false),
            e("docs/.monun/Deep.json", false),
        ];
        assert_eq!(project_files(&tree), [".monun/Plans.json"]);
    }

    #[test]
    fn a_file_shows_the_icon_of_its_kind() {
        assert_eq!(file_icon("a.xlsx"), Icon::Sheet);
        assert_eq!(file_icon("a.csv"), Icon::Sheet);
        assert_eq!(file_icon("README.md"), Icon::MarkdownFile);
        assert_eq!(file_icon("index.html"), Icon::WebFile);
        assert_eq!(file_icon("q.sql"), Icon::SqlFile);
    }

    #[test]
    fn sizes_read_as_a_person_reads_them() {
        assert_eq!((size_text(512), size_text(2048), size_text(3 * 1_048_576 / 2)), ("512 B".into(), "2 KB".into(), "1.5 MB".into()));
    }
}
