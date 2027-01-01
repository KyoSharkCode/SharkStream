//! The collections of scenes: choosing one, making, renaming, copying and taking
//! them out, and copying a scene from one to another.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::scenes::Collection;

use super::menus::Command;
use super::{small, Notice, SharkStreamApp};
use crate::stage::Stage;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The width of the dialogs.
const WIDTH: f32 = 380.0;

/// Something asked about a collection, while its dialog is open.
pub(super) enum Dialog {
    /// The name of a new one, empty or with the scenes of the current one.
    New {
        name: String,
        copy: bool,
    },
    Rename {
        name: String,
    },
    Remove,
}

/// What the selector asks for.
pub(super) enum Request {
    Show(String),
    Menu(egui::Pos2),
}

/// The name of the collection in use and the menu with what can be done.
pub(super) fn selector(
    ui: &mut Ui,
    shelf: &sharkstream::collections::Shelf,
    current: &str,
    busy: bool,
    request: &mut Option<Request>,
) {
    widgets::bar(ui, theme::ALTO_BOTON, |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let hint = tr("Opciones de la colección", "Options of the collection");
            let more = widgets::icon_button(ui, "puntos", hint, true);
            if more.clicked() {
                *request = Some(Request::Menu(more.rect.left_bottom()));
            }
            let name = shelf.get(current).map(|entry| entry.name.as_str()).unwrap_or_default();
            let hint = if busy {
                tr("No durante una grabación o un directo.", "Not during a recording or a stream.")
            } else {
                tr("La colección de escenas", "The collection of scenes")
            };
            ui.add_enabled_ui(!busy, |ui| {
                let mut chosen = current.to_string();
                let list = egui::ComboBox::from_id_salt("coleccion")
                    .width(ui.available_width())
                    .selected_text(RichText::new(name).font(theme::bold(theme::TAM_TEXTO)))
                    .truncate()
                    .show_ui(ui, |ui| {
                        for entry in shelf.entries() {
                            ui.selectable_value(&mut chosen, entry.file.clone(), &entry.name);
                        }
                    });
                list.response.on_hover_text(hint).on_disabled_hover_text(hint);
                if chosen != current {
                    *request = Some(Request::Show(chosen));
                }
            });
        });
    });
}

impl SharkStreamApp {
    pub(super) fn collection_request(&mut self, ctx: &egui::Context, request: Request) {
        match request {
            Request::Show(file) => self.show_collection(&file),
            Request::Menu(at) => self.open_collection_menu(ctx, at),
        }
    }

    /// Puts another collection on the stage. The one there was is saved.
    pub(super) fn show_collection(&mut self, file: &str) {
        if self.busy() || file == self.collection {
            return;
        }
        let file = self.shelf.or_first(file);
        let path = self.shelf.path(&file);
        let collection = Collection::load(&path).unwrap_or_else(|| Collection::first(&self.settings.monitor));
        let Ok(engine) = &self.engine else { return };
        if let Some(stage) = &mut self.stage {
            stage.release(engine);
        }
        let stage = Stage::build(engine, collection, Some(path));
        // The names are of their owner: only how many scenes go to the log.
        log::info(&format!("Colección {file}: {} escenas", stage.scenes().len()));
        self.scene_shown = stage.current();
        self.scene_change = None;
        self.stage = Some(stage);
        // What was in hand belonged to the scenes before.
        self.panel = Default::default();
        self.drag = None;
        self.menu = None;
        self.transparent.forget_photo();
        self.remote.forget_hidden();
        self.collection = file.clone();
        self.settings.set_collection(&file);
        self.settings.save();
    }

    /// Makes a collection with `scenes` and shows it.
    pub(super) fn add_collection(&mut self, name: &str, scenes: Collection) {
        let file = self.shelf.add(name);
        scenes.save(&self.shelf.path(&file));
        self.show_collection(&file);
    }

    fn open_collection_menu(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        let name = self.shelf.get(&self.collection).map(|entry| entry.name.clone()).unwrap_or_default();
        let free = !self.busy();
        let several = self.shelf.entries().len() > 1;
        let commands = [
            (tr("Nueva colección…", "New collection…"), Command::NewCollection(false), free),
            (tr("Duplicar…", "Duplicate…"), Command::NewCollection(true), free),
            (tr("Cambiar nombre…", "Rename…"), Command::RenameCollection, true),
            (tr("Eliminar…", "Delete…"), Command::RemoveCollection, free && several),
        ];
        let commands = commands.map(|(label, command, enabled)| (label.to_string(), command, enabled)).into();
        self.open_simple_menu(ctx, at, &name, commands);
    }

    /// The collections the current scene can be copied to.
    pub(super) fn open_copy_menu(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        let entries = self.shelf.entries().iter().enumerate();
        let commands = entries
            .filter(|(_, entry)| entry.file != self.collection)
            .map(|(place, entry)| (entry.name.clone(), Command::CopyScene(place), true))
            .collect();
        self.open_simple_menu(ctx, at, tr("Copiar esta escena a", "Copy this scene to"), commands);
    }

    /// Copies the current scene, with its sources, to the collection in `place`.
    pub(super) fn copy_scene(&mut self, place: usize) {
        let (Some(stage), Some(entry)) = (&self.stage, self.shelf.entries().get(place)) else { return };
        let path = self.shelf.path(&entry.file);
        let scene = stage.scene().clone();
        let text = trf("«{}» ya está también en «{}».", "“{}” is now in “{}” too.", &[&scene.name, &entry.name]);
        // One that has never been used only has the scene it would begin with.
        let mut collection = Collection::load(&path).unwrap_or(Collection { scenes: Vec::new(), current: 0 });
        collection.take(scene);
        collection.save(&path);
        log::info(&format!("Escena copiada a {}", entry.file));
        self.notice = Some(Notice::Info(text));
    }

    pub(super) fn ask_about_collection(&mut self, command: Command) {
        let name = self.shelf.get(&self.collection).map(|entry| entry.name.clone()).unwrap_or_default();
        self.dialog = match command {
            Command::NewCollection(copy) => Some(Dialog::New { name: if copy { name } else { String::new() }, copy }),
            Command::RenameCollection => Some(Dialog::Rename { name }),
            Command::RemoveCollection => Some(Dialog::Remove),
            _ => None,
        };
    }

    pub(super) fn collection_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let current = self.shelf.get(&self.collection).map(|entry| entry.name.clone()).unwrap_or_default();
        let frame = egui::Frame::NONE
            .fill(theme::PANEL)
            .stroke(egui::Stroke::new(1.0, theme::BORDE))
            .corner_radius(theme::RADIO)
            .inner_margin(22.0);
        let modal = egui::Modal::new(egui::Id::unique("dialogo-coleccion")).frame(frame).backdrop_color(theme::VELO);
        let shown = modal.show(ctx, |ui| {
            ui.set_width(WIDTH);
            let (title, accept) = match &dialog {
                Dialog::New { copy: false, .. } => (tr("Nueva colección", "New collection"), tr("Crear", "Create")),
                Dialog::New { copy: true, .. } => {
                    (tr("Duplicar la colección", "Duplicate the collection"), tr("Duplicar", "Duplicate"))
                }
                Dialog::Rename { .. } => (tr("Cambiar nombre", "Rename"), tr("Guardar", "Save")),
                Dialog::Remove => (tr("Eliminar la colección", "Delete the collection"), tr("Eliminar", "Delete")),
            };
            ui.label(RichText::new(title).font(theme::bold(theme::TAM_TITULO)));
            ui.add_space(8.0);
            let mut entered = false;
            let ready = match &mut dialog {
                Dialog::New { name, copy } => {
                    entered = name_box(ui, name);
                    ui.add_space(4.0);
                    let note = if *copy {
                        tr("Con una copia de todas estas escenas.", "With a copy of all these scenes.")
                    } else {
                        tr(
                            "Empieza con una escena. Las de otra colección se copian con «Copiar a…».",
                            "It starts with one scene. Those of another collection are copied with “Copy to…”.",
                        )
                    };
                    ui.label(small(note, theme::TEXTO_SECUNDARIO));
                    !name.trim().is_empty()
                }
                Dialog::Rename { name } => {
                    entered = name_box(ui, name);
                    !name.trim().is_empty()
                }
                Dialog::Remove => {
                    ui.label(trf(
                        "«{}» y todas sus escenas dejarán de estar en SharkStream.",
                        "“{}” and all its scenes will no longer be in SharkStream.",
                        &[&current],
                    ));
                    true
                }
            };
            ui.add_space(16.0);
            let kind = if matches!(dialog, Dialog::Remove) { ButtonKind::Stop } else { ButtonKind::Primary };
            let mut answer = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if widgets::button(ui, accept, kind, ready).clicked() || (entered && ready) {
                    answer = Some(true);
                }
                if widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked() {
                    answer = Some(false);
                }
            });
            answer
        });
        match shown.inner {
            Some(true) => self.accept(dialog),
            Some(false) => {}
            None if shown.should_close() => {}
            None => self.dialog = Some(dialog),
        }
    }

    fn accept(&mut self, dialog: Dialog) {
        match dialog {
            // A recording may have started from the Stream Deck meanwhile.
            Dialog::New { .. } | Dialog::Remove if self.busy() => {}
            Dialog::New { name, copy } => {
                let scenes = match &self.stage {
                    Some(stage) if copy => stage.collection().clone(),
                    _ => Collection::first(&self.settings.monitor),
                };
                self.add_collection(&name, scenes);
            }
            Dialog::Rename { name } => self.shelf.rename(&self.collection, &name),
            Dialog::Remove => self.remove_collection(),
        }
    }

    fn remove_collection(&mut self) {
        let gone = self.collection.clone();
        let Some(next) = self.shelf.entries().iter().find(|entry| entry.file != gone).map(|entry| entry.file.clone())
        else {
            return;
        };
        self.show_collection(&next);
        if self.collection == gone {
            return;
        }
        if let Err(error) = self.shelf.remove(&gone) {
            log::error(&format!("No se pudo quitar la colección: {error}"));
            self.notice = Some(Notice::Failed(
                tr("No se pudo eliminar la colección.", "The collection could not be deleted.").to_string(),
            ));
        }
    }
}

/// The box for a name, with the keyboard. Returns whether Enter was pressed.
fn name_box(ui: &mut Ui, name: &mut String) -> bool {
    widgets::caption(ui, tr("Nombre", "Name"));
    let response = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).char_limit(60));
    let entered = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    if !response.has_focus() && !entered {
        response.request_focus();
    }
    entered
}
