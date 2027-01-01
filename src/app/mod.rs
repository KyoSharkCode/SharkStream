//! The window of SharkStream, as designed (approved mockup v2):
//!
//! ```text
//! cabecera:  SharkStream                                     cuenta de Twitch
//! izquierda: escenas y fuentes (H y V)   centro: lienzo horizontal | vertical
//!                                                mezclador         | actividad
//! derecha:   información del directo y la fuente elegida
//! pie:       ajustes · rendimiento · cámara virtual · grabar (H/V) · directo
//! ```
//!
//! - `about.rs`: «Acerca de», at the end of the settings.
//! - `mod.rs`: the window, the previews, the recording and the bars.
//! - `import_export.rs`: bringing scenes from a file and saving them into one.
//! - `live.rs`: the stream and the Twitch account.
//! - `stream_info.rs`: the title, the category and the tags.
//! - `activity_panel.rs`: what happens in the channel.
//! - `collections.rs`: the collections of scenes.
//! - `studio.rs`: the two modes, and what the recording one shows.
//! - `canvas_edit.rs`: choosing, moving and resizing sources on the previews.
//! - `menus.rs`: the floating menus (adding a source, quick transformations).
//! - `mixer.rs`: the mixer.
//! - `remote.rs`: the control from the Stream Deck.
//! - `scenes_panel.rs`: the scenes and sources (left) and the chosen source (right).
//! - `settings_page.rs`: the settings, shown in the place of the previews.
//! - `transparent.rs`: recording one source without background.
//! - `updates.rs`: the notice of a new version and the update.

mod about;
mod activity_panel;
mod canvas_edit;
mod collections;
mod group_panel;
mod import_export;
mod live;
mod menus;
mod mixer;
mod remote;
mod scenes_panel;
mod settings_page;
mod stream_info;
mod studio;
mod transparent;
mod updates;
mod web_panel;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Align, Color32, Layout, Rect, RichText, Stroke, StrokeKind, Ui};

use sharkstream::collections::Shelf;
use sharkstream::i18n::{language, set_language, tr, trf, Language};
use sharkstream::scenes::{Canvas, Collection, Placement, Transform};
use sharkstream::settings::Settings;
use sharkstream::twitch::Twitch;
use sharkstream::{log, paths};

use crate::engine::{canvas_size, Encoder, Engine, EngineError, Performance, Sound, FPS};
use crate::instance;
use crate::stage::Stage;
use crate::theme;
use crate::widgets::{self, ButtonKind};

use activity_panel::ActivityList;
use live::{Account, Live};
use remote::Remote;
use scenes_panel::PanelState;
use settings_page::Lists;
use stream_info::StreamInfo;
pub(crate) use studio::choose_apart;
use studio::Disk;
use transparent::Transparent;
use updates::Updates;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The download page.
pub const WEB: &str = "https://kyosharkcode.github.io/SharkStream/";

/// The installer of a new version, for `main` to start once the window has
/// closed and the engine has stopped.
pub type AfterClosing = Rc<RefCell<Option<PathBuf>>>;

fn small(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(color)
}

/// A number with `digits` decimals, written as in the language of the window.
fn decimal(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    match language() {
        Language::Spanish => text.replace('.', ","),
        Language::English => text,
    }
}

/// The lowest level the meters show, in dB: below it, silence.
const METER_FLOOR_DB: f32 = -60.0;
/// How fast the meters fall, in dB per second.
const METER_FALL_DB: f32 = 20.0;

/// The width of the side columns.
const LEFT_WIDTH: f32 = 270.0;
const RIGHT_WIDTH: f32 = 300.0;
/// The space between the blocks of the window.
const GAP: f32 = 14.0;

/// Where the recording is.
enum Recording {
    Off,
    On {
        file: PathBuf,
        since: Instant,
    },
    /// Stopped, while the engine finishes writing the file.
    Saving {
        file: PathBuf,
    },
}

/// What happened last (a recording, a stream), shown in the bottom bar.
enum Notice {
    Saved(PathBuf),
    Info(String),
    Failed(String),
}

/// The picture of a canvas: the texture the window paints and the memory the
/// engine copies each new picture into.
#[derive(Default)]
struct CanvasView {
    texture: Option<egui::TextureHandle>,
    /// The number of the last picture taken.
    seen: i64,
    pixels: Vec<u8>,
}

/// What fills the middle of the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Preview,
    Settings,
}

pub struct SharkStreamApp {
    /// The pictures of the two canvases, as the window paints them.
    views: [CanvasView; 2],
    engine: Result<Engine, EngineError>,
    /// The scenes, built in the engine (none if the engine did not start).
    stage: Option<Stage>,
    panel: PanelState,
    encoder: Option<Encoder>,
    settings: Settings,
    page: Page,
    /// The devices offered in the settings.
    lists: Lists,
    twitch: Twitch,
    account: Account,
    /// Why connecting the account failed, shown in the settings.
    account_error: Option<String>,
    /// The account with a session, which `info` and `activity` are about.
    session_of: Option<String>,
    /// The settings were opened for the account: they go down to it.
    show_account: bool,
    info: StreamInfo,
    activity: ActivityList,
    recording: Recording,
    /// The one of a source without background, apart from the other.
    transparent: Transparent,
    /// Both began with the same button, and end with it.
    together: bool,
    live: Live,
    notice: Option<Notice>,
    /// The window was asked to close during a recording or a stream: it closes
    /// once both have ended.
    close_when_done: bool,
    /// The level shown by each meter (0 to 1, left and right), which falls slowly.
    levels: [[f32; 2]; 2],
    last_frame: Instant,
    /// How the engine is doing, read once a second.
    performance: Performance,
    performance_read: Instant,
    /// The scene shown, and when it last changed with the frames of the engine
    /// then: a few seconds after, the log says how many lagged in between.
    scene_shown: usize,
    scene_change: Option<(Instant, Performance)>,
    /// Where the recordings and the photos go (asked to Windows once).
    recordings_dir: PathBuf,
    photos_dir: PathBuf,
    /// The collections of scenes, and the file of the one on the stage.
    shelf: Shelf,
    collection: String,
    /// Something being asked about a collection.
    dialog: Option<collections::Dialog>,
    disk: Disk,
    /// A volume was changed and is saved once the mouse lets go.
    volume_unsaved: bool,
    /// A source being moved or resized on a preview.
    drag: Option<canvas_edit::Drag>,
    /// The floating menu on screen, if any.
    menu: Option<menus::OpenMenu>,
    /// What there is to tell about the scenes just imported.
    imported: Option<import_export::Report>,
    /// A copied placement and transform, to paste on another source.
    transform_clipboard: Option<(Placement, Transform)>,
    /// The transition the engine has; Settings changes it once the mouse lets go.
    transition_in_engine: sharkstream::settings::Transition,
    remote: Remote,
    updates: Updates,
    after_closing: AfterClosing,
}

impl SharkStreamApp {
    pub fn new(cc: &eframe::CreationContext<'_>, after_closing: AfterClosing) -> Self {
        theme::install(&cc.egui_ctx);

        let settings = Settings::load();
        // Before the engine and the first scene, whose names are in it.
        set_language(settings.language.language());
        let engine = Engine::start(settings.canvas_resolution());
        let transition_in_engine = settings.transition.clone();
        let shelf = Shelf::load();
        let collection = shelf.or_first(settings.collection());
        let stage = engine.as_ref().ok().map(|engine| {
            // The first time, one scene with the screen (the monitor chosen before scenes existed).
            let path = shelf.path(&collection);
            let scenes = Collection::load(&path).unwrap_or_else(|| Collection::first(&settings.monitor));
            Stage::build(engine, scenes, Some(path))
        });
        let scene_shown = stage.as_ref().map_or(0, Stage::current);
        let encoder = engine.as_ref().ok().and_then(|engine| {
            engine.configure_transition(&settings.transition);
            engine.start_sound(&settings.desktop_device, &settings.microphone_device);
            engine.set_volume(Sound::Desktop, settings.desktop_volume);
            engine.set_volume(Sound::Microphone, settings.microphone_volume);
            engine.set_muted(Sound::Desktop, settings.desktop_muted);
            engine.set_muted(Sound::Microphone, settings.microphone_muted);
            let encoder = engine.encoder();
            match encoder {
                Some(encoder) => log::info(&format!("Codificador de video: {}", encoder.name())),
                None => log::error("No hay ningún codificador de video"),
            }
            encoder
        });
        Self {
            views: [CanvasView::default(), CanvasView::default()],
            engine,
            stage,
            panel: PanelState::default(),
            encoder,
            settings,
            page: Page::Preview,
            lists: Lists::default(),
            twitch: Twitch::start(),
            account: Account::Checking,
            account_error: None,
            session_of: None,
            show_account: false,
            info: StreamInfo::default(),
            activity: ActivityList::default(),
            recording: Recording::Off,
            transparent: Transparent::default(),
            together: false,
            live: Live::Off,
            notice: None,
            close_when_done: false,
            levels: [[0.0; 2]; 2],
            last_frame: Instant::now(),
            performance: Performance::default(),
            performance_read: Instant::now() - Duration::from_secs(5),
            scene_shown,
            scene_change: None,
            recordings_dir: paths::recordings_dir(),
            photos_dir: paths::photos_dir(),
            shelf,
            collection,
            dialog: None,
            disk: Disk::default(),
            volume_unsaved: false,
            drag: None,
            menu: None,
            imported: None,
            transform_clipboard: None,
            transition_in_engine,
            remote: Remote::default(),
            updates: Updates::start(&cc.egui_ctx),
            after_closing,
        }
    }

    /// Whether recording and streaming can be used.
    fn ready(&self) -> bool {
        self.engine.is_ok() && self.encoder.is_some()
    }

    fn record_canvas(&self) -> Canvas {
        self.settings.recording_canvas()
    }

    // ---- Recording ----

    /// Starts recording the canvas; in the recording mode, with the avatar apart.
    fn start_recording(&mut self) {
        self.notice = None;
        // One without background on its own goes on as it was.
        let alone = matches!(self.transparent.recording, Recording::Off);
        let apart = self.apart().filter(|_| alone);
        if let Some(apart) = &apart {
            if !self.start_transparent(apart.index, true) {
                // Better to know now than after recording half an hour.
                self.notice.get_or_insert_with(|| {
                    Notice::Failed(trf(
                        "«{}» no tiene imagen: abre su aplicación o apaga «Avatar aparte».",
                        "“{}” has no picture: open its application or turn off “Avatar apart”.",
                        &[&apart.name],
                    ))
                });
                return;
            }
        }
        let Ok(engine) = &self.engine else { return };
        let (canvas, resolution) = (self.record_canvas(), self.settings.recording_resolution());
        match engine.start_recording(&self.recordings_dir, canvas, resolution, self.settings.recording_tracks()) {
            Ok(file) => {
                self.recording = Recording::On { file, since: Instant::now() };
                self.together = apart.is_some();
            }
            Err(error) => {
                let message = error.message();
                if apart.is_some() {
                    self.discard_transparent();
                }
                self.notice = Some(Notice::Failed(message));
            }
        }
    }

    /// A file was saved: it is told, unless there is something worse to tell.
    fn saved(&mut self, file: PathBuf) {
        self.disk.changed();
        if !matches!(self.notice, Some(Notice::Failed(_))) {
            self.notice = Some(Notice::Saved(file));
        }
    }

    fn stop_recording(&mut self) {
        // What began together ends together.
        if std::mem::take(&mut self.together) {
            if let Some(delay) = self.engine.as_ref().ok().and_then(Engine::transparent_delay) {
                log::info(&format!("El avatar aparte empezó a {delay:.1} ms del lienzo"));
            }
            self.stop_transparent();
        }
        let Ok(engine) = &self.engine else { return };
        if let Recording::On { file, .. } = std::mem::replace(&mut self.recording, Recording::Off) {
            engine.stop_recording();
            self.recording = Recording::Saving { file };
        }
    }

    /// Notices when the engine has finished a recording, asked or not.
    fn follow_recording(&mut self) {
        let Ok(engine) = &self.engine else { return };
        if matches!(self.recording, Recording::Off) || engine.recording() {
            return;
        }
        let file = match std::mem::replace(&mut self.recording, Recording::Off) {
            Recording::On { file, .. } | Recording::Saving { file } => file,
            Recording::Off => return,
        };
        match engine.recording_end() {
            Ok(()) => {
                log::info(&format!("Grabación guardada: {}", file.display()));
                self.saved(file);
            }
            Err(error) => self.notice = Some(Notice::Failed(error.message())),
        }
        // If it stopped by itself, the other one does not go on alone.
        if std::mem::take(&mut self.together) {
            self.stop_transparent();
        }
    }

    // ---- Closing ----

    /// Whether something is being recorded or streamed.
    fn busy(&self) -> bool {
        !matches!(self.recording, Recording::Off)
            || !matches!(self.transparent.recording, Recording::Off)
            || !self.live.is_off()
    }

    /// Closing the window during a recording or a stream first ends them (and
    /// saves the recording).
    fn guard_close(&mut self, ctx: &egui::Context) {
        let busy = self.busy();
        if ctx.input(|input| input.viewport().close_requested()) && busy {
            log::info("Cerrar pedido durante una grabación o un directo: primero terminan");
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_when_done = true;
            self.stop_recording();
            self.stop_transparent();
            self.stop_stream();
        }
        if self.close_when_done && !busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Lets the meters rise at once and fall slowly; reads how the engine is
    /// doing once a second.
    fn update_levels(&mut self) {
        let elapsed = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        let Ok(engine) = &self.engine else { return };
        let fall = elapsed * METER_FALL_DB / -METER_FLOOR_DB;
        for (shown, sound) in self.levels.iter_mut().zip(Sound::ALL) {
            for (shown, peak) in shown.iter_mut().zip(engine.peaks(sound)) {
                let level = if peak.is_finite() { (1.0 - peak / METER_FLOOR_DB).clamp(0.0, 1.0) } else { 0.0 };
                *shown = level.max(*shown - fall);
            }
        }
        if self.performance_read.elapsed() >= Duration::from_secs(1) {
            self.performance = engine.performance();
            self.performance_read = Instant::now();
        }
        self.watch_scene_change();
    }

    /// Writes in the log how many frames the engine could not compose in time
    /// during a change of scene (its transition included).
    fn watch_scene_change(&mut self) {
        let (Some(stage), Ok(engine)) = (&self.stage, &self.engine) else { return };
        if stage.current() != self.scene_shown {
            self.scene_shown = stage.current();
            self.scene_change = Some((Instant::now(), engine.performance()));
        }
        if let Some((when, before)) = self.scene_change {
            if when.elapsed() >= Duration::from_secs(4) {
                let after = engine.performance();
                log::info(&format!(
                    "Cambio de escena: {} de {} fotogramas retrasados en los 4 s siguientes",
                    after.lagged.saturating_sub(before.lagged),
                    after.total.saturating_sub(before.total)
                ));
                self.scene_change = None;
            }
        }
    }

    fn toggle_settings(&mut self) {
        self.page = match self.page {
            Page::Preview => {
                self.refresh_lists();
                Page::Settings
            }
            Page::Settings => Page::Preview,
        };
    }

    // ---- Header ----

    fn header(&mut self, ui: &mut Ui) {
        widgets::bar(ui, theme::ALTO_BOTON, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.label(RichText::new("SharkStream").font(theme::bold(theme::TAM_TITULO)).color(theme::TEXTO));
            ui.label(small(VERSION, theme::TEXTO_SECUNDARIO));
            ui.add_space(8.0);
            self.mode_tabs(ui);
            if self.engine.is_err() {
                ui.label(small(tr("Motor detenido", "Engine stopped"), theme::ERROR));
            }
            if self.in_studio() {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (dot, text) = match (self.login(), &self.account) {
                    (Some(login), _) => (theme::OK, login.to_string()),
                    (None, Account::Checking) => (theme::TEXTO_SECUNDARIO, tr("Comprobando…", "Checking…").to_string()),
                    _ => (theme::TEXTO_SECUNDARIO, tr("Sin conectar", "Not connected").to_string()),
                };
                let response = account_chip(ui, dot, &text);
                if response.clicked() {
                    self.open_account();
                }
            });
        });
    }

    // ---- Bottom bar ----

    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let settings_open = self.page == Page::Settings;
            let hint = if settings_open {
                tr("Volver a la vista previa", "Back to the preview")
            } else {
                tr("Ajustes", "Settings")
            };
            if widgets::framed_icon_button(ui, "ajustes", hint, settings_open).clicked() {
                self.toggle_settings();
            }
            if widgets::text_button(ui, tr("Registro", "Log"), theme::TEXTO_SECUNDARIO)
                .on_hover_text(tr(
                    "El registro cuenta qué hizo SharkStream. Sirve para reportar un fallo.",
                    "The log tells what SharkStream did. It helps to report a problem.",
                ))
                .clicked()
            {
                open_log();
            }
            self.notice_line(ui);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if !self.in_studio() {
                    self.live_controls(ui);
                }
                self.record_controls(ui);
                if !self.together {
                    self.transparent_controls(ui);
                }
                if !self.in_studio() {
                    self.virtual_camera(ui);
                }
                self.performance_box(ui);
            });
        });
    }

    /// What happened last, in one line.
    fn notice_line(&mut self, ui: &mut Ui) {
        let Some(notice) = &self.notice else { return };
        let mut open = None;
        match notice {
            Notice::Saved(file) => {
                let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(small(trf("Guardada: {}", "Saved: {}", &[&name]), theme::TEXTO));
                if widgets::text_button(ui, tr("Mostrar", "Show"), theme::ACENTO).clicked() {
                    open = Some(file.clone());
                }
            }
            Notice::Info(message) => {
                ui.label(small(message, theme::TEXTO));
            }
            Notice::Failed(message) => {
                ui.label(small(message, theme::ERROR));
            }
        }
        if let Some(file) = open {
            show_in_folder(&file);
        }
    }

    fn performance_box(&self, ui: &mut Ui) {
        if self.engine.is_err() {
            return;
        }
        let performance = self.performance;
        let lagged =
            if performance.total > 0 { performance.lagged as f64 * 100.0 / performance.total as f64 } else { 0.0 };
        egui::Frame::NONE
            .fill(theme::FONDO)
            .stroke(Stroke::new(1.0, theme::BORDE))
            .corner_radius(theme::RADIO)
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                // As tall as the buttons beside it.
                ui.spacing_mut().interact_size.y = theme::ALTO_BOTON - 14.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let stat = |ui: &mut Ui, label: &str, value: String, color: Color32| {
                        ui.label(small(label, theme::TEXTO_SECUNDARIO));
                        ui.label(RichText::new(value).font(theme::bold(theme::TAM_TEXTO_PEQUENO)).color(color));
                        ui.add_space(6.0);
                    };
                    stat(ui, "CPU", format!("{:.0} %", performance.cpu), theme::TEXTO);
                    stat(ui, "fps", format!("{:.0}", performance.fps), theme::TEXTO);
                    let color = if lagged >= 0.5 { theme::AVISO } else { theme::TEXTO };
                    stat(ui, tr("Retrasados", "Lagged"), format!("{} %", decimal(lagged, 1)), color);
                    if let Some(encoder) = self.encoder {
                        ui.label(small(encoder.name(), theme::TEXTO_SECUNDARIO));
                    }
                })
                .response
                .on_hover_text(tr(
                    "Retrasados: fotogramas que el motor no llegó a componer a tiempo.",
                    "Lagged: frames the engine could not compose in time.",
                ));
            });
    }

    fn virtual_camera(&self, ui: &mut Ui) {
        widgets::button(ui, tr("Cámara virtual", "Virtual camera"), ButtonKind::Plain, false).on_hover_text(tr(
            "Llega en un próximo paso, para cada lienzo.",
            "Coming in a next step, for each canvas.",
        ));
    }

    fn record_controls(&mut self, ui: &mut Ui) {
        let ready = self.ready();
        // The canvas to record: the buttons go right to left.
        let idle = matches!(self.recording, Recording::Off);
        for canvas in [Canvas::Vertical, Canvas::Horizontal] {
            let chosen = self.record_canvas() == canvas;
            let hint = trf("Grabar el lienzo {}", "Record the {} canvas", &[&canvas.name().to_lowercase()]);
            let response =
                ui.add_enabled(idle, |ui: &mut Ui| widgets::letter_toggle(ui, canvas.letter(), chosen, &hint));
            if response.clicked() && idle {
                self.settings.set_recording_canvas(canvas);
                self.settings.save();
            }
        }
        match &self.recording {
            Recording::Off => {
                let hint = trf(
                    "Graba en MP4 en la carpeta {}",
                    "Records MP4 into the folder {}",
                    &[&self.recordings_dir.display().to_string()],
                );
                let kind = if self.in_studio() { ButtonKind::Primary } else { ButtonKind::Plain };
                if widgets::button(ui, tr("Grabar", "Record"), kind, ready).on_hover_text(hint).clicked() {
                    self.start_recording();
                }
            }
            Recording::On { since, .. } => {
                let text = trf("Grabando {}", "Recording {}", &[&clock(since.elapsed())]);
                if widgets::button(ui, &text, ButtonKind::Stop, true).on_hover_text(tr("Detener", "Stop")).clicked() {
                    self.stop_recording();
                }
            }
            Recording::Saving { .. } => {
                widgets::button(ui, tr("Guardando…", "Saving…"), ButtonKind::Plain, false);
            }
        }
    }

    // ---- The middle: the two canvases, the mixer and the activity ----

    fn workspace(&mut self, ui: &mut Ui) {
        let space = ui.available_rect_before_wrap();
        let caption = 22.0;
        let bottom = (space.height() * 0.34).clamp(200.0, 270.0);
        let available = (space.height() - bottom - GAP - caption).max(60.0);
        // Both previews equally tall, side by side.
        let ratio = |canvas| {
            let (width, height) = canvas_edit::canvas_size(canvas);
            width / height
        };
        let (ratio_h, ratio_v) = (ratio(Canvas::Horizontal), ratio(Canvas::Vertical));
        let height = available.min((space.width() - GAP) / (ratio_h + ratio_v));
        let (width_h, width_v) = (height * ratio_h, height * ratio_v);
        let left = space.left() + ((space.width() - width_h - width_v - GAP) / 2.0).max(0.0);
        let top = space.top();

        // Almost black around the previews, so nothing changes how their colours look.
        let around =
            Rect::from_min_max(pos2(space.left(), top - 4.0), pos2(space.right(), top + caption + height + 8.0));
        ui.painter().rect_filled(around.expand2(vec2(GAP / 2.0, 0.0)), theme::RADIO, theme::VISOR_FONDO);

        let columns = [(Canvas::Horizontal, left, width_h), (Canvas::Vertical, left + width_h + GAP, width_v)];
        for (canvas, x, width) in columns {
            let caption_rect = Rect::from_min_size(pos2(x, top), vec2(width, caption));
            self.canvas_caption(ui, caption_rect, canvas);
            let canvas_rect = Rect::from_min_size(pos2(x, top + caption), vec2(width, height));
            ui.painter().rect(
                canvas_rect.expand(1.0),
                0.0,
                theme::VISOR_FONDO,
                Stroke::new(1.0, theme::BORDE),
                StrokeKind::Outside,
            );
            self.show_canvas(ui, canvas, canvas_rect);
        }

        let row_top = top + caption + height + GAP;
        let mixer_rect = Rect::from_min_max(pos2(left, row_top), pos2(left + width_h, space.bottom()));
        let activity_rect = Rect::from_min_max(
            pos2(left + width_h + GAP, row_top),
            pos2(left + width_h + GAP + width_v, space.bottom()),
        );
        let mut mixer_ui = ui.new_child(egui::UiBuilder::new().max_rect(mixer_rect));
        self.mixer(&mut mixer_ui);
        let mut activity_ui = ui.new_child(egui::UiBuilder::new().max_rect(activity_rect));
        if self.in_studio() {
            self.saved_files(&mut activity_ui);
        } else {
            self.activity(&mut activity_ui);
        }
    }

    /// The name of a canvas, its size and whether it is live.
    fn canvas_caption(&self, ui: &mut Ui, rect: Rect, canvas: Canvas) {
        let mut caption =
            ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        caption.label(RichText::new(canvas.name()).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
        let (width, height) = canvas_size(canvas);
        caption.label(small(format!("{width} × {height} · {FPS} fps"), theme::TEXTO_SECUNDARIO));
        let live_here =
            canvas == Canvas::Horizontal && matches!(self.live, Live::On { .. } | Live::Reconnecting { .. });
        let recording_here = !matches!(self.recording, Recording::Off) && self.record_canvas() == canvas;
        caption.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if live_here {
                widgets::status(ui, tr("EN DIRECTO", "LIVE"), theme::TAM_TEXTO_PEQUENO, theme::ERROR);
            }
            if recording_here {
                widgets::status(ui, tr("GRABANDO", "RECORDING"), theme::TAM_TEXTO_PEQUENO, theme::ERROR);
            }
        });
    }

    fn show_canvas(&mut self, ui: &mut Ui, canvas: Canvas, rect: Rect) {
        if let Err(error) = &self.engine {
            Self::problem(ui, rect, &error.message());
            return;
        }
        self.paint_canvas(ui, canvas, rect);
        self.edit_canvas(ui, canvas, rect);
    }

    /// Stops asking the engine for the pictures of the canvases (while they are
    /// not shown).
    fn stop_previews(&mut self) {
        if let Ok(engine) = &self.engine {
            for canvas in Canvas::BOTH {
                engine.preview_request(canvas, 0, 0);
            }
        }
    }

    /// What went wrong, in the place of a preview.
    fn problem(ui: &mut Ui, rect: Rect, message: &str) {
        let builder = egui::UiBuilder::new().max_rect(rect.shrink(16.0)).layout(Layout::top_down(Align::Center));
        let mut ui = ui.new_child(builder);
        ui.add_space((rect.height() / 2.0 - 60.0).max(0.0));
        ui.label(
            RichText::new(tr("Algo no salió bien", "Something went wrong"))
                .font(theme::bold(theme::TAM_TITULO))
                .color(theme::ERROR),
        );
        ui.label(RichText::new(message).font(theme::body(theme::TAM_TEXTO)).color(theme::TEXTO));
        ui.add_space(8.0);
        if widgets::button(&mut ui, tr("Abrir el registro", "Open the log"), ButtonKind::Primary, true).clicked() {
            open_log();
        }
    }

    /// Paints the last picture of `canvas` at `rect`, and asks the engine for
    /// the next ones at that size. The canvas is one more picture of the window,
    /// under everything else (menus, lists).
    fn paint_canvas(&mut self, ui: &mut Ui, canvas: Canvas, rect: Rect) {
        let Ok(engine) = &self.engine else { return };
        // The engine draws at the pixels of the screen.
        let scale = ui.ctx().pixels_per_point();
        let width = (rect.width() * scale).round().max(2.0) as u32;
        let height = (rect.height() * scale).round().max(2.0) as u32;
        engine.preview_request(canvas, width, height);

        let view = &mut self.views[canvas.index() as usize];
        if let Some((width, height)) = engine.preview_frame(canvas, &mut view.seen, &mut view.pixels) {
            // The canvas is opaque: its alpha is left out.
            for pixel in view.pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            let size = [width as usize, height as usize];
            let image = egui::ColorImage::from_rgba_premultiplied(size, &view.pixels[..size[0] * size[1] * 4]);
            match &mut view.texture {
                Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                None => {
                    let name = format!("lienzo-{}", canvas.index());
                    view.texture = Some(ui.ctx().load_texture(name, image, egui::TextureOptions::LINEAR));
                }
            }
        }
        if let Some(texture) = &view.texture {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
        }
    }
}

/// The frame of the blocks of the window: a raised panel with a border.
fn panel_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::BORDE))
        .corner_radius(theme::RADIO)
        .inner_margin(egui::Margin::symmetric(12, 10))
}

/// The pill with the Twitch account, top right.
fn account_chip(ui: &mut Ui, dot: Color32, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::bold(theme::TAM_TEXTO), theme::TEXTO);
    let label =
        ui.painter().layout_no_wrap("Twitch".to_string(), theme::body(theme::TAM_TEXTO), theme::TEXTO_SECUNDARIO);
    let size = vec2(galley.size().x + label.size().x + 44.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() { theme::PANEL_ELEVADO } else { theme::PANEL };
        ui.painter().rect(rect, 15.0, fill, Stroke::new(1.0, theme::BORDE), StrokeKind::Inside);
        let mut x = rect.left() + 14.0;
        ui.painter().circle_filled(pos2(x, rect.center().y), 4.0, dot);
        x += 10.0;
        let label_width = label.size().x;
        ui.painter().galley(pos2(x, rect.center().y - label.size().y / 2.0), label, theme::TEXTO_SECUNDARIO);
        x += label_width + 8.0;
        ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, theme::TEXTO);
    }
    response
        .on_hover_text(tr("La cuenta de Twitch, en Ajustes", "The Twitch account, in Settings"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A duration as a clock: 1:02:03, or 02:03 under an hour.
fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Opens the folder of `file` with the file selected.
fn show_in_folder(file: &Path) {
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        // Explorer wants the path quoted after the comma, not the whole argument.
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", file.display())).spawn()
    };
    #[cfg(not(windows))]
    let result = std::process::Command::new("xdg-open").arg(file.parent().unwrap_or(file)).spawn();
    if let Err(error) = result {
        log::warning(&format!("No se pudo abrir la carpeta: {error}"));
    }
}

/// Opens a web page in the browser of the system.
pub fn open_page(url: &str) {
    // Only web pages: the address comes from outside (Twitch).
    if !url.starts_with("https://") {
        log::warning("Dirección de página no válida: no se abre");
        return;
    }
    if !system_open(url.as_ref()) {
        log::warning("No se pudo abrir el navegador");
    }
}

/// Opens a file or a page with the program the system uses for it. `false` if it
/// could not.
fn system_open(target: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide = |text: &std::ffi::OsStr| text.encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (operation, address) = (wide("open".as_ref()), wide(target));
        // SAFETY: the texts end in zero and live during the call. Windows opens
        // the address with the default browser (Explorer would take the `?` and
        // `&` of the address for a folder).
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                address.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // Above 32 is success.
        result as usize > 32
    }
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open").arg(target).spawn().is_ok()
}

/// Opens the log with the program the system uses for text files.
fn open_log() {
    let Some(file) = log::path() else { return };
    #[cfg(windows)]
    let result = std::process::Command::new("explorer").arg(&file).spawn();
    #[cfg(not(windows))]
    let result = std::process::Command::new("xdg-open").arg(&file).spawn();
    if let Err(error) = result {
        log::warning(&format!("No se pudo abrir el registro: {error}"));
    }
}

impl Drop for SharkStreamApp {
    fn drop(&mut self) {
        // The scenes go back to the engine before it shuts down.
        if let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) {
            stage.release(engine);
        }
    }
}

impl eframe::App for SharkStreamApp {
    /// What goes on whether the window is on screen or not: minimized, only this
    /// runs, and the recording and the stream must be looked after all the same.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.follow_account();
        self.follow_channel();
        self.follow_recording();
        self.follow_transparent();
        self.follow_photo();
        self.follow_stream();
        self.follow_remote(ctx);
        self.follow_update(ctx);
        self.guard_close(ctx);
        self.update_levels();
        if let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) {
            stage.settle(engine);
        }
        if let Ok(engine) = &self.engine {
            engine.keep_awake(self.busy());
        }
        if instance::show_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if ctx.input(|input| input.viewport().visible()) == Some(false) {
            // Nobody sees the previews: the engine does not draw them meanwhile.
            self.stop_previews();
        }
        // The meters, the clocks and the answers of Twitch move on their own.
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.page == Page::Preview && self.imported.is_none() && self.dialog.is_none() {
            self.shortcuts(&ctx);
        }

        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::FONDO);
        egui::Panel::top("cabecera")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(18, 10)))
            .show_separator_line(true)
            .show(ui, |ui| self.header(ui));
        self.update_notice(ui);
        egui::Panel::bottom("pie")
            .exact_size(62.0)
            .frame(egui::Frame::NONE.fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 8)))
            .show_separator_line(true)
            .show(ui, |ui| self.footer(ui));
        if self.engine.is_ok() && self.page == Page::Preview {
            egui::Panel::left("escenas")
                .exact_size(LEFT_WIDTH)
                .resizable(false)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 18, right: 0, top: 12, bottom: 12 }))
                .show_separator_line(false)
                .show(ui, |ui| self.scenes_column(ui));
            egui::Panel::right("fuente")
                .exact_size(RIGHT_WIDTH)
                .resizable(false)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 18, top: 12, bottom: 12 }))
                .show_separator_line(false)
                .show(ui, |ui| self.details_column(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(GAP as i8, 12)))
            .show(ui, |ui| match self.page {
                Page::Settings => {
                    // The canvases are not shown meanwhile: the engine does not draw them.
                    self.stop_previews();
                    self.settings_page(ui);
                }
                Page::Preview => self.workspace(ui),
            });
        self.show_menu(&ctx);
        self.import_report(&ctx);
        self.collection_dialog(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::FONDO.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_shows_hours_only_when_needed() {
        assert_eq!(clock(Duration::from_secs(0)), "00:00");
        assert_eq!(clock(Duration::from_secs(125)), "02:05");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
    }
}
