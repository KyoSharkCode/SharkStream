//! The mixer, under the horizontal preview: a strip for each sound, with its
//! meter, its volume and the button to mute it.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use sharkstream::i18n::tr;
use sharkstream::log;

use super::{decimal, panel_frame, small, SharkStreamApp};
use crate::engine::Sound;
use crate::theme;
use crate::widgets::{self, ButtonKind, Direction};

/// The width of a strip.
const STRIP: f32 = 160.0;

impl SharkStreamApp {
    pub(super) fn mixer(&mut self, ui: &mut Ui) {
        panel_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            widgets::bar(ui, 14.0, |ui| {
                widgets::section(ui, tr("Mezclador", "Mixer"));
                ui.label(small(
                    tr(
                        "En Ajustes puedes grabar cada sonido también en su pista.",
                        "In Settings you can record each sound in its own track too.",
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

    /// Mutes a sound or gives it back, and remembers it for the next time.
    pub(super) fn set_muted(&mut self, sound: Sound, muted: bool) {
        let Ok(engine) = &self.engine else { return };
        log::info(&format!("{sound:?}: {}", if muted { "silenciado" } else { "activado" }));
        engine.set_muted(sound, muted);
        match sound {
            Sound::Desktop => self.settings.desktop_muted = muted,
            Sound::Microphone => self.settings.microphone_muted = muted,
        }
        self.settings.save();
    }

    fn strip(&mut self, ui: &mut Ui, sound: Sound, levels: [f32; 2], meter_height: f32) {
        let Ok(engine) = &self.engine else { return };
        let muted = engine.is_muted(sound);
        let volume = match sound {
            Sound::Desktop => &mut self.settings.desktop_volume,
            Sound::Microphone => &mut self.settings.microphone_volume,
        };
        let mut changed = false;
        let mut toggled = false;
        egui::Frame::NONE
            .fill(theme::FONDO)
            .stroke(egui::Stroke::new(1.0, theme::BORDE))
            .corner_radius(theme::RADIO)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(STRIP - 20.0);
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(
                        egui::Label::new(RichText::new(sound.name()).font(theme::bold(theme::TAM_TEXTO))).truncate(),
                    );
                    let db = if *volume <= -60.0 {
                        "−∞ dB".to_string()
                    } else {
                        format!("{} dB", decimal(f64::from(*volume), 1)).replace('-', "−")
                    };
                    ui.label(small(db, theme::TEXTO_SECUNDARIO));
                    ui.horizontal(|ui| {
                        ui.add_space((STRIP - 20.0 - 60.0) / 2.0);
                        // Left and right, and the volume beside them.
                        for level in levels {
                            widgets::meter(ui, meter_height, 8.0, Direction::Up, level, muted);
                        }
                        ui.add_space(6.0);
                        let fader = widgets::slider(ui, volume, -60.0..=0.0, 0.5, meter_height, Direction::Up);
                        changed |= fader.on_hover_text(tr("Volumen", "Volume")).changed();
                    });
                    let (text, kind) = if muted {
                        (tr("Activar", "Unmute"), ButtonKind::Stop)
                    } else {
                        (tr("Silenciar", "Mute"), ButtonKind::Plain)
                    };
                    if widgets::button(ui, text, kind, true).clicked() {
                        toggled = true;
                    }
                });
            });
        if toggled {
            self.set_muted(sound, !muted);
        }
        let Ok(engine) = &self.engine else { return };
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
