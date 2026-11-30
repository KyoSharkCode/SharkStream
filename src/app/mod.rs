//! The window of SharkStream.
//!
//! - `mod.rs`: the window, the preview, the sound meters and the recording.
//! - `live.rs`: the stream and the Twitch account.
//! - `scenes_panel.rs`: the scenes and their layers, to the right.
//! - `settings_page.rs`: the settings, shown in the place of the preview.

mod live;
mod scenes_panel;
mod settings_page;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align, Color32, Layout, Rect, RichText, Stroke, StrokeKind, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::scenes::Collection;
use sharkstream::settings::Settings;
use sharkstream::twitch::Twitch;
use sharkstream::{log, paths};

use crate::engine::{Encoder, Engine, EngineError, Sound, FPS, HEIGHT, WIDTH};
#[cfg(windows)]
use crate::preview::{Area, Preview};
use crate::stage::Stage;
use crate::theme;
use crate::widgets::{self, ButtonKind};

use live::{Account, Live};
use scenes_panel::PanelState;
use settings_page::Lists;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn small(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(color)
}

/// The lowest level the meters show, in dB: below it, silence.
const METER_FLOOR_DB: f32 = -60.0;
/// How fast the meters fall, in dB per second.
const METER_FALL_DB: f32 = 20.0;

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

/// What happened last (a recording, a stream), shown under the controls.
enum Notice {
    Saved(PathBuf),
    Info(String),
    Failed(String),
}

/// What fills the middle of the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Preview,
    Settings,
}

pub struct SharkStreamApp {
    // The preview is declared before the engine so it is dropped first.
    #[cfg(windows)]
    preview: Option<Preview>,
    /// The preview could not be created: it is not tried on every frame.
    #[cfg(windows)]
    preview_failed: bool,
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
    recording: Recording,
    live: Live,
    notice: Option<Notice>,
    /// The window was asked to close during a recording or a stream: it closes
    /// once both have ended.
    close_when_done: bool,
    /// The level shown by each meter (0 to 1), which falls slowly.
    levels: [f32; 2],
    last_frame: Instant,
}

impl SharkStreamApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);

        let settings = Settings::load();
        let engine = Engine::start();
        let stage = engine.as_ref().ok().map(|engine| {
            // The first time, one scene with the screen (the monitor chosen before scenes existed).
            let collection = Collection::load().unwrap_or_else(|| Collection::first(&settings.monitor));
            Stage::build(engine, collection)
        });
        let encoder = engine.as_ref().ok().and_then(|engine| {
            engine.start_sound(&settings.desktop_device, &settings.microphone_device);
            let encoder = engine.encoder();
            match encoder {
                Some(encoder) => log::info(&format!("Codificador de video: {}", encoder.name())),
                None => log::error("No hay ningún codificador de video"),
            }
            encoder
        });
        Self {
            #[cfg(windows)]
            preview: None,
            #[cfg(windows)]
            preview_failed: false,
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
            recording: Recording::Off,
            live: Live::Off,
            notice: None,
            close_when_done: false,
            levels: [0.0; 2],
            last_frame: Instant::now(),
        }
    }

    /// Whether recording and streaming can be used.
    fn ready(&self) -> bool {
        self.engine.is_ok() && self.encoder.is_some()
    }

    // ---- Recording ----

    fn start_recording(&mut self) {
        let Ok(engine) = &self.engine else { return };
        self.notice = None;
        match engine.start_recording(&paths::recordings_dir()) {
            Ok(file) => self.recording = Recording::On { file, since: Instant::now() },
            Err(error) => self.notice = Some(Notice::Failed(error.message())),
        }
    }

    fn stop_recording(&mut self) {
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
        self.notice = Some(match engine.recording_end() {
            Ok(()) => {
                log::info(&format!("Grabación guardada: {}", file.display()));
                Notice::Saved(file)
            }
            Err(error) => Notice::Failed(error.message()),
        });
    }

    // ---- Closing ----

    /// Closing the window during a recording or a stream first ends them (and
    /// saves the recording).
    fn guard_close(&mut self, ctx: &egui::Context) {
        let busy = !matches!(self.recording, Recording::Off) || !self.live.is_off();
        if ctx.input(|input| input.viewport().close_requested()) && busy {
            log::info("Cerrar pedido durante una grabación o un directo: primero terminan");
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_when_done = true;
            self.stop_recording();
            self.stop_stream();
        }
        if self.close_when_done && !busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Lets the meters rise at once and fall slowly.
    fn update_levels(&mut self) {
        let elapsed = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        let Ok(engine) = &self.engine else { return };
        let fall = elapsed * METER_FALL_DB / -METER_FLOOR_DB;
        for (shown, sound) in self.levels.iter_mut().zip(Sound::ALL) {
            let peak = engine.peak(sound);
            let level = if peak.is_finite() { (1.0 - peak / METER_FLOOR_DB).clamp(0.0, 1.0) } else { 0.0 };
            *shown = level.max(*shown - fall);
        }
    }

    // ---- Top and bottom bars ----

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("SharkStream").font(theme::bold(22.0)).color(theme::TEXTO));
                ui.label(small(trf("Versión {}", "Version {}", &[VERSION]), theme::TEXTO_SECUNDARIO));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.engine.is_ok() {
                    let (text, color) = match self.page {
                        Page::Preview => (tr("Ajustes", "Settings"), theme::TEXTO),
                        Page::Settings => (tr("Volver a la vista previa", "Back to the preview"), theme::ACENTO),
                    };
                    if widgets::text_button(ui, text, color).clicked() {
                        self.toggle_settings();
                    }
                    ui.add_space(16.0);
                }
                let (text, color) = self.status();
                ui.label(RichText::new(text).font(theme::body(theme::TAM_TEXTO)).color(color));
            });
        });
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

    /// The state of the engine in one line, and its colour.
    fn status(&self) -> (String, Color32) {
        match &self.engine {
            Err(_) => (tr("Motor detenido", "Engine stopped").to_string(), theme::ERROR),
            Ok(_) => {
                let mut text = trf(
                    "Motor en marcha · {} × {} · {} fps",
                    "Engine running · {} × {} · {} fps",
                    &[&WIDTH.to_string(), &HEIGHT.to_string(), &FPS.to_string()],
                );
                if let Some(encoder) = self.encoder {
                    text = format!("{text} · {}", encoder.name());
                }
                (text, theme::ACENTO)
            }
        }
    }

    /// The sound meters and the buttons to record and go live, under the
    /// preview.
    fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (index, sound) in Sound::ALL.into_iter().enumerate() {
                self.sound_strip(ui, sound, self.levels[index]);
                ui.add_space(20.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // From the right: the stream, then the recording.
                self.live_controls(ui);
                ui.add_space(20.0);
                self.record_controls(ui);
            });
        });
        let Some(notice) = &self.notice else { return };
        let mut open = None;
        ui.horizontal(|ui| match notice {
            Notice::Saved(file) => {
                let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(small(trf("Grabación guardada: {}", "Recording saved: {}", &[&name]), theme::TEXTO));
                if widgets::text_button(ui, tr("Mostrar en la carpeta", "Show in folder"), theme::ACENTO).clicked() {
                    open = Some(file.clone());
                }
            }
            Notice::Info(message) => {
                ui.label(small(message, theme::TEXTO));
            }
            Notice::Failed(message) => {
                ui.label(small(message, theme::ERROR));
                if widgets::text_button(ui, tr("Abrir el registro", "Open the log"), theme::TEXTO_SECUNDARIO).clicked()
                {
                    open_log();
                }
            }
        });
        if let Some(file) = open {
            show_in_folder(&file);
        }
    }

    /// The name of a sound, its meter and the button to mute it.
    fn sound_strip(&self, ui: &mut Ui, sound: Sound, level: f32) {
        let Ok(engine) = &self.engine else { return };
        let muted = engine.is_muted(sound);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(small(sound.name(), theme::TEXTO_SECUNDARIO));
            ui.horizontal(|ui| {
                widgets::meter(ui, 150.0, level, muted);
                let (text, color) = if muted {
                    (tr("Activar", "Unmute"), theme::AVISO)
                } else {
                    (tr("Silenciar", "Mute"), theme::TEXTO_SECUNDARIO)
                };
                if widgets::text_button(ui, text, color).clicked() {
                    log::info(&format!("{sound:?}: {}", if muted { "activado" } else { "silenciado" }));
                    engine.set_muted(sound, !muted);
                }
            });
        });
    }

    fn record_controls(&mut self, ui: &mut Ui) {
        let ready = self.ready();
        match &self.recording {
            Recording::Off => {
                let hint = trf(
                    "Graba en MP4 en la carpeta {}",
                    "Records MP4 into the folder {}",
                    &[&paths::recordings_dir().display().to_string()],
                );
                if widgets::button(ui, tr("Grabar", "Record"), ButtonKind::Plain, ready).on_hover_text(hint).clicked() {
                    self.start_recording();
                }
            }
            Recording::On { since, .. } => {
                let elapsed = clock(since.elapsed());
                if widgets::button(ui, tr("Detener grabación", "Stop recording"), ButtonKind::Stop, true).clicked() {
                    self.stop_recording();
                }
                ui.label(RichText::new(format!("● {elapsed}")).font(theme::bold(theme::TAM_TEXTO)).color(theme::ERROR));
            }
            Recording::Saving { .. } => {
                widgets::button(ui, tr("Guardando…", "Saving…"), ButtonKind::Plain, false);
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(small("© 2026 KyoSumiVT", theme::TEXTO_SECUNDARIO));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = tr(
                    "El registro cuenta qué hizo SharkStream. Sirve para reportar un fallo.",
                    "The log tells what SharkStream did. It helps to report a problem.",
                );
                if widgets::text_button(ui, tr("Abrir el registro", "Open the log"), theme::TEXTO_SECUNDARIO)
                    .on_hover_text(hint)
                    .clicked()
                {
                    open_log();
                }
            });
        });
    }

    // ---- The preview ----

    /// The largest rectangle with the shape of the canvas that fits in `space`.
    fn canvas_rect(space: Rect) -> Rect {
        let aspect = WIDTH as f32 / HEIGHT as f32;
        let mut size = vec2(space.width(), space.width() / aspect);
        if size.y > space.height() {
            size = vec2(space.height() * aspect, space.height());
        }
        Rect::from_center_size(space.center(), size)
    }

    fn central(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        if self.page == Page::Settings {
            // The preview would cover the settings: it hides meanwhile.
            self.hide_preview();
            self.settings_page(ui);
            return;
        }

        let space = ui.available_rect_before_wrap();
        let canvas = Self::canvas_rect(space.shrink(1.0));
        ui.painter().rect(canvas.expand(1.0), 0.0, theme::PANEL, Stroke::new(1.0, theme::BORDE), StrokeKind::Outside);

        let problem = self.engine.as_ref().err().map(EngineError::message);
        #[cfg(windows)]
        let problem = problem.or_else(|| {
            self.preview_failed
                .then(|| tr("No se pudo crear la vista previa.", "The preview could not be created.").to_string())
        });

        match problem {
            Some(message) => {
                self.hide_preview();
                Self::problem(ui, canvas, &message);
            }
            None => self.place_preview(ui, canvas, frame),
        }
    }

    fn hide_preview(&mut self) {
        #[cfg(windows)]
        if let Some(preview) = &mut self.preview {
            preview.show(false);
        }
    }

    /// What went wrong, in the place of the preview.
    fn problem(ui: &mut Ui, canvas: Rect, message: &str) {
        let builder = egui::UiBuilder::new().max_rect(canvas.shrink(24.0)).layout(Layout::top_down(Align::Center));
        let mut ui = ui.new_child(builder);
        ui.add_space((canvas.height() / 2.0 - 70.0).max(0.0));
        ui.label(
            RichText::new(tr("Algo no salió bien", "Something went wrong")).font(theme::bold(16.0)).color(theme::ERROR),
        );
        ui.add_space(4.0);
        ui.label(RichText::new(message).font(theme::body(theme::TAM_TEXTO)).color(theme::TEXTO));
        ui.label(small(
            tr("Los detalles están en el registro.", "The details are in the log."),
            theme::TEXTO_SECUNDARIO,
        ));
        ui.add_space(10.0);
        if widgets::button(&mut ui, tr("Abrir el registro", "Open the log"), ButtonKind::Primary, true).clicked() {
            open_log();
        }
    }

    /// Puts the window of the preview over `canvas`.
    #[cfg(windows)]
    fn place_preview(&mut self, ui: &mut Ui, canvas: Rect, frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        // The engine wants physical pixels.
        let scale = ui.ctx().pixels_per_point();
        let left = (canvas.left() * scale).round() as i32;
        let top = (canvas.top() * scale).round() as i32;
        let right = (canvas.right() * scale).round() as i32;
        let bottom = (canvas.bottom() * scale).round() as i32;
        if right - left < 2 || bottom - top < 2 {
            return;
        }
        let area = Area { x: left, y: top, width: (right - left) as u32, height: (bottom - top) as u32 };

        if let Some(preview) = &mut self.preview {
            preview.place(area);
            return;
        }
        if self.preview_failed {
            return;
        }
        let parent = match frame.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as windows_sys::Win32::Foundation::HWND,
            _ => {
                log::error("No se pudo obtener la ventana de la aplicación");
                self.preview_failed = true;
                return;
            }
        };
        // 0xAABBGGRR, the colour behind the canvas.
        let [red, green, blue, _] = theme::PANEL.to_array();
        let background = 0xFF00_0000 | (blue as u32) << 16 | (green as u32) << 8 | red as u32;
        self.preview = Preview::new(parent, area, background);
        self.preview_failed = self.preview.is_none();
    }

    #[cfg(not(windows))]
    fn place_preview(&mut self, _ui: &mut Ui, _canvas: Rect, _frame: &eframe::Frame) {}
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
fn open_page(url: &str) {
    // Only web pages: the address comes from outside (Twitch).
    if !url.starts_with("https://") {
        log::warning("Dirección de página no válida: no se abre");
        return;
    }
    #[cfg(windows)]
    let opened = {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide = |text: &str| text.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (operation, address) = (wide("open"), wide(url));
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
    };
    #[cfg(not(windows))]
    let opened = std::process::Command::new("xdg-open").arg(url).spawn().is_ok();
    if !opened {
        log::warning("No se pudo abrir el navegador");
    }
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
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.follow_account();
        self.follow_recording();
        self.follow_stream();
        self.guard_close(&ctx);
        self.update_levels();
        // The meters, the clocks and the answers of Twitch move on their own.
        ctx.request_repaint_after(Duration::from_millis(33));

        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::FONDO);
        egui::Panel::top("cabecera")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)))
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("pie")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 10 }))
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui));
        if self.engine.is_ok() {
            egui::Panel::bottom("controles")
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 10, bottom: 2 }))
                .show_separator_line(false)
                .show(ui, |ui| self.controls(ui));
        }
        if self.engine.is_ok() && self.page == Page::Preview {
            egui::Panel::right("escenas")
                .exact_size(scenes_panel::WIDTH)
                .resizable(false)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 4, right: 16, top: 0, bottom: 0 }))
                .show_separator_line(false)
                .show(ui, |ui| self.scenes_panel(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 0 }))
            .show(ui, |ui| self.central(ui, frame));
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
