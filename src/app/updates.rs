//! The new versions of SharkStream: the notice under the header, and the
//! update itself, which never starts during a recording or a stream.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align, Layout, RichText, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::update::{self, Release, Server};

use super::{open_page, small, SharkStreamApp, WEB};
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The update, once it is asked for.
#[derive(Clone, Default)]
enum Step {
    #[default]
    Idle,
    /// Bytes received and total.
    Downloading(u64, u64),
    /// Downloaded and checked: it is installed as soon as nothing is going on.
    Ready(PathBuf),
    Failed(String),
}

pub struct Updates {
    /// Installed with its installer: a portable copy is updated by hand.
    installed: bool,
    found: Arc<Mutex<Option<Release>>>,
    step: Arc<Mutex<Step>>,
    /// Stops the download: a stream needs the connection.
    stop: Arc<AtomicBool>,
    dismissed: bool,
}

impl Updates {
    /// Looks for a new version in the background.
    pub fn start(ctx: &egui::Context) -> Updates {
        // The installer of the last update is not needed any more.
        let _ = std::fs::remove_dir_all(update::folder());
        let found: Arc<Mutex<Option<Release>>> = Arc::default();
        let (shared, wake) = (found.clone(), ctx.clone());
        std::thread::spawn(move || match update::look_up(&Server::from_env()) {
            Ok(Some(release)) => {
                log::info(&format!("Hay una versión nueva: {}", release.version));
                if let Ok(mut found) = shared.lock() {
                    *found = Some(release);
                }
                wake.request_repaint();
            }
            Ok(None) => log::info("SharkStream está al día"),
            Err(error) => log::info(&format!("No se pudo mirar si hay una versión nueva: {error}")),
        });
        Updates {
            installed: std::env::current_exe().is_ok_and(|executable| update::installed_copy(&executable)),
            found,
            step: Arc::default(),
            stop: Arc::default(),
            dismissed: false,
        }
    }

    fn step(&self) -> Step {
        self.step.lock().map(|step| step.clone()).unwrap_or_default()
    }

    /// The new version to tell about, if any.
    fn news(&self) -> Option<Release> {
        if self.dismissed {
            return None;
        }
        self.found.lock().ok().and_then(|found| found.clone())
    }

    /// Downloads and checks the installer of `release` in the background.
    fn download(&self, ctx: &egui::Context, release: Release) {
        self.stop.store(false, Ordering::Relaxed);
        if let Ok(mut step) = self.step.lock() {
            *step = Step::Downloading(0, 0);
        }
        let (shared, stop, wake) = (self.step.clone(), self.stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let report = |step: Step| {
                if let Ok(mut shared) = shared.lock() {
                    *shared = step;
                }
                wake.request_repaint();
            };
            let result = update::download(&Server::from_env(), &release, &update::folder(), |received, total| {
                report(Step::Downloading(received, total));
                !stop.load(Ordering::Relaxed)
            });
            report(match result {
                Ok(Some(file)) => Step::Ready(file),
                Ok(None) => {
                    log::info("Descarga de la versión nueva detenida: empieza un directo");
                    Step::Idle
                }
                Err(error) => {
                    log::warning(&format!("La versión nueva no se pudo descargar: {error}"));
                    Step::Failed(error)
                }
            });
        });
    }
}

impl SharkStreamApp {
    /// Once the installer is ready and nothing is recorded or streamed,
    /// SharkStream closes; `main` starts the installer when the engine has stopped.
    pub fn follow_update(&mut self, ctx: &egui::Context) {
        match self.updates.step() {
            Step::Downloading(..) if !self.live.is_off() => self.updates.stop.store(true, Ordering::Relaxed),
            Step::Ready(installer) if !self.busy() && self.after_closing.borrow().is_none() => {
                *self.after_closing.borrow_mut() = Some(installer);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// A new version is out: a line under the header, without insisting.
    pub fn update_notice(&mut self, ui: &mut Ui) {
        let Some(release) = self.updates.news() else { return };
        egui::Panel::top("version-nueva")
            .frame(egui::Frame::NONE.fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 8)))
            .show_separator_line(true)
            .show(ui, |ui| {
                widgets::bar(ui, theme::ALTO_BOTON, |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    self.update_line(ui, release);
                });
            });
    }

    fn update_line(&mut self, ui: &mut Ui, release: Release) {
        let step = self.updates.step();
        let title = trf("SharkStream {} ya está disponible", "SharkStream {} is out", &[&release.version]);
        ui.label(RichText::new(title).font(theme::bold(theme::TAM_TEXTO)).color(theme::ACENTO));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let working = matches!(step, Step::Downloading(..) | Step::Ready(_));
            if !self.updates.installed {
                if widgets::button(ui, tr("Descargar", "Download"), ButtonKind::Primary, true).clicked() {
                    open_page(WEB);
                }
            } else if !working {
                let free = !self.busy();
                let response = widgets::button(ui, tr("Actualizar", "Update"), ButtonKind::Primary, free);
                if response.clicked() && free {
                    self.updates.download(ui.ctx(), release.clone());
                }
            }
            if widgets::button(ui, tr("Novedades", "What's new"), ButtonKind::Plain, true).clicked() {
                open_page(&release.page);
            }
            if !working && widgets::text_button(ui, tr("Ahora no", "Not now"), theme::TEXTO_SECUNDARIO).clicked() {
                self.updates.dismissed = true;
            }
            // What is left of the line, next to the title.
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (text, color) = self.update_state(&step);
                ui.add(egui::Label::new(small(text, color)).truncate());
            });
        });
    }

    fn update_state(&self, step: &Step) -> (String, egui::Color32) {
        let text = match step {
            Step::Failed(error) => return (error.clone(), theme::ERROR),
            Step::Downloading(received, total) => {
                let percent = (received * 100).checked_div(*total).unwrap_or(0);
                trf("Descargando… {} %", "Downloading… {} %", &[&percent.to_string()])
            }
            Step::Ready(_) if self.busy() => tr(
                "Lista: se instalará cuando termines de grabar.",
                "Ready: it will install when you finish recording.",
            )
            .into(),
            Step::Ready(_) => tr("Instalando…", "Installing…").into(),
            Step::Idle if !self.updates.installed => {
                tr("Tus ajustes y tus escenas se mantienen.", "Your settings and your scenes stay.").into()
            }
            Step::Idle if self.busy() => {
                tr("Podrás actualizar cuando termines.", "You can update when you finish.").into()
            }
            Step::Idle => tr(
                "Se instala y SharkStream vuelve a abrirse, con tus ajustes y tus escenas.",
                "It installs and SharkStream opens again, with your settings and your scenes.",
            )
            .into(),
        };
        (text, theme::TEXTO_SECUNDARIO)
    }
}
