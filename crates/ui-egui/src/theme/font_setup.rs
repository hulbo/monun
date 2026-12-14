#[cfg(not(target_arch = "wasm32"))]
use super::Blob;
use super::font_fallback::{cjk_hangul_bold, load_fallback};
use super::{Arc, Color32, FontData, FontDefinitions, FontFamily, FontId};
use egui::epaint::text::{FontVariationAxis, Tag};

/// Android's interface font. It is variable (weight, width, italic): [`set_style`] draws the bold
/// and italic roles from it at their weight and slant, as Android has no bold or italic file.
/// Without it the app drew its Latin in egui's own light face, which has no bold.
const ANDROID_SANS: &str = "/system/fonts/Roboto-Regular.ttf";

/// The weight a variable face is set to for bold text (CSS `bold`).
const BOLD_WEIGHT: f32 = 700.0;

/// The light or dark value of a colour, by mode.
pub(super) fn pick<T>(dark: bool, light: T, dark_value: T) -> T {
    if dark { dark_value } else { light }
}

pub const UI: &str = "ui";

pub const UI_BOLD: &str = "ui-bold";

pub const CELL: &str = "cell";

pub const CELL_BOLD: &str = "cell-bold";

pub const CELL_ITALIC: &str = "cell-italic";

pub const CELL_BOLD_ITALIC: &str = "cell-bold-italic";

pub const SERIF: &str = "serif";

pub const MONO: &str = "mono";

/// Inline code in documents: [`MONO`]'s faces, drawn lower by [`CODE_DROP`].
pub const DOC_CODE: &str = "doc-code";

/// How far below its own baseline inline code is drawn, as a share of its size. Consolas keeps
/// more room under its baseline than the interface font, so code set at nine tenths of the text's
/// size sat about 0.15 of its size high on the line, and high in its shaded box.
const CODE_DROP: f32 = 0.15;

pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}

pub fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_BOLD.into()))
}

/// The font family to use for a cell font name and weight.
///
/// When the name is an installed font whose faces were bound by [`font_definitions`], that family
/// is used; otherwise the name is bucketed to one of the built-in roles (mono/serif/cell). egui
/// panics on a family that was never bound, so the installed branch is gated on
/// [`crate::fonts::is_bound`] and never names a family egui hasn't been given.
pub fn cell_family(name: &str, bold: bool, italic: bool) -> FontFamily {
    let role = crate::fonts::role_key(name, bold, italic);
    if crate::fonts::is_bound(&role) {
        return FontFamily::Name(role.into());
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("courier") || lower.contains("mono") || lower.contains("consolas") {
        return FontFamily::Name(MONO.into());
    }
    if lower.contains("times")
        || lower.contains("georgia")
        || lower.contains("cambria")
        || lower.contains("serif") && !lower.contains("sans")
        || lower.contains("garamond")
    {
        return FontFamily::Name(SERIF.into());
    }
    FontFamily::Name(
        match (bold, italic) {
            (true, true) => CELL_BOLD_ITALIC,
            (true, false) => CELL_BOLD,
            (false, true) => CELL_ITALIC,
            (false, false) => CELL,
        }
        .into(),
    )
}

/// Width in points, at 100% zoom, of one line of cell text drawn as the grid draws it: in the
/// face [`cell_family`] picks, which on a machine without the named font is a wider or narrower
/// substitute (#1316). A family the active font set doesn't have yet (bound fonts apply from the
/// next frame) falls back to the engine's estimate rather than letting egui panic on it.
///
/// `exact` lays the text out (a galley kept until the end of the frame); otherwise the glyph
/// advances are summed without kerning, which is cheap and never narrower. This takes the
/// Context lock (`fonts_mut`): never call it, or run a command, while an egui lock is held.
pub fn cell_text_width(ctx: &egui::Context, text: &str, font: &monun_engine::model::Font, exact: bool) -> f32 {
    let family = cell_family(&font.name, font.bold, font.italic);
    let id = FontId::new(font.size * 96.0 / 72.0, family);
    ctx.fonts_mut(|f| {
        f.families().contains(&id.family).then(|| {
            if exact {
                f.layout_no_wrap(text.to_owned(), id, Color32::PLACEHOLDER).size().x
            } else {
                // Half a point covers the galley's rounding of its width up to the pixel grid.
                text.chars().map(|c| f.glyph_width(&id, c)).sum::<f32>() + 0.5
            }
        })
    })
    .unwrap_or_else(|| monun_engine::cmd::format::approx_text_width(text, font.size, font.bold))
}

/// Whether epaint can open face `index` of this font file and it maps characters to glyphs.
/// epaint panics (in `Context::set_fonts`, i.e. on startup) on a face it can't open, so every font
/// file we did not ship is checked first with the same parser and the same call epaint makes
/// (`skrifa::FontRef::from_index`): a corrupt file, something that is not an sfnt at all, or a
/// collection index past the end is rejected instead of crashing the app (#226). A face whose
/// character map is unreadable (a truncated file) would open but draw nothing, so it is refused
/// too and the next candidate gets its turn.
pub(crate) fn font_parses(bytes: &[u8], index: u32) -> bool {
    use skrifa::MetadataProvider;
    skrifa::FontRef::from_index(bytes, index).is_ok_and(|font| font.charmap().has_map())
}

/// Loads the first candidate that exists and parses. A file that exists but can't be parsed is
/// skipped with a warning and the next candidate is tried.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn try_load(paths: &[(&str, u32)]) -> Option<FontData> {
    for (p, index) in paths {
        if let Some(blob) = font_file(p, *index) {
            return Some(FontData::from_blob(blob, *index));
        }
    }
    None
}

/// The interface and script fallback font files, each read once per run and kept as a shared
/// `Blob` for the rest of it. egui shares the blob instead of copying the file into its text
/// engine, because every one of these files is loaded by every font rebuild for as long as the
/// app runs. Only a file that parses is kept: a missing or broken one is looked for again next
/// time.
#[cfg(not(target_arch = "wasm32"))]
fn font_file(path: &str, index: u32) -> Option<Blob> {
    static FILES: std::sync::Mutex<std::collections::BTreeMap<String, Blob>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let mut files = FILES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(blob) = files.get(path) {
        let bytes: &[u8] = (**blob).as_ref();
        return font_parses(bytes, index).then(|| std::sync::Arc::clone(blob));
    }
    let bytes = std::fs::read(path).ok()?;
    if !font_parses(&bytes, index) {
        log::warn!("skipping font {path} (face {index}): not a font file egui can read");
        return None;
    }
    let blob: Blob = std::sync::Arc::new(bytes);
    files.insert(path.to_string(), blob.clone());
    Some(blob)
}

/// Last line of defence before [`FontDefinitions`] reach egui: drops every face epaint could not
/// parse (and its key from every family), so a bad font costs a fallback, never a crash.
pub(crate) fn drop_unparseable_fonts(fonts: &mut FontDefinitions) {
    let bad: Vec<String> = fonts.font_data.iter().filter(|(_, fd)| !font_parses(fd.bytes(), fd.index)).map(|(k, _)| k.clone()).collect();
    for key in &bad {
        log::warn!("dropping font {key:?}: egui can't parse it");
        fonts.font_data.remove(key);
    }
    if !bad.is_empty() {
        for chain in fonts.families.values_mut() {
            chain.retain(|k| !bad.contains(k));
        }
    }
}

/// egui's bundled monospace face, used as the last-resort symbol fallback (see `Hack-Regular.ttf`
/// in `epaint_default_fonts`). It is present whenever egui is built with `default_fonts`.
const HACK: &str = "Hack";

/// A bundled-face character with the same meaning as `c`, for interface chrome whose exact symbol
/// no bundled face has (`✕`, `✓`, `⌃`). Document text still needs a real glyph; this is only a
/// display fallback and never changes the characters a command inserts or stores.
pub fn symbol_fallback(c: char) -> Option<char> {
    match c {
        '✕' => Some('×'),
        '✓' => Some('✔'),
        '⌃' => Some('^'),
        _ => None,
    }
}

/// `text` with every character the current font set cannot draw replaced by its semantic fallback
/// (see [`symbol_fallback`]). Used by chrome tooltips so a host without symbol faces never paints
/// a tofu box; it is not applied to workbook text.
pub fn available_text(ui: &egui::Ui, text: &str) -> String {
    let font = ui_font(13.0);
    text.chars().map(|c| if ui.ctx().fonts_mut(|f| f.has_glyph(&font, c)) { c } else { symbol_fallback(c).unwrap_or(c) }).collect()
}

#[cfg(target_arch = "wasm32")]
pub(super) fn try_load(_paths: &[(&str, u32)]) -> Option<FontData> {
    None
}

fn home_fonts(file: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    format!("{home}/Library/Fonts/{file}")
}

/// Every file in `files` under every directory in `dirs`, directory first, in the same order a
/// nested loop over the directories would add them.
pub(super) fn in_dirs(dirs: &[&str], files: &[&str]) -> Vec<String> {
    dirs.iter().flat_map(|d| files.iter().map(move |f| format!("{d}/{f}"))).collect()
}

/// Candidate font files per role, in preference order.
pub(super) fn candidates(role: &str) -> Vec<(String, u32)> {
    let mac_sys = "/System/Library/Fonts";
    let mac_sup = "/System/Library/Fonts/Supplemental";
    let win = std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    // ChromeOS's Linux container (Crostini) mounts the host's fonts under `chromeos/` (#1762).
    let lin = ["/usr/share/fonts/truetype", "/usr/share/fonts", "/usr/local/share/fonts", "/usr/share/fonts/TTF", "/usr/share/fonts/chromeos"];
    let mut v: Vec<(String, u32)> = Vec::new();
    let mut add = |s: String, i: u32| v.push((s, i));
    match role {
        "ui" => {
            add(format!("{mac_sys}/SFNS.ttf"), 0);
            add(format!("{mac_sys}/HelveticaNeue.ttc"), 0);
            add(format!("{win}\\segoeui.ttf"), 0);
            for p in in_dirs(
                &lin,
                &["cantarell/Cantarell-Regular.otf", "noto/NotoSans-Regular.ttf", "dejavu/DejaVuSans.ttf", "liberation/LiberationSans-Regular.ttf"],
            ) {
                add(p, 0);
            }
            // Fedora keeps each family in its own package folder (#54).
            add("/usr/share/fonts/abattis-cantarell-fonts/Cantarell-Regular.otf".into(), 0);
            add("/usr/share/fonts/google-noto/NotoSans-Regular.ttf".into(), 0);
            add("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".into(), 0);
            add("/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf".into(), 0);
            add(ANDROID_SANS.into(), 0);
        }
        "ui-bold" => {
            add(format!("{mac_sys}/HelveticaNeue.ttc"), 1);
            add(format!("{win}\\segoeuib.ttf"), 0);
            for p in in_dirs(&lin, &["noto/NotoSans-Bold.ttf", "dejavu/DejaVuSans-Bold.ttf", "liberation/LiberationSans-Bold.ttf"]) {
                add(p, 0);
            }
            add("/usr/share/fonts/google-noto/NotoSans-Bold.ttf".into(), 0);
            add("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf".into(), 0);
            add("/usr/share/fonts/liberation-sans-fonts/LiberationSans-Bold.ttf".into(), 0);
            add(ANDROID_SANS.into(), 0);
        }
        "cell" | "cell-bold" | "cell-italic" | "cell-bold-italic" => {
            let (carlito, calibri_win, calibri_mac, arial_mac, arial_win, lib, dejavu) = match role {
                "cell" => {
                    ("Carlito-Regular.ttf", "calibri.ttf", "Calibri.ttf", "Arial.ttf", "arial.ttf", "LiberationSans-Regular.ttf", "DejaVuSans.ttf")
                }
                "cell-bold" => (
                    "Carlito-Bold.ttf",
                    "calibrib.ttf",
                    "Calibri Bold.ttf",
                    "Arial Bold.ttf",
                    "arialbd.ttf",
                    "LiberationSans-Bold.ttf",
                    "DejaVuSans-Bold.ttf",
                ),
                "cell-italic" => (
                    "Carlito-Italic.ttf",
                    "calibrii.ttf",
                    "Calibri Italic.ttf",
                    "Arial Italic.ttf",
                    "ariali.ttf",
                    "LiberationSans-Italic.ttf",
                    "DejaVuSans-Oblique.ttf",
                ),
                _ => (
                    "Carlito-BoldItalic.ttf",
                    "calibriz.ttf",
                    "Calibri Bold Italic.ttf",
                    "Arial Bold Italic.ttf",
                    "arialbi.ttf",
                    "LiberationSans-BoldItalic.ttf",
                    "DejaVuSans-BoldOblique.ttf",
                ),
            };
            // Calibri if the user has it installed system-wide (never from an Office bundle).
            add(format!("/Library/Fonts/{calibri_mac}"), 0);
            add(home_fonts(calibri_mac), 0);
            add(format!("{win}\\{calibri_win}"), 0);
            for p in in_dirs(&lin, &[&format!("crosextra/{carlito}"), &format!("carlito/{carlito}")]) {
                add(p, 0);
            }
            // Fedora keeps each family in its own package folder, as for the UI fonts (#54).
            add(format!("/usr/share/fonts/google-carlito-fonts/{carlito}"), 0);
            add(home_fonts(carlito), 0);
            add(format!("{mac_sup}/{arial_mac}"), 0);
            add(format!("{win}\\{arial_win}"), 0);
            for p in in_dirs(&lin, &[&format!("liberation/{lib}"), &format!("dejavu/{dejavu}")]) {
                add(p, 0);
            }
            add(format!("/usr/share/fonts/liberation-sans-fonts/{lib}"), 0);
            add(format!("/usr/share/fonts/dejavu-sans-fonts/{dejavu}"), 0);
            add(ANDROID_SANS.into(), 0);
        }
        "serif" => {
            add(format!("{mac_sup}/Times New Roman.ttf"), 0);
            add(format!("{win}\\times.ttf"), 0);
            for p in in_dirs(&lin, &["liberation/LiberationSerif-Regular.ttf", "dejavu/DejaVuSerif.ttf"]) {
                add(p, 0);
            }
            add("/usr/share/fonts/liberation-serif-fonts/LiberationSerif-Regular.ttf".into(), 0);
            add("/usr/share/fonts/dejavu-serif-fonts/DejaVuSerif.ttf".into(), 0);
        }
        "mono" => {
            add(format!("{mac_sys}/SFNSMono.ttf"), 0);
            add(format!("{mac_sys}/Menlo.ttc"), 0);
            add(format!("{win}\\consola.ttf"), 0);
            for p in in_dirs(&lin, &["dejavu/DejaVuSansMono.ttf"]) {
                add(p, 0);
            }
            add("/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf".into(), 0);
            // Fedora installs DejaVu Sans Mono only on request. Liberation Mono comes with LibreOffice
            // (in Workstation and KDE by default), Noto Sans Mono (variable, Regular by default) always.
            for p in in_dirs(&lin, &["liberation/LiberationMono-Regular.ttf"]) {
                add(p, 0);
            }
            add("/usr/share/fonts/liberation-mono-fonts/LiberationMono-Regular.ttf".into(), 0);
            add("/usr/share/fonts/google-noto-vf/NotoSansMono[wght].ttf".into(), 0);
        }
        _ => {}
    }
    v
}

/// Builds the font set from system fonts (with egui's defaults as fallback), with the default
/// (non-Japanese) Han order. Never reads the host locale, so tests and snapshots are stable.
pub fn font_definitions() -> FontDefinitions {
    font_definitions_for_language(crate::i18n::Language::En)
}

/// Which Han face leads the fallback chain. Both Han faces cover kana and most kanji, so this only
/// decides glyph shapes (and which face catches a glyph the other lacks); switching between two
/// languages with the same order needs no font rebuild.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HanOrder {
    /// Japanese glyph shapes first (the interface is Japanese).
    Japanese,
    /// Simplified Chinese first: the widest Han coverage, for every other interface language.
    Chinese,
}

impl HanOrder {
    pub fn of(language: crate::i18n::Language) -> Self {
        if language == crate::i18n::Language::Ja { Self::Japanese } else { Self::Chinese }
    }

    /// Whether the font set for `language` carries the Han faces from the start: the Japanese and
    /// Chinese interfaces show Han in every label. Any other interface gets them only once text
    /// needs them ([`note_text`]): together they hold tens of MB (Yu Gothic and Microsoft YaHei
    /// are 13 and 19 MB) that a Korean or English session rarely uses, as the Korean faces carry
    /// kana and the common Hanja.
    pub fn eager(language: crate::i18n::Language) -> bool {
        matches!(language, crate::i18n::Language::Ja | crate::i18n::Language::Zh)
    }
}

/// Set once text needed a Han or kana glyph the loaded faces lack ([`note_text`]); from then on
/// every font set this process builds carries the Han faces.
static HAN_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the font set built for `language` now carries the Han faces.
pub fn han_included(language: crate::i18n::Language) -> bool {
    HanOrder::eager(language) || HAN_REQUESTED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Asks for the Han faces when `text` has a Han or kana character that `font`'s chain can't draw,
/// and returns whether this call asked. Only Han and kana characters are looked up, and nothing
/// once the faces were asked for, so calling this for every painted cell costs next to nothing.
pub fn note_text(ctx: &egui::Context, text: &str, font: &FontId) -> bool {
    if HAN_REQUESTED.load(std::sync::atomic::Ordering::Relaxed) || !text.chars().any(is_han_or_kana) {
        return false;
    }
    let missing = ctx.fonts_mut(|f| text.chars().filter(|&c| is_han_or_kana(c)).any(|c| !f.has_glyph(font, c)));
    if missing {
        HAN_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed);
        ctx.request_repaint();
    }
    missing
}

/// Kana, CJK punctuation and Han ideographs: the characters the Han faces exist for.
fn is_han_or_kana(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3134F}')
}

/// Builds the font set with the Han fallback faces ordered for the interface language.
pub fn font_definitions_for_language(language: crate::i18n::Language) -> FontDefinitions {
    font_definitions_with(language, &[])
}

/// egui's bundled faces alone, with no system-font probing or installed workbook-font binding.
///
/// Integration tests use this through their shared harness, so a minimal CI image and a developer
/// machine see the same font set.
pub fn pinned_font_definitions() -> FontDefinitions {
    font_definitions_impl(crate::i18n::Language::En, &[], false, false)
}

/// [`font_definitions_for_language`] that also binds the workbook fonts in `used` that are
/// installed, so cells set in them render with them; the rest fall back to the roles. The bound
/// families are recorded in [`crate::fonts`] so [`cell_family`] only names a family egui has.
pub fn font_definitions_with(language: crate::i18n::Language, used: &[String]) -> FontDefinitions {
    font_definitions_impl(language, used, true, han_included(language))
}

/// Builds the role font chains, script fallbacks (the Han faces only `with_han`), installed workbook fonts, drops unparseable data and records which families were bound.
pub(super) fn font_definitions_impl(language: crate::i18n::Language, used: &[String], system: bool, with_han: bool) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let base_prop: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let base_mono: Vec<String> = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let mut bound: Vec<String> = Vec::new();
    // The non-Latin fallback faces have to sit at the end of each chain: a Latin font owns Latin,
    // and epaint picks the first face that has the glyph, so they only catch their own scripts.
    let fallback = if system { load_fallback(&mut fonts, HanOrder::of(language), with_han) } else { Vec::new() };
    let hack = fonts.font_data.contains_key(HACK).then_some(HACK);
    for role in [UI, UI_BOLD, CELL, CELL_BOLD, CELL_ITALIC, CELL_BOLD_ITALIC, SERIF, MONO] {
        let chain = build_role_chain(&mut fonts, role, &base_prop, &base_mono, &fallback, hack, system);
        fonts.families.insert(FontFamily::Name(role.into()), chain);
        bound.push(role.to_string());
    }
    // Installed workbook fonts, so a cell's chosen font actually renders in it.
    let mut synthetic_bold: Vec<String> = Vec::new();
    if system {
        for family in crate::fonts::installed_among(used) {
            if crate::fonts::lacks_bold(&crate::fonts::faces_of(&family)) {
                synthetic_bold.extend([true, false].map(|italic| crate::fonts::role_key(&family, true, italic)));
            }
            let roles = crate::fonts::bind_family(&mut fonts, &family);
            // Like the role chains, each ends with Hack's symbols and the script fallbacks, so
            // Hangul in a cell set in Arial or Calibri draws instead of showing tofu.
            for role in &roles {
                if let Some(chain) = fonts.families.get_mut(&FontFamily::Name(role.as_str().into())) {
                    for key in hack.iter().map(|h| h.to_string()).chain(fallback.iter().cloned()) {
                        if !chain.contains(&key) {
                            chain.push(key);
                        }
                    }
                }
            }
            bound.extend(roles);
        }
    }
    // Interface text (formula bar, name box, dialogs) falls back to the cell font before the
    // script faces: whatever a cell can draw, the formula bar can draw too, even where no script
    // fallback face was found (#349: macOS UI font without Hebrew, cells in Arial with it).
    bind_cell_fallback(&mut fonts, &fallback);
    if system {
        bind_hangul_bold(&mut fonts, &fallback);
        bind_styled_fallbacks(&mut fonts, &fallback);
    }
    bind_doc_code(&mut fonts);
    // Default proportional text in widgets uses the UI font.
    if let Some(ui) = fonts.families.get(&FontFamily::Name(UI.into())).cloned() {
        fonts.families.insert(FontFamily::Proportional, ui);
    }
    drop_unparseable_fonts(&mut fonts);
    // Only families egui still has data for count as bound (a dropped face can empty a chain).
    bound.retain(|f| fonts.families.get(&FontFamily::Name(f.as_str().into())).is_some_and(|c| !c.is_empty()));
    crate::fonts::set_bound(bound);
    crate::fonts::set_synthetic_bold(synthetic_bold);
    // Bold interface text with no bold face of its own, for Latin or for Hangul, is thickened
    // where documents draw it. Its Latin face must draw bold, and so must a Hangul face ahead of
    // the regular ones: Malgun Gothic Bold, or the bold copy of a variable CJK face (Android's).
    let ui_bold = fonts.families.get(&FontFamily::Name(UI_BOLD.into())).cloned().unwrap_or_default();
    let latin = ui_bold.iter().any(|k| *k == format!("sys-{UI_BOLD}") && draws_bold(&fonts, k));
    let hangul = ui_bold.iter().any(|k| (k == "sys-cjk-hangul-bold" || k.starts_with("sys-cjk-") && k.ends_with("+b")) && draws_bold(&fonts, k));
    crate::fonts::set_ui_bold_synthetic(system && !(latin && hangul));
    fonts
}

/// Whether the font set's face `key` draws bold: a bold face, or a variable one set to a bold
/// weight ([`set_style`]). Android's Roboto, a regular face where it isn't variable, doesn't.
fn draws_bold(fonts: &FontDefinitions, key: &str) -> bool {
    use skrifa::MetadataProvider as _;
    let Some(fd) = fonts.font_data.get(key) else { return false };
    let set_bold = fd.tweak.coords.as_ref().iter().any(|(tag, weight)| *tag == Tag::new(b"wght") && *weight >= 600.0);
    set_bold || skrifa::FontRef::from_index(fd.bytes(), fd.index).is_ok_and(|face| face.attributes().weight.value() >= 600.0)
}

/// Builds one role family's chain: the loaded system face (or its role fallback), egui's bundled
/// proportional/monospace base, Hack's symbols, then the script fallbacks. Keys without font data
/// are dropped, as before.
fn build_role_chain(
    fonts: &mut FontDefinitions,
    role: &str,
    base_prop: &[String],
    base_mono: &[String],
    fallback: &[String],
    hack: Option<&str>,
    system: bool,
) -> Vec<String> {
    let paths = candidates(role);
    let refs: Vec<(&str, u32)> = paths.iter().map(|(p, i)| (p.as_str(), *i)).collect();
    let mut chain: Vec<String> = Vec::new();
    let loaded = if system { try_load(&refs) } else { None };
    if let Some(mut fd) = loaded {
        // Helvetica Neue Bold's own TrueType hints close Cyrillic е into ө at 13 pt on a Retina
        // screen (#1184). Core Text never runs them, so this draws it the way macOS does.
        if cfg!(target_os = "macos") && role == UI_BOLD {
            fd.tweak.hinting = Some(false);
        }
        set_style(&mut fd, role);
        let key = format!("sys-{role}");
        fonts.font_data.insert(key.clone(), Arc::new(fd));
        chain.push(key);
    } else if role == UI_BOLD {
        chain.push(format!("sys-{UI}"));
    } else if role.starts_with("cell-") {
        chain.push(format!("sys-{CELL}"));
    }
    chain.extend(if role == MONO { base_mono.to_vec() } else { base_prop.to_vec() });
    // egui bundles Hack, a monospace face rich in arrows, triangles and keyboard symbols, but
    // 0.37 only puts it in the Monospace family. The interface draws ↑, ▲, ▼, ▸, ▾ and ↳ as
    // text (filter menus, ribbon, keytips), so add it behind the UI/cell and emoji faces; it
    // only catches characters those do not have.
    if let Some(hack) = hack
        && !chain.iter().any(|k| k.as_str() == hack)
    {
        chain.push(hack.to_string());
    }
    chain.extend(fallback.iter().cloned());
    chain.retain(|k| fonts.font_data.contains_key(k));
    chain
}

/// Puts the bold Hangul face in the bold interface family, ahead of the cell face and the script
/// fallbacks that would draw its Hangul regular.
fn bind_hangul_bold(fonts: &mut FontDefinitions, fallback: &[String]) {
    let paths = cjk_hangul_bold();
    let refs: Vec<(&str, u32)> = paths.iter().map(|(p, i)| (p.as_str(), *i)).collect();
    let Some(mut fd) = try_load(&refs) else { return };
    fd.tweak.set_baseline_fallback(true);
    let key = "sys-cjk-hangul-bold".to_string();
    fonts.font_data.insert(key.clone(), Arc::new(fd));
    let cell_key = format!("sys-{CELL}");
    if let Some(chain) = fonts.families.get_mut(&FontFamily::Name(UI_BOLD.into())) {
        let at = chain.iter().position(|k| *k == cell_key || fallback.contains(k)).unwrap_or(chain.len());
        chain.insert(at, key);
    }
}

/// Whether a role draws its text bold, and italic.
fn role_style(role: &str) -> (bool, bool) {
    match role {
        UI_BOLD | CELL_BOLD => (true, false),
        CELL_ITALIC => (false, true),
        CELL_BOLD_ITALIC => (true, true),
        _ => (false, false),
    }
}

/// Where a variable face with `axes` is set for bold or italic text: its weight axis at
/// [`BOLD_WEIGHT`] and its italic axis on, each within the axis's range. Nothing for a static
/// face (it is the weight it is), nor for regular text (the face's own default).
fn styled_coords(axes: &[FontVariationAxis], bold: bool, italic: bool) -> Vec<(Tag, f32)> {
    let within = |value: f32, axis: &FontVariationAxis| value.max(axis.range.min).min(axis.range.max);
    axes.iter()
        .filter_map(|axis| {
            if bold && axis.tag == Tag::new(b"wght") {
                Some((axis.tag, within(BOLD_WEIGHT, axis)))
            } else if italic && axis.tag == Tag::new(b"ital") {
                Some((axis.tag, within(1.0, axis)))
            } else {
                None
            }
        })
        .collect()
}

/// Sets a role's face to the role's weight and slant if it is a variable face (Android's Roboto).
fn set_style(fd: &mut FontData, role: &str) {
    let (bold, italic) = role_style(role);
    for (tag, value) in styled_coords(&fd.variation_axes(), bold, italic) {
        fd.tweak.coords.push(tag, value);
    }
}

/// Puts in each bold or italic role, ahead of the script fallbacks, a copy of every variable
/// fallback face set to the role's weight and slant (sharing the file's bytes). Android's
/// Noto Sans CJK is its only Hangul face, variable and with no bold file beside it: without the
/// copy a bold heading's Hangul came out regular there.
fn bind_styled_fallbacks(fonts: &mut FontDefinitions, fallback: &[String]) {
    for role in [UI_BOLD, CELL_BOLD, CELL_ITALIC, CELL_BOLD_ITALIC] {
        let (bold, italic) = role_style(role);
        let mut copies: Vec<String> = Vec::new();
        for key in fallback {
            let Some(data) = fonts.font_data.get(key) else { continue };
            let coords = styled_coords(&data.variation_axes(), bold, italic);
            if coords.is_empty() {
                continue;
            }
            // Named by what it is set to, so the bold and the bold italic roles of a face with no
            // italic axis share one copy.
            let wght = coords.iter().any(|(tag, _)| *tag == Tag::new(b"wght"));
            let ital = coords.iter().any(|(tag, _)| *tag == Tag::new(b"ital"));
            let copy_key = format!("{key}+{}{}", if wght { "b" } else { "" }, if ital { "i" } else { "" });
            if !fonts.font_data.contains_key(&copy_key) {
                let mut fd = (**data).clone();
                for (tag, value) in coords {
                    fd.tweak.coords.push(tag, value);
                }
                fonts.font_data.insert(copy_key.clone(), Arc::new(fd));
            }
            copies.push(copy_key);
        }
        if let Some(chain) = fonts.families.get_mut(&FontFamily::Name(role.into())) {
            let at = chain.iter().position(|k| fallback.contains(k)).unwrap_or(chain.len());
            chain.splice(at..at, copies);
        }
    }
}

/// Binds [`DOC_CODE`]: a copy of each [`MONO`] face (the font bytes are shared) drawn
/// [`CODE_DROP`] lower, so code's baseline meets the text around it. The fallback faces move with
/// it, as Hangul in code shares the code's baseline.
fn bind_doc_code(fonts: &mut FontDefinitions) {
    let chain = fonts.families.get(&FontFamily::Name(MONO.into())).cloned().unwrap_or_default();
    let mut keys = Vec::with_capacity(chain.len());
    for key in chain {
        let Some(data) = fonts.font_data.get(&key) else { continue };
        let mut fd = (**data).clone();
        fd.tweak.y_offset_factor += CODE_DROP;
        let code_key = format!("{key}+{DOC_CODE}");
        fonts.font_data.insert(code_key.clone(), Arc::new(fd));
        keys.push(code_key);
    }
    fonts.families.insert(FontFamily::Name(DOC_CODE.into()), keys);
}

/// Inserts the loaded cell face before the script fallbacks of the interface families, so the
/// formula bar and dialogs can draw whatever a cell can (#349).
fn bind_cell_fallback(fonts: &mut FontDefinitions, fallback: &[String]) {
    let cell_key = format!("sys-{CELL}");
    if !fonts.font_data.contains_key(&cell_key) {
        return;
    }
    for role in [UI, UI_BOLD, SERIF, MONO] {
        if let Some(chain) = fonts.families.get_mut(&FontFamily::Name(role.into()))
            && !chain.contains(&cell_key)
        {
            let at = chain.iter().position(|k| fallback.contains(k)).unwrap_or(chain.len());
            chain.insert(at, cell_key.clone());
        }
    }
}

#[cfg(test)]
mod font_binding_tests {
    use super::*;

    /// The families [`font_definitions`] always binds, whatever is installed.
    fn always_bound() -> Vec<String> {
        [UI, UI_BOLD, CELL, CELL_BOLD, CELL_ITALIC, CELL_BOLD_ITALIC, SERIF, MONO].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_name_that_is_not_an_installed_font_gets_a_built_in_role() {
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Nothing installed: every name buckets to a role that font_definitions bound.
        crate::fonts::set_bound(always_bound());
        for name in ["", "Calibri", "Courier New", "Times New Roman", "Grossly Missing Font", "\u{1F600}"] {
            for (b, i) in [(false, false), (true, false), (false, true), (true, true)] {
                let FontFamily::Name(fam) = cell_family(name, b, i) else { panic!("{name:?} should name a family") };
                assert!(crate::fonts::is_bound(&fam), "{name:?} {b} {i} → unbound {fam:?}");
            }
        }
    }

    #[test]
    fn a_bound_installed_font_is_used_by_name() {
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let role = crate::fonts::role_key("Ubuntu", true, false);
        crate::fonts::set_bound(always_bound().into_iter().chain([role.clone()]));
        assert!(matches!(cell_family("Ubuntu", true, false), FontFamily::Name(f) if *f == *role));
        // The same family in a style that wasn't bound falls back to a built-in role that is.
        let FontFamily::Name(fallback) = cell_family("Ubuntu", false, true) else { panic!("should name a family") };
        assert!(crate::fonts::is_bound(&fallback), "the fallback is a bound role");
        crate::fonts::set_bound(always_bound());
    }

    #[test]
    fn arbitrary_names_never_yield_an_unbound_family() {
        let _g = crate::fonts::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // A workbook can hold any font name; none may name a family egui has no data for.
        crate::fonts::set_bound(always_bound());
        for seed in 0..500u32 {
            let name: String =
                (0..(seed % 40)).map(|k| char::from_u32(0x20 + (seed.wrapping_mul(31).wrapping_add(k) % 0x5F)).unwrap_or('x')).collect();
            let FontFamily::Name(fam) = cell_family(&name, seed % 2 == 0, seed % 3 == 0) else { continue };
            assert!(crate::fonts::is_bound(&fam), "{name:?} → unbound {fam:?}");
        }
    }

    fn axis(tag: &[u8; 4], min: f32, max: f32) -> FontVariationAxis {
        FontVariationAxis { tag: Tag::new(tag), name: None, range: egui::Rangef::new(min, max), default: min, hidden: false }
    }

    #[test]
    fn a_variable_face_is_set_bold_and_italic_for_its_roles() {
        // Android's Roboto: weight, width and italic axes.
        let roboto = [axis(b"ital", 0.0, 1.0), axis(b"wdth", 75.0, 100.0), axis(b"wght", 100.0, 900.0)];
        let (bold, italic) = role_style(CELL_BOLD_ITALIC);
        let coords = styled_coords(&roboto, bold, italic);
        assert_eq!(coords, vec![(Tag::new(b"ital"), 1.0), (Tag::new(b"wght"), BOLD_WEIGHT)]);
        let (bold, italic) = role_style(UI_BOLD);
        assert_eq!(styled_coords(&roboto, bold, italic), vec![(Tag::new(b"wght"), BOLD_WEIGHT)]);
        // Regular text keeps the face's own default; a static face is the weight it is.
        let (bold, italic) = role_style(UI);
        assert!(styled_coords(&roboto, bold, italic).is_empty());
        assert!(styled_coords(&[], true, true).is_empty());
        // A weight axis that stops short of bold goes as far as it can.
        assert_eq!(styled_coords(&[axis(b"wght", 300.0, 600.0)], true, false), vec![(Tag::new(b"wght"), 600.0)]);
    }

    #[test]
    fn a_face_set_to_a_bold_weight_draws_bold() {
        let mut fonts = FontDefinitions::default();
        let key = "Ubuntu-Light";
        let Some(light) = fonts.font_data.get(key).cloned() else { panic!("egui bundles {key}") };
        assert!(!draws_bold(&fonts, key), "egui's own face is light");
        let mut set = (*light).clone();
        set.tweak.coords.push(Tag::new(b"wght"), BOLD_WEIGHT);
        fonts.font_data.insert("set-bold".into(), Arc::new(set));
        assert!(draws_bold(&fonts, "set-bold"), "a face set to a bold weight");
        assert!(!draws_bold(&fonts, "no-such-face"));
    }

    #[test]
    fn the_bold_and_italic_roles_are_known_by_name() {
        assert_eq!(role_style(UI_BOLD), (true, false));
        assert_eq!(role_style(CELL_BOLD), (true, false));
        assert_eq!(role_style(CELL_ITALIC), (false, true));
        assert_eq!(role_style(CELL_BOLD_ITALIC), (true, true));
        for role in [UI, CELL, SERIF, MONO] {
            assert_eq!(role_style(role), (false, false), "{role}");
        }
    }
}
