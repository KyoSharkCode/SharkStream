//! Recording one source alone, without background, into a .mov with its
//! transparency: the section of the chosen source, and what goes on meanwhile.

use std::time::Instant;

use eframe::egui::{self, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::settings::TransparentSize;

use super::{clock, decimal, small, Notice, Recording, SharkStreamApp};
use crate::engine::{Engine, FPS};
use crate::log;
use crate::stage::Stage;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// From this share of pictures not recorded in time, it is told.
const LATE_SHOWN: f64 = 0.01;

/// The recording without background, and what is chosen for the next one.
pub(super) struct Transparent {
    pub(super) recording: Recording,
    /// The name of the source being recorded.
    source: String,
    /// The share of pictures the computer did not record in time, in the
    /// recording there is or in the last one.
    late: f64,
}

impl Default for Transparent {
    fn default() -> Self {
        Transparent { recording: Recording::Off, source: String::new(), late: 0.0 }
    }
}

/// What the section asks for.
#[derive(Default)]
pub(super) struct Request {
    start: Option<usize>,
    stop: bool,
    size: Option<TransparentSize>,
    half: Option<bool>,
}

/// What the section shows, besides the source.
pub(super) struct Section<'a> {
    pub(super) state: &'a Transparent,
    pub(super) size: TransparentSize,
    pub(super) half: bool,
    pub(super) request: &'a mut Request,
}

impl Section<'_> {
    /// In the panel of the source `index`.
    pub(super) fn show(&mut self, ui: &mut Ui, engine: &Engine, stage: &Stage, index: usize) {
        ui.add_space(8.0);
        widgets::caption(ui, tr("Grabar sin fondo", "Record without background"));
        let idle = matches!(self.state.recording, Recording::Off);
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for (size, name) in [
                    (TransparentSize::Original, tr("Original", "Original")),
                    (TransparentSize::TwoK, "2K"),
                    (TransparentSize::FourK, "4K"),
                ] {
                    if widgets::tab(ui, name, self.size == size).clicked() && idle {
                        self.request.size = Some(size);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (half, fps) in [(false, FPS), (true, FPS / 2)] {
                    if widgets::tab(ui, &format!("{fps} fps"), self.half == half).clicked() && idle {
                        self.request.half = Some(half);
                    }
                }
            });
        });

        let picture = stage.source_size(engine, index, sharkstream::scenes::Canvas::Horizontal);
        if let Some(picture) = picture {
            self.size_note(ui, picture);
        }
        ui.add_space(4.0);
        self.button(ui, picture.is_some(), index);
        self.late_note(ui);
    }

    /// The size of the video, what it takes, and whether it is only enlarged.
    fn size_note(&self, ui: &mut Ui, picture: (u32, u32)) {
        let (width, height) = self.size.video(picture);
        let fps = if self.half { FPS / 2 } else { FPS };
        let gigabytes = decimal(TransparentSize::gigabytes_per_minute((width, height), fps), 1);
        ui.label(small(
            trf(
                "Video de {} × {}, unos {} GB por minuto.",
                "Video of {} × {}, about {} GB per minute.",
                &[&width.to_string(), &height.to_string(), &gigabytes],
            ),
            theme::TEXTO_SECUNDARIO,
        ));
        if width > picture.0 {
            ui.label(small(
                trf(
                    "La fuente llega a {} × {}: se ampliará. Para más detalle, sube la resolución en su aplicación.",
                    "The source arrives at {} × {}: it will be enlarged. For more detail, raise the resolution in its application.",
                    &[&picture.0.to_string(), &picture.1.to_string()],
                ),
                theme::AVISO,
            ));
        }
    }

    fn button(&mut self, ui: &mut Ui, picture: bool, index: usize) {
        match &self.state.recording {
            Recording::Off => {
                let hint = if picture {
                    tr(
                        "Graba solo esta fuente, con el fondo transparente y el sonido, en un archivo .mov listo para tu editor de video.",
                        "Records only this source, with a transparent background and the sound, into a .mov file ready for your video editor.",
                    )
                } else {
                    tr("La fuente todavía no tiene imagen.", "The source has no picture yet.")
                };
                let text = tr("Grabar sin fondo", "Record without background");
                let button = widgets::button(ui, text, ButtonKind::Primary, picture);
                if button.on_hover_text(hint).clicked() && picture {
                    self.request.start = Some(index);
                }
            }
            Recording::On { since, .. } => {
                let text = trf("Detener {}", "Stop {}", &[&clock(since.elapsed())]);
                if widgets::button(ui, &text, ButtonKind::Stop, true).clicked() {
                    self.request.stop = true;
                }
                ui.label(small(trf("Grabando «{}».", "Recording “{}”.", &[&self.state.source]), theme::TEXTO));
            }
            Recording::Saving { .. } => {
                widgets::button(ui, tr("Guardando…", "Saving…"), ButtonKind::Plain, false);
            }
        }
    }

    fn late_note(&self, ui: &mut Ui) {
        if self.state.late < LATE_SHOWN {
            return;
        }
        let percent = decimal(self.state.late * 100.0, 0);
        let what = if matches!(self.state.recording, Recording::Off) {
            trf(
                "En la última, el equipo no llegó a tiempo en el {} % de las imágenes.",
                "In the last one, the computer was late in {} % of the pictures.",
                &[&percent],
            )
        } else {
            trf(
                "El equipo no llega a tiempo en el {} % de las imágenes.",
                "The computer is late in {} % of the pictures.",
                &[&percent],
            )
        };
        let advice = if self.half {
            tr("Prueba con un tamaño menor.", "Try a smaller size.")
        } else {
            tr("Prueba con 30 fps o un tamaño menor.", "Try 30 fps or a smaller size.")
        };
        let text = format!("{what} {advice}");
        ui.label(small(text, theme::AVISO));
    }
}

impl SharkStreamApp {
    pub(super) fn transparent_request(&mut self, request: Request) {
        if request.size.is_some() || request.half.is_some() {
            self.settings.transparent_size = request.size.unwrap_or(self.settings.transparent_size);
            self.settings.transparent_half = request.half.unwrap_or(self.settings.transparent_half);
            self.settings.save();
        }
        if let Some(index) = request.start {
            self.start_transparent(index);
        }
        if request.stop {
            self.stop_transparent();
        }
    }

    fn start_transparent(&mut self, index: usize) {
        let (Some(stage), Ok(engine)) = (&self.stage, &self.engine) else { return };
        if !matches!(self.transparent.recording, Recording::Off) {
            return;
        }
        let Some(picture) = stage.source_size(engine, index, sharkstream::scenes::Canvas::Horizontal) else { return };
        let size = self.settings.transparent_size.video(picture);
        self.notice = None;
        match stage.record_transparent(engine, index, &self.recordings_dir, size, self.settings.transparent_half) {
            Ok(file) => {
                self.transparent = Transparent {
                    recording: Recording::On { file, since: Instant::now() },
                    source: stage.layers()[index].name.clone(),
                    late: 0.0,
                }
            }
            Err(error) => self.notice = Some(Notice::Failed(error.message())),
        }
    }

    pub(super) fn stop_transparent(&mut self) {
        let Ok(engine) = &self.engine else { return };
        if let Recording::On { file, .. } = std::mem::replace(&mut self.transparent.recording, Recording::Off) {
            engine.stop_transparent();
            self.transparent.recording = Recording::Saving { file };
        }
    }

    /// Notices when it has finished, asked or not.
    pub(super) fn follow_transparent(&mut self) {
        let Ok(engine) = &self.engine else { return };
        if matches!(self.transparent.recording, Recording::Off) {
            return;
        }
        // Read before asking whether it ended: afterwards there is nothing to read.
        let late = engine.transparent_late();
        if engine.recording_transparent() {
            self.transparent.late = late;
            return;
        }
        let file = match std::mem::replace(&mut self.transparent.recording, Recording::Off) {
            Recording::On { file, .. } | Recording::Saving { file } => file,
            Recording::Off => return,
        };
        self.notice = Some(match engine.transparent_end() {
            Ok(()) => {
                log::info(&format!("Grabación sin fondo guardada: {}", file.display()));
                Notice::Saved(file)
            }
            Err(error) => Notice::Failed(error.message()),
        });
    }

    /// In the bottom bar, only while it goes on.
    pub(super) fn transparent_controls(&mut self, ui: &mut Ui) {
        match &self.transparent.recording {
            Recording::Off => {}
            Recording::On { since, .. } => {
                let text = trf("Sin fondo {}", "No background {}", &[&clock(since.elapsed())]);
                let hint = trf(
                    "Grabando «{}» sin fondo. Pulsa para detener.",
                    "Recording “{}” without background. Press to stop.",
                    &[&self.transparent.source],
                );
                if widgets::button(ui, &text, ButtonKind::Stop, true).on_hover_text(hint).clicked() {
                    self.stop_transparent();
                }
            }
            Recording::Saving { .. } => {
                widgets::button(ui, tr("Guardando…", "Saving…"), ButtonKind::Plain, false);
            }
        }
    }
}
