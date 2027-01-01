//! Recording one source alone, without background, into a .mov with its
//! transparency, and taking photos of it: the section of the chosen source, and
//! what goes on meanwhile.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::Ui;

use sharkstream::i18n::{tr, trf};
use sharkstream::photo;
use sharkstream::scenes::Canvas;
use sharkstream::settings::{transparent_gigabytes, Resolution};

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
    /// The recording of a canvas it was to go with did not start: its file is not
    /// wanted.
    discard: bool,
    photo: Photo,
}

impl Default for Transparent {
    fn default() -> Self {
        Transparent { recording: Recording::Off, source: String::new(), late: 0.0, discard: false, photo: Photo::Idle }
    }
}

/// A photo of a source.
enum Photo {
    Idle,
    /// To be taken later, to have time for a pose. The source, by its place and its
    /// name.
    Waiting {
        index: usize,
        name: String,
        at: Instant,
    },
    /// Taken, while it is written.
    Saving(Receiver<Result<PathBuf, String>>),
}

/// The time there is for a pose.
const POSE: Duration = Duration::from_secs(3);

impl Transparent {
    /// Another scenes came: the source to photograph is no longer there.
    pub(super) fn forget_photo(&mut self) {
        if let Photo::Waiting { .. } = self.photo {
            self.photo = Photo::Idle;
        }
    }
}

/// What the section asks for.
#[derive(Default)]
pub(super) struct Request {
    start: Option<usize>,
    stop: bool,
    half: Option<bool>,
    /// A photo of a source, after a while.
    photo: Option<(usize, Duration)>,
}

/// What the section shows, besides the source.
pub(super) struct Section<'a> {
    pub(super) state: &'a Transparent,
    /// That of the recordings.
    pub(super) resolution: Resolution,
    pub(super) half: bool,
    /// The button of the recordings does it too: this one is not the main one.
    pub(super) studio: bool,
    /// It is being recorded together with the canvas.
    pub(super) together: bool,
    pub(super) request: &'a mut Request,
}

impl Section<'_> {
    /// In the panel of the source `index`.
    pub(super) fn show(&mut self, ui: &mut Ui, engine: &Engine, stage: &Stage, index: usize) {
        ui.add_space(8.0);
        widgets::caption(ui, tr("Grabar sin fondo", "Record without background"));
        let idle = matches!(self.state.recording, Recording::Off);
        ui.add_enabled_ui(idle, |ui| {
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
        self.photo_buttons(ui, picture.is_some(), index);
    }

    fn photo_buttons(&mut self, ui: &mut Ui, picture: bool, index: usize) {
        ui.add_space(6.0);
        widgets::caption(ui, tr("Foto sin fondo", "Photo without background"));
        let hint = if picture {
            tr(
                "Guarda una imagen PNG de esta fuente, con el fondo transparente y a la misma resolución, en tu carpeta de imágenes.",
                "Saves a PNG picture of this source, with a transparent background and at the same resolution, in your pictures folder.",
            )
        } else {
            tr("La fuente todavía no tiene imagen.", "The source has no picture yet.")
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Photo::Waiting { at, .. } = &self.state.photo {
                let left = at.saturating_duration_since(Instant::now()).as_secs_f32().ceil();
                let text = trf("¡Posa! {}", "Pose! {}", &[&format!("{left:.0}")]);
                widgets::button(ui, &text, ButtonKind::Primary, false);
                return;
            }
            let free = picture && matches!(self.state.photo, Photo::Idle);
            let now = widgets::button(ui, tr("Tomar foto", "Take a photo"), ButtonKind::Plain, free);
            if now.on_hover_text(hint).clicked() && free {
                self.request.photo = Some((index, Duration::ZERO));
            }
            let later = widgets::button(ui, tr("En 3 s", "In 3 s"), ButtonKind::Plain, free);
            let hint = tr("Te da tres segundos para posar.", "Gives you three seconds for a pose.");
            if later.on_hover_text(hint).clicked() && free {
                self.request.photo = Some((index, POSE));
            }
        });
    }

    /// The size of the video, what it takes, and how the source fits in it.
    fn size_note(&self, ui: &mut Ui, picture: (u32, u32)) {
        let (width, height) = self.resolution.around(picture);
        let fps = if self.half { FPS / 2 } else { FPS };
        let gigabytes = decimal(transparent_gigabytes((width, height), fps), 1);
        ui.label(small(
            trf(
                "Video de {} × {} (la resolución de Ajustes > Grabación), unos {} GB por minuto.",
                "Video of {} × {} (the resolution in Settings > Recording), about {} GB per minute.",
                &[&width.to_string(), &height.to_string(), &gigabytes],
            ),
            theme::TEXTO_SECUNDARIO,
        ));
        // Enlarged until it touches two of the edges.
        if picture.0 < width && picture.1 < height {
            ui.label(small(
                trf(
                    "La fuente llega a {} × {}: se ampliará. Para más detalle, sube la resolución en su aplicación.",
                    "The source arrives at {} × {}: it will be enlarged. For more detail, raise the resolution in its application.",
                    &[&picture.0.to_string(), &picture.1.to_string()],
                ),
                theme::AVISO,
            ));
        }
        if picture.0 * height != picture.1 * width {
            ui.label(small(
                tr(
                    "Su forma no es la del video: se verá entera y lo que sobre quedará transparente.",
                    "Its shape is not that of the video: all of it will show, and what is left over stays transparent.",
                ),
                theme::TEXTO_SECUNDARIO,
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
                let kind = if self.studio { ButtonKind::Plain } else { ButtonKind::Primary };
                let button = widgets::button(ui, text, kind, picture);
                if button.on_hover_text(hint).clicked() && picture {
                    self.request.start = Some(index);
                }
            }
            Recording::On { .. } if self.together => {
                let text = trf(
                    "Grabando «{}» junto con el lienzo.",
                    "Recording “{}” together with the canvas.",
                    &[&self.state.source],
                );
                ui.label(small(text, theme::TEXTO));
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
        if let Some(half) = request.half {
            self.settings.transparent_half = half;
            self.settings.save();
        }
        if let Some(index) = request.start {
            self.start_transparent(index, false);
        }
        if let (Some((index, wait)), Some(stage)) = (request.photo, &self.stage) {
            if let Some(layer) = stage.layers().get(index) {
                self.notice = None;
                let name = layer.name.clone();
                self.transparent.photo = Photo::Waiting { index, name, at: Instant::now() + wait };
            }
        }
        if request.stop {
            self.stop_transparent();
        }
    }

    /// Takes the photo whose time has come, and notices when it is saved.
    pub(super) fn follow_photo(&mut self) {
        match &self.transparent.photo {
            Photo::Idle => {}
            Photo::Waiting { index, name, at } if *at <= Instant::now() => {
                let (index, name) = (*index, name.clone());
                self.transparent.photo = Photo::Idle;
                self.take_photo(index, &name);
            }
            Photo::Waiting { .. } => {}
            Photo::Saving(result) => {
                let result = match result.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => Err(String::new()),
                };
                self.transparent.photo = Photo::Idle;
                self.disk.changed();
                self.notice = Some(match result {
                    Ok(file) => {
                        log::info(&format!("Foto guardada: {}", file.display()));
                        Notice::Saved(file)
                    }
                    Err(error) => {
                        log::error(&format!("La foto no se pudo guardar: {error}"));
                        Notice::Failed(trf(
                            "No se pudo guardar la foto. {}",
                            "The photo could not be saved. {}",
                            &[&error],
                        ))
                    }
                });
            }
        }
    }

    fn take_photo(&mut self, index: usize, name: &str) {
        let (Some(stage), Ok(engine)) = (&self.stage, &self.engine) else { return };
        // Three seconds are enough to change the scene or take the source out.
        if stage.layers().get(index).is_none_or(|layer| layer.name != name) {
            return;
        }
        let size = stage
            .source_size(engine, index, Canvas::Horizontal)
            .map(|picture| self.settings.recording_resolution().around(picture));
        let Some((size, pixels)) = size.and_then(|size| Some((size, stage.photo(engine, index, size)?))) else {
            let text = tr("La fuente no tiene imagen ahora.", "The source has no picture right now.");
            self.notice = Some(Notice::Failed(text.to_string()));
            return;
        };
        let name = engine.file_name(tr("SharkStream foto", "SharkStream photo"), "png");
        let folder = self.photos_dir.clone();
        // A large one takes a while to be written: the window does not wait.
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let file = photo::free_file(&folder, &name);
            let result = photo::save(&file, &pixels, size).map(|()| file).map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        self.transparent.photo = Photo::Saving(receiver);
    }

    /// Starts recording a source of the current scene; with `follow`, together with
    /// the canvas, whose recording starts right after. Returns whether it started.
    pub(super) fn start_transparent(&mut self, index: usize, follow: bool) -> bool {
        let (Some(stage), Ok(engine)) = (&self.stage, &self.engine) else { return false };
        if !matches!(self.transparent.recording, Recording::Off) {
            return false;
        }
        let Some(picture) = stage.source_size(engine, index, Canvas::Horizontal) else { return false };
        let size = self.settings.recording_resolution().around(picture);
        self.notice = None;
        let half = self.settings.transparent_half;
        match stage.record_transparent(engine, index, &self.recordings_dir, size, half, follow) {
            Ok(file) => {
                self.transparent.recording = Recording::On { file, since: Instant::now() };
                self.transparent.source = stage.layers()[index].name.clone();
                self.transparent.late = 0.0;
                self.transparent.discard = false;
                true
            }
            Err(error) => {
                self.notice = Some(Notice::Failed(error.message()));
                false
            }
        }
    }

    /// The canvas it was to go with is not being recorded: it ends and leaves no
    /// file.
    pub(super) fn discard_transparent(&mut self) {
        self.stop_transparent();
        self.transparent.discard = true;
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
        self.disk.changed();
        let file = match std::mem::replace(&mut self.transparent.recording, Recording::Off) {
            Recording::On { file, .. } | Recording::Saving { file } => file,
            Recording::Off => return,
        };
        let ended = engine.transparent_end();
        if std::mem::take(&mut self.transparent.discard) {
            let _ = std::fs::remove_file(&file);
            return;
        }
        match ended {
            Ok(()) => {
                log::info(&format!("Grabación sin fondo guardada: {}", file.display()));
                self.saved(file);
            }
            Err(error) => self.notice = Some(Notice::Failed(error.message())),
        }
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
