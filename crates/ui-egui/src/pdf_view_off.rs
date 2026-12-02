//! PDF files in a build without the `pdf` feature (the web build): their tab says it can't show
//! them.

use egui::Ui;
use serde_json::Value as Json;

use crate::SheetApp;
use crate::theme::{self, Tokens};

/// Nothing to keep without a renderer.
#[derive(Default)]
pub struct State;

/// Says the PDF can't be shown here.
pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let rect = ui.max_rect();
    let text = app.ui.language.tr("This version of Monun can't show PDF files.");
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, theme::ui_font(14.0), t.text_dim);
}

pub(crate) fn tidy(_: &mut SheetApp, _: &egui::Context) {}

/// How a preview's pages are sized (as the `pdf` build has it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Page,
    Width,
    Off,
}

/// A PDF to show from its bytes (an API answer's): here it only says it can't be shown.
pub struct Preview;

impl Preview {
    pub fn new(_: std::sync::Arc<Vec<u8>>, _: &egui::Context) -> Preview {
        Preview
    }

    pub fn pages(&self) -> Option<usize> {
        None
    }

    pub fn show(&mut self, ui: &mut Ui, lang: crate::i18n::Language, _: (u16, Fit)) -> Option<u16> {
        let t = Tokens::get(ui.ctx());
        ui.label(egui::RichText::new(lang.tr("This version of Monun can't show PDF files.")).font(theme::ui_font(13.0)).color(t.text_dim));
        None
    }
}

pub fn spread(_: &SheetApp, _: u64) -> Option<bool> {
    None
}

pub fn status(_: &SheetApp) -> Option<String> {
    None
}

pub fn inspect(_: &SheetApp) -> Json {
    Json::Null
}
