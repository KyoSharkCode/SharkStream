//! The two modes of the program and what is particular to the recording one: one
//! button for the canvas and the avatar apart, and what there is on the disk.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, RichText, Ui};

use sharkstream::i18n::{language, tr, trf, Language};
use sharkstream::scenes::{Canvas, Collection, Kind};
use sharkstream::settings::{transparent_gigabytes, Mode, Resolution};
use sharkstream::{log, paths};

use super::{clock, decimal, panel_frame, show_in_folder, small, Notice, Recording, SharkStreamApp};
use crate::engine::FPS;
use crate::stage::Apart;
use crate::theme;
use crate::widgets;

/// How often the disk is looked at.
const EVERY: Duration = Duration::from_secs(4);
/// How many files the list shows.
const LISTED: usize = 12;

/// What there is on the disk, read now and then.
#[derive(Default)]
pub(super) struct Disk {
    read: Option<Instant>,
    free: Option<u64>,
    files: Vec<SavedFile>,
}

struct SavedFile {
    path: PathBuf,
    name: String,
    bytes: u64,
    when: SystemTime,
}

impl Disk {
    /// The next time it is looked at right away: something was just saved.
    pub(super) fn changed(&mut self) {
        self.read = None;
    }

    fn refresh(&mut self, recordings: &std::path::Path, photos: &std::path::Path) {
        if self.read.is_some_and(|read| read.elapsed() < EVERY) {
            return;
        }
        self.read = Some(Instant::now());
        self.free = paths::free_space(recordings);
        self.files = [recordings, photos]
            .into_iter()
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flatten()
            .filter_map(|file| {
                let (file, data) = file.ok().and_then(|file| Some((file.path(), file.metadata().ok()?)))?;
                let kind = file.extension()?.to_str()?.to_ascii_lowercase();
                let ours = data.is_file() && ["mp4", "mov", "png"].contains(&kind.as_str());
                let name = file.file_name()?.to_string_lossy().into_owned();
                ours.then(|| SavedFile {
                    path: file,
                    name,
                    bytes: data.len(),
                    when: data.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                })
            })
            .collect();
        self.files.sort_by_key(|file| std::cmp::Reverse(file.when));
        self.files.truncate(LISTED);
    }
}

/// About how many gigabytes a minute of a canvas takes. Only an estimate: the
/// quality is constant, so it depends on how much moves.
fn canvas_gigabytes(resolution: Resolution) -> f64 {
    let (width, height) = resolution.size(Canvas::Horizontal);
    0.4 * f64::from(width * height) / f64::from(1920 * 1080)
}

/// How long `gigabytes` a minute fit in `free` bytes.
fn time_left(free: u64, gigabytes: f64) -> String {
    let minutes = (free as f64 / 1e9 / gigabytes) as u64;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours @ 1..10, minutes) => format!("{hours} h {minutes} min"),
        (hours, _) => format!("{hours} h"),
    }
}

fn size_text(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes >= 1000.0 {
        format!("{} GB", decimal(megabytes / 1000.0, 1))
    } else {
        format!("{} MB", decimal(megabytes, if megabytes < 10.0 { 1 } else { 0 }))
    }
}

/// What a saved file is, by its name, and when it was made. Another one that
/// is there tells its name.
fn described(name: &str) -> (&str, String) {
    let (base, kind) = name.rsplit_once('.').unwrap_or((name, ""));
    // `SharkStream … 2027-01-31 21-05-09`
    let date = base.len().checked_sub(19).and_then(|at| base.get(at..)).filter(|_| base.starts_with("SharkStream"));
    let parts: Option<Vec<&str>> = date.map(|date| date.split(['-', ' ']).collect());
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    match parts.as_deref() {
        Some(&[_, month, day, hour, minute, second]) if [month, day, hour, minute, second].into_iter().all(digits) => {
            let what = match kind {
                "mov" => tr("Sin fondo", "No background"),
                "png" => tr("Foto sin fondo", "Photo without background"),
                _ => tr("Lienzo", "Canvas"),
            };
            (what, format!("{day}/{month} {hour}:{minute}:{second}"))
        }
        _ => (name, kind.to_uppercase()),
    }
}

impl SharkStreamApp {
    pub(super) fn in_studio(&self) -> bool {
        self.settings.mode == Mode::Studio
    }

    /// The two modes, in the header.
    pub(super) fn mode_tabs(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let mut chosen = None;
        ui.add_enabled_ui(!busy, |ui| {
            for (mode, name, hint) in [
                (
                    Mode::Stream,
                    tr("Directo", "Stream"),
                    tr("Para transmitir, y grabar mientras tanto.", "To stream, and record meanwhile."),
                ),
                (
                    Mode::Studio,
                    tr("Grabación", "Recording"),
                    tr(
                        "Para grabar videos que vas a editar, con sus propias escenas y ajustes.",
                        "To record videos you are going to edit, with scenes and settings of their own.",
                    ),
                ),
            ] {
                let hint = if busy {
                    tr("No durante una grabación o un directo.", "Not during a recording or a stream.")
                } else {
                    hint
                };
                let tab = widgets::tab(ui, name, self.settings.mode == mode);
                if tab.on_hover_text(hint).on_disabled_hover_text(hint).clicked() && self.settings.mode != mode {
                    chosen = Some(mode);
                }
            }
        });
        if let Some(mode) = chosen.filter(|_| !busy) {
            self.enter_mode(mode);
        }
    }

    /// Changes the mode: its collection and the size of its canvases.
    pub(super) fn enter_mode(&mut self, mode: Mode) {
        let Ok(engine) = &self.engine else { return };
        let mut settings = self.settings.clone();
        settings.enter(mode);
        if !engine.resize_canvases(settings.canvas_resolution()) {
            self.notice = Some(Notice::Failed(
                tr("No se pudo cambiar la resolución.", "The resolution could not be changed.").to_string(),
            ));
            return;
        }
        if let Some(stage) = &self.stage {
            stage.place_all(engine);
        }
        log::info(&format!("Modo {mode:?}"));
        self.settings = settings;
        self.notice = None;
        self.disk.changed();
        if self.settings.collection().is_empty() {
            // The first time: scenes for the videos, apart from those of the stream.
            let first = Collection::first(&self.settings.monitor);
            self.add_collection(tr("Grabación", "Recording"), first);
        } else {
            let file = self.settings.collection().to_string();
            self.show_collection(&file);
        }
        self.settings.save();
    }

    /// The source that is recorded apart, if that is wanted and there is one.
    pub(super) fn apart(&self) -> Option<Apart> {
        let studio = self.settings.studio().filter(|studio| studio.apart)?;
        self.stage.as_ref()?.apart(&studio.source)
    }

    /// In the place of the information of the stream: what is going to be recorded.
    pub(super) fn recording_information(&mut self, ui: &mut Ui) {
        self.disk.refresh(&self.recordings_dir, &self.photos_dir);
        let idle = matches!(self.recording, Recording::Off);
        let apart = self.apart();
        let (Some(studio), Some(stage), Ok(engine)) = (self.settings.studio().cloned(), &self.stage, &self.engine)
        else {
            return;
        };
        let mut changed = studio.clone();
        let mut hide = false;
        panel_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tr("Grabación", "Recording"));
            ui.add_space(2.0);
            let canvas = self.settings.recording_canvas();
            let (width, height) = studio.resolution.size(canvas);
            // It begins the sentence in English, and not in Spanish.
            let canvas_name = match language() {
                Language::Spanish => canvas.name().to_lowercase(),
                Language::English => canvas.name().to_string(),
            };
            ui.label(small(
                trf(
                    "Lienzo {}, {} × {} a {} fps. La resolución se elige en Ajustes.",
                    "{} canvas, {} × {} at {} fps. The resolution is chosen in Settings.",
                    &[&canvas_name, &width.to_string(), &height.to_string(), &FPS.to_string()],
                ),
                theme::TEXTO_SECUNDARIO,
            ));
            ui.add_enabled_ui(idle, |ui| {
                widgets::switch(ui, tr("Avatar aparte, sin fondo", "Avatar apart, no background"), &mut changed.apart);
                if changed.apart {
                    apart_choice(ui, stage, apart.as_ref(), &mut changed.source);
                }
                let tracks = tr("Cada sonido en su pista", "Each sound in its track");
                widgets::switch(ui, tracks, &mut changed.tracks).on_hover_text(tr(
                    "La primera pista lleva todo; la segunda, solo tu micrófono; la tercera, solo el sonido del equipo.",
                    "The first track has everything; the second one, only your microphone; the third one, only the sound of the computer.",
                ));
            });
            if let Some(apart) = apart.as_ref().filter(|apart| changed.apart && apart.shown(stage, canvas)) {
                ui.label(small(
                    trf(
                        "«{}» también se verá en el video del lienzo.",
                        "“{}” will also show in the video of the canvas.",
                        &[&apart.name],
                    ),
                    theme::AVISO,
                ));
                hide = widgets::text_button(ui, tr("Ocultarlo ahí", "Hide it there"), theme::ACENTO).clicked();
            }
            let mut gigabytes = canvas_gigabytes(studio.resolution);
            if let Some(picture) = apart.as_ref().and_then(|apart| apart.size(stage, engine)) {
                let fps = if self.settings.transparent_half { FPS / 2 } else { FPS };
                gigabytes += transparent_gigabytes(studio.resolution.around(picture), fps);
            }
            if let Some(free) = self.disk.free {
                let text = trf(
                    "{} libres: unas {} de grabación.",
                    "{} free: about {} of recording.",
                    &[&size_text(free), &time_left(free, gigabytes)],
                );
                let low = free as f64 / 1e9 / gigabytes < 10.0;
                ui.label(small(text, if low { theme::AVISO } else { theme::TEXTO_SECUNDARIO }));
            }
            if let Recording::On { since, .. } = &self.recording {
                let text = trf("GRABANDO {}", "RECORDING {}", &[&clock(since.elapsed())]);
                widgets::status(ui, &text, theme::TAM_TEXTO, theme::ERROR);
            }
        });
        if hide {
            if let (Some(apart), Some(stage), Ok(engine)) = (&apart, &mut self.stage, &self.engine) {
                apart.hide(stage, engine, self.settings.recording_canvas());
                stage.save();
            }
        }
        if changed != studio {
            self.settings.studio = Some(changed);
            self.settings.save();
        }
    }

    /// In the place of the activity of the channel: the last files saved.
    pub(super) fn saved_files(&mut self, ui: &mut Ui) {
        self.disk.refresh(&self.recordings_dir, &self.photos_dir);
        panel_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            widgets::bar(ui, 14.0, |ui| widgets::section(ui, tr("Guardado", "Saved")));
            ui.add_space(4.0);
            if self.disk.files.is_empty() {
                ui.label(small(
                    tr("Aquí verás tus grabaciones y tus fotos.", "Your recordings and photos will show here."),
                    theme::TEXTO_SECUNDARIO,
                ));
            }
            egui::ScrollArea::vertical().id_salt("guardado").auto_shrink([false, false]).show(ui, |ui| {
                for file in &self.disk.files {
                    let (kind, when) = described(&file.name);
                    let text = RichText::new(kind).font(theme::body(theme::TAM_TEXTO)).color(theme::TEXTO);
                    let label = ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click()));
                    let hint = tr("Mostrar en su carpeta", "Show in its folder");
                    let hint = format!("{}\n{hint}", file.name);
                    if label.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        show_in_folder(&file.path);
                    }
                    ui.label(small(format!("{when} · {}", size_text(file.bytes)), theme::TEXTO_SECUNDARIO));
                    ui.add_space(4.0);
                }
            });
        });
    }
}

/// The list to choose what is recorded apart.
fn apart_choice(ui: &mut Ui, stage: &crate::stage::Stage, current: Option<&Apart>, source: &mut String) {
    let Some(current) = current else {
        ui.label(small(
            tr(
                "Añade tu avatar a esta escena con el «+» de las fuentes.",
                "Add your avatar to this scene with the “+” of the sources.",
            ),
            theme::AVISO,
        ));
        return;
    };
    let mut chosen = current.name.clone();
    egui::ComboBox::from_id_salt("fuente-aparte")
        .width(ui.available_width())
        .selected_text(&current.name)
        .truncate()
        .show_ui(ui, |ui| {
            for layer in stage.layers().iter().filter(|layer| layer.kind.takes_effects()) {
                ui.selectable_value(&mut chosen, layer.name.clone(), &layer.name);
            }
        });
    if chosen != current.name {
        *source = chosen;
    }
}

/// Which source of `layers` goes apart: the one called `name` or, if it is not
/// there, the avatar.
pub(crate) fn choose_apart<'a>(layers: impl Iterator<Item = (&'a str, Kind)> + Clone, name: &str) -> Option<usize> {
    let find = |wanted: &dyn Fn(&str, Kind) -> bool| {
        layers.clone().position(|(name, kind)| kind.takes_effects() && wanted(name, kind))
    };
    find(&|other, _| !name.is_empty() && other == name).or_else(|| find(&|_, kind| kind == Kind::Spout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_apart_is_the_chosen_one_or_the_avatar() {
        let layers = [("Chat", Kind::Browser), ("Yo", Kind::Camera), ("Mi avatar", Kind::Spout), ("Logo", Kind::Image)];
        let choose = |name: &str| choose_apart(layers.iter().copied(), name);
        assert_eq!(choose(""), Some(2));
        assert_eq!(choose("Logo"), Some(3));
        // One with a background, or of another scene: the avatar.
        assert_eq!(choose("Yo"), Some(2));
        assert_eq!(choose("Otro"), Some(2));
        assert_eq!(choose_apart(layers[..2].iter().copied(), ""), None);
    }

    #[test]
    fn saved_files_are_told_by_what_they_are() {
        assert_eq!(described("SharkStream 2027-01-31 21-05-09.mp4").1, "31/01 21:05:09");
        assert_eq!(described("SharkStream sin fondo 2027-01-31 21-05-09.mov").1, "31/01 21:05:09");
        // Of someone else, or renamed.
        assert_eq!(described("Mi vídeo ñandú de prueba.mp4"), ("Mi vídeo ñandú de prueba.mp4", "MP4".into()));
        assert_eq!(described("SharkStream.mp4").0, "SharkStream.mp4");
    }

    #[test]
    fn the_time_left_is_told_in_hours() {
        assert_eq!(time_left(20_000_000_000, 0.4), "50 min");
        assert_eq!(time_left(100_000_000_000, 0.4), "4 h 10 min");
        assert_eq!(time_left(1_000_000_000_000, 0.4), "41 h");
        assert!(canvas_gigabytes(Resolution::FourK) > 3.9 * canvas_gigabytes(Resolution::FullHd));
    }
}
