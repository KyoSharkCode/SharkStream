//! The window of SharkStream.

use eframe::egui::{self, vec2, Align, Color32, Layout, Rect, RichText, Stroke, StrokeKind, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::log;

use crate::engine::{Engine, EngineError, ScreenError, FPS, HEIGHT, WIDTH};
#[cfg(windows)]
use crate::preview::{Area, Preview};
use crate::theme;
use crate::widgets::{self, ButtonKind};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn small(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(color)
}

pub struct SharkStreamApp {
    // The preview is declared before the engine so it is dropped first.
    #[cfg(windows)]
    preview: Option<Preview>,
    /// The preview could not be created: it is not tried on every frame.
    #[cfg(windows)]
    preview_failed: bool,
    engine: Result<Engine, EngineError>,
    screen: Result<(), ScreenError>,
}

impl SharkStreamApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);

        let engine = Engine::start();
        let screen = match &engine {
            Ok(engine) => engine.show_screen(),
            Err(_) => Ok(()),
        };
        if let Err(error) = screen {
            log::error(&format!("No se pudo mostrar la pantalla: {error:?}"));
        }
        Self {
            #[cfg(windows)]
            preview: None,
            #[cfg(windows)]
            preview_failed: false,
            engine,
            screen,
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
                let (text, color) = self.status();
                ui.label(RichText::new(text).font(theme::body(theme::TAM_TEXTO)).color(color));
            });
        });
    }

    /// The state of the engine in one line, and its colour.
    fn status(&self) -> (String, Color32) {
        match (&self.engine, self.screen) {
            (Err(_), _) => (tr("Motor detenido", "Engine stopped").to_string(), theme::ERROR),
            (Ok(_), Err(_)) => (tr("Motor en marcha · sin pantalla", "Engine running · no screen").to_string(), theme::AVISO),
            (Ok(_), Ok(())) => {
                let text = trf(
                    "Motor en marcha · {} × {} · {} fps",
                    "Engine running · {} × {} · {} fps",
                    &[&WIDTH.to_string(), &HEIGHT.to_string(), &FPS.to_string()],
                );
                (text, theme::ACENTO)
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
        let space = ui.available_rect_before_wrap();
        let canvas = Self::canvas_rect(space.shrink(1.0));
        ui.painter().rect(canvas.expand(1.0), 0.0, theme::PANEL, Stroke::new(1.0, theme::BORDE), StrokeKind::Outside);

        let problem = match (&self.engine, self.screen) {
            (Err(error), _) => Some(error.message()),
            (Ok(_), Err(error)) => Some(error.message().to_string()),
            (Ok(_), Ok(())) => None,
        };
        #[cfg(windows)]
        let problem = problem.or_else(|| {
            self.preview_failed.then(|| {
                tr("No se pudo crear la vista previa.", "The preview could not be created.").to_string()
            })
        });

        match problem {
            Some(message) => {
                #[cfg(windows)]
                if let Some(preview) = &mut self.preview {
                    preview.show(false);
                }
                Self::problem(ui, canvas, &message);
            }
            None => self.place_preview(ui, canvas, frame),
        }
    }

    /// What went wrong, in the place of the preview.
    fn problem(ui: &mut Ui, canvas: Rect, message: &str) {
        let builder = egui::UiBuilder::new().max_rect(canvas.shrink(24.0)).layout(Layout::top_down(Align::Center));
        let mut ui = ui.new_child(builder);
        ui.add_space((canvas.height() / 2.0 - 70.0).max(0.0));
        ui.label(RichText::new(tr("Algo no salió bien", "Something went wrong")).font(theme::bold(16.0)).color(theme::ERROR));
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

impl eframe::App for SharkStreamApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::FONDO);
        egui::Panel::top("cabecera")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)))
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("pie")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 10 }))
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 0 }))
            .show(ui, |ui| self.central(ui, frame));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::FONDO.to_normalized_gamma_f32()
    }
}
