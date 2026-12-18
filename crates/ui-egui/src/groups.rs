//! File groups, with file tabs ([`SheetApp::file_tabs`]): a named set of files worked on together
//! (one job, such as SFR001), the way a Visual Studio solution keeps its open documents. The group
//! button in the title bar switches between them: the files of the group in use close (unsaved
//! changes are asked about once, for all of them) and the other group's files open as they were
//! left. A new group starts empty. The group in use follows its tabs as files open and close, and
//! its files open again the next time 모눈 starts.

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use egui::{Align2, Rect, Sense, Ui, pos2, vec2};

use monun_engine::docs::TextKind;

use crate::SheetApp;
use crate::dialogs::Dialog;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};
use crate::widgets::DialogButton;

/// One group: its name and the files that were open in it, in tab order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileGroup {
    pub name: String,
    /// The files' paths, in tab order. A file never saved has none, so it is not kept.
    pub files: Vec<String>,
    /// The file whose tab was in front.
    pub active: Option<String>,
    /// When it last became the group in use (milliseconds since 1970), for Most Recently Used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    /// Its folders ([`crate::group_folders`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<crate::group_folders::Folder>,
    /// The folder each of its files sits in (path → folder id); a file not here sits at the top.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub placed: std::collections::BTreeMap<String, u64>,
    /// The environment its API requests read their folders' variables in (`Dev`, `Prod`;
    /// [`crate::group_folders::Folder::envs`]), as chosen at a request's line: this PC's, never in
    /// a project's file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
}

/// The order the group panel and the group menu list the groups in (the panel's Sort button).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupOrder {
    /// The order they are kept in: as made, then as dragged (or moved up and down).
    #[default]
    Custom,
    /// By name, a number by its value (REQ-9 before REQ-10).
    Name,
    /// The group in use first, then the others by when they were last in use.
    Recent,
}

/// The order the group panel lists a group's files in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileOrder {
    /// As their tabs are.
    #[default]
    Tabs,
    /// By name.
    Name,
    /// By type (the extension), then by name.
    Kind,
}

/// Reads a saved order; one this version doesn't know reads as the default.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    let v = Json::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

/// Compares two names the way a person sorts them: letters regardless of case, a run of digits by
/// its value (REQ-9 before REQ-10), Hangul in 가나다 order (its code points are in that order).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    fn digits(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
        let mut run = String::new();
        while let Some(c) = it.next_if(char::is_ascii_digit) {
            run.push(c);
        }
        run
    }
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let order = match (x.peek().copied(), y.peek().copied()) {
            // Alike but for case or leading zeros: in a fixed order all the same.
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (m, n) = (digits(&mut x), digits(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                m.len().cmp(&n.len()).then_with(|| m.cmp(n))
            }
            (Some(c), Some(d)) => {
                x.next();
                y.next();
                c.to_lowercase().cmp(d.to_lowercase())
            }
        };
        if order != Equal {
            return order;
        }
    }
}

/// The groups in the order the panel and the group menu list them ([`UiState::group_order`]).
///
/// [`UiState::group_order`]: crate::UiState::group_order
pub fn ordered(app: &SheetApp) -> Vec<FileGroup> {
    let mut groups = app.ui.groups.clone();
    match group_order(app) {
        GroupOrder::Custom => {}
        GroupOrder::Name => groups.sort_by(|a, b| natural_cmp(&a.name, &b.name)),
        GroupOrder::Recent => {
            let current = &app.ui.group;
            groups.sort_by_key(|g| std::cmp::Reverse(if &g.name == current { u64::MAX } else { g.used.unwrap_or(0) }));
        }
    }
    groups
}

/// Whether the groups and files are listed only in a fixed order, by name, type or use, never in
/// one of the user's own: in the Android app ([`SheetApp::github`]), where a finger scrolling the
/// panel would drag a row to another place. Nothing there drags.
pub(crate) fn fixed_order(app: &SheetApp) -> bool {
    app.github.is_some()
}

/// The order the groups are listed in: by name where only a fixed order is ([`fixed_order`]) and
/// Your Own Order is set.
pub(crate) fn group_order(app: &SheetApp) -> GroupOrder {
    match app.ui.group_order {
        GroupOrder::Custom if fixed_order(app) => GroupOrder::Name,
        order => order,
    }
}

/// The order a group's files are listed in: by name where only a fixed order is ([`fixed_order`])
/// and Your Own Order is set.
pub(crate) fn file_order(app: &SheetApp) -> FileOrder {
    match app.ui.file_order {
        FileOrder::Tabs if fixed_order(app) => FileOrder::Name,
        order => order,
    }
}

/// A path's file name.
fn file_name(path: &str) -> &str {
    std::path::Path::new(path).file_name().and_then(std::ffi::OsStr::to_str).unwrap_or(path)
}

/// A group's files in the order the panel lists them.
pub fn ordered_files(files: &[String], order: FileOrder) -> Vec<String> {
    let kind = |p: &str| std::path::Path::new(p).extension().and_then(std::ffi::OsStr::to_str).unwrap_or_default().to_lowercase();
    let mut files = files.to_vec();
    match order {
        FileOrder::Tabs => {}
        FileOrder::Name => files.sort_by(|a, b| natural_cmp(file_name(a), file_name(b))),
        FileOrder::Kind => files.sort_by(|a, b| kind(a).cmp(&kind(b)).then_with(|| natural_cmp(file_name(a), file_name(b)))),
    }
    files
}

/// Notes that the group `name` is the one in use from now, for Most Recently Used.
fn touch(app: &mut SheetApp, name: &str) {
    let now = crate::now_ms().max(0.0) as u64;
    if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == name) {
        g.used = Some(now);
    }
}

/// Moves the group `name` to place `to` in the order the groups are kept in (Your Own Order).
fn reorder(app: &mut SheetApp, name: &str, to: usize) {
    let Some(from) = app.ui.groups.iter().position(|g| g.name == name) else { return };
    let g = app.ui.groups.remove(from);
    let to = to.min(app.ui.groups.len());
    app.ui.groups.insert(to, g);
    persist(app);
}

/// Where a switch goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A group kept already.
    Group(String),
    /// A new group: empty, or (`take`) with the files open now.
    New { name: String, take: bool },
    /// Another project ([`crate::projects`]; `None`: This PC), at the group this PC last used in it.
    Project(Option<String>),
}

/// The longest group name.
const NAME_MAX: usize = 60;

/// The widest a group's name is drawn on the button.
const NAME_MAX_W: f32 = 160.0;

/// The index of the group in use, made (as the Default group) the first time one is needed. A
/// saved name no group has any more falls back to the first group.
fn ensure(app: &mut SheetApp) -> usize {
    if let Some(i) = app.ui.groups.iter().position(|g| g.name == app.ui.group) {
        return i;
    }
    if app.ui.groups.is_empty() {
        let name = app.ui.language.tr("Default group").to_string();
        app.ui.groups.push(FileGroup { name, ..FileGroup::default() });
    }
    app.ui.group = app.ui.groups.first().map(|g| g.name.clone()).unwrap_or_default();
    0
}

/// The name of the group in use.
pub fn current(app: &mut SheetApp) -> String {
    let i = ensure(app);
    app.ui.groups.get(i).map(|g| g.name.clone()).unwrap_or_default()
}

/// The open files' paths in tab order, and the one in front.
fn open_files(app: &SheetApp) -> (Vec<String>, Option<String>) {
    let mut files: Vec<String> = Vec::new();
    for w in app.session.windows() {
        if let Some(path) = app.session.documents().iter().find(|d| d.uid == w.doc_uid).and_then(|d| d.path.clone())
            && !files.contains(&path)
        {
            files.push(path);
        }
    }
    (files, app.session.active().and_then(|d| d.path.clone()))
}

/// Keeps the group in use in step with the tabs (every frame, with file tabs). While quitting asks
/// about unsaved files it holds still: the files it closes stay in the group.
pub(crate) fn sync(app: &mut SheetApp) {
    if app.groups_frozen {
        let asking = app.dialog.as_ref().is_some_and(|d| d.name() == "saveChanges");
        if asking || app.allow_close {
            return;
        }
        // The quit was cancelled.
        app.groups_frozen = false;
    }
    // A repository's project (the Android app's) is only read: its groups keep their files, open
    // or not.
    if crate::github::repo_project(app) {
        return;
    }
    if !app.project_arrivals.is_empty() {
        open_arrivals(app);
    }
    let (files, active) = open_files(app);
    let i = ensure(app);
    // A file saved under a new name keeps its folder; one never saved goes to its folder now.
    let mut changed = crate::group_folders::follow_documents(app, i);
    if let Some(g) = app.ui.groups.get_mut(i)
        && (g.files != files || g.active != active)
    {
        if g.files != files {
            changed = true;
            g.files = files;
            g.tidy_folders();
        }
        g.active = active;
    }
    // A project of the root keeps its groups' files in its own file (which is in front stays here).
    if changed {
        crate::projects::save_current(app);
    }
}

/// Opens the files of the group in use, as they were left (the desktop app at start, before the
/// files it was asked to open).
pub fn restore(app: &mut SheetApp) {
    crate::projects::at_start(app);
    let i = ensure(app);
    if let Some(g) = app.ui.groups.get(i).cloned() {
        open_group(app, &g);
    }
}

/// Opens a group's files in its tab order, the one that was in front in front again. A file that
/// can't be opened (moved, deleted, password-protected, on another PC) is taken out of the group
/// (the group follows its tabs, a project of the root's too) and named in a message.
fn open_group(app: &mut SheetApp, g: &FileGroup) {
    // A repository's project's files open one by one as they are tapped, each fetched first.
    if crate::github::repo_project(app) {
        return;
    }
    let mut missing = Vec::new();
    for path in &g.files {
        if app.session.documents().iter().any(|d| d.path.as_deref() == Some(path.as_str())) {
            continue;
        }
        if app.run("file.open", json!({"path": path})).is_err() {
            missing.push(path.clone());
        }
    }
    if let Some(active) = &g.active
        && let Some(i) = app.session.documents().iter().position(|d| d.path.as_deref() == Some(active.as_str()))
    {
        app.session.set_active(i);
    }
    app.follow_active_window();
    app.after_engine();
    // On Android (copies of a repository's files) a copy gone is simply listed no more.
    if app.github.is_none() {
        tell_missing(app, &missing);
    }
}

/// Says which of a group's files could not be opened (and so were taken out of it).
fn tell_missing(app: &mut SheetApp, missing: &[String]) {
    if missing.is_empty() {
        return;
    }
    let lang = app.ui.language;
    let mut text = format!("{}\n\n{}", lang.tr("These files of the group could not be opened, so they were taken out of it:"), missing.join("\n"));
    // A message already up (why a project gave way) comes first.
    if let Some((_, earlier)) = app.message.take() {
        text = format!("{earlier}\n\n{text}");
    }
    app.message = Some((lang.tr("Monun").to_string(), text));
}

/// Opens the files added outside 모눈 to the group in use ([`SheetApp::project_arrivals`]) as tabs,
/// behind the file in front, which stays in front. One that can't be opened is taken out of the
/// group and named in a message; those of a group no longer in use stay in its list only.
fn open_arrivals(app: &mut SheetApp) {
    let arrivals = std::mem::take(&mut app.project_arrivals);
    let front = app.session.active().map(|d| d.uid);
    let mut missing = Vec::new();
    for (group, path) in arrivals {
        if group != app.ui.group || app.session.documents().iter().any(|d| d.path.as_deref() == Some(path.as_str())) {
            continue;
        }
        if app.run("file.open", json!({"path": path})).is_err() {
            missing.push(path);
        }
    }
    if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == app.ui.group) {
        g.files.retain(|f| !missing.contains(f));
        g.placed.retain(|f, _| !missing.contains(f));
    }
    if let Some(i) = front.and_then(|uid| app.session.documents().iter().position(|d| d.uid == uid)) {
        app.session.set_active(i);
    }
    app.follow_active_window();
    app.after_engine();
    tell_missing(app, &missing);
}

/// Writes the groups now (the desktop's `ui.json`, and a project of the root's own file), so a
/// change outlasts a crash.
pub(crate) fn persist(app: &mut SheetApp) {
    crate::projects::save_current(app);
    if let Some(save) = &app.services.save_ui {
        save(&app.ui);
    }
}

/// Goes to `target`: a cell or document being typed is entered first, and unsaved files are asked
/// about (Save, Don't Save, Cancel) before anything closes. A new group taking the open files
/// along closes nothing.
pub fn switch(app: &mut SheetApp, target: Target) {
    switch_then_delete(app, target, None);
}

/// Goes to `target` as [`switch`] does, then deletes the group `delete` (the one left, when Delete
/// Group was chosen for the group in use). Cancelled, nothing is deleted.
fn switch_then_delete(app: &mut SheetApp, target: Target, delete: Option<String>) {
    if let Err(e) = app.settle_drafts() {
        app.alert(e);
        return;
    }
    // A project that can't be read is said so before anything is asked or closed.
    if let Target::Project(Some(name)) = &target
        && let Err(e) = crate::projects::open(app, name)
    {
        app.alert(e);
        return;
    }
    if let Target::New { name, take: true } = &target {
        sync(app);
        let i = ensure(app);
        let files = app.ui.groups.get_mut(i).map(std::mem::take).unwrap_or_default();
        let used = files.used;
        app.ui.groups.push(FileGroup { name: name.clone(), ..files });
        if let Some(left) = app.ui.groups.get_mut(i) {
            left.name = app.ui.group.clone();
            left.used = used;
        }
        app.ui.group = name.clone();
        touch(app, name);
        persist(app);
        return;
    }
    let unsaved: Vec<String> = app.session.documents().iter().filter(|d| d.is_dirty()).map(|d| d.display_title()).collect();
    if unsaved.is_empty() {
        go(app, &target);
        delete_left(app, delete);
    } else {
        let (name, new, project) = match &target {
            Target::Group(name) => (name.clone(), false, false),
            Target::New { name, .. } => (name.clone(), true, false),
            Target::Project(name) => (name.clone().unwrap_or_default(), false, true),
        };
        app.open_dialog("switchGroup", json!({"target": name, "new": new, "project": project, "files": unsaved, "delete": delete}));
    }
}

/// Deletes the group left behind by a switch (Delete Group on the group in use); never the group
/// in use, should the switch not have happened.
fn delete_left(app: &mut SheetApp, delete: Option<String>) {
    if let Some(name) = delete
        && name != app.ui.group
    {
        app.ui.groups.retain(|g| g.name != name);
        persist(app);
    }
}

/// Where Delete Group on the group in use goes: the group listed after it, or else the one before.
fn neighbour(app: &SheetApp, name: &str) -> Option<String> {
    let list = ordered(app);
    let i = list.iter().position(|g| g.name == name)?;
    list.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| list.get(j))).map(|g| g.name.clone())
}

/// Takes the file `path` out of the group `group`; the file itself stays where it is. In the group
/// in use that closes it (asking first about unsaved changes): the group follows its tabs.
fn remove_file(app: &mut SheetApp, group: &str, path: &str) {
    if group == app.ui.group {
        let uid = app.session.documents().iter().find(|d| d.path.as_deref() == Some(path)).map(|d| d.uid);
        if let Some(window) = uid.and_then(|uid| app.session.doc_window(uid)) {
            app.enter_window(window);
            app.run_or_alert("file.close", json!({"document": true}));
            return;
        }
    }
    if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == group) {
        g.files.retain(|f| f != path);
        g.placed.remove(path);
        if g.active.as_deref() == Some(path) {
            g.active = None;
        }
    }
    persist(app);
}

/// Closes every file, then opens the target group's files (none for a new group). A project is
/// read first: one that can't be leaves everything as it was.
fn go(app: &mut SheetApp, target: &Target) {
    let opened = match target {
        Target::Project(Some(name)) => match crate::projects::open(app, name) {
            Ok(o) => Some(o),
            Err(e) => {
                app.alert(e);
                return;
            }
        },
        _ => None,
    };
    sync(app);
    // The project file read again first: a file added to a group outside 모눈 since it was read (a
    // script putting its report there) opens with that group.
    crate::projects::save_current(app);
    app.backstage = None;
    // Each close takes the workbook in front with all its windows.
    for _ in 0..app.session.documents().len() {
        if app.session.active().is_none() || app.run("file.close", json!({"force": true, "document": true})).is_err() {
            break;
        }
    }
    let group = match target {
        Target::Group(name) => app.ui.groups.iter().find(|g| &g.name == name).cloned(),
        Target::New { name, .. } => {
            let g = FileGroup { name: name.clone(), ..FileGroup::default() };
            app.ui.groups.push(g.clone());
            Some(g)
        }
        Target::Project(name) => {
            crate::projects::swap(app, name.clone(), opened);
            let i = ensure(app);
            app.ui.groups.get(i).cloned()
        }
    };
    if let Some(g) = group {
        app.ui.group = g.name.clone();
        touch(app, &g.name);
        open_group(app, &g);
    }
    sync(app);
    persist(app);
}

/// Saves every file with unsaved changes, asking where for one never saved. `false` when one is
/// still unsaved (its Save As was cancelled, or saving failed).
fn save_all(app: &mut SheetApp) -> bool {
    let unsaved: Vec<u64> = app.session.documents().iter().filter(|d| d.is_dirty()).map(|d| d.uid).collect();
    for uid in unsaved {
        let Some(window) = app.session.doc_window(uid) else { continue };
        app.enter_window(window);
        app.run_or_alert("file.save", json!({}));
        if app.session.documents().iter().any(|d| d.uid == uid && d.is_dirty()) {
            return false;
        }
    }
    true
}

/// A group name typed into New Group or Rename Group, trimmed; the reason it can't be used, if any.
fn check_name(app: &SheetApp, name: &str, renaming: Option<&str>) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name for the group.");
    }
    if name.chars().count() > NAME_MAX {
        return Err("A group name has at most 60 characters.");
    }
    if app.ui.groups.iter().any(|g| Some(g.name.as_str()) != renaming && g.name.eq_ignore_ascii_case(name)) {
        return Err("There is already a group with this name.");
    }
    Ok(name.to_string())
}

/// The group button in the title bar, in place of Share: the group in use, and a menu to switch to
/// another group, make one, rename this one or delete another.
pub fn button(app: &mut SheetApp, ui: &mut Ui, t: &Tokens) {
    let lang = app.ui.language;
    let name = current(app);
    let font = theme::ui_font(12.5);
    let shown = crate::file_tabs::fit(ui, &name, &font, NAME_MAX_W);
    let tw = ui.painter().layout_no_wrap(shown.clone(), font.clone(), t.text).size().x;
    let (r, resp) = ui.allocate_exact_size(vec2(24.0 + tw + 18.0, 23.0), Sense::click());
    let label = lang.tr("Group: {name}").replace("{name}", &name);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 4.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let icon = Rect::from_center_size(pos2(r.left() + 12.0, r.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), icon, Icon::Folder, t.text_dim);
    ui.painter().text(pos2(icon.right() + 5.0, r.center().y), Align2::LEFT_CENTER, &shown, font, t.text);
    let arrow = Rect::from_center_size(pos2(r.right() - 8.0, r.center().y), vec2(9.0, 9.0));
    icons::paint(ui.painter(), arrow, Icon::Chevron, t.text_dim);
    let resp = resp.on_hover_text(lang.tr("Group: the set of files you work on together. Switching closes these files and opens the other group's."));
    egui::Popup::menu(&resp).show(|ui| menu(app, ui));
}

fn menu(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    ui.set_min_width(220.0);
    let current = current(app);
    let groups = ordered(app);
    let mut chosen = None;
    for g in &groups {
        let on = g.name == current;
        let count = lang.tr("{n} files").replace("{n}", &g.files.len().to_string());
        let text = egui::RichText::new(format!("{}    {count}", g.name));
        if ui.add(egui::Button::selectable(on, text)).clicked() && !on {
            chosen = Some(g.name.clone());
        }
    }
    ui.separator();
    if ui.button(lang.tr("New Group…")).clicked() {
        app.open_dialog("newGroup", json!({}));
    }
    if ui.button(lang.tr("Rename Group…")).clicked() {
        app.open_dialog("renameGroup", json!({"name": current}));
    }
    let others: Vec<String> = groups.iter().map(|g| g.name.clone()).filter(|n| *n != current).collect();
    if !others.is_empty() {
        ui.menu_button(lang.tr("Delete Group"), |ui| {
            for name in others {
                if ui.button(&name).clicked() {
                    app.open_dialog("deleteGroup", json!({"name": name}));
                }
            }
        });
    }
    if let Some(name) = chosen {
        ui.close();
        switch(app, Target::Group(name));
    }
}

/// What a click in the group panel asks for, done once the panel is drawn.
enum PanelAction {
    /// Go to this group.
    Switch(String),
    /// Show or hide a group's files.
    Fold(String),
    /// Show this file of another group: its group's files open with it in front.
    Open {
        group: String,
        path: String,
    },
    /// Show the file in this window (of the group in use).
    Activate(u64),
    /// Close this window's file, every file but this window's, or every file.
    Close(u64),
    CloseOthers(u64),
    CloseAll,
    /// Close these windows' files (the files picked).
    CloseThese(Vec<u64>),
    /// Open a group dialog (New, Rename, Delete).
    Dialog(&'static str, Json),
    /// Move a group to this place in Your Own Order.
    Reorder {
        name: String,
        to: usize,
    },
    /// Take these files out of their group.
    Remove {
        group: String,
        paths: Vec<String>,
    },
    /// Copy this group into another project (`None`: This PC).
    Send {
        group: String,
        project: Option<String>,
    },
    /// Put files of a group in a folder (`Some(None)`: at the group's top), and/or next to another
    /// of its files (`true`: before it) in the group's order, in the order given.
    Arrange {
        group: String,
        files: Vec<FileRef>,
        folder: Option<Option<u64>>,
        next_to: Option<(FileRef, bool)>,
    },
    /// Fold or unfold a folder.
    FoldFolder {
        group: String,
        id: u64,
    },
    /// Move a folder into another (`None`: to the group's top).
    MoveFolder {
        group: String,
        id: u64,
        to: Option<u64>,
    },
    /// A new API request in this folder of the group in use.
    NewRequest(u64),
    /// A new file of any other kind (New › Other File) in this folder of the group in use.
    NewFile(u64),
}

/// A file row's file: its window and document (a file of the group in use), its path (`None` for
/// one never saved).
#[derive(Clone, Debug, PartialEq, Eq)]
struct FileRef {
    window: Option<u64>,
    doc: Option<u64>,
    path: Option<String>,
}

impl FileRef {
    /// The same row: the same window (a workbook's second window is a row of its own), else the
    /// same path.
    fn same(&self, other: &FileRef) -> bool {
        match (self.window, other.window) {
            (Some(a), Some(b)) => a == b,
            _ => self.path.is_some() && self.path == other.path,
        }
    }
}

/// Files of one group picked in the group panel, as Windows' Explorer picks them: a Ctrl-click
/// adds or takes out a file, a Shift-click picks every file shown from the one last clicked. A
/// picked file dragged (or moved by its menu, closed or taken out) takes the others with it; a
/// plain click picks no more than the file clicked.
#[derive(Clone, Debug, Default)]
pub(crate) struct Picks {
    group: String,
    files: Vec<FileRef>,
    /// The file a Shift-click counts from: the last clicked without Shift.
    anchor: Option<FileRef>,
}

impl Picks {
    /// Whether `file` of the group `group` is picked.
    fn has(&self, group: &str, file: &FileRef) -> bool {
        self.group == group && self.files.iter().any(|f| f.same(file))
    }

    /// Several files of `group` picked, `file` among them: what is done to it is done to them all.
    fn with(&self, group: &str, file: &FileRef) -> bool {
        self.files.len() > 1 && self.has(group, file)
    }
}

/// The modifier keys held as the primary button was let go this frame (the event says, for a
/// click whose keys are up again by the frame's end).
fn click_modifiers(ui: &Ui) -> egui::Modifiers {
    ui.input(|i| {
        i.events
            .iter()
            .rev()
            .find_map(|e| match e {
                egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: false, modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(i.modifiers)
    })
}

/// Where the group panel keeps whether a group was unfolded or folded by hand.
fn fold_id(name: &str) -> egui::Id {
    egui::Id::unique(("monun.group_panel.open", name))
}

/// The group panel's Sort menu (the ↕ in its title strip): the order of the groups, and of each
/// group's files. Where only a fixed order is ([`fixed_order`]), Your Own Order isn't offered and
/// the order chosen is kept in the app's storage ([`crate::github::keep_orders`]).
pub(crate) fn sort_menu(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let fixed = fixed_order(app);
    let (groups, files) = (group_order(app), file_order(app));
    ui.set_min_width(220.0);
    ui.label(egui::RichText::new(lang.tr("Order of groups")).strong());
    let mut chosen = false;
    for (order, label) in [(GroupOrder::Custom, "Your own order"), (GroupOrder::Name, "By name"), (GroupOrder::Recent, "Most recently used first")] {
        if fixed && order == GroupOrder::Custom {
            continue;
        }
        if ui.radio(groups == order, lang.tr(label)).clicked() {
            app.ui.group_order = order;
            chosen = true;
        }
    }
    ui.separator();
    ui.label(egui::RichText::new(lang.tr("Order of files")).strong());
    for (order, label) in [(FileOrder::Tabs, "Your own order"), (FileOrder::Name, "By name"), (FileOrder::Kind, "By type")] {
        if fixed && order == FileOrder::Tabs {
            continue;
        }
        if ui.radio(files == order, lang.tr(label)).clicked() {
            app.ui.file_order = order;
            chosen = true;
        }
    }
    if !fixed {
        ui.separator();
        ui.label(egui::RichText::new(lang.tr("In your own order, drag a group or a file to move it.")).small().weak());
    }
    if chosen {
        crate::github::keep_orders(app);
        ui.close();
    }
}

/// A file of the group in use as the group panel and the title bar's file list show it: an open
/// window's file (one never saved among them).
#[derive(Clone, Debug)]
pub struct OpenFile {
    /// The window it shows in.
    pub window: u64,
    /// Its document.
    pub doc: u64,
    pub path: Option<String>,
    /// Its window's title (`Book1`, `Book1:2` for a workbook's second window, `Doc1.md`).
    pub title: String,
    pub kind: Option<TextKind>,
    pub dirty: bool,
    pub front: bool,
}

/// The files of the group in use in the order the panel lists them: the open windows, as they were
/// put in Your Own Order, or by name or type as the Sort menu says.
pub fn open_files_listed(app: &SheetApp) -> Vec<OpenFile> {
    let front = app.session.active_window();
    let mut rows: Vec<OpenFile> = app
        .session
        .windows()
        .iter()
        .filter_map(|w| {
            let d = app.session.documents().iter().find(|d| d.uid == w.doc_uid)?;
            Some(OpenFile {
                window: w.id,
                doc: d.uid,
                path: d.path.clone(),
                title: app.session.window_title(w.id)?,
                kind: d.text_kind(),
                dirty: d.is_dirty(),
                front: front == Some(w.id),
            })
        })
        .collect();
    let kind = |f: &OpenFile| {
        std::path::Path::new(f.path.as_deref().unwrap_or(&f.title)).extension().and_then(std::ffi::OsStr::to_str).unwrap_or_default().to_lowercase()
    };
    match file_order(app) {
        FileOrder::Tabs => {}
        FileOrder::Name => rows.sort_by(|a, b| natural_cmp(&a.title, &b.title)),
        FileOrder::Kind => rows.sort_by(|a, b| kind(a).cmp(&kind(b)).then_with(|| natural_cmp(&a.title, &b.title))),
    }
    rows
}

/// How the panel's file rows are drawn: the panel's width, and the order its files are listed in
/// (in Your Own Order a file drags to another place; in any order, onto a folder).
struct Rows<'a> {
    t: &'a Tokens,
    lang: crate::i18n::Language,
    width: f32,
    order: FileOrder,
    /// The groups are a repository's project's ([`crate::github::repo_project`]): only read, so
    /// nothing is offered that would change them (renaming, folders, moving files, taking one out).
    fixed: bool,
    /// Nothing drags ([`fixed_order`]): a finger's drag scrolls the panel.
    still: bool,
}

/// How far a folder's rows stand in from those of the folder (or group) it sits in.
const INDENT: f32 = 16.0;

/// A file's row: its icon and name (cut to fit before `end` pixels from the right), in `ink`, the
/// row shaded while it is the file in front or under the pointer, and in the accent's tint while it
/// is picked, `depth` folders in; `label` names it for assistive technology.
fn file_row(
    ui: &mut Ui,
    rows: &Rows,
    (icon, name, label): (Icon, &str, &str),
    (front, picked, ink): (bool, bool, egui::Color32),
    (end, depth): (f32, usize),
) -> (Rect, egui::Response) {
    let t = rows.t;
    let sense = if rows.still { Sense::click() } else { Sense::click_and_drag() };
    let (r, resp) = ui.allocate_exact_size(vec2(rows.width, 24.0), sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, front || picked, label));
    if picked {
        ui.painter().rect_filled(r, 4.0, t.accent_soft);
    } else if front || resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let at = Rect::from_center_size(pos2(r.left() + 46.0 + INDENT * depth as f32, r.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), at, icon, if front { t.accent } else { t.text_dim });
    let font = theme::ui_font(12.5);
    let shown = crate::file_tabs::fit(ui, name, &font, (r.right() - at.right() - 6.0 - end).max(20.0));
    ui.painter().text(pos2(at.right() + 6.0, r.center().y), Align2::LEFT_CENTER, shown, font, ink);
    (r, resp)
}

/// A folder's row, `depth` folders in: its arrow, icon and name, and how many files it holds (those
/// of the folders within it too). A click folds or unfolds it.
fn folder_row(ui: &mut Ui, rows: &Rows, f: &crate::group_folders::Folder, depth: usize, count: usize) -> (Rect, egui::Response) {
    let t = rows.t;
    let (r, resp) = ui.allocate_exact_size(vec2(rows.width, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &f.name));
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let x = r.left() + 46.0 + INDENT * depth as f32;
    let arrow = Rect::from_center_size(pos2(x - 14.0, r.center().y), vec2(9.0, 9.0));
    icons::paint(ui.painter(), arrow, if f.folded { Icon::Right } else { Icon::Chevron }, t.text_dim);
    let at = Rect::from_center_size(pos2(x, r.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), at, if f.folded { Icon::Folder } else { Icon::OpenFolder }, t.text_dim);
    let small = theme::ui_font(11.5);
    let mut count_w = if count > 0 {
        let shown = count.to_string();
        ui.painter().text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, &shown, small.clone(), t.text_dim);
        ui.painter().layout_no_wrap(shown, small, t.text_dim).size().x + 8.0
    } else {
        0.0
    };
    // A folder with variables or headers (for its API requests) says so.
    if !f.vars.is_empty() || !f.headers.is_empty() || f.insecure {
        let mark = Rect::from_center_size(pos2(r.right() - 8.0 - count_w - 8.0, r.center().y), vec2(12.0, 12.0));
        icons::paint(ui.painter(), mark, Icon::Settings, t.text_dim);
        count_w += 18.0;
    }
    let font = theme::ui_font(12.5);
    let name = crate::file_tabs::fit(ui, &f.name, &font, (r.right() - at.right() - 14.0 - count_w).max(20.0));
    ui.painter().text(pos2(at.right() + 6.0, r.center().y), Align2::LEFT_CENTER, name, font, t.text);
    (r, resp)
}

/// A file listed under a group: a window of the group in use, or a file another group keeps.
struct Item {
    file: FileRef,
    title: String,
    icon: Icon,
    front: bool,
    dirty: bool,
    /// The folder it sits in; `None` at the group's top.
    folder: Option<u64>,
    /// It can't be opened here: a file of a repository's project the repository doesn't have (on
    /// a PC's disk), on Android ([`crate::github::available`]).
    unavailable: bool,
}

/// The files of the group in use (`g`), from its windows as listed.
fn items_in_use(app: &SheetApp, g: &FileGroup, listed: &[OpenFile]) -> Vec<Item> {
    listed
        .iter()
        .map(|f| Item {
            file: FileRef { window: Some(f.window), doc: Some(f.doc), path: f.path.clone() },
            title: f.title.clone(),
            icon: crate::file_tabs::file_icon(f.kind),
            front: f.front,
            dirty: f.dirty,
            folder: match &f.path {
                Some(p) => g.folder_of(p),
                None => app.folder_pending.get(&f.doc).copied().filter(|id| g.folder(*id).is_some()),
            },
            unavailable: false,
        })
        .collect()
}

/// The files `files` a group keeps without their windows (another group's, or the files of a
/// repository's project not open), in the order the panel lists them.
fn items_kept(g: &FileGroup, files: &[String], order: FileOrder) -> Vec<Item> {
    ordered_files(files, order)
        .into_iter()
        .map(|path| Item {
            title: file_name(&path).to_string(),
            icon: crate::file_tabs::path_icon(&path),
            front: false,
            dirty: false,
            folder: g.folder_of(&path),
            file: FileRef { window: None, doc: None, path: Some(path) },
            unavailable: false,
        })
        .collect()
}

/// A group's rows: of the group in use its windows (and, a repository's project's, its files not
/// open with them, all in the order chosen), else the files it keeps. On Android a file kept that the repository doesn't
/// have is marked so.
fn items_of(app: &SheetApp, g: &FileGroup, (on, fixed): (bool, bool), listed: &[OpenFile]) -> Vec<Item> {
    let order = file_order(app);
    let mut items = if on { items_in_use(app, g, listed) } else { items_kept(g, &g.files, order) };
    if on && fixed {
        let rest: Vec<String> = g.files.iter().filter(|f| !listed.iter().any(|o| o.path.as_ref() == Some(*f))).cloned().collect();
        items.extend(items_kept(g, &rest, order));
        // One list in the order chosen: a file doesn't move up as it is opened.
        let key = |it: &Item| it.file.path.clone().unwrap_or_else(|| it.title.clone());
        let sorted = ordered_files(&items.iter().map(key).collect::<Vec<_>>(), order);
        items.sort_by_key(|it| sorted.iter().position(|p| *p == key(it)));
    }
    if app.github.is_some() {
        for it in items.iter_mut().filter(|it| it.file.window.is_none()) {
            it.unavailable = it.file.path.as_deref().is_some_and(|p| !crate::github::available(app, p));
        }
    }
    items
}

/// What a row of a group's tree stands for.
#[derive(Clone, Copy)]
enum Spot {
    Folder(u64),
    /// The file at this index of the tree's items.
    File(usize),
}

/// A group's files and folders being drawn, and what was asked of them.
struct Tree<'a> {
    g: &'a FileGroup,
    items: &'a [Item],
    rows: &'a Rows<'a>,
    /// The group in use (its files are windows).
    on: bool,
    drawn: Vec<(Rect, Spot)>,
    /// The file being dragged (its index), and whether it was let go this frame.
    moving: Option<(usize, bool)>,
    /// The files picked, and the file Shift-clicked this frame (its index): every file shown from
    /// the anchor to it is picked once the tree is drawn.
    picks: &'a mut Picks,
    shift_to: Option<usize>,
    action: Option<PanelAction>,
}

impl Tree<'_> {
    /// The files the file `k` stands for: those picked with it, in the group's order, else itself.
    fn along(&self, k: usize) -> Vec<usize> {
        let g = &self.g.name;
        match self.items.get(k) {
            Some(item) if self.picks.with(g, &item.file) => {
                self.items.iter().enumerate().filter(|(_, i)| self.picks.has(g, &i.file)).map(|(j, _)| j).collect()
            }
            _ => vec![k],
        }
    }

    /// The files at these indices.
    fn files_at(&self, at: &[usize]) -> Vec<FileRef> {
        at.iter().filter_map(|j| self.items.get(*j)).map(|i| i.file.clone()).collect()
    }
}

/// The files and folders of a group under its row `head`: folders first (by name, each with what
/// it holds unless folded), then the files at that level. A file drags onto a folder (or the
/// group's row, for its top) to go in it, and in Your Own Order between files to move there; the
/// files picked with it go along.
fn group_files(ui: &mut Ui, g: &FileGroup, items: &[Item], (rows, on): (&Rows, bool), head: Rect, picks: &mut Picks) -> Option<PanelAction> {
    // A file picked that has left (closed, taken out) is picked no more.
    if picks.group == g.name {
        picks.files.retain(|f| items.iter().any(|i| i.file.same(f)));
    }
    let mut tree = Tree { g, items, rows, on, drawn: Vec::new(), moving: None, picks, shift_to: None, action: None };
    level(&mut tree, ui, None, 0);
    if let Some(k) = tree.shift_to {
        pick_through(&mut tree, k);
    }
    drop_on(&mut tree, ui, head);
    tree.action
}

/// A Shift-click on the file `k`: every file shown from the anchor (the last file clicked without
/// Shift, else the file in front) to it is picked, and no other.
fn pick_through(tree: &mut Tree, k: usize) {
    let shown: Vec<usize> = tree.drawn.iter().filter_map(|(_, s)| if let Spot::File(j) = s { Some(*j) } else { None }).collect();
    let g = tree.g.name.clone();
    let anchor = tree
        .picks
        .anchor
        .as_ref()
        .filter(|_| tree.picks.group == g)
        .and_then(|a| tree.items.iter().position(|i| i.file.same(a)))
        .or_else(|| tree.items.iter().position(|i| i.front));
    let range = match (anchor.and_then(|a| shown.iter().position(|j| *j == a)), shown.iter().position(|j| *j == k)) {
        (Some(a), Some(b)) => shown.get(a.min(b)..=a.max(b)).map(<[usize]>::to_vec).unwrap_or_default(),
        _ => vec![k],
    };
    let anchor = anchor.filter(|a| range.contains(a)).unwrap_or(k);
    tree.picks.anchor = tree.items.get(anchor).map(|i| i.file.clone());
    tree.picks.files = tree.files_at(&range);
    tree.picks.group = g;
}

/// A Ctrl-click on the file `k`: it is added to the files picked, or taken out (the first time, the
/// file last clicked, else the one in front, is picked with it).
fn pick_toggle(tree: &mut Tree, k: usize) {
    let g = tree.g.name.clone();
    let Some(file) = tree.items.get(k).map(|i| i.file.clone()) else { return };
    if tree.picks.group != g || tree.picks.files.is_empty() {
        let first = tree
            .picks
            .anchor
            .as_ref()
            .filter(|_| tree.picks.group == g)
            .and_then(|a| tree.items.iter().find(|i| i.file.same(a)))
            .or_else(|| tree.items.iter().find(|i| i.front))
            .map(|i| i.file.clone());
        tree.picks.files = first.into_iter().collect();
        tree.picks.group = g.clone();
    }
    if tree.picks.has(&g, &file) {
        tree.picks.files.retain(|f| !f.same(&file));
    } else {
        tree.picks.files.push(file.clone());
    }
    tree.picks.anchor = Some(file);
}

/// The folders in `parent` and their contents, then the files in `parent`, `depth` folders in.
fn level(tree: &mut Tree, ui: &mut Ui, parent: Option<u64>, depth: usize) {
    let (g, items, rows) = (tree.g, tree.items, tree.rows);
    if depth >= crate::group_folders::DEPTH_MAX {
        return;
    }
    for f in g.subfolders(parent) {
        let count = items.iter().filter(|it| it.folder.is_some_and(|id| g.is_within(id, f.id))).count();
        let (r, resp) = folder_row(ui, rows, f, depth, count);
        tree.drawn.push((r, Spot::Folder(f.id)));
        if resp.clicked() {
            tree.action = Some(PanelAction::FoldFolder { group: g.name.clone(), id: f.id });
        }
        let lang = rows.lang;
        let mut asked = None;
        // A repository's project's folders are only read: no menu to change them.
        if !rows.fixed {
            resp.context_menu(|ui| {
                ui.set_min_width(180.0);
                if tree.on && ui.button(lang.tr("New API Request")).clicked() {
                    asked = Some(PanelAction::NewRequest(f.id));
                }
                if tree.on && ui.button(lang.tr("New Other File…")).clicked() {
                    asked = Some(PanelAction::NewFile(f.id));
                }
                if ui.button(lang.tr("New Folder…")).clicked() {
                    asked = Some(PanelAction::Dialog("newFolder", json!({"group": g.name, "parent": f.id})));
                }
                if ui.button(lang.tr("Rename Folder…")).clicked() {
                    asked = Some(PanelAction::Dialog("renameFolder", json!({"group": g.name, "id": f.id, "name": f.name})));
                }
                if let Some(crate::group_folders::MoveTo::Folder(to)) = crate::group_folders::move_menu(ui, g, lang, &[f.parent], Some(f.id)) {
                    asked = Some(PanelAction::MoveFolder { group: g.name.clone(), id: f.id, to });
                }
                ui.separator();
                if ui.button(lang.tr("Folder Settings…")).on_hover_text(lang.tr("Variables and headers of the API requests in it")).clicked() {
                    asked = Some(PanelAction::Dialog("folderSettings", json!({"group": g.name, "id": f.id})));
                }
                if ui.button(lang.tr("Delete Folder…")).clicked() {
                    asked = Some(PanelAction::Dialog("deleteFolder", json!({"group": g.name, "id": f.id})));
                }
            });
        }
        if asked.is_some() {
            tree.action = asked;
        }
        if !f.folded {
            level(tree, ui, Some(f.id), depth + 1);
        }
    }
    for (k, item) in items.iter().enumerate() {
        if item.folder == parent {
            item_row(tree, ui, k, item, depth);
        }
    }
}

/// A file's row in a group's tree: of the group in use, a click shows it, its ✕ (or the middle
/// button) closes it, and the right button offers Close, Close Others, Close All, Copy Full Path
/// and Move to Folder; of another group, a click goes to that group with it in front, and the right
/// button takes it out of the group or moves it to a folder. A file with unsaved changes has a dot
/// in its ✕'s place.
fn item_row(tree: &mut Tree, ui: &mut Ui, k: usize, item: &Item, depth: usize) {
    if item.unavailable {
        unavailable_row(ui, tree.rows, item, depth);
        return;
    }
    let (g, rows, on) = (tree.g, tree.rows, tree.on);
    let (t, lang) = (rows.t, rows.lang);
    let ink = if item.front {
        t.accent_text
    } else if on {
        t.text
    } else {
        t.text_dim
    };
    let label = if item.dirty { format!("{} ({})", item.title, lang.tr("unsaved changes")) } else { item.title.clone() };
    let end = if on { 24.0 } else { 6.0 };
    let picked = tree.picks.has(&g.name, &item.file);
    let (r, resp) = file_row(ui, rows, (item.icon, &item.title, &label), (item.front, picked, ink), (end, depth));
    tree.drawn.push((r, Spot::File(k)));
    // A file not picked, dragged or right-clicked, goes alone.
    if (resp.drag_started() || resp.secondary_clicked()) && !picked {
        tree.picks.files.clear();
    }
    // A repository's project's files stay where it has them.
    if !rows.fixed && (resp.dragged() || resp.drag_stopped()) {
        tree.moving = Some((k, resp.drag_stopped()));
    }
    // Shift and Ctrl pick files; a plain click picks none but counts from the file clicked (and
    // shows it, below).
    let mut plain = false;
    if resp.clicked() {
        let m = click_modifiers(ui);
        if m.shift {
            tree.shift_to = Some(k);
        } else if m.command || m.ctrl {
            pick_toggle(tree, k);
        } else {
            tree.picks.files.clear();
            tree.picks.anchor = Some(item.file.clone());
            tree.picks.group = g.name.clone();
            plain = true;
        }
    }
    // What its menu does, it does to the files picked with it.
    let along = tree.along(k);
    let files = tree.files_at(&along);
    let folders: Vec<Option<u64>> = along.iter().filter_map(|j| tree.items.get(*j)).map(|i| i.folder).collect();
    let mut action = None;
    let move_to = |to: crate::group_folders::MoveTo| match to {
        crate::group_folders::MoveTo::Folder(to) => {
            PanelAction::Arrange { group: g.name.clone(), files: files.clone(), folder: Some(to), next_to: None }
        }
        crate::group_folders::MoveTo::NewFolder => {
            let made_for: Vec<Json> = files.iter().map(|f| json!({"path": f.path, "doc": f.doc})).collect();
            PanelAction::Dialog("newFolder", json!({"group": g.name, "files": made_for}))
        }
    };
    if let Some(window) = item.file.window {
        // The close button, or the unsaved dot in its place while the pointer is elsewhere.
        let x = Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(18.0, 18.0));
        let close = ui.interact(x, ui.scope_id().with(("monun.group_file_close", window)), Sense::click());
        let close_label = lang.tr("Close File");
        close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, close_label));
        if ui.rect_contains_pointer(r) {
            if close.hovered() {
                ui.painter().rect_filled(x, 3.0, t.pressed);
            }
            icons::paint(ui.painter(), x.shrink(4.5), Icon::Close, if close.hovered() { t.text } else { t.text_dim });
            if close.on_hover_text(close_label).clicked() {
                action = Some(PanelAction::Close(window));
            }
        } else if item.dirty {
            ui.painter().circle_filled(x.center(), 3.0, t.text_dim);
        }
        let resp = resp.on_hover_text(item.file.path.clone().unwrap_or_else(|| item.title.clone()));
        if resp.middle_clicked() {
            action = Some(PanelAction::Close(window));
        } else if plain && action.is_none() && !item.front {
            action = Some(PanelAction::Activate(window));
        }
        let windows: Vec<u64> = files.iter().filter_map(|f| f.window).collect();
        let paths: Vec<String> = files.iter().filter_map(|f| f.path.clone()).collect();
        resp.context_menu(|ui| {
            ui.set_min_width(180.0);
            if ui.button(lang.tr("Close")).clicked() {
                action = Some(if windows.len() > 1 { PanelAction::CloseThese(windows.clone()) } else { PanelAction::Close(window) });
            }
            if ui.button(lang.tr("Close Others")).clicked() {
                action = Some(PanelAction::CloseOthers(window));
            }
            if ui.button(lang.tr("Close All")).clicked() {
                action = Some(PanelAction::CloseAll);
            }
            if let Some(path) = &item.file.path {
                ui.separator();
                if ui.button(lang.tr("Copy Full Path")).clicked() {
                    ui.ctx().copy_text(if paths.len() > 1 { paths.join("\r\n") } else { path.clone() });
                }
                if let Some(label) = SHOW_IN_FOLDER
                    && ui.button(lang.tr(label)).clicked()
                {
                    show_in_folder(path);
                }
            }
            if !rows.fixed {
                ui.separator();
                if let Some(to) = crate::group_folders::move_menu(ui, g, lang, &folders, None) {
                    action = Some(move_to(to));
                }
            }
        });
    } else if let Some(path) = &item.file.path {
        let resp = resp.on_hover_text(path);
        if plain {
            action = Some(PanelAction::Open { group: g.name.clone(), path: path.clone() });
        }
        let paths: Vec<String> = files.iter().filter_map(|f| f.path.clone()).collect();
        // A repository's project's files are never taken out or moved here.
        if !rows.fixed {
            resp.context_menu(|ui| {
                if ui.button(lang.tr("Remove from Group")).on_hover_text(lang.tr("The file itself stays where it is.")).clicked() {
                    action = Some(PanelAction::Remove { group: g.name.clone(), paths: paths.clone() });
                }
                if let Some(to) = crate::group_folders::move_menu(ui, g, lang, &folders, None) {
                    action = Some(move_to(to));
                }
            });
        }
    }
    if action.is_some() {
        tree.action = action;
    }
}

/// A file a group lists that can't be opened here ([`Item::unavailable`]): its row dimmed, nothing
/// done on a tap, and under the pointer why and where the file is. Nothing is said otherwise, and
/// the file stays in its group.
fn unavailable_row(ui: &mut Ui, rows: &Rows, item: &Item, depth: usize) {
    let (t, lang) = (rows.t, rows.lang);
    let (r, resp) = ui.allocate_exact_size(vec2(rows.width, 24.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, &item.title));
    let ink = t.text_dim.gamma_multiply(0.55);
    let at = Rect::from_center_size(pos2(r.left() + 46.0 + INDENT * depth as f32, r.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), at, item.icon, ink);
    let font = theme::ui_font(12.5);
    let shown = crate::file_tabs::fit(ui, &item.title, &font, (r.right() - at.right() - 12.0).max(20.0));
    ui.painter().text(pos2(at.right() + 6.0, r.center().y), Align2::LEFT_CENTER, shown, font, ink);
    let path = item.file.path.as_deref().unwrap_or_default();
    resp.on_hover_text(format!("{}\n{path}", lang.tr("Not in the repository, so it can't be opened here:")));
}

/// A file of the tree being dragged, with the files picked with it (their count by the pointer):
/// over a folder (or the group's row `head`, for its top) the folder is outlined and letting go
/// puts them in it; elsewhere among the files, in Your Own Order, a line marks where they would go,
/// and letting go moves them there in their order (into the folder of the file they land next to).
fn drop_on(tree: &mut Tree, ui: &Ui, head: Rect) {
    let Some((k, dropped)) = tree.moving else { return };
    let (items, t) = (tree.items, tree.rows.t);
    // The file dragged and those picked with it.
    let moving = tree.along(k);
    let files = tree.files_at(&moving);
    let folders: Vec<Option<u64>> = moving.iter().filter_map(|j| items.get(*j)).map(|i| i.folder).collect();
    let Some(p) = ui.ctx().pointer_interact_pos() else { return };
    let span = tree.drawn.iter().fold(head, |a, (r, _)| a.union(*r));
    if !span.expand2(vec2(24.0, 8.0)).contains(p) {
        return;
    }
    if !dropped {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // How many go, by the pointer.
        if files.len() > 1 {
            let font = theme::ui_font(11.5);
            let count = ui.painter().layout_no_wrap(files.len().to_string(), font, egui::Color32::WHITE);
            let badge = Rect::from_min_size(p + vec2(12.0, 10.0), vec2((count.size().x + 10.0).max(18.0), 18.0));
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("monun.group_files_dragged")));
            painter.rect_filled(badge, 9.0, t.accent_dark);
            painter.galley(badge.center() - count.size() / 2.0, count, egui::Color32::WHITE);
        }
    }
    let into = if head.contains(p) {
        Some((head, None))
    } else {
        tree.drawn.iter().find_map(|(r, s)| match s {
            Spot::Folder(id) if r.contains(p) => Some((*r, Some(*id))),
            _ => None,
        })
    };
    let group = tree.g.name.clone();
    if let Some((r, folder)) = into {
        if !dropped {
            ui.painter().rect_stroke(r.shrink(1.0), 4.0, egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        } else if folders.iter().any(|f| *f != folder) {
            tree.action = Some(PanelAction::Arrange { group, files, folder: Some(folder), next_to: None });
        }
        return;
    }
    if tree.rows.order != FileOrder::Tabs {
        return;
    }
    let others: Vec<(Rect, usize)> = tree
        .drawn
        .iter()
        .filter_map(|(r, s)| match s {
            Spot::File(j) if !moving.contains(j) => Some((*r, *j)),
            _ => None,
        })
        .collect();
    let to = others.iter().filter(|(r, _)| r.center().y < p.y).count();
    if !dropped {
        let Some(y) = others.get(to).map(|(r, _)| r.top()).or_else(|| others.last().map(|(r, _)| r.bottom())) else { return };
        ui.painter().hline(egui::Rangef::new(head.left() + 36.0, head.right()), y, egui::Stroke::new(2.0, t.accent));
        return;
    }
    // Before the file below the line, else after the one above it.
    let next_to = match (others.get(to), to.checked_sub(1).and_then(|i| others.get(i))) {
        (Some((_, below)), _) => items.get(*below).map(|n| (n, true)),
        (None, Some((_, above))) => items.get(*above).map(|n| (n, false)),
        (None, None) => None,
    };
    let Some((near, before)) = next_to else { return };
    let folder = folders.iter().any(|f| *f != near.folder).then_some(near.folder);
    tree.action = Some(PanelAction::Arrange { group, files, folder, next_to: Some((near.file.clone(), before)) });
}

/// The file menu's item that shows a file in its folder, as the system names it; none where there
/// is no file manager to show it in.
const SHOW_IN_FOLDER: Option<&str> = if cfg!(windows) {
    Some("Show in Folder")
} else if cfg!(target_os = "macos") {
    Some("Show in Finder")
} else {
    None
};

/// Opens the folder holding `path` with the file selected: in Explorer on Windows, in the Finder
/// on macOS.
fn show_in_folder(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
    }
    // `open -R` reveals the file; waited for on a thread of its own, so it leaves no process behind.
    #[cfg(target_os = "macos")]
    if let Ok(mut open) = std::process::Command::new("open").arg("-R").arg(path).spawn() {
        std::thread::spawn(move || {
            let _ = open.wait();
        });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
}

/// Closes every file but the one in window `keep` (every file, for `None`), one after another,
/// until one asks to be saved; the question is answered first, as Visual Studio asks.
fn close_each(app: &mut SheetApp, keep: Option<u64>) {
    let windows: Vec<u64> = app.session.windows().iter().map(|w| w.id).filter(|w| Some(*w) != keep).collect();
    if !close_these(app, &windows) {
        return;
    }
    if let Some(keep) = keep.filter(|k| app.session.window(*k).is_some()) {
        app.run_or_alert("window.activate", json!({"window": keep}));
    }
}

/// Closes the files in these windows one after another, until one asks to be saved (then `false`).
fn close_these(app: &mut SheetApp, windows: &[u64]) -> bool {
    for w in windows {
        if app.session.window(*w).is_none() {
            continue;
        }
        match app.run("window.close", json!({"window": w})) {
            Ok(r) if r.get("closed").and_then(Json::as_bool) == Some(false) => return false,
            Ok(_) => {}
            Err(e) => {
                app.alert(e);
                return false;
            }
        }
    }
    true
}

/// Puts files of the group `group` in `folder` (`Some(None)`: at the group's top) and/or next to
/// another of its files (`true`: before it), in the order given: a window among the windows (the
/// group in use), a path among the group's files (another group). A file never saved goes in its
/// folder once it is.
fn arrange(app: &mut SheetApp, group: &str, files: &[FileRef], folder: Option<Option<u64>>, next_to: Option<(FileRef, bool)>) {
    if let Some(folder) = folder
        && let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == group)
    {
        for file in files {
            match (&file.path, file.doc) {
                (Some(path), _) => g.place(path, folder),
                (None, Some(doc)) => match folder.filter(|f| g.folder(*f).is_some()) {
                    Some(f) => {
                        app.folder_pending.insert(doc, f);
                    }
                    None => {
                        app.folder_pending.remove(&doc);
                    }
                },
                (None, None) => {}
            }
        }
    }
    if let Some((other, before)) = next_to {
        // One by one: each before the file, or (the last first) each after it, so they keep their order.
        let one_by_one: Vec<&FileRef> = if before { files.iter().collect() } else { files.iter().rev().collect() };
        for file in one_by_one {
            put_next_to(app, group, file, &other, before);
        }
    }
    persist(app);
}

/// Moves a file of the group `group` next to another (`true`: before it) in the group's order.
fn put_next_to(app: &mut SheetApp, group: &str, file: &FileRef, other: &FileRef, before: bool) {
    let at = |i: usize| if before { i } else { i + 1 };
    match (file.window, other.window, &file.path, &other.path) {
        (Some(w), Some(o), _, _) => {
            let others: Vec<u64> = app.session.windows().iter().map(|x| x.id).filter(|x| *x != w).collect();
            if let Some(i) = others.iter().position(|x| *x == o) {
                app.session.move_window(w, at(i));
            }
        }
        (None, None, Some(path), Some(o)) => {
            if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == group)
                && let Some(from) = g.files.iter().position(|f| f == path)
            {
                let moved = g.files.remove(from);
                let i = g.files.iter().position(|f| f == o).map_or(g.files.len(), at);
                g.files.insert(i.min(g.files.len()), moved);
            }
        }
        _ => {}
    }
}

/// A group's row in the panel: the arrow folds it, the rest goes to it; in Your Own Order it drags.
/// Returns the row, the response (for dragging) and what its menu asked for.
/// `count` is how many files it has (the group in use counts its files never saved too).
fn group_row(
    app: &SheetApp,
    ui: &mut Ui,
    g: &FileGroup,
    (i, last): (usize, usize),
    (on, open, count): (bool, bool, usize),
    rows: &Rows,
) -> (Rect, egui::Response, Option<PanelAction>) {
    let (t, lang) = (rows.t, rows.lang);
    let own_order = group_order(app) == GroupOrder::Custom;
    let mut action = None;
    let sense = if own_order { Sense::click_and_drag() } else { Sense::click() };
    let (r, resp) = ui.allocate_exact_size(vec2(rows.width, 28.0), sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &g.name));
    if on {
        ui.painter().rect_filled(r, 4.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let arrow = Rect::from_center_size(pos2(r.left() + 10.0, r.center().y), vec2(10.0, 10.0));
    icons::paint(ui.painter(), arrow, if open { Icon::Chevron } else { Icon::Right }, t.text_dim);
    let folder = Rect::from_center_size(pos2(arrow.right() + 12.0, r.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), folder, Icon::Folder, if on { t.accent } else { t.text_dim });
    let count = lang.tr("{n} files").replace("{n}", &count.to_string());
    let small = theme::ui_font(11.5);
    let count_w = ui.painter().layout_no_wrap(count.clone(), small.clone(), t.text_dim).size().x;
    ui.painter().text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, &count, small, t.text_dim);
    let font = if on { theme::ui_bold(13.0) } else { theme::ui_font(13.0) };
    let name = crate::file_tabs::fit(ui, &g.name, &font, (r.right() - folder.right() - count_w - 20.0).max(20.0));
    ui.painter().text(pos2(folder.right() + 6.0, r.center().y), Align2::LEFT_CENTER, name, font, t.text);
    let on_arrow = resp.interact_pointer_pos().is_some_and(|p| p.x < folder.left());
    if resp.clicked() {
        action = Some(if on || on_arrow { PanelAction::Fold(g.name.clone()) } else { PanelAction::Switch(g.name.clone()) });
    }
    let resp = resp.on_hover_text(if on { lang.tr("The group in use") } else { lang.tr("Go to this group: its files open, these close") });
    resp.context_menu(|ui| {
        if !on && ui.button(lang.tr("Go to This Group")).clicked() {
            action = Some(PanelAction::Switch(g.name.clone()));
        }
        // A repository's project's groups are only read.
        if rows.fixed {
            ui.label(egui::RichText::new(lang.tr("The repository's projects are only read here: they are changed on a PC.")).small().weak());
            return;
        }
        if ui.button(lang.tr("Rename Group…")).clicked() {
            action = Some(PanelAction::Dialog("renameGroup", json!({"name": g.name})));
        }
        if ui.button(lang.tr("New Folder…")).clicked() {
            action = Some(PanelAction::Dialog("newFolder", json!({"group": g.name})));
        }
        // Any group but the only one; the group in use goes to its neighbour first.
        let delete = ui.add_enabled(last > 0, egui::Button::new(lang.tr("Delete Group…")));
        if delete.on_disabled_hover_text(lang.tr("The only group can't be deleted.")).clicked() {
            action = Some(PanelAction::Dialog("deleteGroup", json!({"name": g.name})));
        }
        if let Some(send) = send_menu(app, ui, &g.name) {
            action = Some(send);
        }
        if own_order && (i > 0 || i < last) {
            ui.separator();
            if i > 0 && ui.button(lang.tr("Move Up")).clicked() {
                action = Some(PanelAction::Reorder { name: g.name.clone(), to: i - 1 });
            }
            if i < last && ui.button(lang.tr("Move Down")).clicked() {
                action = Some(PanelAction::Reorder { name: g.name.clone(), to: i + 1 });
            }
        }
    });
    (r, resp, action)
}

/// A group's Send to Project menu: a copy of it in another project (This PC's groups among them).
fn send_menu(app: &SheetApp, ui: &mut Ui, group: &str) -> Option<PanelAction> {
    let lang = app.ui.language;
    let targets = crate::projects::targets(app);
    if targets.is_empty() {
        let why = if app.ui.root.is_some() {
            "Make another project first: the project button's New Project…"
        } else {
            "Choose a working root folder to keep projects in it."
        };
        ui.add_enabled(false, egui::Button::new(lang.tr("Send to Project"))).on_disabled_hover_text(lang.tr(why));
        return None;
    }
    let mut action = None;
    ui.menu_button(lang.tr("Send to Project"), |ui| {
        for (label, project) in targets {
            if ui.button(label).clicked() {
                action = Some(PanelAction::Send { group: group.to_string(), project });
            }
        }
    });
    action
}

/// The group panel (the pane beside the files, with file tabs): every group with its files, the
/// group in use marked and its files shown, in the order its Sort menu chose. With no tabs at the
/// bottom it is where the files of the group in use are shown, closed and put in order. A click on a
/// group goes to it, and on a file of another group goes to that group with the file in front. New
/// (the plus in the panel's title strip) makes a file or a group; a group's right-click menu renames
/// or deletes it (and in Your Own Order moves it, as dragging it does). The title bar's group button
/// keeps its menu.
pub(crate) fn panel(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let t = Tokens::get(ui.ctx());
    let current = current(app);
    let groups = ordered(app);
    // A group unfolded or folded by hand stays so until the group in use changes: then only the
    // new one shows its files, the one left (and any other) folded.
    let seen_id = egui::Id::unique("monun.group_panel.current");
    if ui.data(|d| d.get_temp::<String>(seen_id)).as_deref() != Some(current.as_str()) {
        ui.data_mut(|d| {
            for g in &groups {
                d.remove::<bool>(fold_id(&g.name));
            }
            d.insert_temp(seen_id, current.clone());
        });
        app.group_picks = Picks::default();
    }
    let mut picks = std::mem::take(&mut app.group_picks);
    let listed = open_files_listed(app);
    let order = file_order(app);
    let fixed = crate::github::repo_project(app);
    let rows = Rows { t: &t, lang, width: ui.available_width(), order, fixed, still: fixed_order(app) };
    let mut action = None;
    // The groups' rows as drawn, and the one being dragged or let go (Your Own Order).
    let mut group_rects: Vec<(String, Rect)> = Vec::new();
    let mut dragged = None;
    let mut dropped = None;
    let last = groups.len().saturating_sub(1);
    for (i, g) in groups.iter().enumerate() {
        let on = g.name == current;
        let open = ui.data(|d| d.get_temp::<bool>(fold_id(&g.name))).unwrap_or(on);
        let items = items_of(app, g, (on, fixed), &listed);
        let (r, resp, asked) = group_row(app, ui, g, (i, last), (on, open, items.len()), &rows);
        group_rects.push((g.name.clone(), r));
        if resp.dragged() {
            dragged = Some(g.name.clone());
        }
        if resp.drag_stopped() {
            dropped = Some(g.name.clone());
        }
        action = asked.or(action);
        if !open {
            continue;
        }
        if items.is_empty() && g.folders.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(40.0);
                ui.label(egui::RichText::new(lang.tr("No files")).font(theme::ui_font(12.0)).color(t.text_dim).italics());
            });
        }
        let asked = group_files(ui, g, &items, (&rows, on), r, &mut picks);
        action = asked.or(action);
        ui.add_space(4.0);
    }
    // A group dragged goes between the rows nearest the pointer: a line shows where. Let go away
    // from the panel, it stays where it was.
    if let Some(name) = dragged.as_ref().or(dropped.as_ref())
        && let Some(p) = ui.ctx().pointer_interact_pos()
        && ui.min_rect().expand(24.0).contains(p)
    {
        let others: Vec<Rect> = group_rects.iter().filter(|(n, _)| n != name).map(|(_, r)| *r).collect();
        let to = others.iter().filter(|r| r.center().y < p.y).count();
        if dropped.is_some() {
            action = Some(PanelAction::Reorder { name: name.clone(), to });
        } else {
            let y = others.get(to).map_or(ui.min_rect().bottom(), |r| r.top() - 1.0);
            let x = group_rects.first().map_or(ui.min_rect().x_range(), |(_, r)| r.x_range());
            ui.painter().hline(x, y, egui::Stroke::new(2.0, t.accent));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    app.group_picks = picks;
    if let Some(action) = action {
        act(app, ui, action, &current);
    }
}

/// Does what the group panel asked for.
fn act(app: &mut SheetApp, ui: &Ui, action: PanelAction, current: &str) {
    match action {
        PanelAction::Reorder { name, to } => reorder(app, &name, to),
        PanelAction::Remove { group, paths } => {
            for path in paths {
                remove_file(app, &group, &path);
            }
        }
        PanelAction::Send { group, project } => {
            app.run_or_alert("group.sendToProject", json!({"group": group, "project": project}));
            let shown = crate::projects::display(app, project.as_deref());
            if app.message.is_none() {
                let lang = app.ui.language;
                let note = lang.tr("Copied the group “{group}” to the project “{project}”.").replace("{group}", &group).replace("{project}", &shown);
                app.toast = Some((note, crate::now_ms()));
            }
        }
        PanelAction::Switch(name) => switch(app, Target::Group(name)),
        PanelAction::Fold(name) => {
            let id = fold_id(&name);
            let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(name == current);
            ui.data_mut(|d| d.insert_temp(id, !open));
        }
        PanelAction::Activate(w) => {
            app.run_or_alert("window.activate", json!({"window": w}));
            crate::panes::tuck_after_pick(app, ui.ctx());
        }
        PanelAction::Close(w) => app.run_or_alert("window.close", json!({"window": w})),
        PanelAction::CloseOthers(w) => close_each(app, Some(w)),
        PanelAction::CloseAll => close_each(app, None),
        PanelAction::CloseThese(windows) => {
            close_these(app, &windows);
        }
        PanelAction::Arrange { group, files, folder, next_to } => arrange(app, &group, &files, folder, next_to),
        PanelAction::FoldFolder { group, id } => {
            if let Some(f) = app.ui.groups.iter_mut().find(|g| g.name == group).and_then(|g| g.folders.iter_mut().find(|f| f.id == id)) {
                f.folded = !f.folded;
            }
            persist(app);
        }
        PanelAction::MoveFolder { group, id, to } => {
            if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == group) {
                g.move_folder(id, to);
            }
            persist(app);
        }
        PanelAction::NewRequest(folder) => crate::api_view::new_request(app, Some(folder)),
        PanelAction::NewFile(folder) => crate::file_tabs::new_other(app, Some(folder)),
        PanelAction::Open { group, path } => {
            // A repository's project's file: fetched and opened alone (in its group, gone to first).
            if crate::github::repo_project(app) {
                if group != current {
                    switch(app, Target::Group(group.clone()));
                }
                if app.ui.group == group {
                    crate::github::open_listed(app, &path, ui.ctx());
                    crate::panes::tuck_after_pick(app, ui.ctx());
                }
                return;
            }
            // Its group's files open with it in front.
            if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == group) {
                g.active = Some(path);
            }
            switch(app, Target::Group(group));
        }
        PanelAction::Dialog(name, params) => app.open_dialog(name, params),
    }
}

/// The file in front, after the group button in the title bar (› Doc1.md ▾): a click lists the
/// group's files (type to filter) to show another.
pub fn file_button(app: &mut SheetApp, ui: &mut Ui, t: &Tokens) {
    let lang = app.ui.language;
    let files = open_files_listed(app);
    let Some(front) = files.iter().find(|f| f.front).cloned() else { return };
    let font = theme::ui_font(12.5);
    let shown = crate::file_tabs::fit(ui, &front.title, &font, FILE_NAME_MAX_W);
    let tw = ui.painter().layout_no_wrap(shown.clone(), font.clone(), t.text).size().x;
    let (r, resp) = ui.allocate_exact_size(vec2(24.0 + tw + 18.0, 23.0), Sense::click());
    let label = lang.tr("Open files");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(r, 4.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, t.hover);
    }
    let icon = Rect::from_center_size(pos2(r.left() + 12.0, r.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), icon, crate::file_tabs::file_icon(front.kind), t.accent);
    ui.painter().text(pos2(icon.right() + 5.0, r.center().y), Align2::LEFT_CENTER, &shown, font, t.text);
    let arrow = Rect::from_center_size(pos2(r.right() - 8.0, r.center().y), vec2(9.0, 9.0));
    icons::paint(ui.painter(), arrow, Icon::Chevron, t.text_dim);
    let resp = resp.on_hover_text(front.path.clone().unwrap_or_else(|| front.title.clone()));
    let values: Vec<String> = files.iter().map(|f| f.window.to_string()).collect();
    let titles: Vec<String> = files.iter().map(|f| if f.dirty { format!("{} ●", f.title) } else { f.title.clone() }).collect();
    let rows: Vec<(&str, String)> = values.iter().map(String::as_str).zip(titles).collect();
    let current = front.window.to_string();
    if let crate::ribbon::ComboResult::Picked(v) = crate::ribbon::editable_combo(ui, &resp, "open_files", &current, &rows, false)
        && let Ok(w) = v.parse::<u64>()
        && front.window != w
    {
        app.run_or_alert("window.activate", json!({"window": w}));
    }
    // Between the group button and this one: the file is the group's.
    let (gap, _) = ui.allocate_exact_size(vec2(12.0, 23.0), Sense::hover());
    icons::paint(ui.painter(), Rect::from_center_size(gap.center(), vec2(8.0, 8.0)), Icon::Right, t.text_dim);
}

/// The widest the file button's name is drawn.
const FILE_NAME_MAX_W: f32 = 200.0;

/// The group panel's + menu: a new file of each kind (in the group in use), Open…, and New Group….
pub(crate) fn new_menu(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    ui.set_min_width(200.0);
    if ui.button(lang.tr("New Excel Workbook")).clicked() {
        app.run_or_alert("file.new", json!({}));
    }
    if ui.button(lang.tr("New Markdown Document")).clicked() {
        crate::file_tabs::new_markdown(app);
    }
    if ui.button(lang.tr("New SQL File")).clicked() {
        crate::file_tabs::new_text(app, TextKind::Sql);
    }
    if ui.button(lang.tr("New Text File")).clicked() {
        crate::file_tabs::new_text(app, TextKind::Plain);
    }
    if cfg!(feature = "word") && ui.button(lang.tr("New Word Document")).clicked() {
        crate::file_tabs::new_text(app, TextKind::Word);
    }
    if cfg!(feature = "hwp") && ui.button(lang.tr("New Hangul Document")).clicked() {
        crate::file_tabs::new_text(app, TextKind::Hwp);
    }
    if ui.button(lang.tr("New Site Link…")).clicked() {
        crate::web_view::new_link(app);
    }
    if ui.button(lang.tr("New API Request")).clicked() {
        crate::api_view::new_request(app, None);
    }
    if ui.button(lang.tr("New Other File…")).clicked() {
        crate::file_tabs::new_other(app, None);
    }
    ui.separator();
    if ui.button(lang.tr("Open…")).clicked() {
        app.run_or_alert("file.open", json!({}));
    }
    // A repository's project's groups and folders are made on a PC.
    if crate::github::repo_project(app) {
        return;
    }
    ui.separator();
    if ui.button(lang.tr("New Folder…")).clicked() {
        let group = current(app);
        app.open_dialog("newFolder", json!({"group": group}));
    }
    if ui.button(lang.tr("New Group…")).clicked() {
        app.open_dialog("newGroup", json!({}));
    }
}

/// The group dialogs: New Group, Rename Group, Delete Group, and the unsaved files a switch asks
/// about.
pub(crate) fn dialog(app: &mut SheetApp, ui: &mut Ui, d: &mut Dialog, open: &mut bool) {
    let lang = app.ui.language;
    let t = Tokens::get(ui.ctx());
    let text = |d: &Dialog, k: &str| d.values.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    match d.name() {
        "newGroup" | "renameGroup" => {
            let renaming = (d.name() == "renameGroup").then(|| text(d, "was"));
            ui.add_space(4.0);
            ui.label(lang.tr("Group name:"));
            let mut name = text(d, "name");
            let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).accessible_name(lang.tr("Group name:"));
            if d.values.get("focused").and_then(Json::as_bool) != Some(true) {
                field.request_focus();
                d.values.insert("focused".into(), json!(true));
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            d.values.insert("name".into(), json!(name));
            if renaming.is_none() {
                let mut take = d.values.get("take").and_then(Json::as_bool).unwrap_or(false);
                ui.add_space(4.0);
                if ui.checkbox(&mut take, lang.tr("Keep the open files, in the new group")).changed() {
                    d.values.insert("take".into(), json!(take));
                }
                let hint = if take {
                    "The open files stay open and move to the new group."
                } else {
                    "The open files close and stay in this group; the new group starts empty."
                };
                ui.label(egui::RichText::new(lang.tr(hint)).color(t.text_dim));
            }
            let error = text(d, "error");
            if !error.is_empty() {
                ui.label(egui::RichText::new(lang.tr(&error)).color(t.danger));
            }
            ui.add_space(8.0);
            let row = [DialogButton::confirm("OK"), DialogButton::neutral("Cancel")];
            match crate::widgets::dialog_buttons(ui, &row) {
                Some(0) => submit_name(app, d, open, renaming.as_deref()),
                Some(_) => *open = false,
                None if enter => submit_name(app, d, open, renaming.as_deref()),
                None => {}
            }
        }
        "deleteGroup" => {
            let name = text(d, "name");
            // The group in use: its files close and its neighbour opens first.
            let next = if name == app.ui.group { neighbour(app, &name) } else { None };
            ui.add_space(4.0);
            ui.label(lang.tr("Delete the group “{name}”? Its files stay where they are.").replace("{name}", &name));
            if let Some(next) = &next {
                ui.label(
                    egui::RichText::new(lang.tr("Its open files close, and the group “{name}” opens.").replace("{name}", next)).color(t.text_dim),
                );
            }
            ui.add_space(8.0);
            let row = [DialogButton::discard("Delete"), DialogButton::neutral("Cancel")];
            match crate::widgets::dialog_buttons(ui, &row) {
                Some(0) => {
                    *open = false;
                    match next {
                        Some(next) => switch_then_delete(app, Target::Group(next), Some(name)),
                        None => delete_left(app, Some(name)),
                    }
                }
                Some(_) => *open = false,
                None => {}
            }
        }
        "switchGroup" => {
            let name = text(d, "target");
            let new = d.values.get("new").and_then(Json::as_bool) == Some(true);
            let project = d.values.get("project").and_then(Json::as_bool) == Some(true);
            let files: Vec<String> = d
                .values
                .get("files")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(Json::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            ui.add_space(4.0);
            let question = if project {
                let shown = crate::projects::display(app, Some(name.as_str()).filter(|n| !n.is_empty()));
                lang.tr("Save changes to these files before going to the project “{name}”?").replace("{name}", &shown)
            } else {
                lang.tr("Save changes to these files before going to the group “{name}”?").replace("{name}", &name)
            };
            ui.label(question);
            ui.add_space(4.0);
            for f in &files {
                ui.label(egui::RichText::new(format!("•  {f}")).color(t.text_dim));
            }
            ui.add_space(8.0);
            let row = [DialogButton::confirm("Save"), DialogButton::discard("Don't Save"), DialogButton::neutral("Cancel")];
            let target = if project {
                Target::Project(Some(name).filter(|n| !n.is_empty()))
            } else if new {
                Target::New { name, take: false }
            } else {
                Target::Group(name)
            };
            let delete = Some(text(d, "delete")).filter(|n| !n.is_empty());
            match crate::widgets::dialog_buttons(ui, &row) {
                Some(0) => {
                    *open = false;
                    if save_all(app) {
                        go(app, &target);
                        delete_left(app, delete);
                    }
                }
                Some(1) => {
                    *open = false;
                    go(app, &target);
                    delete_left(app, delete);
                }
                Some(_) => *open = false,
                None => {}
            }
        }
        _ => *open = false,
    }
}

/// OK in New Group or Rename Group: the name is checked, then the group made (and gone to) or
/// renamed.
fn submit_name(app: &mut SheetApp, d: &mut Dialog, open: &mut bool, renaming: Option<&str>) {
    let typed = d.values.get("name").and_then(Json::as_str).unwrap_or_default().to_string();
    let name = match check_name(app, &typed, renaming) {
        Ok(name) => name,
        Err(e) => {
            d.values.insert("error".into(), json!(e));
            return;
        }
    };
    *open = false;
    match renaming {
        Some(was) => {
            if let Some(g) = app.ui.groups.iter_mut().find(|g| g.name == was) {
                g.name = name.clone();
            }
            if app.ui.group == was {
                app.ui.group = name;
            }
            persist(app);
        }
        None => {
            let take = d.values.get("take").and_then(Json::as_bool).unwrap_or(false);
            switch(app, Target::New { name, take });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_a_person_reads_them() {
        let mut names = ["REQ-10", "req-9", "REQ-016_리포팅툴", "REQ-016_데이터이관", "기본 그룹", "Default group", "REQ-033"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["Default group", "req-9", "REQ-10", "REQ-016_데이터이관", "REQ-016_리포팅툴", "REQ-033", "기본 그룹"]);
        assert_eq!(natural_cmp("a2", "a02"), "a2".cmp("a02"), "alike but for zeros, still in a fixed order");
        assert_eq!(natural_cmp("abc", "ab"), std::cmp::Ordering::Greater);
    }

    #[test]
    fn files_list_by_tab_name_or_type() {
        let files: Vec<String> = ["/w/보고서.xlsx", "/w/기획.md", "/w/a10.md", "/w/a9.sql"].map(String::from).to_vec();
        let names = |order| ordered_files(&files, order).iter().map(|p| file_name(p).to_string()).collect::<Vec<_>>();
        assert_eq!(names(FileOrder::Tabs), ["보고서.xlsx", "기획.md", "a10.md", "a9.sql"]);
        assert_eq!(names(FileOrder::Name), ["a9.sql", "a10.md", "기획.md", "보고서.xlsx"]);
        assert_eq!(names(FileOrder::Kind), ["a10.md", "기획.md", "a9.sql", "보고서.xlsx"]);
    }

    #[test]
    fn an_unknown_saved_order_reads_as_the_default() {
        let ui: crate::UiState = serde_json::from_str(r#"{"groupOrder":"byColour","fileOrder":"kind"}"#).unwrap();
        assert_eq!((ui.group_order, ui.file_order), (GroupOrder::Custom, FileOrder::Kind));
        let back = serde_json::to_value(&ui).unwrap();
        assert_eq!((back["groupOrder"].as_str(), back["fileOrder"].as_str()), (Some("custom"), Some("kind")));
    }
}
