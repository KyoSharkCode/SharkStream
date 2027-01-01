//! Bringing scenes from a file, telling what came and what did not, and saving
//! the scenes into one.

use eframe::egui::{self, RichText, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::import::{self, Imported, Remark};
use sharkstream::log;
use sharkstream::scenes::Collection;

use super::menus::Command;
use super::{small, Notice, SharkStreamApp};
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The width of the dialog.
const WIDTH: f32 = 460.0;

/// What there is to tell after importing.
pub struct Report {
    summary: String,
    left_out: Vec<Remark>,
    to_check: Vec<Remark>,
    /// Nothing shows on the vertical canvas yet.
    only_horizontal: bool,
}

impl Report {
    fn new(imported: &Imported) -> Report {
        let mut layers = imported.scenes.iter().flat_map(|scene| &scene.layers).peekable();
        Report {
            summary: import::summary(imported),
            left_out: imported.left_out.clone(),
            to_check: imported.to_check.clone(),
            only_horizontal: layers.peek().is_some() && layers.all(|layer| !layer.visible_v),
        }
    }
}

impl SharkStreamApp {
    /// The menu to bring scenes, opening at `at`.
    pub(super) fn open_import_menu(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        let commands = vec![
            (tr("A esta colección", "To this collection").to_string(), Command::Import(false), true),
            (tr("A una colección nueva", "To a new collection").to_string(), Command::Import(true), true),
        ];
        let title = tr("Importar escenas de un archivo", "Import scenes from a file");
        self.open_simple_menu(ctx, at, title, commands);
    }

    /// Asks for a file of scenes and adds them to the ones there are or, `apart`, to
    /// a new collection with the name of the file.
    pub(super) fn import_scenes(&mut self, apart: bool) {
        let Some((name, text)) = pick_scenes() else { return };
        let result = text
            .map_err(|error| trf("No se pudo leer el archivo: {}", "The file could not be read: {}", &[&error]))
            .and_then(|text| import::read(&text).map_err(|error| error.message()));
        match result {
            Ok(imported) => self.add_imported(imported, apart.then_some(name.as_str())),
            Err(message) => {
                log::warning("El archivo elegido no dio ninguna escena");
                self.notice = Some(Notice::Failed(message));
            }
        }
    }

    /// Puts on the stage what was read: in a new collection if it is given a name.
    pub(super) fn add_imported(&mut self, imported: Imported, collection: Option<&str>) {
        if self.stage.is_none() || self.engine.is_err() {
            return;
        }
        // The names are of their owner: only how many go to the log.
        log::info(&format!(
            "Escenas importadas: {}, sin poder traer {} fuentes y con {} por revisar",
            imported.scenes.len(),
            imported.left_out.len(),
            imported.to_check.len()
        ));
        self.imported = Some(Report::new(&imported));
        self.notice = None;
        if let Some(name) = collection {
            let name = if name.trim().is_empty() { tr("Escenas importadas", "Imported scenes") } else { name };
            self.add_collection(name, Collection { scenes: imported.scenes, current: 0 });
            return;
        }
        self.panel.select(None);
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        stage.import(engine, imported.scenes);
        stage.save();
    }

    /// Saves every scene into the file chosen.
    pub(super) fn export_scenes(&mut self, links: bool) {
        let Some(stage) = &self.stage else { return };
        let Some(file) = choose_target() else { return };
        self.notice = Some(match std::fs::write(&file, stage.export(links)) {
            Ok(()) => {
                log::info("Escenas exportadas");
                Notice::Saved(file)
            }
            Err(error) => Notice::Failed(trf(
                "No se pudo guardar el archivo: {}",
                "The file could not be saved: {}",
                &[&error.to_string()],
            )),
        });
    }

    /// The dialog with what came and what did not.
    pub(super) fn import_report(&mut self, ctx: &egui::Context) {
        let Some(report) = &self.imported else { return };
        let frame = egui::Frame::NONE
            .fill(theme::PANEL)
            .stroke(egui::Stroke::new(1.0, theme::BORDE))
            .corner_radius(theme::RADIO)
            .inner_margin(22.0);
        let modal = egui::Modal::new(egui::Id::unique("escenas-importadas")).frame(frame).backdrop_color(theme::VELO);
        let shown = modal.show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.label(RichText::new(tr("Escenas importadas", "Scenes imported")).font(theme::bold(theme::TAM_TITULO)));
            ui.add_space(6.0);
            ui.label(&report.summary);
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                remarks(ui, tr("No pudieron venir", "Could not come"), &report.left_out);
                remarks(ui, tr("Dales un vistazo", "Take a look at these"), &report.to_check);
            });
            ui.add_space(10.0);
            if report.only_horizontal {
                ui.label(small(
                    tr(
                        "Están solo en el lienzo horizontal. Para ver una fuente en el vertical, enciende su V en la lista.",
                        "They are only on the horizontal canvas. To see a source on the vertical one, turn on its V in the list.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
                ui.add_space(4.0);
            }
            ui.label(small(
                tr(
                    "Las cámaras, ventanas y juegos que no estén abiertos ahora encontrarán su sitio cuando se vean por primera vez.",
                    "Cameras, windows and games that are not open right now will find their place when they first show.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
            ui.add_space(14.0);
            widgets::button(ui, tr("Entendido", "Got it"), ButtonKind::Primary, true).clicked()
        });
        if shown.inner || shown.should_close() {
            self.imported = None;
        }
    }
}

/// A list of sources and what happened to each one.
fn remarks(ui: &mut Ui, title: &str, remarks: &[Remark]) {
    if remarks.is_empty() {
        return;
    }
    ui.add_space(12.0);
    widgets::section(ui, title);
    ui.add_space(2.0);
    for remark in remarks {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&remark.source).font(theme::bold(theme::TAM_TEXTO)));
            ui.label(RichText::new(remark.what.text()).color(theme::TEXTO_SECUNDARIO));
        });
    }
}

/// Asks for a file of scenes with the dialog of Windows, and reads it. Also gives
/// its name.
#[cfg(windows)]
fn pick_scenes() -> Option<(String, Result<String, String>)> {
    let mut dialog = rfd::FileDialog::new()
        .set_title(tr("Elige el archivo de escenas", "Choose the file of scenes"))
        .add_filter(tr("Escenas", "Scenes"), &["json"]);
    // Where the most common streaming program keeps its scenes, if it is here.
    let folder = std::env::var_os("APPDATA")
        .map(|roaming| std::path::PathBuf::from(roaming).join("obs-studio").join("basic").join("scenes"));
    if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
        dialog = dialog.set_directory(folder);
    }
    let file = dialog.pick_file()?;
    let name = file.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    Some((name, std::fs::read_to_string(file).map_err(|error| error.to_string())))
}

#[cfg(not(windows))]
fn pick_scenes() -> Option<(String, Result<String, String>)> {
    None
}

/// Asks where to save the scenes with the dialog of Windows.
#[cfg(windows)]
fn choose_target() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title(tr("Guardar las escenas", "Save the scenes"))
        .add_filter(tr("Escenas", "Scenes"), &["json"])
        .set_file_name(tr("Escenas de SharkStream.json", "SharkStream scenes.json"))
        .save_file()
}

#[cfg(not(windows))]
fn choose_target() -> Option<std::path::PathBuf> {
    None
}
