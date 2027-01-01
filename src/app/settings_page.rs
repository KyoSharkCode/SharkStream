//! The settings: the sound devices, the quality of the stream and the Twitch
//! account. They take the place of the previews while open; the sound is still
//! measured, to see which device is the right one.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use sharkstream::i18n::{set_language, tr, trf};
use sharkstream::log;
use sharkstream::scenes::Canvas;
use sharkstream::settings::{LanguageChoice, Resolution, Transition, TransitionKind, STREAM_BITRATES};

use super::live::Account;
use super::{about, open_page, small, Notice, Page, SharkStreamApp};
use crate::engine::{Choice, Sound};
use crate::theme;
use crate::widgets::{self, ButtonKind, Direction};

/// The sizes of a recording. A stream has the first two.
const RECORDING_SIZES: [(Resolution, &str); 3] =
    [(Resolution::FullHd, "1080p"), (Resolution::TwoK, "2K"), (Resolution::FourK, "4K")];

/// The width of the column of the settings.
const COLUMN: f32 = 620.0;
/// The width of the label in front of each choice.
const LABEL: f32 = 170.0;
/// The width of the lists to choose from.
const LIST: f32 = 300.0;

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
    Tracks(bool),
    RecordResolution(Resolution),
    StreamResolution(Resolution),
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
                    widgets::bar(ui, theme::ALTO_BOTON, |ui| {
                        let back = tr("Volver a la vista previa", "Back to the preview");
                        if widgets::framed_icon_button(ui, "atras", back, false).clicked() {
                            self.page = Page::Preview;
                        }
                        ui.label(RichText::new(tr("Ajustes", "Settings")).font(theme::bold(theme::TAM_TITULO)));
                    });
                    self.language_section(ui);
                    self.sound_section(ui, &mut changes);
                    self.transition_section(ui, &mut changes);
                    self.recording_section(ui, &mut changes);
                    self.stream_section(ui, &mut changes);
                    self.account_section(ui);
                    self.stream_deck_section(ui);
                    about::section(ui);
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
            Change::Tracks(tracks) => self.settings.set_recording_tracks(tracks),
            Change::RecordResolution(_) | Change::StreamResolution(_) => {
                let mut settings = self.settings.clone();
                match change {
                    Change::RecordResolution(resolution) => settings.set_recording_resolution(resolution),
                    Change::StreamResolution(resolution) => settings.stream_resolution = resolution,
                    _ => {}
                }
                let resized = engine.resize_canvases(settings.canvas_resolution());
                if let Some(stage) = &self.stage {
                    stage.place_all(engine);
                }
                if !resized {
                    self.notice = Some(Notice::Failed(
                        tr("No se pudo cambiar la resolución.", "The resolution could not be changed.").into(),
                    ));
                    return;
                }
                self.settings = settings;
            }
            Change::Transition(transition) => {
                // Saved and given to the engine by settings_page, once the mouse lets go.
                self.settings.transition = transition;
                return;
            }
        }
        self.settings.save();
    }

    fn language_section(&mut self, ui: &mut Ui) {
        card(ui, tr("Idioma", "Language"), |ui| {
            ui.horizontal(|ui| {
                for (choice, name) in [
                    (LanguageChoice::Auto, tr("Automático", "Automatic")),
                    (LanguageChoice::Spanish, "Español"),
                    (LanguageChoice::English, "English"),
                ] {
                    let chosen = self.settings.language == choice;
                    if widgets::tab(ui, name, chosen).clicked() && !chosen {
                        self.settings.language = choice;
                        set_language(choice.language());
                        self.settings.save();
                    }
                }
            });
            ui.label(small(
                tr("Automático usa el idioma de Windows.", "Automatic follows the language of Windows."),
                theme::TEXTO_SECUNDARIO,
            ));
        });
    }

    fn sound_section(&mut self, ui: &mut Ui, changes: &mut Vec<Change>) {
        card(ui, tr("Sonido", "Sound"), |ui| {
            ui.label(small(
                tr(
                    "Si el medidor de uno no se mueve con el sonido, prueba con otro dispositivo.",
                    "If the meter of one does not move with the sound, try another device.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
            ui.add_space(4.0);
            let windows_default = tr("El de Windows", "The Windows one");
            for (index, (sound, current, options)) in [
                (Sound::Desktop, &self.settings.desktop_device, &self.lists.desktop),
                (Sound::Microphone, &self.settings.microphone_device, &self.lists.microphone),
            ]
            .into_iter()
            .enumerate()
            {
                let levels = self.levels[index];
                row(ui, sound.name(), |ui| {
                    if let Some(id) = choice_box(ui, sound.name(), current, windows_default, options) {
                        changes.push(Change::Device(sound, id));
                    }
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        for level in levels {
                            widgets::meter(ui, ui.available_width(), 6.0, Direction::Across, level, false);
                        }
                    });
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
        });
    }

    fn transition_section(&self, ui: &mut Ui, changes: &mut Vec<Change>) {
        card(ui, tr("Transiciones", "Transitions"), |ui| {
            let current = self.settings.transition.clone();
            let mut chosen = current.clone();
            row(ui, tr("Al cambiar de escena", "When the scene changes"), |ui| {
                let name = |kind: TransitionKind| match kind {
                    TransitionKind::Cut => tr("Corte", "Cut"),
                    TransitionKind::Fade => tr("Desvanecido", "Fade"),
                    TransitionKind::Stinger => tr("Stinger (un video)", "Stinger (a video)"),
                };
                egui::ComboBox::from_id_salt("transicion").width(LIST).selected_text(name(chosen.kind)).show_ui(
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
                        let mut duration = chosen.duration_ms as f32;
                        if widgets::slider(ui, &mut duration, 100.0..=2000.0, 50.0, 200.0, Direction::Across).changed()
                        {
                            chosen.duration_ms = duration as _;
                        }
                        ui.label(format!("{} ms", chosen.duration_ms));
                    });
                }
                TransitionKind::Stinger => {
                    ui.label(small(
                    tr(
                        "Un video con transparencia (.webm o .mov) que pasa por encima mientras la escena cambia debajo.",
                        "A video with transparency (.webm or .mov) that plays on top while the scene changes underneath.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
                    for (label, path, empty) in [
                        (
                            tr("Video horizontal", "Horizontal video"),
                            &mut chosen.stinger_h,
                            tr("Ninguno todavía", "None yet"),
                        ),
                        (
                            tr("Video vertical", "Vertical video"),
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
                                ui.selectable_value(
                                    &mut chosen.point_in_frames,
                                    false,
                                    tr("milisegundos", "milliseconds"),
                                );
                            });
                        ui.label(small(
                            tr("desde que empieza el video", "after the video starts"),
                            theme::TEXTO_SECUNDARIO,
                        ));
                    });
                }
            }
            if chosen != current {
                changes.push(Change::Transition(chosen));
            }
        });
    }

    fn recording_section(&self, ui: &mut Ui, changes: &mut Vec<Change>) {
        card(ui, tr("Grabación", "Recording"), |ui| {
            if let Some(chosen) = self.resolution_row(ui, &RECORDING_SIZES, self.settings.recording_resolution()) {
                changes.push(Change::RecordResolution(chosen));
            }
            ui.label(small(
                tr(
                    "Cuanto mayor es el video, más espacio ocupa y más trabajo da a la tarjeta gráfica.",
                    "The larger the video, the more space it takes and the more work it gives the graphics card.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
            if self.settings.recording_resolution() == Resolution::FourK {
                ui.label(small(
                    tr(
                        "El 4K se nota si lo que grabas también llega en 4K (tu pantalla, el juego o tu avatar): lo que llega más pequeño solo se amplía. Los lienzos pasan a 4K también durante el directo, que se envía en su propia resolución.",
                        "4K shows if what you record also arrives in 4K (your screen, the game or your avatar): what arrives smaller is only enlarged. The canvases are in 4K during a stream too, which is sent at its own resolution.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
            }
            ui.add_space(6.0);
            let mut tracks = self.settings.recording_tracks();
            ui.add_enabled_ui(!self.busy(), |ui| {
                if widgets::switch(ui, tr("Cada sonido en su pista", "Each sound in its track"), &mut tracks).changed()
                {
                    changes.push(Change::Tracks(tracks));
                }
            });
            ui.label(small(
                tr(
                    "Además de la pista con todo, el video lleva otra solo con tu micrófono y otra solo con el sonido del equipo, para editarlos por separado.",
                    "Besides the track with everything, the video has one with only your microphone and one with only the sound of the computer, to edit them apart.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
            ui.label(small(
                if self.in_studio() {
                    tr(
                        "Estos son los del modo Grabación. El modo Directo tiene los suyos.",
                        "These are those of the Recording mode. The Stream mode has its own.",
                    )
                } else {
                    tr(
                        "Estos son los del modo Directo. El modo Grabación tiene los suyos.",
                        "These are those of the Stream mode. The Recording mode has its own.",
                    )
                },
                theme::TEXTO_SECUNDARIO,
            ));
        });
    }

    /// The sizes a video can have. Returns the one chosen, if it changed.
    fn resolution_row(&self, ui: &mut Ui, sizes: &[(Resolution, &str)], current: Resolution) -> Option<Resolution> {
        let mut chosen = None;
        let busy = self.busy();
        row(ui, tr("Resolución", "Resolution"), |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                for &(resolution, name) in sizes {
                    if widgets::tab(ui, name, current == resolution).clicked() && current != resolution {
                        chosen = Some(resolution);
                    }
                }
            });
            let (width, height) = current.size(Canvas::Horizontal);
            ui.label(small(format!("{width} × {height}"), theme::TEXTO_SECUNDARIO));
        });
        if busy {
            ui.label(small(
                tr(
                    "No se puede cambiar durante una grabación o un directo.",
                    "It cannot be changed during a recording or a stream.",
                ),
                theme::AVISO,
            ));
        }
        chosen
    }

    fn stream_section(&self, ui: &mut Ui, changes: &mut Vec<Change>) {
        card(ui, tr("Directo", "Stream"), |ui| {
            if let Some(chosen) = self.resolution_row(ui, &RECORDING_SIZES[..2], self.settings.stream_resolution) {
                changes.push(Change::StreamResolution(chosen));
            }
            if self.settings.stream_resolution == Resolution::TwoK {
                ui.label(small(
                    tr(
                        "Twitch ofrece el 2K con un modo de emisión que SharkStream todavía no tiene: puede que rechace el directo o que no se vea bien. Haz antes un directo corto de prueba.",
                        "Twitch offers 2K through a broadcasting mode SharkStream does not have yet: it may refuse the stream, or it may not look right. Do a short test stream first.",
                    ),
                    theme::AVISO,
                ));
                ui.add_space(4.0);
            }
            row(ui, tr("Calidad", "Quality"), |ui| {
                let label = |kbps: u32| {
                    let note = match kbps {
                        6000 => tr(" (la que recomienda Twitch)", " (the one Twitch recommends)"),
                        k if k > 6000 => tr(" (más de lo recomendado, para 2K)", " (more than recommended, for 2K)"),
                        k if k <= 3000 => tr(" (para conexiones lentas)", " (for slow connections)"),
                        _ => "",
                    };
                    format!("{kbps} kbps{note}")
                };
                let mut chosen = self.settings.stream_bitrate;
                egui::ComboBox::from_id_salt("calidad").width(LIST).selected_text(label(chosen)).show_ui(ui, |ui| {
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
        });
    }

    fn account_section(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.show_account) {
            ui.scroll_to_cursor(Some(egui::Align::Min));
        }
        let mut action = None;
        card(ui, tr("Cuenta de Twitch", "Twitch account"), |ui| match &self.account {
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
        });
        match action {
            Some(AccountAction::Connect) => {
                self.account_error = None;
                self.twitch.connect();
            }
            Some(AccountAction::Cancel) => {
                self.twitch.cancel();
                self.back_to_account();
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

/// A titled block of the page, as wide as the column.
pub(super) fn card(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::BORDE))
        .corner_radius(theme::RADIO)
        .inner_margin(18.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

/// A label and, beside it, what it sets.
fn row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let size = egui::vec2(LABEL, ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(size);
            ui.add(egui::Label::new(widgets::caption_text(label)).wrap());
        });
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
    egui::ComboBox::from_id_salt(salt).width(LIST).selected_text(selected).show_ui(ui, |ui| {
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
        .set_title(tr("Elige el video de la transición", "Choose the transition video"))
        .add_filter(tr("Videos", "Videos"), &["webm", "mov", "mp4", "mkv"])
        .pick_file()?;
    Some(sharkstream::paths::for_engine(&file))
}

#[cfg(not(windows))]
fn pick_video() -> Option<String> {
    None
}
