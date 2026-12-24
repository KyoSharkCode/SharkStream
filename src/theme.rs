//! Look of SharkStream: the theme of SharkTools and SharkCut.
//!
//! Neutral charcoal greys with a very slight blue tint, and the brand only in
//! accents (focus, selection, the main action). The values are the ones of
//! `Theme.qml` in SharkCut, so the applications look like one family. Around the
//! previews, as around SharkCut's viewer, almost black: it does not change how
//! their colours look.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};

// Surfaces, from deepest to most raised.
pub const FONDO: Color32 = Color32::from_rgb(0x14, 0x16, 0x1C);
pub const PANEL: Color32 = Color32::from_rgb(0x1B, 0x1E, 0x26);
pub const PANEL_ELEVADO: Color32 = Color32::from_rgb(0x23, 0x27, 0x33);
pub const BORDE: Color32 = Color32::from_rgb(0x2C, 0x31, 0x40);
/// Around the previews.
pub const VISOR_FONDO: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x10);

/// Over the window, behind a dialog.
pub const VELO: Color32 = Color32::from_black_alpha(0x99);

// Text (never pure white: easier on the eyes).
pub const TEXTO: Color32 = Color32::from_rgb(0xE6, 0xE8, 0xEE);
pub const TEXTO_SECUNDARIO: Color32 = Color32::from_rgb(0x9A, 0xA3, 0xB5);
pub const TEXTO_DESACTIVADO: Color32 = Color32::from_rgb(0x5F, 0x67, 0x78);

// Accents derived from the brand, with restrained saturation.
pub const ACENTO: Color32 = Color32::from_rgb(0x4F, 0xC3, 0xD1);
/// Pure Bioluz: the knob of a slider while it is dragged.
pub const CABEZAL: Color32 = Color32::from_rgb(0x6F, 0xE3, 0xF0);

// States.
pub const OK: Color32 = Color32::from_rgb(0x4F, 0xBF, 0x8F);
pub const AVISO: Color32 = Color32::from_rgb(0xE0, 0xB4, 0x40);
pub const ERROR: Color32 = Color32::from_rgb(0xD0, 0x46, 0x5F);

// Measures.
pub const RADIO: f32 = 6.0;
/// Corner radius of pop-up menus and tooltips.
pub const RADIO_MENU: f32 = 4.0;
/// Corner radius of the items of a list.
pub const RADIO_LISTA: f32 = 3.0;
/// Height of buttons and tabs.
pub const ALTO_BOTON: f32 = 30.0;
pub const TAM_TEXTO: f32 = 13.0;
pub const TAM_TEXTO_PEQUENO: f32 = 11.0;
pub const TAM_TITULO: f32 = 18.0;
/// The name of the application in «Acerca de».
pub const TAM_NOMBRE: f32 = 22.0;

const BOLD: &str = "negrita";

/// Running text.
pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Bold text: names, headings, labels.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// The font of the system (Segoe UI on Windows, as in SharkCut), if it is
/// there: the first file of the list that can be read.
fn system_font(files: &[&str]) -> Option<Vec<u8>> {
    files.iter().find_map(|file| std::fs::read(file).ok())
}

/// The scripts the font of the system does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    /// Japanese and Chinese share most of their characters.
    Han,
    Hangul,
}

fn script(letter: char) -> Option<Script> {
    match letter {
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7AF}' => Some(Script::Hangul),
        '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}' => {
            Some(Script::Han)
        }
        _ => None,
    }
}

/// Gets ready to show a text someone else wrote (the names on Twitch): the
/// first time it has Japanese, Chinese or Korean, their fonts of Windows are
/// added behind the usual one. They are large, so not before.
pub fn prepare_for(ctx: &egui::Context, text: &str) {
    static ADDED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    for script in text.chars().filter_map(script) {
        if ADDED[script as usize].swap(true, Ordering::Relaxed) {
            continue;
        }
        let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let files: &[&str] = match script {
            Script::Han => &["YuGothM.ttc", "msyh.ttc"],
            Script::Hangul => &["malgun.ttf"],
        };
        for file in files {
            if let Ok(bytes) = std::fs::read(format!("{windows}\\Fonts\\{file}")) {
                let families = [FontFamily::Proportional, FontFamily::Name(BOLD.into())];
                let families = families.map(|family| InsertFontFamily { family, priority: FontPriority::Lowest });
                ctx.add_font(FontInsert::new(file, FontData::from_owned(bytes), families.to_vec()));
            }
        }
    }
}

pub fn install(ctx: &egui::Context) {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let regular = system_font(&[
        &format!("{windows}\\Fonts\\segoeui.ttf"),
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]);
    let bold = system_font(&[
        &format!("{windows}\\Fonts\\segoeuib.ttf"),
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ]);

    let mut fonts = FontDefinitions::default();
    // The fonts that come with egui stay behind as a fallback.
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut family = |name: &str, bytes: Option<Vec<u8>>| {
        let mut names = fallback.clone();
        if let Some(bytes) = bytes {
            fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            names.insert(0, name.to_string());
        }
        names
    };
    let regular = family("sistema", regular);
    let bold = family("sistema-negrita", bold);
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let visuals = &mut style.visuals;
        *visuals = egui::Visuals::dark();
        visuals.panel_fill = FONDO;
        // Tooltips and the lists that drop down: raised, as in SharkCut.
        visuals.window_fill = PANEL_ELEVADO;
        visuals.extreme_bg_color = FONDO;
        visuals.override_text_color = Some(TEXTO);
        visuals.hyperlink_color = ACENTO;
        visuals.selection.bg_fill = ACENTO.gamma_multiply(0.35);
        // The border of the field being written.
        visuals.selection.stroke = egui::Stroke::new(1.0, ACENTO);
        visuals.disabled_alpha = 0.4;
        visuals.window_stroke = egui::Stroke::new(1.0, BORDE);
        visuals.window_corner_radius = RADIO.into();
        visuals.menu_corner_radius = RADIO_MENU.into();
        visuals.window_shadow = egui::Shadow::NONE;
        visuals.popup_shadow = egui::Shadow::NONE;
        visuals.widgets.noninteractive.bg_stroke.color = BORDE;
        // Fields and lists: the quiet border of the buttons on the raised panel.
        let widgets = &mut visuals.widgets;
        for (state, fill, border) in [
            (&mut widgets.inactive, PANEL_ELEVADO, BORDE),
            (&mut widgets.hovered, PANEL_ELEVADO, TEXTO_DESACTIVADO),
            (&mut widgets.active, BORDE, ACENTO),
            (&mut widgets.open, PANEL_ELEVADO, ACENTO),
        ] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = egui::Stroke::new(1.0, border);
            state.corner_radius = RADIO.into();
            state.expansion = 0.0;
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        // Lists and fields are as easy to hit as the family's controls.
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll.bar_width = 8.0;
        // Discreet scroll bars: faint at rest, clearer while scrolling or under the pointer.
        style.spacing.scroll.dormant_handle_opacity = 0.3;
        style.spacing.scroll.active_handle_opacity = 0.5;
        style.spacing.scroll.interact_handle_opacity = 0.8;
        for (text_style, font) in style.text_styles.iter_mut() {
            font.size = match text_style {
                egui::TextStyle::Small => TAM_TEXTO_PEQUENO,
                egui::TextStyle::Heading => TAM_TITULO,
                _ => TAM_TEXTO,
            };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_texts_need_another_font() {
        assert_eq!("El ñandú ¡olé! Привет".chars().find_map(script), None);
        assert_eq!("星街".chars().find_map(script), Some(Script::Han));
        assert_eq!("すいせい".chars().find_map(script), Some(Script::Han));
        assert_eq!("한국어".chars().find_map(script), Some(Script::Hangul));
    }
}
