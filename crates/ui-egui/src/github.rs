//! A GitHub repository's files (the Android app's, `SheetApp::github`): its folders listed in the
//! start page's place, a file tapped copied to the device and opened. On a wide window (Samsung
//! DeX, a tablet: [`State::editable`]) the copy may be changed and saved, and Upload to GitHub
//! ([`ask_upload`]) sends it back as one commit of that one file: the contents API's `PUT` over
//! the blob it was downloaded as ([`Origin::sha`]), so a change made on GitHub since is never
//! overwritten. On a phone's narrow screen the copy opens read-only
//! ([`monun_engine::DocState::read_only`]). Reading needs a token with Contents: read on the one
//! repository; uploading, Contents: read and write.
//!
//! A repository that is a working root folder of 모눈's on a PC keeps its projects in `.monun`
//! ([`crate::projects`]): they are fetched with the listing into the folder standing for the
//! repository's top ([`copy_root`]), which becomes the working root, so the group panel shows
//! their groups. They are only read here ([`repo_project`]): a group's files open one by one as
//! they are tapped, and one the repository doesn't have (a file on a PC's disk) is listed dimmed
//! and can't be picked, with no message and nothing taken out of the group.
//!
//! GitHub's version is the one that counts: as the app starts, and as it comes back to the front
//! after a while, the copies on the device are brought up to date ([`refresh`]), a copy changed
//! here but not uploaded replaced too; and a copy saved is uploaded at once ([`auto_push`]), with
//! no message asked for. Only a change made on GitHub since stops it, and is said.

use std::collections::BTreeMap;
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
use crate::widgets::{DialogButton, dialog_buttons, icon_button};

/// GitHub's REST API.
pub const API: &str = "https://api.github.com";

/// The largest file opened: what GitHub's contents API serves.
const FILE_MAX: u64 = 100 * 1024 * 1024;

/// The largest listing read (a repository of some 100,000 files).
const TREE_MAX: u64 = 50 * 1024 * 1024;

/// The longest a listing or a file may take (read only where the `github` feature fetches).
#[cfg(feature = "github")]
const TIMEOUT: Duration = Duration::from_secs(90);

/// The longest an upload may take (a large file on a phone's network).
#[cfg(feature = "github")]
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// How many files a search lists.
const FOUND_MAX: usize = 200;

/// Where the copies' origins are kept, in the copies' folder.
const ORIGINS: &str = "copies.json";

/// Where the memos on copies are kept, in the copies' folder: the Android app keeps no `ui.json`.
const MEMOS: &str = "memos.json";

/// Where the order the group panel lists groups and files in is kept, in the copies' folder.
const ORDERS: &str = "orders.json";

/// How long the app is away (in the background, or not drawn) before the copies are brought up to
/// date again as it comes back (seconds).
const AWAY: u64 = 30;

/// What an upload over a change made on GitHub comes back with ([`Step::Conflict`] says it).
const CONFLICT: &str = "The file changed on GitHub.";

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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// From the repository's top, `/` between folders.
    pub path: String,
    pub dir: bool,
    pub size: u64,
    /// A file's blob name as GitHub has it now ([`blob_sha`]): set against a copy's
    /// [`Origin::sha`], it says whether the file changed on GitHub since.
    pub sha: String,
}

impl Entry {
    /// Its name, without the folders it is in.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Where a copy on the device came from: the repository's file, and the blob GitHub had when it
/// was downloaded or last uploaded (what an upload replaces).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Origin {
    pub owner: String,
    pub repo: String,
    pub branch: String,
    /// From the repository's top.
    pub path: String,
    /// Its blob's name ([`blob_sha`]).
    pub sha: String,
    /// When it was last downloaded, and last uploaded (seconds since 1970; 0: never).
    pub fetched: u64,
    pub pushed: u64,
}

impl Origin {
    fn new(place: &Settings, path: &str, sha: String) -> Origin {
        Origin {
            owner: place.owner.trim().into(),
            repo: place.repo.trim().into(),
            branch: place.branch().into(),
            path: path.into(),
            sha,
            fetched: now(),
            pushed: 0,
        }
    }

    /// Whether it is a file of the repository and branch `s` names.
    fn of(&self, s: &Settings) -> bool {
        self.owner == s.owner.trim() && self.repo == s.repo.trim() && self.branch == s.branch()
    }

    /// Its repository and branch, as settings without a token (the settings' own is sent).
    fn place(&self) -> Settings {
        Settings { owner: self.owner.clone(), repo: self.repo.clone(), branch: self.branch.clone(), ..Settings::default() }
    }

    /// Its file's name, without the folders it is in.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// The time now, in seconds since 1970 (0 where there is no clock).
fn now() -> u64 {
    (crate::now_ms() / 1000.0).max(0.0) as u64
}

/// How long ago `then` was, as a person says it (`now` the time now; both in seconds since
/// 1970); `None` for never (0).
pub fn ago(lang: crate::i18n::Language, then: u64, now: u64) -> Option<String> {
    if then == 0 {
        return None;
    }
    let secs = now.saturating_sub(then);
    Some(match secs {
        0..60 => lang.tr("just now").to_owned(),
        60..3600 => lang.tr("{n} min ago").replace("{n}", &(secs / 60).to_string()),
        3600..86_400 => lang.tr("{n} h ago").replace("{n}", &(secs / 3600).to_string()),
        _ => lang.tr("{n} d ago").replace("{n}", &(secs / 86_400).to_string()),
    })
}

/// Git's name for a file holding `bytes`, as GitHub's API gives it: the SHA-1 of its blob.
pub fn blob_sha(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", bytes.len()).as_bytes());
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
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

/// What is being fetched: the listing, or one file (its repository and path).
enum Job {
    Tree(Slot<(Vec<Entry>, bool)>),
    File(Settings, String, Slot<Vec<u8>>),
}

/// Upload to GitHub, asked for the copy in front, or made as a copy is saved ([`auto_push`]).
struct Upload {
    /// The copy's path on the device, and where it came from.
    copy: String,
    origin: Origin,
    /// The commit's message, as typed.
    message: String,
    step: Step,
    /// Made as the copy was saved: no dialog while it goes, only a toast once it is through, and
    /// the dialog if GitHub refuses it.
    quiet: bool,
}

/// A copy brought up to date ([`refresh`]): its path on the device, where it came from, the blob
/// GitHub has, the file as GitHub has it (`None`: the copy already is), and the copy's blob as it
/// was read then (a copy written since, saved say, is left).
struct Fresh {
    copy: String,
    origin: Origin,
    sha: String,
    bytes: Option<Vec<u8>>,
    seen: Option<String>,
}

/// The GitHub window of the copy in front ([`sync_dialog`]): how it stands against GitHub, and
/// Download Again and Upload.
struct Panel {
    /// The copy's path on the device.
    copy: String,
    step: PanelStep,
}

/// How a copy's file stands on GitHub, as the listing last read says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Remote {
    /// Not known: not listed yet, or another repository's.
    Unknown,
    /// As it was downloaded or uploaded.
    Same,
    /// Changed on GitHub since.
    Newer,
    /// No longer in the repository.
    Gone,
}

/// Where the GitHub window is.
enum PanelStep {
    /// How the copy stands, and what may be done.
    Status,
    /// Download Again, over changes made here that weren't uploaded: asked first.
    Replace,
    /// The file is on its way.
    Fetching,
    Failed(Fail),
}

/// A copy's file as git names it (its blob; `None`: it couldn't be read), as last worked out, and
/// the file's size and time then: worked out again only when they change.
struct Local {
    len: u64,
    modified: Option<std::time::SystemTime>,
    blob: Option<String>,
}

/// Where an upload is.
enum Step {
    /// The commit's message is asked for.
    Asking,
    /// On its way; what comes back is the name GitHub gave the blob sent.
    Sending(Slot<String>),
    /// The copy is as GitHub has it: nothing to send.
    Same,
    /// The file changed on GitHub since the copy was downloaded: nothing was sent.
    Conflict,
    /// The file is downloaded again, over the copy.
    Fetching,
    Failed(Fail),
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
    /// Copies may be changed, saved and uploaded: the window is wide (Samsung DeX, a tablet; the
    /// shell says). Otherwise they open read-only.
    pub editable: bool,
    /// How long the app is away (in the background, or not drawn) before the copies are brought
    /// up to date again as it comes back to the front (seconds; [`AWAY`]).
    pub away: u64,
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
    /// Where each copy came from, by its path on the device (kept in [`ORIGINS`]).
    origins: BTreeMap<String, Origin>,
    /// A file tapped whose copy holds changes not uploaded: whether to open the copy or download
    /// the file again is asked first.
    held: Option<String>,
    upload: Option<Upload>,
    sync: Option<Panel>,
    /// When the listing was last read (seconds since 1970; 0: not yet), and why the last read
    /// failed, if it did.
    listed: u64,
    list_failed: Option<Fail>,
    /// Each copy's file as git names it ([`State::blob_of`]).
    local: std::collections::HashMap<String, Local>,
    /// The memos and the group panel's order kept beside the copies were taken in ([`load_kept`]).
    kept_loaded: bool,
    /// The listing is to be read as soon as nothing else is on its way: as the app starts and
    /// comes back to the front.
    list_due: bool,
    /// The next listing read brings the copies up to date ([`refresh`]).
    refresh_due: bool,
    /// The copies being brought up to date.
    refresh_job: Option<Slot<Vec<Fresh>>>,
    /// When the app was last drawn (seconds since 1970): a frame after a long while is the app
    /// come back to the front.
    seen: u64,
    /// The open copies' files as git names them, as the last frame had them: one whose file is
    /// written since (saved; an editor's typing never shows as changes not saved, it is saved as it
    /// is taken in) is uploaded if it is no longer as it came from GitHub ([`auto_push`]).
    open_blobs: std::collections::HashMap<String, String>,
    /// The copies saved, to upload one at a time ([`auto_push`]).
    to_push: Vec<String>,
    /// The copies saved here whose upload failed (no network, say; not refused for a change made
    /// on GitHub): [`refresh`] sends them again rather than replace them.
    unsent: std::collections::HashSet<String>,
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
            origins: load_origins(&cache),
            cache,
            api,
            browsing: false,
            changed: false,
            editable: false,
            away: AWAY,
            tree: None,
            truncated: false,
            folder: String::new(),
            find: String::new(),
            job: None,
            projects_job: None,
            projects_seen: false,
            error: None,
            held: None,
            upload: None,
            sync: None,
            listed: 0,
            list_failed: None,
            local: std::collections::HashMap::new(),
            kept_loaded: false,
            list_due: true,
            refresh_due: true,
            refresh_job: None,
            seen: 0,
            open_blobs: std::collections::HashMap::new(),
            to_push: Vec::new(),
            unsent: std::collections::HashSet::new(),
        }
    }

    /// Whether a listing or a file is on its way.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Where the copy at `copy` (its path on the device) came from, if it is one.
    pub fn origin(&self, copy: &str) -> Option<&Origin> {
        self.origins.get(copy)
    }

    /// Whether Upload to GitHub's dialog shows.
    pub fn uploading(&self) -> bool {
        self.upload.is_some()
    }

    /// Whether the GitHub window shows.
    pub fn syncing(&self) -> bool {
        self.sync.is_some()
    }

    /// Keeps `origin` as where the copy at `copy` came from (downloaded or uploaded: nothing of it
    /// is left to send).
    fn set_origin(&mut self, copy: String, origin: Origin) {
        self.local.remove(&copy);
        self.unsent.remove(&copy);
        self.origins.insert(copy, origin);
        self.keep_origins();
    }

    /// How the file the copy `origin` came from stands on GitHub, as the listing last read says.
    fn remote(&self, origin: &Origin) -> Remote {
        let Some(tree) = self.tree.as_ref().filter(|_| origin.of(&self.settings)) else { return Remote::Unknown };
        match tree.iter().find(|e| !e.dir && e.path == origin.path) {
            Some(e) if e.sha.is_empty() => Remote::Unknown,
            Some(e) if e.sha == origin.sha => Remote::Same,
            Some(_) => Remote::Newer,
            None if self.truncated => Remote::Unknown,
            None => Remote::Gone,
        }
    }

    /// Whether the copy at `copy` is to go up to GitHub or is on its way: saved and waiting, being
    /// uploaded, or its upload failed.
    fn going_up(&self, copy: &str) -> bool {
        self.to_push.iter().any(|c| c == copy) || self.upload.as_ref().is_some_and(|u| u.copy == copy) || self.unsent.contains(copy)
    }

    /// Whether the file of the copy at `copy` differs from the blob it came from.
    fn file_changed(&mut self, copy: &str) -> bool {
        let Some(sha) = self.origins.get(copy).map(|o| o.sha.clone()) else { return false };
        self.blob_of(copy).is_some_and(|b| b != sha)
    }

    /// The file of the copy at `copy` as git names it (`None`: it can't be read): worked out again
    /// only when the file's size or time changes.
    fn blob_of(&mut self, copy: &str) -> Option<String> {
        let meta = std::fs::metadata(copy).ok();
        let (len, modified) = (meta.as_ref().map_or(0, |m| m.len()), meta.as_ref().and_then(|m| m.modified().ok()));
        if let Some(l) = self.local.get(copy)
            && l.len == len
            && l.modified == modified
        {
            return l.blob.clone();
        }
        let blob = std::fs::read(copy).ok().map(|bytes| blob_sha(&bytes));
        self.local.insert(copy.to_string(), Local { len, modified, blob: blob.clone() });
        blob
    }

    /// The listing's entry of the file `path` gets the blob `sha` and `size` (one just downloaded
    /// or uploaded), when it is of the repository the listing is.
    fn listed_as(&mut self, origin: &Origin, sha: &str, size: u64) {
        if !origin.of(&self.settings) {
            return;
        }
        if let Some(e) = self.tree.as_mut().and_then(|t| t.iter_mut().find(|e| !e.dir && e.path == origin.path)) {
            e.sha = sha.to_string();
            e.size = size;
        }
    }

    /// Reads the listing again, to see whether files changed on GitHub: unless something is on
    /// its way, or it was read less than `fresh` seconds ago.
    fn check(&mut self, ctx: &egui::Context, fresh: u64) {
        if self.job.is_none() && self.settings.ready() && now().saturating_sub(self.listed) >= fresh {
            self.list(ctx);
        }
    }

    /// Reads the repository's list of files again, on a thread.
    fn list(&mut self, ctx: &egui::Context) {
        self.list_due = false;
        let slot: Slot<(Vec<Entry>, bool)> = Arc::default();
        let (url, token) = (tree_url(&self.api, &self.settings), self.settings.token.clone());
        let fetch = move || get(&url, &token, "application/vnd.github+json", TREE_MAX).and_then(|body| parse_tree(&body));
        self.error = spawn(slot.clone(), ctx.clone(), fetch).err();
        if self.error.is_none() {
            self.job = Some(Job::Tree(slot));
        }
    }

    /// Fetches the file `path` of the repository `place`, on a thread.
    fn fetch(&mut self, place: Settings, path: &str, ctx: &egui::Context) -> Result<(), Fail> {
        let slot: Slot<Vec<u8>> = Arc::default();
        let (url, token) = (file_url(&self.api, &place, path), self.settings.token.clone());
        spawn(slot.clone(), ctx.clone(), move || get(&url, &token, "application/vnd.github.raw+json", FILE_MAX))?;
        self.job = Some(Job::File(place, path.to_string(), slot));
        Ok(())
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

    /// Keeps where the copies came from, beside them.
    fn keep_origins(&self) {
        let written = serde_json::to_vec_pretty(&self.origins).map_err(|e| e.to_string()).and_then(|bytes| {
            std::fs::create_dir_all(&self.cache).and_then(|()| std::fs::write(self.cache.join(ORIGINS), bytes)).map_err(|e| e.to_string())
        });
        if let Err(e) = written {
            log::warn!("{ORIGINS}: {e}");
        }
    }
}

/// Where the copies in `cache` came from, as last kept.
fn load_origins(cache: &Path) -> BTreeMap<String, Origin> {
    std::fs::read(cache.join(ORIGINS))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| log::warn!("{ORIGINS}: {e}")).ok())
        .unwrap_or_default()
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

/// One file of the repository (`contents`): what an upload `PUT`s to.
pub fn contents_url(api: &str, s: &Settings, path: &str) -> String {
    let path: Vec<String> = path.split('/').map(enc).collect();
    format!("{}/repos/{}/{}/contents/{}", api.trim_end_matches('/'), enc(s.owner.trim()), enc(s.repo.trim()), path.join("/"))
}

/// One file's content on the branch, as it is (`contents`, read raw).
pub fn file_url(api: &str, s: &Settings, path: &str) -> String {
    format!("{}?ref={}", contents_url(api, s, path), enc(s.branch()))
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
            let sha = if dir { String::new() } else { t.get("sha").and_then(Json::as_str).unwrap_or_default().to_string() };
            Some(Entry { path, dir, size: t.get("size").and_then(Json::as_u64).unwrap_or(0), sha })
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

/// What GitHub's answer `status` with `body` means: the body, or why not. `writing`: the answer
/// to an upload, where 403 is a token that may only read and 409 (or 422 about the blob) a change
/// made on GitHub since the copy was downloaded.
#[cfg(feature = "github")]
fn judge(status: u16, body: Vec<u8>, writing: bool) -> Result<Vec<u8>, Fail> {
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let said =
        serde_json::from_slice::<Json>(&body).ok().and_then(|j| j.get("message").and_then(Json::as_str).map(str::to_string)).unwrap_or_default();
    // GitHub says "<path> does not match <sha>"; a branch's rules (a pull request required) are
    // a 409 too, and say so.
    let stale = said.is_empty() || said.contains("does not match") || said.to_lowercase().contains("sha");
    Err(match status {
        401 => Fail::new("GitHub refused the token: check it and when it expires.", ""),
        403 if writing => Fail::new("GitHub refused to write: the token needs Contents: Read and write on this repository ({detail}).", said),
        404 => Fail::new("Not found: check the owner, repository and branch, and that the token may read the repository.", ""),
        409 | 422 if writing && stale => Fail::new(CONFLICT, ""),
        _ => Fail::new("GitHub answered {detail}.", format!("{status} {said}").trim_end().to_string()),
    })
}

/// The blob's name GitHub gave the file an upload wrote (`content.sha` of its answer).
fn uploaded(body: &[u8]) -> Option<String> {
    let j: Json = serde_json::from_slice(body).ok()?;
    Some(j.get("content")?.get("sha")?.as_str()?.to_string())
}

/// The version of GitHub's REST API asked for.
#[cfg(feature = "github")]
const API_VERSION: &str = "2022-11-28";

/// An agent for GitHub, giving up after `timeout`.
#[cfg(feature = "github")]
fn agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // Android has no certificate store rustls reads without Java: the ones built in (Mozilla's).
    let roots = if cfg!(target_os = "android") { RootCerts::WebPki } else { RootCerts::PlatformVerifier };
    let tls = TlsConfig::builder().provider(TlsProvider::Rustls).root_certs(roots).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .user_agent(concat!("Monun/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// The `Authorization` header's value for `token`, if there is one.
#[cfg(feature = "github")]
fn bearer(token: &str) -> Option<String> {
    let token = token.trim();
    (!token.is_empty()).then(|| format!("Bearer {token}"))
}

/// What GitHub answered, within `limit` bytes, judged ([`judge`]).
#[cfg(feature = "github")]
fn answered(answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>, limit: u64, writing: bool) -> Result<Vec<u8>, Fail> {
    let mut answer = answer.map_err(|e| Fail::new("No answer from GitHub ({detail}).", e.to_string()))?;
    let status = answer.status().as_u16();
    let body = match answer.body_mut().with_config().limit(limit).read_to_vec() {
        Ok(b) => b,
        Err(ureq::Error::BodyExceedsLimit(_)) => return Err(Fail::new("The file is larger than 100 MB.", "")),
        Err(e) => return Err(Fail::new("No answer from GitHub ({detail}).", e.to_string())),
    };
    judge(status, body, writing)
}

/// GETs `url` with `token` (when there is one), what GitHub answers within `limit` bytes.
#[cfg(feature = "github")]
fn get(url: &str, token: &str, accept: &str, limit: u64) -> Result<Vec<u8>, Fail> {
    let mut req = agent(TIMEOUT).get(url).header("Accept", accept).header("X-GitHub-Api-Version", API_VERSION);
    if let Some(auth) = bearer(token) {
        req = req.header("Authorization", auth);
    }
    answered(req.call(), limit, false)
}

/// PUTs `body` (JSON) to `url` with `token`: an upload. What GitHub answers.
#[cfg(feature = "github")]
fn put(url: &str, token: &str, body: &Json) -> Result<Vec<u8>, Fail> {
    let bytes = serde_json::to_vec(body).map_err(|e| Fail::new("No answer from GitHub ({detail}).", e.to_string()))?;
    let mut req = agent(UPLOAD_TIMEOUT)
        .put(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .header("Content-Type", "application/json");
    if let Some(auth) = bearer(token) {
        req = req.header("Authorization", auth);
    }
    answered(req.send(&bytes[..]), TREE_MAX, true)
}

/// Without the `github` feature nothing is read.
#[cfg(not(feature = "github"))]
fn get(_url: &str, _token: &str, _accept: &str, _limit: u64) -> Result<Vec<u8>, Fail> {
    Err(Fail::new("This build reads no repository.", ""))
}

/// Nor sent.
#[cfg(not(feature = "github"))]
fn put(_url: &str, _token: &str, _body: &Json) -> Result<Vec<u8>, Fail> {
    Err(Fail::new("This build reads no repository.", ""))
}

/// Each frame: the listing read as the app starts or comes back to the front, what the threads
/// brought taken in (a file asked for from the group panel or by Upload's dialog comes while the
/// page isn't shown), a copy saved uploaded ([`auto_push`]), and the copies open made writable on
/// a wide window, or read-only on a narrow one ([`sync_read_only`]).
pub(crate) fn tick(app: &mut SheetApp, ctx: &egui::Context) {
    if app.github.is_none() {
        return;
    }
    load_kept(app);
    if let Some(st) = app.github.as_mut() {
        // Drawn again after a while: back to the front (Android draws nothing while the app is in
        // the background: its window is gone, and the focus it gives back comes before the new
        // one, so egui never hears of it), or looked at again after long. GitHub is read again,
        // and the copies brought up to date.
        let now = now();
        if st.seen > 0 && now.saturating_sub(st.seen) >= st.away {
            st.list_due = true;
            st.refresh_due = true;
        }
        st.seen = now;
        if st.list_due && st.job.is_none() && st.settings.ready() && !st.editing {
            st.list(ctx);
        }
    }
    poll(app, ctx);
    poll_refresh(app, ctx);
    poll_upload(app, ctx);
    auto_push(app, ctx);
    sync_read_only(app);
}

/// Keeps the memos (the interface's settings', [`crate::UiState::memos`]) in the copies' folder, as
/// the desktop keeps them in `ui.json`: the Android app keeps no `ui.json`. A copy's memos are kept
/// by its path, which stays as the file is downloaded again; they never go to GitHub.
pub(crate) fn keep_memos(app: &SheetApp) {
    let Some(st) = app.github.as_ref() else { return };
    let written = serde_json::to_vec_pretty(&app.ui.memos)
        .map_err(|e| e.to_string())
        .and_then(|bytes| std::fs::create_dir_all(&st.cache).and_then(|()| std::fs::write(st.cache.join(MEMOS), bytes)).map_err(|e| e.to_string()));
    if let Err(e) = written {
        log::warn!("{MEMOS}: {e}");
    }
}

/// The order the group panel lists groups and files in, as kept in [`ORDERS`].
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Orders {
    #[serde(deserialize_with = "crate::groups::lenient")]
    groups: crate::groups::GroupOrder,
    #[serde(deserialize_with = "crate::groups::lenient")]
    files: crate::groups::FileOrder,
}

/// Keeps the order the group panel lists groups and files in (its Sort menu's) in the copies'
/// folder, as the desktop keeps it in `ui.json`.
pub(crate) fn keep_orders(app: &SheetApp) {
    let Some(st) = app.github.as_ref() else { return };
    let orders = Orders { groups: crate::groups::group_order(app), files: crate::groups::file_order(app) };
    let written = serde_json::to_vec_pretty(&orders)
        .map_err(|e| e.to_string())
        .and_then(|bytes| std::fs::create_dir_all(&st.cache).and_then(|()| std::fs::write(st.cache.join(ORDERS), bytes)).map_err(|e| e.to_string()));
    if let Err(e) = written {
        log::warn!("{ORDERS}: {e}");
    }
}

/// Takes in what is kept in the copies' folder, once a run: the memos ([`keep_memos`]) the
/// settings don't have yet, and the group panel's order ([`keep_orders`]).
fn load_kept(app: &mut SheetApp) {
    let Some(st) = app.github.as_mut() else { return };
    if std::mem::replace(&mut st.kept_loaded, true) {
        return;
    }
    let cache = st.cache.clone();
    if let Ok(bytes) = std::fs::read(cache.join(ORDERS)) {
        match serde_json::from_slice::<Orders>(&bytes) {
            Ok(o) => (app.ui.group_order, app.ui.file_order) = (o.groups, o.files),
            Err(e) => log::warn!("{ORDERS}: {e}"),
        }
    }
    let Ok(bytes) = std::fs::read(cache.join(MEMOS)) else { return };
    match serde_json::from_slice::<Vec<crate::memos::DocMemo>>(&bytes) {
        Ok(kept) => {
            for m in kept {
                if !app.ui.memos.iter().any(|o| o.id == m.id && o.path == m.path) {
                    app.ui.memos.push(m);
                }
            }
        }
        Err(e) => log::warn!("{MEMOS}: {e}"),
    }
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
    File(Settings, String, Result<Vec<u8>, Fail>),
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
    // A download that fails is said on the list while it shows, else over the files.
    let page_shown = app.github.as_ref().is_some_and(|g| g.browsing) || app.session.active().is_none();
    let lang = app.ui.language;
    let Some(st) = app.github.as_mut() else { return };
    let done = match &st.job {
        Some(Job::Tree(s)) => taken(s).map(Done::Tree),
        Some(Job::File(place, path, s)) => taken(s).map(|r| Done::File(place.clone(), path.clone(), r)),
        None => None,
    };
    let Some(done) = done else {
        if st.job.is_some() || st.projects_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        return;
    };
    st.job = None;
    // Downloading again after an upload refused ends the upload's dialog; one the GitHub window
    // asked for, that window.
    let again = st.upload.as_ref().is_some_and(|u| matches!(u.step, Step::Fetching));
    let pulled = st.sync.as_ref().is_some_and(|s| matches!(s.step, PanelStep::Fetching));
    let mut freshen = false;
    match done {
        Done::Tree(Ok((tree, cut))) => {
            // The folder shown stays, if it still is one.
            if !st.folder.is_empty() && !tree.iter().any(|e| e.dir && e.path == st.folder) {
                st.folder.clear();
            }
            let projects = project_files(&tree);
            st.tree = Some(tree);
            st.truncated = cut;
            st.listed = now();
            st.list_failed = None;
            freshen = std::mem::take(&mut st.refresh_due);
            if projects.is_empty() {
                take_projects(app, &[]);
            } else {
                st.fetch_projects(projects, ctx);
            }
        }
        Done::Tree(Err(e)) => {
            st.list_failed = Some(e.clone());
            st.error = Some(e);
        }
        Done::File(_, _, Err(e)) if again => {
            if let Some(up) = st.upload.as_mut() {
                up.step = Step::Failed(e);
            }
        }
        Done::File(_, _, Err(e)) if pulled => {
            if let Some(panel) = st.sync.as_mut() {
                panel.step = PanelStep::Failed(e);
            }
        }
        Done::File(_, _, Err(e)) if page_shown => st.error = Some(e),
        Done::File(_, _, Err(e)) => app.message = Some(("GitHub".into(), e.text(lang))),
        Done::File(place, path, Ok(bytes)) => {
            if again {
                st.upload = None;
            }
            if pulled {
                st.sync = None;
            }
            downloaded(app, &place, &path, &bytes);
        }
    }
    if freshen {
        refresh(app, ctx);
    }
}

/// Brings the copies of the repository's files up to date where the listing just read says GitHub
/// has them otherwise: as the app starts and comes back to the front ([`State::refresh_due`]).
/// GitHub's version wins, over a copy changed here but not uploaded too (what is changed here goes
/// up as it is saved, [`auto_push`]); a copy open with changes not saved yet, or saved and waiting
/// to go up or on its way, is left, and one whose upload failed is sent again instead
/// ([`State::unsent`]). The files come on a thread, each copy read there to see whether it already
/// is as GitHub has it.
fn refresh(app: &mut SheetApp, ctx: &egui::Context) {
    if let Some(st) = app.github.as_mut() {
        let again: Vec<String> = st.unsent.iter().filter(|c| !st.to_push.contains(c)).cloned().collect();
        st.to_push.extend(again);
    }
    let Some(st) = app.github.as_ref() else { return };
    let Some(tree) = st.tree.as_ref() else { return };
    let stale: Vec<(String, Origin, String)> = st
        .origins
        .iter()
        .filter(|(copy, o)| o.of(&st.settings) && !unsaved(app, copy) && !st.going_up(copy))
        .filter_map(|(copy, o)| {
            let e = tree.iter().find(|e| !e.dir && e.path == o.path && !e.sha.is_empty())?;
            Some((copy.clone(), o.clone(), e.sha.clone()))
        })
        .collect();
    if stale.is_empty() || st.refresh_job.is_some() {
        return;
    }
    let (api, token) = (st.api.clone(), st.settings.token.clone());
    let slot: Slot<Vec<Fresh>> = Arc::default();
    let fetch = move || {
        Ok(stale
            .into_iter()
            .filter_map(|(copy, origin, sha)| {
                let seen = std::fs::read(&copy).ok().map(|b| blob_sha(&b));
                if seen.as_deref() == Some(sha.as_str()) {
                    // As GitHub has it (uploaded as the app last went away, say): only where it
                    // came from moves on.
                    return (origin.sha != sha).then_some(Fresh { copy, origin, sha, bytes: None, seen });
                }
                match get(&file_url(&api, &origin.place(), &origin.path), &token, "application/vnd.github.raw+json", FILE_MAX) {
                    Ok(bytes) => Some(Fresh { copy, origin, sha: blob_sha(&bytes), bytes: Some(bytes), seen }),
                    Err(e) => {
                        log::warn!("{}: {} {}", origin.path, e.sentence, e.detail);
                        None
                    }
                }
            })
            .collect())
    };
    let Some(st) = app.github.as_mut() else { return };
    match spawn(slot.clone(), ctx.clone(), fetch) {
        Ok(()) => st.refresh_job = Some(slot),
        Err(e) => log::warn!("{} {}", e.sentence, e.detail),
    }
}

/// Takes what [`refresh`] brought: each copy written as GitHub has it and shown so where it is open
/// ([`show_again`]), and a toast says what came. A copy changed meanwhile (not saved, saved, or
/// going up) stays.
fn poll_refresh(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(st) = app.github.as_mut() else { return };
    let Some(slot) = st.refresh_job.as_ref() else { return };
    let Some(done) = taken(slot) else {
        ctx.request_repaint_after(Duration::from_millis(100));
        return;
    };
    st.refresh_job = None;
    let Ok(fresh) = done else { return };
    let mut came = Vec::new();
    for f in fresh {
        let going = app.github.as_ref().is_none_or(|st| st.going_up(&f.copy));
        if unsaved(app, &f.copy) || going || std::fs::read(&f.copy).ok().map(|b| blob_sha(&b)) != f.seen {
            continue;
        }
        if let Some(bytes) = &f.bytes {
            let path = Path::new(&f.copy);
            if let Err(e) = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, bytes)) {
                log::warn!("{}: {e}", f.copy);
                continue;
            }
        }
        let Some(st) = app.github.as_mut() else { return };
        let mut origin = f.origin;
        origin.sha = f.sha;
        if f.bytes.is_some() {
            origin.fetched = now();
            came.push(origin.name().to_string());
        }
        st.set_origin(f.copy.clone(), origin);
        if f.bytes.is_some() {
            show_again(app, &f.copy);
        }
    }
    let lang = app.ui.language;
    let said = match came.as_slice() {
        [] => return,
        [name] => lang.tr("Downloaded {name} from GitHub.").replace("{name}", name),
        _ => lang.tr("Brought {n} files up to date from GitHub.").replace("{n}", &came.len().to_string()),
    };
    app.toast = Some((said, crate::now_ms()));
}

/// Shows the copy at `copy` as its file now is, where it is open: a text file read again in its
/// tab, another closed and opened again (the file in front stays in front).
fn show_again(app: &mut SheetApp, copy: &str) {
    let Some(d) = app.session.documents().iter().find(|d| d.path.as_deref() == Some(copy)) else { return };
    let uid = d.uid;
    if d.is_text_file() && !(d.is_pdf() || d.is_word() || d.is_hwp() || d.is_image() || d.is_web() || d.is_slides()) {
        if let Err(e) = app.run("file.reload", json!({"document": uid})) {
            log::warn!("{copy}: {e}");
        }
        return;
    }
    let front = app.session.active_window();
    let windows: Vec<u64> = app.session.windows().iter().filter(|w| w.doc_uid == uid).map(|w| w.id).collect();
    for w in &windows {
        let _ = app.run("window.close", json!({"window": w, "force": true}));
    }
    app.open_path(copy);
    if let Some(front) = front.filter(|w| !windows.contains(w)) {
        let _ = app.run("window.activate", json!({"window": front}));
    }
}

/// The file `path` of the repository `place` came: its copy written and opened over an older one,
/// and a toast says so. A copy already as GitHub has it (Download Again of a file that didn't
/// change) is left open as it is.
fn downloaded(app: &mut SheetApp, place: &Settings, path: &str, bytes: &[u8]) {
    let Some(st) = app.github.as_ref() else { return };
    let name = path.rsplit('/').next().unwrap_or(path).to_string();
    let copy = copy_path(&st.cache, place, path).map(|c| c.to_string_lossy().into_owned());
    let as_it_is = copy.as_deref().is_some_and(|c| {
        app.session.documents().iter().any(|d| d.path.as_deref() == Some(c)) && !unsaved(app, c) && std::fs::read(c).is_ok_and(|b| b == bytes)
    });
    match copy {
        Some(copy) if as_it_is => {
            let sha = blob_sha(bytes);
            if let Some(st) = app.github.as_mut() {
                let mut origin = st.origins.get(&copy).cloned().unwrap_or_else(|| Origin::new(place, path, sha.clone()));
                (origin.sha, origin.fetched) = (sha.clone(), now());
                st.listed_as(&origin, &sha, bytes.len() as u64);
                st.set_origin(copy.clone(), origin);
            }
            open_here(app, &copy);
            app.toast = Some((app.ui.language.tr("{name} is as GitHub has it.").replace("{name}", &name), crate::now_ms()));
        }
        _ => {
            open_copy(app, place, path, bytes);
            if app.github.as_ref().is_some_and(|st| st.error.is_none()) {
                app.toast = Some((app.ui.language.tr("Downloaded {name} from GitHub.").replace("{name}", &name), crate::now_ms()));
            }
        }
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
/// then opened as a copy, as a file tapped in the list is ([`tap`]). One the repository doesn't
/// have does nothing.
pub(crate) fn open_listed(app: &mut SheetApp, path: &str, ctx: &egui::Context) {
    let Some(rel) = repo_path(app, path) else { return };
    let lang = app.ui.language;
    tap(app, &rel, ctx);
    let name = rel.rsplit('/').next().unwrap_or(&rel);
    let held = app.github.as_ref().is_some_and(|st| st.held.is_some());
    if held {
        // Its copy holds changes not uploaded: the list asks what to do.
        if let Some(st) = app.github.as_mut() {
            st.browsing = true;
        }
    } else {
        app.toast = Some((lang.tr("Opening {name}…").replace("{name}", name), crate::now_ms()));
    }
}

/// Takes what an upload brought: the copy's origin moved on to what was sent, or why not.
fn poll_upload(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(st) = app.github.as_mut() else { return };
    let Some(up) = st.upload.as_mut() else { return };
    let result = match &up.step {
        Step::Sending(slot) => taken(slot),
        _ => return,
    };
    let Some(result) = result else {
        ctx.request_repaint_after(Duration::from_millis(100));
        return;
    };
    match result {
        Ok(sha) => {
            let (copy, mut origin) = (up.copy.clone(), up.origin.clone());
            (origin.sha, origin.pushed) = (sha, now());
            st.upload = None;
            // The list knows the file as it now is on GitHub: its blob and size.
            let size = std::fs::metadata(&copy).map_or(0, |m| m.len());
            st.listed_as(&origin, &origin.sha.clone(), size);
            let name = origin.name().to_string();
            st.set_origin(copy, origin);
            app.toast = Some((app.ui.language.tr("Uploaded {name} to GitHub.").replace("{name}", &name), crate::now_ms()));
        }
        Err(e) if e.sentence == CONFLICT => (up.step, up.quiet) = (Step::Conflict, false),
        Err(e) => {
            // Sent again as the app comes back, rather than replaced by GitHub's version.
            st.unsent.insert(up.copy.clone());
            (up.step, up.quiet) = (Step::Failed(e), false);
        }
    }
}

/// Every copy open (a file in the copies' folder, however it was opened: a group's files open
/// again with it) is read-only, but on a wide window one whose origin is known, which may be
/// changed and uploaded. On a narrow window a copy being changed goes read-only once it is saved.
fn sync_read_only(app: &mut SheetApp) {
    let Some(st) = app.github.as_ref() else { return };
    let flip: Vec<(u64, bool)> = app
        .session
        .documents()
        .iter()
        .filter_map(|d| {
            let path = d.path.as_deref().filter(|p| Path::new(p).starts_with(&st.cache))?;
            let writable = st.editable && st.origins.contains_key(path);
            let flip = if writable { d.read_only } else { !d.read_only && !d.is_dirty() };
            flip.then_some((d.uid, !writable))
        })
        .collect();
    for (uid, read_only) in flip {
        if let Some(d) = app.session.document_mut(uid) {
            d.read_only = read_only;
        }
    }
}

/// Copies the file `path` of the repository `place` (its `bytes`) to the device and opens the
/// copy, in place of an older copy of it open.
fn open_copy(app: &mut SheetApp, place: &Settings, path: &str, bytes: &[u8]) {
    let Some(st) = app.github.as_mut() else { return };
    let Some(copy) = copy_path(&st.cache, place, path) else {
        st.error = Some(Fail::new("This file's name can't be kept on the device.", ""));
        return;
    };
    let written = copy.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&copy, bytes));
    if let Err(e) = written {
        st.error = Some(Fail::new("The copy couldn't be written ({detail}).", e.to_string()));
        return;
    }
    let copy = copy.to_string_lossy().into_owned();
    let origin = Origin::new(place, path, blob_sha(bytes));
    st.listed_as(&origin, &origin.sha.clone(), bytes.len() as u64);
    st.set_origin(copy.clone(), origin);
    let older: Vec<u64> = app.session.documents().iter().filter(|d| d.path.as_deref() == Some(copy.as_str())).map(|d| d.uid).collect();
    let windows: Vec<u64> = app.session.windows().iter().filter(|w| older.contains(&w.doc_uid)).map(|w| w.id).collect();
    for w in windows {
        let _ = app.run("window.close", json!({"window": w, "force": true}));
    }
    open_here(app, &copy);
}

/// Opens the copy at `copy` (brought to the front, if it is open): writable on a wide window.
fn open_here(app: &mut SheetApp, copy: &str) {
    app.open_path(copy);
    let editable = app.github.as_ref().is_some_and(|g| g.editable);
    if let Some(d) = app.session.active_mut().filter(|d| d.path.as_deref() == Some(copy))
        && !d.is_dirty()
    {
        d.read_only = !editable;
    }
    if let Some(st) = app.github.as_mut() {
        st.browsing = false;
        st.held = None;
    }
}

/// Whether the copy at `copy` holds changes not uploaded: its document's, not saved, or its
/// file's, not as GitHub had it.
fn changed_here(app: &mut SheetApp, copy: &str) -> bool {
    unsaved(app, copy) || app.github.as_mut().is_some_and(|st| st.file_changed(copy))
}

/// Whether the copy at `copy` is open with changes not saved: its document's, or typing an editor
/// holds that the document hasn't taken in yet.
fn unsaved(app: &SheetApp, copy: &str) -> bool {
    let typing = |uid: u64| app.doc_view.draft.as_ref().is_some_and(|dr| dr.uid == uid && dr.is_dirty());
    app.session.documents().iter().filter(|d| d.path.as_deref() == Some(copy)).any(|d| d.is_dirty() || typing(d.uid))
}

/// A file of the list tapped: downloaded and opened, unless its copy holds changes not uploaded
/// (then whether to open the copy or download the file again is asked: [`State::held`]).
fn tap(app: &mut SheetApp, path: &str, ctx: &egui::Context) {
    let copy = app.github.as_ref().and_then(|st| copy_path(&st.cache, &st.settings, path)).map(|c| c.to_string_lossy().into_owned());
    let held = copy.is_some_and(|c| changed_here(app, &c));
    let Some(st) = app.github.as_mut() else { return };
    if held {
        st.held = Some(path.to_string());
        return;
    }
    st.held = None;
    let place = st.settings.clone();
    st.error = st.fetch(place, path, ctx).err();
}

/// Whether the file in front is a copy that may be uploaded: writable (on a wide window), of a
/// kind Monun writes.
pub fn can_upload(app: &SheetApp) -> bool {
    let Some(st) = app.github.as_ref() else { return false };
    app.session.active().is_some_and(|d| {
        !d.read_only && !(d.is_pdf() || d.is_image() || d.is_web() || d.is_slides()) && d.path.as_ref().is_some_and(|p| st.origins.contains_key(p))
    })
}

/// Upload to GitHub, for the copy in front: its dialog asks for the commit's message.
pub fn ask_upload(app: &mut SheetApp) {
    // One upload at a time: one made as the copy was saved goes on.
    if !can_upload(app) || app.github.as_ref().is_some_and(|st| st.upload.is_some()) {
        return;
    }
    let lang = app.ui.language;
    let Some(copy) = app.session.active().and_then(|d| d.path.clone()) else { return };
    let Some(st) = app.github.as_mut() else { return };
    let Some(origin) = st.origins.get(&copy).cloned() else { return };
    let message = lang.tr("Update {name}").replace("{name}", origin.name());
    st.upload = Some(Upload { copy, origin, message, step: Step::Asking, quiet: false });
}

/// Uploads a copy as it is saved, with no message asked for (`Update plan.md`): one at a time, each
/// once the one before is through. A copy open (or closed this frame, saved as it closed) whose
/// file was written since the frame before goes if it is no longer as it came from GitHub: the file
/// is watched, not the document, whose changes an editor saves as it takes them in. While it goes
/// only the title bar's GitHub button says so; GitHub's refusal (a change made there since) or a
/// failure shows Upload's dialog.
fn auto_push(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(st) = app.github.as_ref() else { return };
    let open: Vec<String> = app.session.documents().iter().filter_map(|d| d.path.clone()).filter(|p| st.origins.contains_key(p)).collect();
    let lang = app.ui.language;
    let Some(st) = app.github.as_mut() else { return };
    let before = std::mem::take(&mut st.open_blobs);
    let mut now = std::collections::HashMap::new();
    for copy in open {
        if let Some(blob) = st.blob_of(&copy) {
            now.insert(copy, blob);
        }
    }
    for (copy, was) in &before {
        let is = match now.get(copy) {
            Some(b) => Some(b.clone()),
            None => st.blob_of(copy),
        };
        // A copy downloaded over is as GitHub has it: nothing to send.
        let from = st.origins.get(copy).map(|o| o.sha.as_str());
        if let Some(is) = is
            && is != *was
            && from != Some(is.as_str())
            && !st.to_push.contains(copy)
        {
            st.to_push.push(copy.clone());
        }
    }
    st.open_blobs = now;
    if st.upload.is_some() || st.to_push.is_empty() {
        return;
    }
    let copy = st.to_push.remove(0);
    let Some(origin) = st.origins.get(&copy).cloned() else { return };
    if !st.file_changed(&copy) {
        return;
    }
    let message = lang.tr("Update {name}").replace("{name}", origin.name());
    let step = sending(app, &copy, &origin, message.clone(), ctx);
    let Some(st) = app.github.as_mut() else { return };
    match step {
        Step::Same => {
            st.unsent.remove(&copy);
        }
        step => {
            if matches!(step, Step::Failed(_)) {
                st.unsent.insert(copy.clone());
            }
            let quiet = matches!(step, Step::Sending(_));
            st.upload = Some(Upload { copy, origin, message, step, quiet });
        }
    }
}

/// The file in front, when it is a copy of a repository's file: its path on the device.
fn front_copy(app: &SheetApp) -> Option<String> {
    let st = app.github.as_ref()?;
    app.session.active().and_then(|d| d.path.clone()).filter(|p| st.origins.contains_key(p))
}

/// The title bar's GitHub button, while a copy of a repository's file is in front: how it stands
/// at a glance (a spinner while a file is on its way to or from GitHub; a dot, in the warning
/// colour when GitHub has a newer version, the accent's when this device has changes not
/// uploaded) and, pressed, GitHub's window ([`sync_dialog`]). Whether it shows.
pub(crate) fn bar_button(app: &mut SheetApp, ui: &mut Ui, size: egui::Vec2) -> bool {
    let Some(copy) = front_copy(app) else { return false };
    let changed = changed_here(app, &copy);
    let lang = app.ui.language;
    let Some(st) = app.github.as_mut() else { return false };
    let Some(origin) = st.origins.get(&copy) else { return false };
    let remote = st.remote(origin);
    let moving = matches!(st.job, Some(Job::File(..))) || st.upload.as_ref().is_some_and(|u| matches!(u.step, Step::Sending(_)));
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "GitHub"));
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 4.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let at = egui::Rect::from_center_size(r.center(), vec2(16.0, 16.0));
    if moving {
        egui::Spinner::new().size(14.0).color(t.accent).paint_at(ui, at);
    } else {
        icons::paint(ui.painter(), at, Icon::Sync, t.text_dim);
    }
    let dot = match remote {
        Remote::Newer | Remote::Gone => Some(t.warning),
        _ if changed => Some(t.accent),
        _ => None,
    };
    if let Some(color) = dot {
        ui.painter().circle_filled(pos2(at.right() - 1.0, at.top() + 2.0), 3.5, color);
    }
    if resp.on_hover_text(lang.tr("GitHub: how this file stands, Download Again and Upload")).clicked() {
        open_sync(app, copy, ui.ctx());
    }
    true
}

/// GitHub's window, for the copy at `copy`: the listing is read again to see whether the file
/// changed on GitHub, unless it was a moment ago.
fn open_sync(app: &mut SheetApp, copy: String, ctx: &egui::Context) {
    let Some(st) = app.github.as_mut() else { return };
    st.sync = Some(Panel { copy, step: PanelStep::Status });
    st.check(ctx, 30);
}

/// Download Again, pressed in GitHub's window: the file downloaded over the copy, once a copy with
/// changes not uploaded is `replace`d with consent.
fn pull(app: &mut SheetApp, ctx: &egui::Context, replace: bool) {
    let Some(copy) = app.github.as_ref().and_then(|st| st.sync.as_ref()).map(|p| p.copy.clone()) else { return };
    let ask = !replace && changed_here(app, &copy);
    let Some(st) = app.github.as_mut() else { return };
    let step = match st.origins.get(&copy).cloned() {
        _ if ask => PanelStep::Replace,
        Some(origin) => match st.fetch(origin.place(), &origin.path, ctx) {
            Ok(()) => PanelStep::Fetching,
            Err(e) => PanelStep::Failed(e),
        },
        None => PanelStep::Failed(Fail::new("This file's name can't be kept on the device.", "")),
    };
    if let Some(panel) = st.sync.as_mut() {
        panel.step = step;
    }
}

/// What a button of GitHub's window asked for.
enum Asked {
    Pull { replace: bool },
    Upload,
    Check,
    Back,
    Close,
}

/// GitHub's window, while it shows: where the copy in front came from, when it was downloaded and
/// uploaded, whether the file changed on GitHub since (as the listing last read says) and whether
/// this device has changes not uploaded; Download Again (over changes not uploaded only when
/// that is said yes to), Upload and Check Again.
fn sync_dialog(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(copy) = app.github.as_ref().and_then(|st| st.sync.as_ref()).map(|p| p.copy.clone()) else { return };
    let changed = changed_here(app, &copy);
    // Not while another upload (one made as a copy was saved) goes.
    let may_upload = can_upload(app) && front_copy(app).as_deref() == Some(copy.as_str());
    let up_busy = app.github.as_ref().is_some_and(|st| st.upload.is_some());
    let lang = app.ui.language;
    let Some(st) = app.github.as_mut() else { return };
    let Some(origin) = st.origins.get(&copy).cloned() else {
        st.sync = None;
        return;
    };
    let remote = st.remote(&origin);
    let checking = matches!(st.job, Some(Job::Tree(_)));
    let busy_now = st.job.is_some();
    let (listed, failed) = (st.listed, st.list_failed.clone());
    let Some(panel) = st.sync.as_ref() else { return };
    let t = Tokens::get(ctx);
    let now = now();
    let mut asked = None;
    let width = (ctx.content_rect().width() - 48.0).clamp(260.0, 420.0);
    egui::Modal::new(egui::Id::unique("monun.github.sync")).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(RichText::new("GitHub").font(theme::ui_bold(16.0)).color(t.text));
        let place = format!("{}/{} · {}", origin.owner, origin.repo, origin.branch);
        ui.label(RichText::new(place).font(theme::ui_font(12.5)).color(t.text_dim));
        ui.label(RichText::new(&origin.path).font(theme::ui_font(13.0)).color(t.text));
        ui.add_space(8.0);
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let text = |ui: &mut Ui, s: &str, color: egui::Color32| {
            ui.add(egui::Label::new(RichText::new(s).font(theme::ui_font(13.0)).color(color)).wrap());
        };
        let never = || lang.tr("not yet").to_owned();
        egui::Grid::new("monun.github.sync.state").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            let label = |ui: &mut Ui, s: &str| {
                ui.label(RichText::new(lang.tr(s)).font(theme::ui_font(13.0)).color(t.text_dim));
            };
            label(ui, "Downloaded");
            text(ui, &ago(lang, origin.fetched, now).unwrap_or_else(never), t.text);
            ui.end_row();
            if origin.pushed > 0 {
                label(ui, "Uploaded");
                text(ui, &ago(lang, origin.pushed, now).unwrap_or_else(never), t.text);
                ui.end_row();
            }
            label(ui, "On GitHub");
            match (remote, &failed) {
                _ if checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        text(ui, lang.tr("Checking…"), t.text_dim);
                    });
                }
                (Remote::Same, _) => text(ui, lang.tr("Not changed since it was downloaded."), t.text),
                (Remote::Newer, _) => text(ui, lang.tr("Changed on GitHub since it was downloaded."), t.warning),
                (Remote::Gone, _) => text(ui, lang.tr("No longer in the repository."), t.danger),
                (Remote::Unknown, Some(e)) => text(ui, &lang.tr("Couldn't check: {detail}").replace("{detail}", &e.text(lang)), t.danger),
                (Remote::Unknown, None) => text(ui, lang.tr("Not checked yet."), t.text_dim),
            }
            ui.end_row();
            label(ui, "On this device");
            if changed {
                text(ui, lang.tr("Changes not uploaded to GitHub."), t.accent_text);
            } else {
                text(ui, lang.tr("No changes."), t.text);
            }
            ui.end_row();
            label(ui, "Checked");
            ui.horizontal(|ui| {
                text(ui, &ago(lang, listed, now).unwrap_or_else(never), t.text);
                if ui.add_enabled(!busy_now, egui::Button::new(lang.tr("Check Again"))).clicked() {
                    asked = Some(Asked::Check);
                }
            });
            ui.end_row();
        });
        ui.add_space(10.0);
        match &panel.step {
            PanelStep::Status => {
                let mut buttons =
                    vec![if remote == Remote::Newer { DialogButton::confirm("Download again") } else { DialogButton::neutral("Download again") }];
                if may_upload {
                    buttons.push(DialogButton::neutral("Upload to GitHub").enabled(changed && !up_busy));
                }
                buttons.push(DialogButton::neutral("Close"));
                match dialog_buttons(ui, &buttons) {
                    Some(0) => asked = Some(Asked::Pull { replace: false }),
                    Some(1) if may_upload => asked = Some(Asked::Upload),
                    Some(_) => asked = Some(Asked::Close),
                    None if escape => asked = Some(Asked::Close),
                    None => {}
                }
            }
            PanelStep::Replace => {
                text(ui, lang.tr("This device's copy has changes not uploaded to GitHub."), t.warning);
                text(ui, lang.tr("Downloading it again replaces those changes."), t.text_dim);
                ui.add_space(8.0);
                match dialog_buttons(ui, &[DialogButton::discard("Download from GitHub"), DialogButton::neutral("Cancel")]) {
                    Some(0) => asked = Some(Asked::Pull { replace: true }),
                    Some(_) => asked = Some(Asked::Back),
                    None if escape => asked = Some(Asked::Back),
                    None => {}
                }
            }
            PanelStep::Fetching => {
                busy(ui, &lang.tr("Downloading {name} again…").replace("{name}", origin.name()), &t);
                if dialog_buttons(ui, &[DialogButton::neutral("Close")]).is_some() || escape {
                    asked = Some(Asked::Close);
                }
            }
            PanelStep::Failed(e) => {
                text(ui, &e.text(lang), t.danger);
                ui.add_space(8.0);
                match dialog_buttons(ui, &[DialogButton::neutral("Download again"), DialogButton::neutral("Close")]) {
                    Some(0) => asked = Some(Asked::Pull { replace: false }),
                    Some(_) => asked = Some(Asked::Close),
                    None if escape => asked = Some(Asked::Close),
                    None => {}
                }
            }
        }
    });
    match asked {
        Some(Asked::Pull { replace }) => pull(app, ctx, replace),
        Some(Asked::Upload) => {
            st.sync = None;
            ask_upload(app);
        }
        Some(Asked::Check) => st.check(ctx, 0),
        Some(Asked::Back) => {
            if let Some(panel) = st.sync.as_mut() {
                panel.step = PanelStep::Status;
            }
        }
        Some(Asked::Close) => st.sync = None,
        None => {}
    }
}

/// Upload, pressed: the copy saved if it has changes not saved, then sent on a thread as one
/// commit over the blob it came from.
fn send(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(up) = app.github.as_ref().and_then(|st| st.upload.as_ref()) else { return };
    let (copy, origin, message) = (up.copy.clone(), up.origin.clone(), up.message.trim().to_string());
    // The file is what goes: what isn't saved is saved first (and goes with this upload, not after
    // it as a save does, [`auto_push`]).
    let step = if app.session.active().is_some_and(|d| d.path.as_deref() == Some(copy.as_str()) && d.is_dirty())
        && let Err(e) = app.run("file.save", json!({}))
    {
        Step::Failed(Fail::new("The copy couldn't be saved ({detail}).", crate::clean_error(&e)))
    } else {
        // Saved for this upload: not queued again as a save ([`auto_push`]).
        if let Some(st) = app.github.as_mut()
            && let Some(blob) = st.blob_of(&copy)
        {
            st.open_blobs.insert(copy.clone(), blob);
        }
        sending(app, &copy, &origin, message, ctx)
    };
    if let Some(up) = app.github.as_mut().and_then(|st| st.upload.as_mut()) {
        up.step = step;
    }
}

/// Where an upload of the copy at `copy` (its file as saved) goes once started ([`send`],
/// [`auto_push`]).
fn sending(app: &mut SheetApp, copy: &str, origin: &Origin, message: String, ctx: &egui::Context) -> Step {
    let bytes = match std::fs::read(copy) {
        Ok(b) => b,
        Err(e) => return Step::Failed(Fail::new("The copy couldn't be read ({detail}).", e.to_string())),
    };
    let sha = blob_sha(&bytes);
    if sha == origin.sha {
        return Step::Same;
    }
    let Some(st) = app.github.as_ref() else { return Step::Asking };
    let (url, token) = (contents_url(&st.api, &origin.place(), &origin.path), st.settings.token.clone());
    let body = json!({
        "message": message,
        "content": monun_engine::io::base64_encode(&bytes),
        "branch": origin.branch,
        "sha": origin.sha,
    });
    let slot: Slot<String> = Arc::default();
    // GitHub names the blob as Git does: the name made here, should its answer not say.
    match spawn(slot.clone(), ctx.clone(), move || put(&url, &token, &body).map(|answer| uploaded(&answer).unwrap_or(sha))) {
        Ok(()) => Step::Sending(slot),
        Err(e) => Step::Failed(e),
    }
}

/// What a button of Upload's dialog asked for.
enum Pressed {
    Send,
    Close,
    Again,
}

/// The GitHub dialogs over the files, while one is asked for: GitHub's window, Upload to GitHub.
pub fn dialog(app: &mut SheetApp, ctx: &egui::Context) {
    sync_dialog(app, ctx);
    upload_dialog(app, ctx);
}

/// Upload to GitHub's dialog, while it is asked for: the commit's message, then how it went.
fn upload_dialog(app: &mut SheetApp, ctx: &egui::Context) {
    let lang = app.ui.language;
    let unsaved = app.session.active().is_some_and(|d| d.is_dirty());
    let Some(st) = app.github.as_mut() else { return };
    let Some(up) = st.upload.as_mut().filter(|u| !u.quiet) else { return };
    let t = Tokens::get(ctx);
    let mut pressed = None;
    let width = (ctx.content_rect().width() - 48.0).clamp(240.0, 400.0);
    egui::Modal::new(egui::Id::unique("monun.github.upload")).show(ctx, |ui| {
        ui.set_width(width);
        ui.label(RichText::new(lang.tr("Upload to GitHub")).font(theme::ui_bold(16.0)).color(t.text));
        let place = format!("{}/{} · {}", up.origin.owner, up.origin.repo, up.origin.branch);
        ui.label(RichText::new(place).font(theme::ui_font(12.5)).color(t.text_dim));
        ui.label(RichText::new(&up.origin.path).font(theme::ui_font(13.0)).color(t.text));
        ui.add_space(8.0);
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let name = up.origin.name().to_string();
        let text = |ui: &mut Ui, s: &str, color: egui::Color32| {
            ui.add(egui::Label::new(RichText::new(s).font(theme::ui_font(13.0)).color(color)).wrap());
        };
        match &up.step {
            Step::Asking => {
                ui.label(RichText::new(lang.tr("Commit message")).font(theme::ui_font(13.0)).color(t.text_dim));
                let edit = egui::TextEdit::multiline(&mut up.message).desired_rows(2).desired_width(f32::INFINITY).font(theme::ui_font(14.0));
                ui.add(edit).accessible_name(lang.tr("Commit message"));
                if unsaved {
                    text(ui, lang.tr("Changes not saved yet are saved first."), t.text_dim);
                }
                ui.add_space(8.0);
                let ready = !up.message.trim().is_empty();
                match dialog_buttons(ui, &[DialogButton::confirm("Upload").enabled(ready), DialogButton::neutral("Cancel")]) {
                    Some(0) => pressed = Some(Pressed::Send),
                    Some(_) => pressed = Some(Pressed::Close),
                    None if escape => pressed = Some(Pressed::Close),
                    None => {}
                }
            }
            Step::Sending(_) => busy(ui, lang.tr("Uploading…"), &t),
            Step::Fetching => busy(ui, &lang.tr("Downloading {name} again…").replace("{name}", &name), &t),
            Step::Same | Step::Failed(_) => {
                match &up.step {
                    Step::Failed(e) => text(ui, &e.text(lang), t.danger),
                    _ => text(ui, lang.tr("Nothing to upload: this copy is as GitHub has it."), t.text),
                }
                ui.add_space(8.0);
                if dialog_buttons(ui, &[DialogButton::confirm("OK")]).is_some() || escape {
                    pressed = Some(Pressed::Close);
                }
            }
            Step::Conflict => {
                let said = lang
                    .tr("{name} changed on GitHub after this copy was downloaded, so nothing was uploaded: the change made there isn't overwritten.");
                text(ui, &said.replace("{name}", &name), t.danger);
                ui.add_space(4.0);
                text(ui, lang.tr("Download it again for GitHub's version (the changes made here are lost), or keep this copy as it is."), t.text_dim);
                ui.add_space(8.0);
                match dialog_buttons(ui, &[DialogButton::discard("Download again"), DialogButton::neutral("Keep this copy")]) {
                    Some(0) => pressed = Some(Pressed::Again),
                    Some(_) => pressed = Some(Pressed::Close),
                    None if escape => pressed = Some(Pressed::Close),
                    None => {}
                }
            }
        }
    });
    match pressed {
        Some(Pressed::Send) => send(app, ctx),
        Some(Pressed::Close) => st.upload = None,
        Some(Pressed::Again) => {
            let Some(up) = st.upload.as_ref() else { return };
            let (place, path) = (up.origin.place(), up.origin.path.clone());
            let step = match st.fetch(place, &path, ctx) {
                Ok(()) => Step::Fetching,
                Err(e) => Step::Failed(e),
            };
            if let Some(up) = st.upload.as_mut() {
                up.step = step;
            }
        }
        None => {}
    }
}

/// Back, pressed while the files are listed over the open files: the list closes, as a phone's
/// back closes what was opened over the page (GitHub's window and the memo panel first). Whether
/// it did.
pub(crate) fn back_to_files(app: &mut SheetApp) -> bool {
    let files_open = app.session.active().is_some();
    let memos = crate::panes::memos_shown(app) && crate::panes::memo_allowed(app);
    match app.github.as_mut() {
        // An upload on its way stays, its dialog with it: back does nothing meanwhile.
        Some(st) if st.upload.as_ref().is_some_and(|u| !u.quiet && matches!(u.step, Step::Sending(_))) => true,
        // GitHub's window or the upload's dialog closes first (a download goes on, and so does
        // an upload made as a copy was saved, which shows none).
        Some(st) if st.sync.is_some() || st.upload.as_ref().is_some_and(|u| !u.quiet) => {
            st.sync = None;
            if st.upload.as_ref().is_some_and(|u| !u.quiet) {
                st.upload = None;
            }
            true
        }
        // Then the memo panel.
        Some(_) if memos => {
            app.run_or_alert("review.showComments", json!({"on": false}));
            true
        }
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

/// What a file's row of the list says at its right: its size, and for a file downloaded here when
/// it was, or that it changed on GitHub since (then `true`: said in the warning colour).
fn aside(st: &State, e: &Entry, lang: crate::i18n::Language, now: u64) -> (String, bool) {
    let size = size_text(e.size);
    let copy = copy_path(&st.cache, &st.settings, &e.path).map(|c| c.to_string_lossy().into_owned());
    match copy.as_deref().and_then(|c| st.origins.get(c)) {
        Some(o) if !e.sha.is_empty() && e.sha != o.sha => (format!("{size} · {}", lang.tr("newer on GitHub")), true),
        Some(o) => match ago(lang, o.fetched.max(o.pushed), now) {
            Some(when) => (format!("{size} · {}", lang.tr("downloaded {when}").replace("{when}", &when)), false),
            None => (size, false),
        },
        None => (size, false),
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
    /// The file held ([`State::held`]): its copy opened as it is, or the file downloaded again
    /// over it.
    OpenHere(String),
    Replace(String),
    Folder(String),
    List,
}

/// The browser, in the start page's place: the settings while there are none (or asked for),
/// else the folder's files, a file opened by a tap.
pub fn page(app: &mut SheetApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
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
        Some(Act::Open(path)) => tap(app, &path, &ctx),
        Some(Act::OpenHere(path)) => {
            if let Some(copy) = copy_path(&st.cache, &st.settings, &path) {
                open_here(app, &copy.to_string_lossy());
            }
        }
        Some(Act::Replace(path)) => {
            st.held = None;
            let place = st.settings.clone();
            st.error = st.fetch(place, &path, &ctx).err();
        }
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
        "A fine-grained token for this repository alone, kept on this device: Contents: Read-only to read its files, or Read and write to upload changes too (on a wide screen such as Samsung DeX).",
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
                st.held = None;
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
    if let Some(Job::File(_, path, _)) = &st.job {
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
    if let Some(path) = &st.held {
        held(ui, path, (lang, t), act);
    }
    let Some(tree) = &st.tree else { return };
    let finding = !st.find.trim().is_empty();
    if !finding {
        crumbs(ui, &st.settings.repo, &st.folder, t, act);
    }
    let rows = if finding { found(tree, &st.find) } else { listing(tree, &st.folder) };
    if !finding && !st.folder.is_empty() {
        let up = st.folder.rsplit_once('/').map_or(String::new(), |(up, _)| up.to_string());
        if row(ui, (Icon::Back, "..", "", t.text_dim), width, t).clicked() {
            *act = Some(Act::Folder(up));
        }
    }
    let now = now();
    for e in &rows {
        let (icon, (aside, newer)) = if e.dir { (Icon::Folder, (String::new(), false)) } else { (file_icon(e.name()), aside(st, e, lang, now)) };
        let name = if finding { e.path.as_str() } else { e.name() };
        let aside_color = if newer { t.warning } else { t.text_dim };
        if row(ui, (icon, name, &aside, aside_color), width, t).clicked() {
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

/// The file `path` tapped while its copy holds changes not uploaded: open the copy as it is, or
/// download the file again over it.
fn held(ui: &mut Ui, path: &str, (lang, t): (crate::i18n::Language, &Tokens), act: &mut Option<Act>) {
    let frame = egui::Frame::new().fill(t.notice_warn_bg).stroke(Stroke::new(1.0, t.notice_warn_border)).corner_radius(6.0).inner_margin(10.0);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let name = path.rsplit('/').next().unwrap_or(path);
        ui.label(RichText::new(name).font(theme::ui_bold(14.0)).color(t.text));
        let said = lang.tr("This device's copy has changes not uploaded to GitHub.");
        ui.add(egui::Label::new(RichText::new(said).font(theme::ui_font(13.0)).color(t.text)).wrap());
        let lost = lang.tr("Downloading it again replaces those changes.");
        ui.add(egui::Label::new(RichText::new(lost).font(theme::ui_font(12.5)).color(t.text_dim)).wrap());
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(lang.tr("Open this device's copy")).clicked() {
                *act = Some(Act::OpenHere(path.to_string()));
            }
            if ui.button(lang.tr("Download from GitHub")).clicked() {
                *act = Some(Act::Replace(path.to_string()));
            }
        });
    });
    ui.add_space(8.0);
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
fn row(ui: &mut Ui, (icon, name, aside, aside_color): (Icon, &str, &str, egui::Color32), width: f32, t: &Tokens) -> egui::Response {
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
        let g = ui.painter().layout_no_wrap(aside.to_string(), theme::ui_font(12.0), aside_color);
        let w = g.size().x;
        ui.painter().galley(pos2(r.right() - 8.0 - w, r.center().y - g.size().y / 2.0), g, aside_color);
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
        assert_eq!(contents_url("https://api.github.com", &s, "docs/a b.md"), "https://api.github.com/repos/someone/notes/contents/docs/a%20b.md");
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
        let e = |path: &str, dir: bool| Entry { path: path.into(), dir, ..Entry::default() };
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
    fn a_tree_gives_each_files_blob() {
        let body = br#"{"tree":[{"path":"a.md","type":"blob","size":3,"sha":"abc"},{"path":"d","type":"tree","sha":"def"}]}"#;
        let (tree, _) = parse_tree(body).unwrap_or_default();
        assert_eq!(tree.iter().map(|e| e.sha.as_str()).collect::<Vec<_>>(), ["abc", ""], "a folder's is no file's");
    }

    #[test]
    fn times_read_as_how_long_ago() {
        let en = crate::i18n::Language::En;
        assert_eq!(ago(en, 0, 1000), None, "never");
        assert_eq!(ago(en, 1000, 1030).as_deref(), Some("just now"));
        assert_eq!(ago(en, 1000, 1000 + 5 * 60).as_deref(), Some("5 min ago"));
        assert_eq!(ago(en, 1000, 1000 + 3 * 3600).as_deref(), Some("3 h ago"));
        assert_eq!(ago(en, 1000, 1000 + 2 * 86_400).as_deref(), Some("2 d ago"));
    }

    #[test]
    fn a_copy_stands_against_github_as_the_listing_says() {
        let cache = std::env::temp_dir().join(format!("monun-github-stand-{}", std::process::id()));
        let mut st = State::new(settings(), cache.clone());
        let origin = Origin::new(&settings(), "a.md", "old".into());
        assert_eq!(st.remote(&origin), Remote::Unknown, "not listed yet");
        let entry = |sha: &str| Entry { path: "a.md".into(), size: 2048, sha: sha.into(), ..Entry::default() };
        st.tree = Some(vec![entry("old")]);
        assert_eq!(st.remote(&origin), Remote::Same);
        st.tree = Some(vec![entry("new")]);
        assert_eq!(st.remote(&origin), Remote::Newer);
        st.tree = Some(vec![]);
        assert_eq!(st.remote(&origin), Remote::Gone);
        let elsewhere = Origin { repo: "other".into(), ..origin.clone() };
        assert_eq!(st.remote(&elsewhere), Remote::Unknown, "another repository's");
        // The list's row says it too.
        let copy = copy_path(&cache, &settings(), "a.md").map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
        st.origins.insert(copy, origin);
        let en = crate::i18n::Language::En;
        assert_eq!(aside(&st, &entry("new"), en, now()), ("2 KB · newer on GitHub".into(), true));
        assert_eq!(aside(&st, &entry("old"), en, now()), ("2 KB · downloaded just now".into(), false));
        assert_eq!(aside(&st, &Entry { path: "b.md".into(), size: 5, ..Entry::default() }, en, now()), ("5 B".into(), false));
    }

    #[test]
    fn whether_a_copys_file_changed_is_worked_out_again_as_it_changes() {
        let cache = std::env::temp_dir().join(format!("monun-github-local-{}", std::process::id()));
        let mut st = State::new(settings(), cache.clone());
        let copy = cache.join("x.md");
        let _ = std::fs::create_dir_all(&cache);
        let _ = std::fs::write(&copy, "one");
        let copy = copy.to_string_lossy().into_owned();
        st.set_origin(copy.clone(), Origin::new(&settings(), "x.md", blob_sha(b"one")));
        assert!(!st.file_changed(&copy));
        let _ = std::fs::write(&copy, "one and two");
        assert!(st.file_changed(&copy), "a new size");
        st.set_origin(copy.clone(), Origin::new(&settings(), "x.md", blob_sha(b"one and two")));
        assert!(!st.file_changed(&copy), "uploaded: as GitHub has it again");
        assert_eq!(st.blob_of(&copy), Some(blob_sha(b"one and two")));
        let _ = std::fs::remove_file(&copy);
        assert_eq!(st.blob_of(&copy), None, "gone");
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn a_file_is_named_as_git_names_its_blob() {
        // What `git hash-object` says of each.
        assert_eq!(blob_sha(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(blob_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    }

    #[test]
    fn githubs_answers_to_an_upload_are_told_apart() {
        let body = |message: &str| serde_json::to_vec(&json!({"message": message})).unwrap_or_default();
        assert_eq!(judge(201, b"{}".to_vec(), true), Ok(b"{}".to_vec()));
        let stale = judge(409, body("docs/plan.md does not match 593e1d70e9661dda5e6d66d13a3ab6f876a522c7"), true);
        assert_eq!(stale.map_err(|e| e.sentence), Err(CONFLICT));
        assert_eq!(judge(422, body("Invalid request.\n\n\"sha\" wasn't supplied."), true).map_err(|e| e.sentence), Err(CONFLICT));
        // A branch whose rules want a pull request says so: it is no change made on GitHub.
        let ruled = judge(409, body("Repository rule violations found"), true).map_err(|e| e.text(crate::i18n::Language::En));
        assert_eq!(ruled, Err("GitHub answered 409 Repository rule violations found.".into()));
        let read_only = judge(403, body("Resource not accessible by personal access token"), true).map_err(|e| e.sentence);
        assert!(read_only.is_err_and(|s| s.contains("Read and write")));
        // Reading, a 409 is only an answer.
        assert!(judge(409, body(""), false).is_err_and(|e| e.sentence == "GitHub answered {detail}."));
        assert_eq!(uploaded(br#"{"content":{"sha":"abc"},"commit":{"sha":"def"}}"#), Some("abc".into()));
        assert_eq!(uploaded(b"{}"), None);
    }

    #[test]
    fn where_copies_came_from_is_kept_beside_them() {
        let cache = std::env::temp_dir().join(format!("monun-github-origins-{}", std::process::id()));
        let mut st = State::new(settings(), cache.clone());
        let copy = cache.join("someone").join("notes").join("main").join("a.md").to_string_lossy().into_owned();
        st.origins.insert(copy.clone(), Origin::new(&settings(), "a.md", blob_sha(b"x")));
        st.keep_origins();
        let again = State::new(settings(), cache.clone());
        assert_eq!(again.origin(&copy).map(|o| (o.path.as_str(), o.branch.as_str())), Some(("a.md", "main")));
        let _ = std::fs::remove_dir_all(&cache);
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
