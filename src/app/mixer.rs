//! The mixer, under the horizontal preview: a strip for each sound, with its
//! meter, its volume and the button to mute it.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use sharkstream::i18n::tr;
use sharkstream::log;

use super::{panel_frame, small, SharkStreamApp};
use crate::engine::Sound;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The width of a strip.
const STRIP: f32 = 160.0;

impl SharkStreamApp {
    pub(super) fn mixer(&mut self, ui: &mut Ui) {
        panel_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Mezclador", "Mixer")).font(theme::bold(14.0)));
                ui.label(small(
                    tr(
                        "Las pistas y el VOD de Twitch llegan en un próximo paso.",
                        "Tracks and the Twitch VOD are coming in a next step.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
            });
            ui.add_space(6.0);
            let meter_height = (ui.available_height() - 76.0).clamp(50.0, 150.0);
            egui::ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    for (index, sound) in Sound::ALL.into_iter().enumerate() {
                        self.strip(ui, sound, self.levels[index], meter_height);
                    }
                });
            });
        });
    }

    fn strip(&mut self, ui: &mut Ui, sound: Sound, level: f32, meter_height: f32) {
        let Ok(engine) = &self.engine else { return };
        let muted = engine.is_muted(sound);
        let volume = match sound {
            Sound::Desktop => &mut self.settings.desktop_volume,
            Sound::Microphone => &mut self.settings.microphone_volume,
        };
        let mut changed = false;
        egui::Frame::NONE
            .fill(theme::FONDO)
            .stroke(egui::Stroke::new(1.0, theme::BORDE))
            .corner_radius(theme::RADIO + 2.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(STRIP - 20.0);
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(
                        egui::Label::new(RichText::new(sound.name()).font(theme::bold(theme::TAM_TEXTO_PEQUENO)))
                            .truncate(),
                    );
                    let db = if *volume <= -60.0 {
                        "−∞ dB".to_string()
                    } else {
                        format!("{:.1} dB", volume).replace('.', ",").replace('-', "−")
                    };
                    ui.label(small(db, theme::TEXTO_SECUNDARIO));
                    ui.horizontal(|ui| {
                        ui.add_space((STRIP - 20.0 - 60.0) / 2.0);
                        // Two bars, as stereo, and the volume beside them.
                        widgets::vertical_meter(ui, meter_height, level, muted);
                        widgets::vertical_meter(ui, meter_height, level * 0.96, muted);
                        ui.add_space(6.0);
                        ui.spacing_mut().slider_width = meter_height;
                        let slider = egui::Slider::new(volume, -60.0..=0.0).vertical().show_value(false);
                        if ui.add(slider).on_hover_text(tr("Volumen", "Volume")).changed() {
                            changed = true;
                        }
                    });
                    let (text, kind) = if muted {
                        (tr("Activar", "Unmute"), ButtonKind::Stop)
                    } else {
                        (tr("Silenciar", "Mute"), ButtonKind::Plain)
                    };
                    if widgets::button(ui, text, kind, true).clicked() {
                        log::info(&format!("{sound:?}: {}", if muted { "activado" } else { "silenciado" }));
                        engine.set_muted(sound, !muted);
                    }
                });
            });
        if changed {
            let db = match sound {
                Sound::Desktop => self.settings.desktop_volume,
                Sound::Microphone => self.settings.microphone_volume,
            };
            engine.set_volume(sound, db);
        }
        // Saved once the mouse lets go (not on every step of the fader).
        if changed {
            self.volume_unsaved = true;
        } else if self.volume_unsaved && !ui.ctx().input(|input| input.pointer.any_down()) {
            self.volume_unsaved = false;
            self.settings.save();
        }
    }
}
