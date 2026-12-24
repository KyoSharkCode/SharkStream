//! «Acerca de», at the end of the settings: the version, the licence, who made
//! it and the credits.

use eframe::egui::{self, RichText, Ui};

use sharkstream::i18n::{tr, trf};

use super::settings_page::card;
use super::{open_page, small, VERSION};
use crate::theme;
use crate::widgets;

const PRIVACY: &str = "https://kyosharkcode.github.io/SharkStream/privacidad.html";
const REPOSITORY: &str = "https://github.com/KyoSharkCode/SharkStream";
const LICENSES: &str = "https://github.com/KyoSharkCode/SharkStream/blob/main/licenses/LEEME.md";
const ISSUES: &str = "https://github.com/KyoSharkCode/SharkStream/issues";

pub fn section(ui: &mut Ui) {
    card(ui, tr("Acerca de", "About"), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("SharkStream").font(theme::bold(theme::TAM_NOMBRE)).color(theme::TEXTO));
            let line = trf("Versión {} · © 2026 KyoSumiVT", "Version {} · © 2026 KyoSumiVT", &[VERSION]);
            ui.label(small(line, theme::TEXTO_SECUNDARIO));
        });
        paragraph(
            ui,
            tr(
                "Software libre bajo la licencia GPL 3.0. El nombre, el logotipo y el icono son una marca de KyoSumiVT y no entran en la GPL.",
                "Free software under the GPL 3.0 licence. The name, the logo and the icon are a trademark of KyoSumiVT and are not covered by the GPL.",
            ),
        );
        paragraph(
            ui,
            tr(
                "Basada en libobs, el motor de OBS Studio, y en otros programas libres (FFmpeg, x264, Qt, Chromium…), cada uno con su licencia. Sus autores no tienen relación con SharkStream ni la respaldan.",
                "Based on libobs, the engine of OBS Studio, and on other free programs (FFmpeg, x264, Qt, Chromium…), each with its own licence. Their authors are not related to SharkStream and do not endorse it.",
            ),
        );
        paragraph(
            ui,
            tr(
                "No recoge datos ni pasa por ningún servidor nuestro: habla con Twitch directamente desde tu equipo, y con GitHub para saber si hay una versión nueva.",
                "It collects no data and goes through no server of ours: it talks to Twitch directly from your computer, and to GitHub to know if there is a new version.",
            ),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr("¿Quién es KyoSumi?", "Who is KyoSumi?"))
                .font(theme::bold(theme::TAM_TEXTO))
                .color(theme::TEXTO),
        );
        paragraph(
            ui,
            tr(
                "Soy Kyo Sumi, VTuber (KyoSumiVT en Twitch, Kick, YouTube y TikTok) y creadora de SharkTools, una suite de apps pensadas para hacerle la vida más fácil a quien crea contenido. No soy desarrolladora: las ideo, las diseño y las pruebo, y están hechas con inteligencia artificial, con la ayuda de Zoe (Claude, de Anthropic). Puedes bajar cada app por separado o la suite completa. ¡Gracias por estar aquí!",
                "I am Kyo Sumi, a VTuber (KyoSumiVT on Twitch, Kick, YouTube and TikTok) and the creator of SharkTools, a suite of apps made to make life easier for people who create content. I am not a developer: I come up with them, design them and test them, and they are made with artificial intelligence, with the help of Zoe (Claude, by Anthropic). You can get each app on its own or the whole suite. Thank you for being here!",
            ),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (text, url) in [
                (tr("Política de privacidad", "Privacy policy"), PRIVACY),
                (tr("Código fuente", "Source code"), REPOSITORY),
                (tr("Licencias", "Licences"), LICENSES),
                (tr("Informar de un problema", "Report a problem"), ISSUES),
            ] {
                if widgets::text_button(ui, text, theme::ACENTO).clicked() {
                    open_page(url);
                }
            }
        });
    });
}

fn paragraph(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(theme::TEXTO_SECUNDARIO)).wrap());
}
