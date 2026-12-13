//! The settings: the sound devices, the quality of the stream and the Twitch
//! account. They take the place of the preview while
//! open (the preview is a window of its own and would cover them); the sound
//! meters stay visible underneath, to see which device is the right one.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::settings::{Transition, TransitionKind, STREAM_BITRATES};

use super::live::Account;
use super::{open_page, small, SharkStreamApp};
use crate::engine::{Choice, Sound};
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The width of the column of the settings.
const COLUMN: f32 = 560.0;
/// The width of the label in front of each choice.
const LABEL: f32 = 150.0;

/// The options offered, read from the engine when the page opens.
#[derive(Default)]
pub struct Lists {
    desktop: Vec<Choice>,
    microphone: Vec<Choice>,
}

/// What changed on the page, applied after drawing it.
enum Change {
    Device(Sound, String),
    Bitrate(u32),
    Transition(Transition),
}

impl SharkStreamApp {
    /// Reads again the devices there are now.
    pub(super) fn refresh_lists(&mut self) {
        let Ok(engine) = &self.engine else { return };
        self.lists = Lists { desktop: engine.devices(Sound::Desktop), microphone: engine.devices(Sound::Microphone) };
        log::info(&format!(
            "Opciones: {} salidas de sonido, {} micrófonos",
            self.lists.desktop.len(),
            self.lists.microphone.len()
        ));
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        let mut changes = Vec::new();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(COLUMN);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new(tr("Ajustes", "Settings")).font(theme::bold(theme::TAM_TITULO)));
                    self.sound_section(ui, &mut changes);
                    self.transition_section(ui, &mut changes);
                    self.stream_section(ui, &mut changes);
                    self.account_section(ui);
                    ui.add_space(16.0);
                });
            });
        });
        for change in changes {
            self.apply(change);
        }
        // The engine makes the transition again (and loads the video) once the mouse lets go,
        // not at every step of a slider.
        let dragging = ui.ctx().input(|input| input.pointer.any_down());
        if !dragging && self.transition_in_engine != self.settings.transition {
            if let Ok(engine) = &self.engine {
                engine.configure_transition(&self.settings.transition);
            }
            self.transition_in_engine = self.settings.transition.clone();
            self.settings.save();
        }
    }

    fn apply(&mut self, change: Change) {
        let Ok(engine) = &self.engine else { return };
        match change {
            Change::Device(sound, id) => {
                log::info(&format!("Dispositivo de {sound:?} cambiado"));
                engine.set_device(sound, &id);
                match sound {
                    Sound::Desktop => self.settings.desktop_device = id,
                    Sound::Microphone => self.settings.microphone_device = id,
                }
            }
            Change::Bitrate(kbps) => self.settings.stream_bitrate = kbps,
            Change::Transition(transition) => {
                // Saved and given to the engine by settings_page, once the mouse lets go.
                self.settings.transition = transition;
                return;
            }
        }
        self.settings.save();
    }

    fn sound_section(&mut self, ui: &mut Ui, changes: &mut Vec<Change>) {
        heading(ui, tr("Sonido", "Sound"));
        ui.label(small(
            tr(
                "Si un medidor de abajo no se mueve con el sonido, prueba con otro dispositivo.",
                "If a meter below does not move with the sound, try another device.",
            ),
            theme::TEXTO_SECUNDARIO,
        ));
        ui.add_space(4.0);
        let windows_default = tr("El de Windows", "The Windows one");
        for (sound, current, options) in [
            (Sound::Desktop, &self.settings.desktop_device, &self.lists.desktop),
            (Sound::Microphone, &self.settings.microphone_device, &self.lists.microphone),
        ] {
            row(ui, sound.name(), |ui| {
                if let Some(id) = choice_box(ui, sound.name(), current, windows_default, options) {
                    changes.push(Change::Device(sound, id));
                }
            });
        }
        ui.add_space(2.0);
        if widgets::text_button(ui, tr("Buscar dispositivos otra vez", "Look for devices again"), theme::ACENTO)
            .on_hover_text(tr(
                "Por si conectaste o encendiste algo con la aplicación abierta.",
                "In case you plugged in or switched on something with the application open.",
            ))
            .clicked()
        {
            self.refresh_lists();
        }
    }

    fn transition_section(&self, ui: &mut Ui, changes: &mut Vec<Change>) {
        heading(ui, tr("Transiciones", "Transitions"));
        let current = self.settings.transition.clone();
        let mut chosen = current.clone();
        row(ui, tr("Al cambiar de escena", "When the scene changes"), |ui| {
            let name = |kind: TransitionKind| match kind {
                TransitionKind::Cut => tr("Corte", "Cut"),
                TransitionKind::Fade => tr("Desvanecido", "Fade"),
                TransitionKind::Stinger => tr("Stinger (un vídeo)", "Stinger (a video)"),
            };
            egui::ComboBox::from_id_salt("transicion").width(300.0).selected_text(name(chosen.kind)).show_ui(
                ui,
                |ui| {
                    for kind in [TransitionKind::Cut, TransitionKind::Fade, TransitionKind::Stinger] {
                        ui.selectable_value(&mut chosen.kind, kind, name(kind));
                    }
                },
            );
        });
        match chosen.kind {
            TransitionKind::Cut => {}
            TransitionKind::Fade => {
                row(ui, tr("Duración", "Duration"), |ui| {
                    ui.add(egui::Slider::new(&mut chosen.duration_ms, 100..=2000).suffix(" ms").step_by(50.0));
                });
            }
            TransitionKind::Stinger => {
                ui.label(small(
                    tr(
                        "Un vídeo con transparencia (.webm o .mov) que pasa por encima mientras la escena cambia debajo.",
                        "A video with transparency (.webm or .mov) that plays on top while the scene changes underneath.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
                for (label, path, empty) in [
                    (
                        tr("Vídeo horizontal", "Horizontal video"),
                        &mut chosen.stinger_h,
                        tr("Ninguno todavía", "None yet"),
                    ),
                    (
                        tr("Vídeo vertical", "Vertical video"),
                        &mut chosen.stinger_v,
                        tr("El mismo que el horizontal", "The same as the horizontal one"),
                    ),
                ] {
                    row(ui, label, |ui| {
                        let shown = std::path::Path::new(path.as_str())
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| empty.to_string());
                        ui.add(egui::Label::new(small(shown, theme::TEXTO)).truncate());
                        if widgets::text_button(ui, tr("Elegir…", "Choose…"), theme::ACENTO).clicked() {
                            if let Some(file) = pick_video() {
                                *path = file;
                            }
                        }
                        if !path.is_empty()
                            && widgets::text_button(ui, tr("Quitar", "Remove"), theme::TEXTO_SECUNDARIO).clicked()
                        {
                            path.clear();
                        }
                    });
                }
                row(ui, tr("Cambio de escena", "Scene change"), |ui| {
                    if chosen.point_in_frames {
                        ui.add(egui::DragValue::new(&mut chosen.point_frames).range(0..=1_000).speed(0.5));
                    } else {
                        ui.add(egui::DragValue::new(&mut chosen.point_ms).range(0..=10_000).speed(10.0));
                    }
                    egui::ComboBox::from_id_salt("unidad_transicion")
                        .width(110.0)
                        .selected_text(if chosen.point_in_frames {
                            tr("fotogramas", "frames")
                        } else {
                            tr("milisegundos", "milliseconds")
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen.point_in_frames, true, tr("fotogramas", "frames"));
                            ui.selectable_value(&mut chosen.point_in_frames, false, tr("milisegundos", "milliseconds"));
                        });
                    ui.label(small(
                        tr("desde que empieza el vídeo", "after the video starts"),
                        theme::TEXTO_SECUNDARIO,
                    ));
                });
            }
        }
        if chosen != current {
            changes.push(Change::Transition(chosen));
        }
    }

    fn stream_section(&self, ui: &mut Ui, changes: &mut Vec<Change>) {
        heading(ui, tr("Directo", "Stream"));
        row(ui, tr("Calidad", "Quality"), |ui| {
            let label = |kbps: u32| {
                let note = match kbps {
                    6000 => tr(" (la que recomienda Twitch)", " (the one Twitch recommends)"),
                    k if k <= 3000 => tr(" (para conexiones lentas)", " (for slow connections)"),
                    _ => "",
                };
                format!("{kbps} kbps{note}")
            };
            let mut chosen = self.settings.stream_bitrate;
            egui::ComboBox::from_id_salt("calidad").width(300.0).selected_text(label(chosen)).show_ui(ui, |ui| {
                for kbps in STREAM_BITRATES {
                    ui.selectable_value(&mut chosen, kbps, label(kbps));
                }
            });
            if chosen != self.settings.stream_bitrate {
                changes.push(Change::Bitrate(chosen));
            }
        });
        ui.label(small(
            tr(
                "Cuanto más alta, mejor se ve, pero tu conexión tiene que poder subirla con margen.",
                "Higher looks better, but your connection has to be able to upload it with room to spare.",
            ),
            theme::TEXTO_SECUNDARIO,
        ));
    }

    fn account_section(&mut self, ui: &mut Ui) {
        heading(ui, tr("Cuenta de Twitch", "Twitch account"));
        let mut action = None;
        match &self.account {
            Account::Checking => {
                ui.label(small(tr("Comprobando la cuenta…", "Checking the account…"), theme::TEXTO_SECUNDARIO));
            }
            Account::NotConnected => {
                ui.label(small(
                    tr(
                        "Conecta tu cuenta para transmitir sin copiar ni pegar la clave de transmisión.",
                        "Connect your account to go live without copying and pasting the stream key.",
                    ),
                    theme::TEXTO,
                ));
                if let Some(error) = &self.account_error {
                    ui.label(small(error, theme::ERROR));
                }
                ui.add_space(4.0);
                if widgets::button(ui, tr("Conectar con Twitch", "Connect with Twitch"), ButtonKind::Primary, true)
                    .clicked()
                {
                    action = Some(AccountAction::Connect);
                }
            }
            Account::Waiting { code, page } => {
                ui.label(small(
                    tr(
                        "Se abrió Twitch en el navegador. Comprueba que aparece este código y pulsa «Activar»:",
                        "Twitch opened in the browser. Check that this code appears and press «Activate»:",
                    ),
                    theme::TEXTO,
                ));
                ui.label(small(
                    tr(
                        "Si no se abrió, entra en www.twitch.tv/activate y escríbelo allí.",
                        "If it did not open, go to www.twitch.tv/activate and type it there.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
                ui.add_space(4.0);
                ui.label(RichText::new(code).font(theme::bold(26.0)).color(theme::ACENTO));
                ui.label(small(
                    tr(
                        "Aprueba solo el código que te muestra SharkStream ahora. Nunca escribas en Twitch un código que te pase otra persona: le darías acceso a tu cuenta.",
                        "Only approve the code SharkStream shows you now. Never type into Twitch a code someone else gives you: you would give them access to your account.",
                    ),
                    theme::AVISO,
                ));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if widgets::text_button(ui, tr("Abrir la página otra vez", "Open the page again"), theme::ACENTO)
                        .clicked()
                    {
                        open_page(page);
                    }
                    ui.add_space(12.0);
                    if widgets::text_button(ui, tr("Copiar el código", "Copy the code"), theme::TEXTO_SECUNDARIO)
                        .clicked()
                    {
                        ui.ctx().copy_text(code.clone());
                    }
                    ui.add_space(12.0);
                    if widgets::text_button(ui, tr("Cancelar", "Cancel"), theme::TEXTO_SECUNDARIO).clicked() {
                        action = Some(AccountAction::Cancel);
                    }
                });
            }
            Account::Connected { login } => {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(trf("Conectada como {}", "Connected as {}", &[login]))
                            .font(theme::body(theme::TAM_TEXTO)),
                    );
                    ui.add_space(12.0);
                    if widgets::text_button(ui, tr("Desconectar", "Disconnect"), theme::TEXTO_SECUNDARIO)
                        .on_hover_text(tr(
                            "Cierra la sesión de SharkStream en Twitch.",
                            "Ends the SharkStream session on Twitch.",
                        ))
                        .clicked()
                    {
                        action = Some(AccountAction::Disconnect);
                    }
                });
            }
        }
        match action {
            Some(AccountAction::Connect) => {
                self.account_error = None;
                self.twitch.connect();
            }
            Some(AccountAction::Cancel) => {
                self.twitch.cancel();
                self.account = Account::NotConnected;
            }
            Some(AccountAction::Disconnect) => self.twitch.disconnect(),
            None => {}
        }
    }
}

enum AccountAction {
    Connect,
    Cancel,
    Disconnect,
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(text).font(theme::bold(15.0)).color(theme::TEXTO));
    ui.add_space(2.0);
}

/// A label and, beside it, what it sets.
fn row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL, 24.0), egui::Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            theme::body(theme::TAM_TEXTO),
            theme::TEXTO_SECUNDARIO,
        );
        content(ui);
    });
}

/// A list to choose one of `options`, plus a first entry with an empty id
/// (`default_name`). Returns the id chosen, if it changed.
fn choice_box(ui: &mut Ui, salt: &str, current: &str, default_name: &str, options: &[Choice]) -> Option<String> {
    let selected = if current.is_empty() {
        default_name.to_string()
    } else {
        options
            .iter()
            .find(|option| option.id == current)
            .map(|option| option.name.clone())
            .unwrap_or_else(|| tr("No está conectado ahora", "Not connected right now").to_string())
    };
    let mut chosen = current.to_string();
    egui::ComboBox::from_id_salt(salt).width(COLUMN - LABEL - 16.0).selected_text(selected).show_ui(ui, |ui| {
        ui.selectable_value(&mut chosen, String::new(), default_name);
        for option in options {
            ui.selectable_value(&mut chosen, option.id.clone(), &option.name);
        }
    });
    (chosen != current).then_some(chosen)
}

/// Asks for a stinger video with the dialog of Windows.
#[cfg(windows)]
fn pick_video() -> Option<String> {
    let file = rfd::FileDialog::new()
        .set_title(tr("Elige el vídeo de la transición", "Choose the transition video"))
        .add_filter(tr("Vídeos", "Videos"), &["webm", "mov", "mp4", "mkv"])
        .pick_file()?;
    Some(sharkstream::paths::for_engine(&file))
}

#[cfg(not(windows))]
fn pick_video() -> Option<String> {
    None
}
