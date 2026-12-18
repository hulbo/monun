# 모눈 (Monun) — instructions for agents

Monun is a personal, Rust-native spreadsheet for one Korean freelancer (Windows desktop). It reads
and writes XLSX and aims to behave like Excel for Windows. The repository is public
(github.com/hulbo/monun): tests, samples, docs and commit messages use made-up names, never those
of the user's clients or work, nor paths, people or systems from the user's documents.

## Working here
- Talk to the user in Korean.
- When a change is built, tested and checked in the app, commit and push to `origin main` without
  asking. Ask first only for destructive git operations.
- Defaults the user chose: new workbooks in D2Coding 11 (Naver's free font, not shipped: a PC
  without it draws the fallbacks; prefs.json's 굴림체 of 1.1.2 and earlier moves to it), 130 px
  default columns, Excel-for-Windows cell size at 100%, Korean interface.

## Layout
Cargo workspace, layered (`cargo xtask layers`): `core`/`numfmt` → `formula`/`functions` →
`model`/`calc`/`xlsx` → `chart` → `engine` → `ui-egui`/`mcp` → `apps/monun` (desktop),
`apps/monun-cli`, `apps/monun-web`, `apps/monun-android` (a GitHub repository's viewer in the making, built
and installed with `pwsh scripts/android.ps1`; the install guide is `docs/ANDROID.md`, the design
`docs/DEVELOPMENT.md`). Nothing below `ui-egui` depends on egui. The Android app's input methods
(Korean, on a phone's keyboard and DeX's) go through a Java view, `apps/monun-android/java/`, that
its `build.rs` compiles with javac and d8 into a dex the library embeds (`src/text_input.rs`).
- Worksheet functions: `crates/functions/src/*.rs` (`f!(...)` rows plus tests).
- Commands (every user-visible action): `crates/engine/src/cmd/*`; UI-only ones in `crates/ui-egui`.
- UI: `crates/ui-egui` (ribbon, grid painting in `grid/quadrant.rs` and `grid/cell_paint.rs`,
  fonts in `fonts.rs` and `theme/font_setup.rs`).
- Files in the window (`SheetApp::file_tabs`, the desktop's): no tabs at the bottom. The group panel
  (`groups::panel`, shown from the start) lists the group in use's open windows
  (`groups::open_files_listed`, unsaved files too), closes and orders them, and its + makes files and
  groups. A group's files sort into folders (`group_folders`: `FileGroup::folders`, and `placed`,
  path → folder; a file never saved goes by its document, `SheetApp::folder_pending`); the title bar's `groups::file_button` names the file in front and lists the others. A
  workbook shows Excel's sheet tabs (`tabs::sheet_tabs`, through `file_tabs::bottom_bar`); other
  files have no bottom bar. Its title strip tucks it into the window's edge
  (`UiState::group_tucked`, `panes::tucked`): a handle floats over the files there (an egui `Area`,
  so a web page has it cut out; `SheetApp::group_handle` is where it stands, and the sheet's and
  the documents' vertical scroll bars start below it, `panes::below_handle`; a web page, whose
  scroll bar is its own, leaves the handle's strip by the edge, `panes::beside_handle`. The handle
  itself never moves for a kind of file); under the pointer the panel slides out over the files as a card
  as tall as what it holds (`panes::slid_out`, the layer's look) and stays while the pointer (a finger's touch: until a press elsewhere or a file picked in it,
  `panes::tuck_after_pick`), a
  menu it opened or a drag is on it (`SheetApp::group_peek`), and its pin keeps it shown again as
  it was.
  Another pane shows in the group panel's place while open. Tests:
  `common::app` turns the group panel off; a test of it turns it on. The mouse's Back and Forward
  buttons go between the windows that were in front (`file_history`); a web page goes through its
  own pages first and passes the button on (`web_view::State::file_steps`, from a script in
  `apps/monun/src/web.rs`), and so does one pressed on its tab's tool bar (`web_view::Order::Step`).
- Document security (DRM, such as the Fasoo agent) decrypts a file only as one of the
  programs it has a module for (Excel, Hancom, Acrobat, Notepad…) reads it, so a protected file is
  refused (`io::DRM_PROTECTED`). Never decrypt it or pass Monun off as one of those programs. A
  notice with release steps and a watch for the released file was tried and taken out: the user
  wants it opened automatically or not at all.
- Docs: `README.md` is the short public front page (what Monun is, download, features, install); the
  details are in `docs/FEATURES.md` (the user's guide), `docs/DEVELOPMENT.md` (build, structure,
  tests, releases) and `docs/PLANNING.md` (background, goals, principles, design). A user-visible
  change goes in `docs/FEATURES.md`; README only when it changes the front page.
- Code colours: `monun_markdown::code` (`highlight`, `lang_of`; SQL, Python, LaTeX and the languages a
  Markdown code block names) is shared by the code editor, the document view and editor
  (`code_editor::layout_job`), printing (`print/document.rs`) and the web page export (`doc_html.rs`).
- Source files (.java, .vue, .yml, .xml…, `Dockerfile`): `monun_markdown::code::source_of` is the one
  table of them (extension or name → status-bar label and colours). The engine opens them as text
  (`FileKind::Text`, `TextKind::Code`; a `.json` that isn't a Monun workbook too) and saves them as
  they came; the editor colours them by the document's name (`doc_view::doc_lang`). New › Other File
  (`file_tabs::new_other`, `file.new {document, name}`) makes one by name, one entry for every kind.
- Translations: `crates/ui-egui/src/i18n/ko.rs` (`cargo xtask i18n-report` lists gaps); wrap new
  labels in `lang.tr(...)`.
- macOS: no Mac here; GitHub's Mac runners build it (`.github/workflows/mac.yml`: when asked, on a
  push to the `mac-build` branch and for release tags, never on a push to main). It bundles
  `Monun.app` (`scripts/mac-bundle.sh`, `packaging/macos/Info.plist`, whose document types must
  match `file_types::TYPES`), makes the disk image, screenshots the app (`scripts/mac-look.sh`)
  into the run's artifact `Monun-mac`, and a tag's run attaches the disk image to its release.
  Self-update is Windows only.
- App icon: `assets/app-icon/monun.svg` is the source; the PNG, `.ico` and `.icns` files are
  rendered from it (see `assets/app-icon/README.md`).
- PDF tabs: `crates/ui-egui/src/pdf_view/` (feature `pdf`, desktop and the Android app), drawn by `pdfcraft-render`
  from a pinned PdfCraft commit; its patched hayro and vello crates are patched in from the same
  commit in the root `Cargo.toml`. Bump all of them together. The engine knows a PDF only as an
  empty read-only document tab (`TextKind::Pdf`, `docs::pdf_workbook`).
- Word tabs: `crates/ui-egui/src/word_view/` (feature `word`, desktop and the Android app). The document lives in a
  WordCraft `Session` (`wordcraft-engine`, `-render`, `-pdf` from a pinned WordCraft commit; its
  Krilla patch is copied into the root `Cargo.toml`). The engine knows only an empty tab
  (`TextKind::Word`, `docs::word_workbook`) and refuses edits, saves, exports and prints of it.
  Save, Save As, Export as PDF, Print and Undo/Redo are handled by `word_view::command`, hooked into
  `SheetApp::run_command`. `word_view::tidy` mirrors the session's dirty flag onto the tab.
- Picture tabs: `crates/ui-egui/src/image_view.rs`. The engine knows a picture only as an empty
  read-only tab (`TextKind::Image`, `docs::image_workbook`); the tab decodes the file off the UI
  thread with the `image` crate and shows it fitted, at 100% or at the tab's zoom.
- API request tabs: `crates/ui-egui/src/api_view/` (feature `api`, desktop). A `.http` file is a text
  file to the engine (`TextKind::Http`); the tab parses it (`http_file`: VS Code REST Client and
  IntelliJ format, a request edited is written back alone) and edits it through the document draft
  (`Draft::set`), so Save, Undo and AutoRecover are a text file's. `{{Name}}` reads the group folders'
  variables (`group_folders::Folder::vars`, the innermost first), the file's and the request's own
  `@Name = value`; the folders' headers go too. `send.rs` sends on a thread with `ureq` (rustls,
  certificates by Windows' store through the platform verifier; an answer that is a PDF is drawn in its
  body from its bytes (`api_view::pdf`, `pdf_view::Preview`: no file; a whole page, the width or its
  own zoom, `pdf_view::Fit`, not the tab's), and Save As keeps it;
  `=3.5.1`, the version WordCraft's font store builds).
- GitHub viewer (the Android app's start page): `crates/ui-egui/src/github.rs` (feature `github`,
  `SheetApp::github`, `None` on the desktop). It lists a repository with `git/trees`, fetches a file
  tapped with `contents` (raw) on a thread, copies it to the app's storage and opens the copy,
  where it came from and the blob downloaded kept in `copies.json` (`github::Origin`). On a narrow
  window the copy is read-only (`DocState::read_only`: never dirty; `writable` refuses saves,
  exports and prints); on a wide one (`State::editable`, set by the shell) it is saved, and Upload
  to GitHub (`github::ask_upload`) PUTs it to `contents` over the blob downloaded, one commit per
  file; a save uploads it at once with no message asked (`github::auto_push`). A 409/422 (changed
  on GitHub) is never overwritten: download again or keep the copy. GitHub's version wins: as the
  app starts and comes back to the front, every copy GitHub has otherwise is downloaded again
  over it (`github::refresh`). The app's group panel has no order of the user's own and nothing
  drags in it (`groups::fixed_order`).
  Certificates: Mozilla's built in on Android (`RootCerts::WebPki`), the platform verifier elsewhere.
  A repository's `.monun` projects come with the listing into the copies' top (`github::copy_root`),
  which becomes the working root; while one is in use (`github::repo_project`) it is only read: the
  group panel lists its files, a tap fetches one, a file the repository lacks is dimmed and can't
  be picked (no message, nothing taken out), and nothing is written.
- Web tabs: `crates/ui-egui/src/web_view.rs` and `apps/monun/src/web.rs` (Windows and macOS). An HTML file or
  a site link (`.url`, which New › Site Link writes) is an empty read-only tab to the engine
  (`TextKind::Web`, `docs::web_workbook`). Each frame the tab lists which page shows where
  (`web.panes`, physical pixels; hidden behind the Backstage) and what was asked of it
  (`web.orders`). A web view is a child window over egui's, so every egui layer drawn over the page
  this frame (Middle, Foreground and Tooltip: the floating memo or group panel, popups, dialogs,
  tooltips) is listed as a hole (`Pane::holes`, `web_view::settle`). After `ui`, the desktop app's
  `web::Web` makes, moves, shows and hides a WebView2 view per tab with `wry` (`=0.57.2`, no
  default features) as a child of the eframe window, cuts the holes out of its `WRY_WEBVIEW`
  container with a window region (`winsafe =0.0.29`, safe Win32; the region is the window's once
  set, so it is `leak`ed), hands the keyboard back on a click in egui (`focus_parent`), and reports
  titles and addresses back (`web.pages`) (`web/windows.rs`). On macOS (`web/mac.rs`) the view is WebKit's,
  and nothing can be cut out of a view there: the page goes in an `NSView` of its own that clips it
  to the largest part no hole covers (`web_view::open_part`), through AppKit's safe `objc2`
  bindings (no `unsafe`); an address `NSURL` can't read is percent-encoded or refused, never given
  to `wry`, which would panic on it. Control screenshots don't show the page (it isn't drawn by
  egui): `ui.inspect`'s `web` says whether it loaded; the Mac build server's `mac-look.sh` takes
  the screen's capture.
- Presentation tabs: `crates/pptx` (`monun-pptx`, layer 0, `zip` and `roxmltree` only) turns a .pptx
  into one HTML page of its slides (HTML and inline SVG; placeholders inherit from the layout and
  master by `idx`, then type; text levels stack `defaultTextStyle` < master `txStyles` < master,
  layout and shape `lstStyle`; colours resolve through the slide's colour map). The engine knows an
  empty read-only tab (`TextKind::Slides`, `docs::slides_workbook`). `crates/ui-egui/src/slides_view.rs`
  (feature `slides`, desktop) writes the page on a thread into `%TEMP%\monun-slides\<pid>-<uid>` and
  `web_view` shows it as a web tab's page (rewritten when the file changes; the folder goes when
  the tab closes and in `slides_view::clean_up` at exit). Charts are a box with their title.
- 한글 tabs: `crates/ui-egui/src/hwp_view/` (feature `hwp`, desktop and the Android app). The document lives on a thread of
  its own (`thread.rs`) in rhwp's `HwpDocument` (crates.io `rhwp = "=0.9.0"`, no default features but
  `wasm-api`, whose facade holds some caret queries the core keeps crate-private; its error path panics
  outside a browser, so every call is guarded). The tab talks to it by `proto::Req`/`Reply` and never
  waits but for Save. Pages are rhwp's SVG drawn by resvg (`render.rs`), the font files a page names
  read into memory once (`render::fonts_for`: fontdb otherwise maps a file per glyph run, 0.3 s a
  page). Printing draws the pages at 300 dpi on several threads into a PDF of pictures (`pdf.rs`,
  lopdf); rhwp's own PDF writer is too slow, so there is no PDF export. The engine knows only an
  empty tab (`TextKind::Hwp`,
  `docs::hwp_workbook`) and refuses edits, saves, exports and prints of it.

## Rules
- Never crash: no `unwrap()`, `expect()`, `panic!`, indexing on input-derived data or `unsafe` in
  non-test code; errors are `Result`s. Production crate roots deny the panicking lints. The one
  exception is `apps/monun-android`'s `#[unsafe(no_mangle)]` on `android_main` (Android finds the
  app by that name); that crate denies `unsafe_code` and allows only that attribute.
- No vendor (Microsoft and others) icons, artwork, fonts, templates or sample files. Font files
  are never committed; the app uses the system's fonts. Every asset file has a row in
  `ATTRIBUTION.md` (`cargo xtask assets`).
- Before committing: `cargo fmt --all`, `cargo clippy --workspace --lib --bins -- -D warnings`, and
  the tests of the crates touched (`cargo test -p monun-ui-egui` and so on).
- Known failures unrelated to a change: three `monun-ui-egui` integration tests
  (`file_menu::save_a_copy_with_a_bare_name_asks_where_to_save_it`,
  `interaction::column_autocomplete_folds_case_beyond_ascii`,
  `interaction::language_switch_renders_the_ribbon_and_persists`) need an embedded font set this
  machine lacks, and `monun-engine`'s unit tests use a unix-only API and don't build on Windows.
- The antivirus on this machine blocks serde's build script as the dev profile builds it
  ("access denied" running `build-script-build`). Release builds are unaffected. In a worktree,
  add `debug-assertions = false` for `[profile.dev.package.serde]` and `serde_core` to
  `.cargo/config.toml` locally, with `git update-index --skip-worktree` so it isn't committed.
- Disk: build output grows fast. One worktree's `target` reached 80 GB (47 GB of it
  `debug\incremental`) and filled C:, which crashed rustc. Once a change is committed, delete
  that worktree's `target\debug\incremental`. Delete the `target` of worktrees no longer in use,
  after checking that no cargo, rustc or monun process runs from them. Say what was freed.

## Running and looking at the app
- `cargo build --release -p monun -p monun-cli`; the desktop shortcut runs
  `target/release/monun.exe`. Close the app before building (Windows locks the exe).
- Drive it: start with `--control 7979` (monun-cli reads the token file the app writes), then
  `monun-cli send 7979 <method> '<json>'` (`ui.screenshot`, `ui.click`, `ui.text`,
  `engine.execute`; see `crates/ui-egui/src/control.rs`). It starts on the start page with no file
  open (file tabs, `crates/ui-egui/src/file_tabs.rs`): run `file.new` first. `MONUN_NO_PREFS=1` keeps
  a test run off the user's `ui.json` and `prefs.json` entirely; a `--control` run reads them but never
  writes them, and doesn't reopen the user's file group (`crates/ui-egui/src/groups.rs`).
- A normal start hands its files to a 모눈 already running and ends (`apps/monun/src/single_instance.rs`,
  `%APPDATA%\Monun\instance.json`); `--control` and `MONUN_NO_PREFS` runs never do, so a test run
  never reaches the user's own 모눈.
- After moving the checkout, run `cargo clean -p xtask`: xtask compiles its own path in.
- Headless: `monun-cli eval '=SUM(1,2,3)'`,
  `monun-cli run --cmd 'cell.set={"cell":"A1","input":"1"}' --out book.xlsx`.
- Settings and logs: `%APPDATA%\Monun` (`prefs.json`, `ui.json`, `logs/monun.log`; a frame over
  250 ms is logged there as `slow frame`, with where its time went). `--control` runs keep no log
  file, so they never touch the user's: their log is standard error (`verify` keeps it in
  `target\verify\app.log`).
- A normal start of the release build registers the running exe for .xlsx and the other types it
  opens under `HKCU` (Open with, Default apps; `apps/monun/src/file_types.rs`). Debug builds and
  `--control` runs don't, so a worktree's build never takes over the user's file types.
- AutoRecover (`crates/ui-egui/src/recovery.rs`) keeps copies of unsaved work in
  `%APPDATA%\Monun\recovery\<pid>-<stamp>` and reopens a crashed run's copies at start. `--control`
  and `MONUN_NO_PREFS` runs neither write nor pick them up.
- `update.cmd` (the user's "모눈 업데이트" desktop shortcut) runs `scripts/update.ps1` in
  `C:\Project\monun`: fast-forwards `main` from origin and rebuilds the release exe.
- Releases (for PCs that don't build; `docs/DEVELOPMENT.md` "릴리스 만들기"): `pwsh scripts/release.ps1 -Version x.y.z`
  bumps `[workspace.package] version`, builds, compiles `packaging/monun.iss` (Inno Setup 6.7+) into
  `dist\Monun-x.y.z-Setup.exe`, commits "모눈 x.y.z", pushes it to main with tag `vx.y.z` and creates
  the GitHub release with `gh`. Publishing is outward-facing: only when the user asks. It needs a
  clean tree at `origin/main`; `-BuildOnly` makes the setup alone. When the user's 모눈 runs from
  `target\release` it builds in `target\installer`. The setup installs per user (no admin) into
  `%LOCALAPPDATA%\Programs\Monun` under a fixed `AppId`, never touches `%APPDATA%\Monun`, and its
  uninstaller removes the file-type entries when they point at the installed exe. Beside the exe it
  installs the licences: `LICENSE-*`, `NOTICE`, `ATTRIBUTION.md` and `THIRD-PARTY-LICENSES.txt`,
  which `cargo xtask third-party` writes from the crates built into monun.exe. Each release also
  carries `latest.json` (version, setup URL, SHA-256, notes): an installed 모눈 (`unins000.exe`
  beside it) reads it and updates itself, NanoGit's way (`crates/ui-egui/src/update.rs`; the setup
  runs as the app exits with `/RELAUNCH=1`, and its desktop shortcut "모눈 업데이트" runs
  `monun.exe --update`). Source builds update with `update.cmd` instead. The antivirus now and
  then stops ISCC writing the setup's icon (`EndUpdateResource failed (110)`); the script retries.
  `.cargo/config.toml` links the C runtime statically, so the exe needs no VC++ Redistributable.

## Skill and subagents (`.claude/`)
- `verify` skill: `.claude/skills/verify/verify.ps1` runs fmt, clippy, `cargo xtask layers` and
  `assets`, the touched crates' tests (the known failures pass), a release build, then the app with
  `-Setup` commands and a screenshot in `target\verify\app.png`. It runs in the `verifier`
  subagent. Use it before every commit.
- `verifier` runs the checks and reports, `reviewer` reviews the diff read-only, and `ko-translator`
  fills `ko.rs`; only `ko-translator` edits files. Cargo runs one at a time (one target directory),
  and two agents never edit the same file.
