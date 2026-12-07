//! 모눈 on Android: the whole app in a NativeActivity, run by eframe with OpenGL ES.
//!
//! The library is empty on other targets, so the workspace builds, lints and tests as before.
#![cfg(target_os = "android")]

use std::path::{Path, PathBuf};

use monun_engine::Session;
use monun_ui_egui::github;
use monun_ui_egui::{Services, SheetApp};
use winit::platform::android::activity::AndroidApp;

mod clipboard;
mod text_input;

/// Where the repository read and its token are kept, in the app's own storage.
const SETTINGS: &str = "github.json";

/// Where Android starts the app: `android-activity` calls it by this exported name.
// Exporting the name is all the attribute does; nothing in the crate runs unsafe code.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("monun"));
    let options = eframe::NativeOptions {
        android_app: Some(android.clone()),
        renderer: eframe::Renderer::Glow,
        // egui-winit has no clipboard on Android: Ctrl+C, X and V come as keys, and the shell
        // turns them into egui's clipboard events with Android's clipboard (`raw_input_hook`).
        clipboard_shortcuts: false,
        ..Default::default()
    };
    // The app's own storage (no other app reads it): the settings, and the files' copies.
    let data = android.internal_data_path();
    let result = eframe::run_native(
        "Monun",
        options,
        Box::new(move |cc| {
            let mut session = Session::new();
            // A phone's width goes to the sheet: the cell's text shows where it is tapped instead.
            session.prefs.formula_bar = false;
            let mut app = SheetApp::new(session, services());
            app.use_file_tabs();
            // Nothing of a PC's: no working root, no groups to reopen.
            monun_ui_egui::projects::detach(&mut app);
            app.ui.language = monun_ui_egui::i18n::Language::system();
            // The start page is the repository's files.
            let settings = data.as_deref().and_then(load).unwrap_or_default();
            let cache = data.clone().unwrap_or_else(std::env::temp_dir).join("github");
            app.github = Some(github::State::new(settings, cache));
            SheetApp::setup_context_for_language(&cc.egui_ctx, app.ui.dark, app.ui.language);
            cc.egui_ctx.add_plugin(CopyOut);
            // Korean and other composed text from the input methods (a phone's keyboard, DeX's).
            text_input::start(&cc.egui_ctx);
            cc.egui_ctx.add_plugin(text_input::ImeOut::default());
            Ok(Box::new(Shell { app, android, insets: None, data, wide: None }))
        }),
    );
    if let Err(e) = result {
        log::error!("monun: {e}");
    }
}

/// What the app asks of Android: its clipboard (cells copied with their HTML, as on a PC).
fn services() -> Services {
    Services {
        copy_html: Some(Box::new(clipboard::set_html)),
        paste_html: Some(Box::new(clipboard::html)),
        paste_text: Some(Box::new(clipboard::text)),
        ..Services::default()
    }
}

/// Lays the window out for its width, as it starts and as it turns wide or narrow: a phone's
/// screen has the ribbon folded to its tabs, the group panel tucked into the edge and no formula
/// bar; a wide one (Samsung DeX, a tablet, an unfolded phone) is laid out as on a PC. There the
/// repository's files may be changed and uploaded; on a phone's screen they are read.
fn lay_out(app: &mut SheetApp, wide: bool) {
    app.ui.ribbon_collapsed = !wide;
    app.ui.group_tucked = !wide;
    app.session.prefs.formula_bar = wide;
    if let Some(gh) = app.github.as_mut() {
        gh.editable = wide;
    }
}

/// The repository and token kept in `data`, if any.
fn load(data: &Path) -> Option<github::Settings> {
    let text = std::fs::read(data.join(SETTINGS)).ok()?;
    serde_json::from_slice(&text).map_err(|e| log::warn!("{SETTINGS}: {e}")).ok()
}

/// Keeps the repository and token in `data`.
fn save(data: &Path, settings: &github::Settings) {
    let written = serde_json::to_vec_pretty(settings)
        .map_err(|e| e.to_string())
        .and_then(|bytes| std::fs::write(data.join(SETTINGS), bytes).map_err(|e| e.to_string()));
    if let Err(e) = written {
        log::error!("{SETTINGS}: {e}");
    }
}

/// The app eframe runs, and the activity it runs in.
struct Shell {
    app: SheetApp,
    android: AndroidApp,
    /// The bars' margins last given to egui (logged as they change).
    insets: Option<[i32; 4]>,
    /// The app's own storage.
    data: Option<PathBuf>,
    /// Whether the window was last laid out wide ([`lay_out`]).
    wide: Option<bool>,
}

impl Shell {
    /// Where the status bar, the navigation bar and a camera cut-out leave the app room: the
    /// activity's content rectangle within its window, in pixels from each edge.
    fn bars(&self) -> Option<[i32; 4]> {
        let window = self.android.native_window()?;
        let r = self.android.content_rect();
        let (w, h) = (window.width(), window.height());
        let sane = r.left >= 0 && r.top >= 0 && r.right > r.left && r.bottom > r.top && r.right <= w && r.bottom <= h;
        sane.then(|| [r.left, r.top, w - r.right, h - r.bottom])
    }
}

impl eframe::App for Shell {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        text_input::take(&mut raw.events);
        monun_ui_egui::clipboard_keys::translate(&mut raw.events, clipboard::text);
        self.app.raw_input_hook(ctx, raw);
        let Some(bars) = self.bars() else { return };
        if self.insets != Some(bars) {
            log::info!("system bars (px from left, top, right, bottom): {bars:?}");
            self.insets = Some(bars);
        }
        let ppp = ctx.pixels_per_point().max(0.1);
        let [left, top, right, bottom] = bars.map(|px| px as f32 / ppp);
        raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 { left, right, top, bottom }));
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
        // The repository's settings, kept as soon as they change.
        if let Some(gh) = self.app.github.as_mut()
            && gh.changed
        {
            gh.changed = false;
            if let Some(data) = &self.data {
                save(data, &gh.settings);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The app's panels take the whole of the `Ui` they are given: give it the room the bars
        // leave. Under the status bar the accent colour, so its white icons read on a light theme;
        // under the navigation bar the window's.
        let room = ui.ctx().content_rect();
        let wide = room.width() >= monun_ui_egui::ribbon::NARROW_W;
        if self.wide != Some(wide) {
            self.wide = Some(wide);
            lay_out(&mut self.app, wide);
        }
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, ui.visuals().panel_fill);
        let status = egui::Rect::from_min_max(whole.min, egui::pos2(whole.max.x, room.min.y));
        ui.painter().rect_filled(status, 0.0, monun_ui_egui::theme::Tokens::get(ui.ctx()).accent);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room));
        self.app.ui(&mut inner);
    }
}

/// Writes what each pass copied (`OutputCommand::CopyText`: a text field's or a label's
/// selection, cells as text) to Android's clipboard; egui-winit keeps it only in the app. As an
/// output hook it sees the pass's whole output, a label's copy made as the pass ends too.
struct CopyOut;

impl egui::Plugin for CopyOut {
    fn debug_name(&self) -> &'static str {
        "monun.android_clipboard"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        for command in &output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                let _ = clipboard::set_text(text);
            }
        }
    }
}
