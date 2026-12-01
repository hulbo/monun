//! Title bar (Quick Access Toolbar), ribbon tabs and ribbon groups, and keyboard shortcuts.

use egui::{Align2, Color32, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use monun_engine::model::{HAlign, Style, VAlign};
use serde_json::json;

use crate::SheetApp;
use crate::icons::{self, Icon};
use crate::keytips::keytip_table;
use crate::theme::{self, Cat, Tokens};
use crate::widgets::{big_button, big_split_button, color_palette, icon_button, small_button, small_split_button, split_button, toggle_button};

mod automate;
mod contextual;
mod controls;
mod data;
mod formulas;
mod galleries;
mod home;
mod insert;
mod page_layout;
mod review;
mod shortcuts;
mod title_bar;
pub use title_bar::{NARROW_W, narrow};
mod view;

use automate::automate;
use contextual::{chart_design, table_design};
pub(crate) use controls::{ComboResult, editable_combo};
use controls::{act, keytip};
use data::data;
use formulas::formulas;
pub use home::FONTS;
use home::home;
use insert::{draw, insert};
use page_layout::page_layout;
use review::review;
pub use shortcuts::shortcut;
pub use title_bar::{MAC_CONTENT_LEFT, MAC_TITLE_BAR, TITLE_LEFT_PAD, title_bar};
use title_bar::{TITLE_BAR_H, TITLE_CONTROL_H};
use view::view;

pub const TABS: &[&str] = &["Home", "Insert", "Draw", "Page Layout", "Formulas", "Data", "Review", "View", "Automate"];
const _: () = assert!(TITLE_CONTROL_H < TITLE_BAR_H, "title-bar controls keep a margin above and below");

/// Draws the ribbon tabs and the active tab's horizontally scrollable card, resetting an unavailable contextual tab to Home.
/// With the app's title bar the tabs sit in it (see [`tab_strip`]) and only the card is drawn here.
pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    // A document tab has its own toolbar and no ribbon; the sheets keep the ribbon as it was.
    let collapsed = app.ui.ribbon_collapsed || crate::doc_view::is_active(app);
    let tabs_here = !app.chrome.title_bar;
    let tabs_h = if tabs_here { 34.0 } else { 4.0 };
    let h = if collapsed { tabs_h } else { tabs_h + 92.0 };
    // A contextual tab exists only while its object is selected (Excel hides Table Design once the
    // cell leaves the table); a remembered one that is gone would draw an empty ribbon.
    if CONTEXTUAL_TABS.contains(&app.ui.ribbon_tab.as_str()) && !contextual_tabs(app).contains(&app.ui.ribbon_tab.as_str()) {
        app.ui.ribbon_tab = "Home".to_string();
    }
    let top = if tabs_here { 0 } else { 4 };
    egui::Panel::top("ribbon")
        .exact_size(h)
        .frame(egui::Frame::NONE.fill(t.window).inner_margin(egui::Margin { left: 10, right: 10, top, bottom: 6 }))
        .show(ui, |ui| {
            if tabs_here {
                let tabs_rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 32.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(tabs_rect), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        tab_strip(app, ui);
                    });
                });
            }
            if collapsed {
                return;
            }
            // Ribbon card. The row above it can be wider than a narrow window, so the card is kept
            // within the window (with the margin it has on the left), or its right scroll arrow
            // would be drawn off screen.
            let left = ui.cursor().min.x;
            let screen = ui.ctx().content_rect();
            let fits = (screen.right() - left - (left - screen.left()).max(0.0)).max(0.0);
            let card = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width().min(fits), 88.0));
            ui.painter().rect_filled(card, 10.0, t.ribbon);
            ui.painter().rect_stroke(card, 10.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Inside);
            let inner = card.shrink2(vec2(10.0, 6.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                // One scroll state per tab: a tab opened after scrolling another starts at its
                // left edge, and a tab keeps its own offset while others are used.
                let tab = app.ui.ribbon_tab.clone();
                let mut area = egui::ScrollArea::horizontal()
                    .id_salt(("ribbon_scroll", tab.as_str()))
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
                // egui 0.37 keeps `ScrollArea`'s offset private; `scroll_offset` is the supported
                // way to move it. An arrow click records the requested offset for the next frame.
                // Expire it if this tab stops rendering, rather than replaying it much later.
                if let Some((frame, x)) = ui.ctx().data_mut(|d| d.remove_temp::<(u64, f32)>(RibbonOverflow::scroll_target_id(tab.as_str())))
                    && ui.ctx().cumulative_frame_nr().saturating_sub(frame) <= 1
                {
                    area = area.horizontal_scroll_offset(x);
                }
                let scroll = area.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        match app.ui.ribbon_tab.as_str() {
                            "Home" => home(app, ui),
                            "Insert" => insert(app, ui),
                            "Draw" => draw(app, ui),
                            "Page Layout" => page_layout(app, ui),
                            "Formulas" => formulas(app, ui),
                            "Data" => data(app, ui),
                            "Review" => review(app, ui),
                            "View" => view(app, ui),
                            "Automate" => automate(app, ui),
                            "Table Design" => table_design(app, ui),
                            "Chart Design" => chart_design(app, ui),
                            crate::paper_view::TAB => crate::paper_view::ribbon_tab(app, ui),
                            _ => home(app, ui),
                        }
                    });
                });
                scroll_arrows(ui, &t, tab.as_str(), scroll);
            });
        });
}

/// The File tab and the ribbon tabs (contextual ones last), laid out left to right in `ui`: in
/// the title bar when the app draws one, else above the ribbon card. Clicking the active tab
/// collapses the ribbon, double-clicking toggles it, and a tab click leaves the File view.
pub(crate) fn tab_strip(app: &mut SheetApp, ui: &mut Ui) {
    tab_strip_within(app, ui, f32::INFINITY);
}

/// The least room the title bar keeps for File, a tab and the overflow list.
pub(crate) const TABS_MIN: f32 = 130.0;
/// The overflow list's button (»).
const OVERFLOW_W: f32 = 26.0;

/// File and the ribbon's tabs in `room` (from where they start): the tabs that don't fit wait in an
/// overflow list (») after the last that does, the active tab always among those shown.
pub(crate) fn tab_strip_within(app: &mut SheetApp, ui: &mut Ui, room: f32) {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing.x = 2.0;
    let start = ui.cursor().left();
    if app.chrome.file_tab {
        file_menu(app, ui);
    }
    // A document tab has no ribbon, so only File stays.
    if crate::doc_view::is_active(app) {
        return;
    }
    let mut tabs: Vec<&str> = TABS.to_vec();
    let ctx_tabs = contextual_tabs(app);
    tabs.extend(ctx_tabs.iter());
    let font = theme::ui_font(13.5);
    let widths: Vec<f32> =
        tabs.iter().map(|tab| ui.painter().layout_no_wrap(app.ui.language.tr(tab).to_string(), font.clone(), t.text).size().x + 22.0 + 2.0).collect();
    let left = room - (ui.cursor().left() - start);
    let active = app.ui.ribbon_tab.clone();
    let (shown, hidden) = fit_tabs(&tabs, &widths, left, &active);
    for tab in shown {
        ribbon_tab(app, ui, tab, ctx_tabs.contains(&tab), &t);
    }
    if !hidden.is_empty() {
        overflow_tabs(app, ui, &hidden, &t);
    }
}

/// Which tabs show in `room` and which wait in the overflow list: as many as fit, in order, beside
/// the overflow button; the active one always shows (in the last place, when it wouldn't).
fn fit_tabs<'a>(tabs: &[&'a str], widths: &[f32], room: f32, active: &str) -> (Vec<&'a str>, Vec<&'a str>) {
    if widths.iter().sum::<f32>() <= room {
        return (tabs.to_vec(), Vec::new());
    }
    let mut used = OVERFLOW_W;
    let mut fit = 0;
    for w in widths {
        if used + w > room {
            break;
        }
        used += w;
        fit += 1;
    }
    let mut shown: Vec<&'a str> = tabs.iter().take(fit).copied().collect();
    if let Some(&tab) = tabs.iter().skip(fit).find(|tab| **tab == active) {
        shown.pop();
        shown.push(tab);
    }
    let hidden = tabs.iter().filter(|tab| !shown.contains(tab)).copied().collect();
    (shown, hidden)
}

/// One of the ribbon's tabs: a click shows its commands (again on the active one, hides them), a
/// double-click shows or hides the ribbon.
fn ribbon_tab(app: &mut SheetApp, ui: &mut Ui, tab: &str, contextual: bool, t: &Tokens) {
    let collapsed = app.ui.ribbon_collapsed;
    let active = app.ui.ribbon_tab == tab && app.backstage.is_none();
    let font = theme::ui_font(13.5);
    let label = app.ui.language.tr(tab);
    let tw = ui.painter().layout_no_wrap(label.to_string(), font.clone(), t.text).size().x;
    let (r, resp) = ui.allocate_exact_size(vec2(tw + 22.0, 30.0), Sense::click());
    if resp.hovered() && !active {
        ui.painter().rect_filled(r.shrink2(vec2(2.0, 4.0)), 5.0, t.hover);
    }
    let color = if contextual {
        t.accent
    } else if active {
        t.text
    } else {
        t.text_dim
    };
    // A point above the centre, so the labels' glyphs line up with the title bar's buttons and
    // the AutoSave label beside them (the larger tab font otherwise reads a pixel low).
    let text_at = r.center() - vec2(0.0, 1.0);
    ui.painter().text(text_at, Align2::CENTER_CENTER, label, if active { theme::ui_bold(13.5) } else { font }, color);
    if active {
        let ul = Rect::from_center_size(pos2(r.center().x, r.bottom() - 3.0), vec2(tw.clamp(20.0, 40.0), 3.0));
        ui.painter().rect_filled(ul, 1.5, t.accent);
    }
    if resp.clicked() {
        if active && !collapsed {
            app.ui.ribbon_collapsed = true;
        } else {
            show_tab(app, tab);
        }
    }
    if resp.double_clicked() {
        app.ui.ribbon_collapsed = !collapsed;
    }
    if app.keytips.prefix() == Some("")
        && let Some(sequence) = keytip_table::tab_sequence(tab)
    {
        keytip(app, ui, sequence, pos2(r.center().x, r.bottom() - 1.0));
    }
}

/// Shows the ribbon tab `tab`'s commands.
fn show_tab(app: &mut SheetApp, tab: &str) {
    app.ui.ribbon_tab = tab.to_string();
    app.ui.ribbon_collapsed = false;
    app.backstage = None;
}

/// The overflow list (») of the tabs the title bar has no room for: one picked shows its commands.
fn overflow_tabs(app: &mut SheetApp, ui: &mut Ui, hidden: &[&str], t: &Tokens) {
    let lang = app.ui.language;
    let text = egui::RichText::new("»").font(theme::ui_font(15.0)).color(t.text_dim);
    let button = ui.add(egui::Button::new(text).frame(false).min_size(vec2(OVERFLOW_W - 2.0, 30.0)));
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, lang.tr("More tabs")));
    let button = button.on_hover_text(lang.tr("More tabs"));
    egui::Popup::menu(&button).show(|ui| {
        for tab in hidden {
            if ui.button(lang.tr(tab)).clicked() {
                show_tab(app, tab);
                ui.close();
            }
        }
    });
}

/// How much of the active tab's groups the ribbon card shows, recorded each frame for the scroll
/// arrows and for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RibbonOverflow {
    /// Width of all the tab's groups.
    pub content: f32,
    /// Width of the card's content area.
    pub visible: f32,
    /// How far the groups are scrolled.
    pub offset: f32,
    /// Height of the tallest group (a column of small buttons) and of the content area.
    pub content_height: f32,
    pub visible_height: f32,
}

impl RibbonOverflow {
    /// Returns the stable id for the ribbon overflow state.
    fn id() -> egui::Id {
        egui::Id::unique("ribbon_overflow")
    }

    /// Where an arrow click asks the next frame's `ScrollArea` to scroll to.
    fn scroll_target_id(tab: &str) -> egui::Id {
        egui::Id::unique(("ribbon_scroll_target", tab))
    }

    /// Last frame's overflow.
    pub fn get(ctx: &egui::Context) -> RibbonOverflow {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }

    /// Whether the groups are wider than the card.
    pub fn overflows(&self) -> bool {
        self.content > self.visible + 0.5
    }
}

/// When the tab's groups are wider than the card, arrows at its edges scroll them (horizontal wheel or
/// trackpad input over the card still does too).
fn scroll_arrows(ui: &mut Ui, t: &Tokens, tab: &str, scroll: egui::scroll_area::ScrollAreaOutput<()>) {
    let inner = scroll.inner_rect;
    let max = (scroll.content_size.x - inner.width()).max(0.0);
    let overflow = RibbonOverflow {
        content: scroll.content_size.x,
        visible: inner.width(),
        offset: scroll.state.clamped_offset().x,
        content_height: scroll.content_size.y,
        visible_height: inner.height(),
    };
    ui.ctx().data_mut(|d| d.insert_temp(RibbonOverflow::id(), overflow));
    if !overflow.overflows() {
        return;
    }
    let step = (inner.width() * 0.6).max(60.0);
    let mut target = None;
    for (left, show) in [(true, overflow.offset > 0.5), (false, overflow.offset < max - 0.5)] {
        if !show {
            continue;
        }
        let r = if left {
            Rect::from_min_size(inner.left_top(), vec2(18.0, inner.height()))
        } else {
            Rect::from_min_size(pos2(inner.right() - 18.0, inner.top()), vec2(18.0, inner.height()))
        };
        let resp = ui.interact(r, ui.scope_id().with(("ribbon_scroll_arrow", left)), Sense::click());
        ui.painter().rect_filled(r, 4.0, if resp.hovered() { t.hover } else { t.ribbon });
        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Inside);
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), if left { Icon::Left } else { Icon::Right }, t.text);
        let name = if left { "Scroll ribbon left" } else { "Scroll ribbon right" };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if resp.on_hover_text(crate::i18n::current(ui.ctx()).tr(name)).clicked() {
            target = Some(if left { overflow.offset - step } else { overflow.offset + step });
        }
    }
    if let Some(x) = target {
        let frame = ui.ctx().cumulative_frame_nr();
        ui.ctx().data_mut(|d| d.insert_temp(RibbonOverflow::scroll_target_id(tab), (frame, x.clamp(0.0, max))));
        ui.ctx().request_repaint();
    }
}

/// The File tab opens the Backstage view (New, Open, Info, Save As, Print, Export, Options…), like
/// Excel's; the ribbon's tab and collapsed state are left as they were for when it closes.
fn file_menu(app: &mut SheetApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let label = egui::RichText::new(app.ui.language.tr("File")).font(theme::ui_font(13.5)).color(t.accent);
    let file = ui.add(egui::Button::new(label).frame(false).min_size(vec2(46.0, 30.0)));
    if file.clicked() {
        app.open_backstage(crate::backstage::Page::Home);
    }
    if app.keytips.prefix() == Some("")
        && let Some(sequence) = keytip_table::tab_sequence("File")
    {
        keytip(app, ui, sequence, pos2(file.rect.center().x, file.rect.bottom() - 1.0));
    }
}

/// System / Light / Dark, as in the View tab's Display theme box (`view.theme`).
fn theme_choices(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let mode = app.ui.theme_mode();
    for (value, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
        if ui.radio(mode == value, lang.tr(label)).clicked() {
            act(app, "view.theme", json!({"mode": value}));
            ui.close();
        }
    }
}

const CONTEXTUAL_TABS: [&str; 3] = ["Table Design", "Chart Design", crate::paper_view::TAB];

fn contextual_tabs(app: &SheetApp) -> Vec<&'static str> {
    let mut v = Vec::new();
    if let Some(d) = app.session.active()
        && let Some(sh) = d.wb.active()
    {
        if sh.table_at(d.selection.active).is_some() {
            v.push("Table Design");
        }
        if app.selected_chart.is_some_and(|id| sh.charts.iter().any(|c| c.id == id)) {
            v.push("Chart Design");
        }
        if app.grid.hf_edit.is_some() {
            v.push(crate::paper_view::TAB);
        }
    }
    v
}

#[cfg(test)]
mod fit_tabs_tests {
    use super::fit_tabs;

    #[test]
    fn the_tabs_that_dont_fit_wait_in_the_overflow_list_with_the_active_one_shown() {
        let tabs = ["Home", "Insert", "Draw", "Data", "View"];
        let widths = [60.0, 60.0, 60.0, 60.0, 60.0];
        assert_eq!(fit_tabs(&tabs, &widths, 400.0, "Home"), (tabs.to_vec(), vec![]), "all fit");
        // Room for two beside the overflow button.
        let (shown, hidden) = fit_tabs(&tabs, &widths, 160.0, "Home");
        assert_eq!((shown, hidden), (vec!["Home", "Insert"], vec!["Draw", "Data", "View"]));
        // The active one takes the last place.
        let (shown, hidden) = fit_tabs(&tabs, &widths, 160.0, "View");
        assert_eq!((shown, hidden), (vec!["Home", "View"], vec!["Insert", "Draw", "Data"]));
        // No room at all: the active one still shows.
        let (shown, _) = fit_tabs(&tabs, &widths, 10.0, "Data");
        assert_eq!(shown, vec!["Data"]);
    }
}
