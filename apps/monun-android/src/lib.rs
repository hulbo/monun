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
fn android_main(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("monun"));
    let options = eframe::NativeOptions { android_app: Some(app), renderer: eframe::Renderer::Glow, ..Default::default() };
    let result = eframe::run_native(
        "Monun",
        options,
        Box::new(|cc| {
            let mut app = SheetApp::new(Session::new(), Services::default());
            app.use_file_tabs();
            // Nothing of a PC's: no working root, no groups to reopen.
            monun_ui_egui::projects::detach(&mut app);
            SheetApp::setup_context_for_language(&cc.egui_ctx, app.ui.dark, app.ui.language);
            Ok(Box::new(Shell { app }))
        }),
    );
    if let Err(e) = result {
        log::error!("monun: {e}");
    }
}

/// The app eframe runs.
struct Shell {
    app: SheetApp,
}

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
}
