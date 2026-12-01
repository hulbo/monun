//! 모눈 on Android: the whole app in a NativeActivity, run by eframe with OpenGL ES.
//!
//! The library is empty on other targets, so the workspace builds, lints and tests as before.
#![cfg(target_os = "android")]

use monun_engine::Session;
use monun_ui_egui::{Services, SheetApp};
use winit::platform::android::activity::AndroidApp;

/// Where Android starts the app: `android-activity` calls it by this exported name.
// Exporting the name is all the attribute does; nothing in the crate runs unsafe code.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("monun"));
    let options = eframe::NativeOptions { android_app: Some(android.clone()), renderer: eframe::Renderer::Glow, ..Default::default() };
    let result = eframe::run_native(
        "Monun",
        options,
        Box::new(move |cc| {
            let mut session = Session::new();
            // A phone's width goes to the sheet: the cell's text shows where it is tapped instead.
            session.prefs.formula_bar = false;
            let mut app = SheetApp::new(session, Services::default());
            app.use_file_tabs();
            // Nothing of a PC's: no working root, no groups to reopen.
            monun_ui_egui::projects::detach(&mut app);
            app.ui.language = monun_ui_egui::i18n::Language::system();
            narrow(&mut app);
            SheetApp::setup_context_for_language(&cc.egui_ctx, app.ui.dark, app.ui.language);
            Ok(Box::new(Shell { app, android, insets: None }))
        }),
    );
    if let Err(e) = result {
        log::error!("monun: {e}");
    }
}

/// A phone's screen: the ribbon folded to its tabs and the group panel tucked into the edge.
fn narrow(app: &mut SheetApp) {
    app.ui.ribbon_collapsed = true;
    app.ui.group_tucked = true;
}

/// The app eframe runs, and the activity it runs in.
struct Shell {
    app: SheetApp,
    android: AndroidApp,
    /// The bars' margins last given to egui (logged as they change).
    insets: Option<[i32; 4]>,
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
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The app's panels take the whole of the `Ui` they are given: give it the room the bars
        // leave. Under the status bar the accent colour, so its white icons read on a light theme;
        // under the navigation bar the window's.
        let room = ui.ctx().content_rect();
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, ui.visuals().panel_fill);
        let status = egui::Rect::from_min_max(whole.min, egui::pos2(whole.max.x, room.min.y));
        ui.painter().rect_filled(status, 0.0, monun_ui_egui::theme::Tokens::get(ui.ctx()).accent);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room));
        self.app.ui(&mut inner);
    }
}
