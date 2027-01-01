//! The scenes and their sources (the column on the left) and the chosen
//! source (the column on the right).
//!
//! One list of scenes and one of sources: each source says on which canvas it
//! shows (H and V), and has its own place on each one.

use std::collections::HashMap;

use eframe::egui::{self, Align, Layout, Ui};
use serde_json::Value;

use sharkstream::i18n::{tr, trf};
use sharkstream::scenes::{Canvas, Crop, Effects, Kind, Layer, Placement, Transform};

use super::group_panel::{self, GroupAction};
use super::web_panel::{self, WebDraft};
use super::{canvas_edit, collections, panel_frame, small, transparent, Notice, SharkStreamApp};
use crate::engine::{Choice, Engine};
use crate::icons;
use crate::stage::Stage;
use crate::theme;
use crate::widgets;

/// What the panels remember between frames.
pub struct PanelState {
    /// The chosen source of the current scene.
    pub(super) selected: Option<usize>,
    /// The chosen group: never at the same time as a source.
    pub(super) group: Option<u32>,
    /// A scene being renamed.
    renaming_scene: Option<SceneName>,
    /// The name of the source being written, as it is in its box: with the space
    /// at the end or the empty text there may be halfway, which are not names.
    source_name: Option<(usize, String)>,
    /// The same for the name of the group.
    pub(super) group_name: Option<(usize, String)>,
    /// The canvas whose placement the right column shows.
    pub(super) placing: Canvas,
    /// The options of the settings of the chosen source, read when it is
    /// chosen (reading them is slow: windows, cameras…).
    options: HashMap<&'static str, Vec<Choice>>,
    /// A floating menu asked for in the lists, and where.
    menu_request: Option<(MenuRequest, egui::Pos2)>,
    /// The page of the chosen web source on each canvas, as it is being written:
    /// given to the engine when the text is done (each change reloads the page).
    pub(super) web: [Option<WebDraft>; 2],
    /// The links being written to add to the chosen source or group.
    pub(super) links: String,
}

#[derive(Clone, Copy)]
enum MenuRequest {
    AddSource,
    Source(usize),
    Group(u32),
    Export,
    Import,
    CopyScene,
}

/// The new name of a scene, while it is written.
struct SceneName {
    index: usize,
    text: String,
    /// The box has taken the keyboard: from then on, losing it ends the renaming.
    started: bool,
}

impl SceneName {
    fn new(index: usize, name: &str) -> SceneName {
        SceneName { index, text: name.to_string(), started: false }
    }
}

impl Default for PanelState {
    fn default() -> Self {
        PanelState {
            selected: None,
            group: None,
            renaming_scene: None,
            source_name: None,
            group_name: None,
            placing: Canvas::Horizontal,
            options: HashMap::new(),
            menu_request: None,
            web: [None, None],
            links: String::new(),
        }
    }
}

impl PanelState {
    pub(super) fn select(&mut self, layer: Option<usize>) {
        if self.selected != layer || self.group.is_some() {
            self.group = None;
            self.selected = layer;
            self.options.clear();
            self.web = [None, None];
            self.source_name = None;
            self.links.clear();
        }
    }

    pub(super) fn select_group(&mut self, group: Option<u32>) {
        if self.group != group {
            self.select(None);
            self.group = group;
            self.group_name = None;
        }
    }

    pub(super) fn open_group_menu(&mut self, id: u32, at: egui::Pos2) {
        self.menu_request = Some((MenuRequest::Group(id), at));
    }
}

/// A change asked for in the panels, applied after drawing them.
pub(super) enum Action {
    SelectScene(usize),
    AddScene,
    RemoveScene(usize),
    RenameScene(usize, String),
    RemoveLayer(usize),
    MoveLayer(usize, bool),
    Visible(usize, Canvas, bool),
    Lock(usize, bool),
    RenameLayer(usize, String),
    Place(usize, Canvas, Placement),
    Crop(usize, Canvas, Crop),
    /// A setting of the source that a canvas shows (the same one for both, but
    /// for the web sources with a page for each).
    Text(usize, Canvas, &'static str, String),
    Flag(usize, Canvas, &'static str, bool),
    Number(usize, Canvas, &'static str, i64),
    Press(usize, Canvas, &'static str),
    /// The link for the vertical canvas; empty, the same as the horizontal one.
    VerticalLink(usize, String),
    /// More links for a source: from then on it is a group.
    MoreLinks(usize, String),
    LeaveGroup(usize),
    Group(u32, GroupAction),
    ChooseImage(usize),
    Separate(usize),
    Effects(usize, Effects),
    RefreshOptions,
}

impl SharkStreamApp {
    /// The column on the left: scenes and sources.
    pub(super) fn scenes_column(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        let state = &mut self.panel;
        let mut actions = Vec::new();
        let mut collection = None;
        let shelf = &self.shelf;
        let choose = |ui: &mut Ui| collections::selector(ui, shelf, &self.collection, busy, &mut collection);

        scenes_list(ui, stage, state, busy, shelf.entries().len() > 1, choose, &mut actions);
        ui.add_space(super::GAP);
        sources_list(ui, stage, state, &mut actions);

        let pointer_down = ui.ctx().input(|input| input.pointer.any_down());
        if let Err(message) = apply_all(engine, stage, state, actions, pointer_down) {
            self.notice = Some(Notice::Failed(message));
        }
        match self.panel.menu_request.take() {
            Some((MenuRequest::AddSource, at)) => self.open_add_menu(ui.ctx(), at),
            Some((MenuRequest::Source(index), at)) => {
                let target = super::menus::Target { index, canvas: self.panel.placing };
                self.open_source_menu(ui.ctx(), at, target);
            }
            Some((MenuRequest::Group(id), at)) => self.open_group_menu(ui.ctx(), at, id, self.panel.placing),
            Some((MenuRequest::Export, at)) => self.open_export_menu(ui.ctx(), at),
            Some((MenuRequest::Import, at)) => self.open_import_menu(ui.ctx(), at),
            Some((MenuRequest::CopyScene, at)) => self.open_copy_menu(ui.ctx(), at),
            None => {}
        }
        if let Some(request) = collection {
            self.collection_request(ui.ctx(), request);
        }
    }

    /// The column on the right: the stream information and the chosen source.
    pub(super) fn details_column(&mut self, ui: &mut Ui) {
        if self.in_studio() {
            self.recording_information(ui);
        } else {
            self.stream_information(ui);
        }
        ui.add_space(super::GAP);

        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        let state = &mut self.panel;
        let mut actions = Vec::new();
        let mut request = transparent::Request::default();
        let mut recorder = transparent::Section {
            state: &self.transparent,
            resolution: self.settings.recording_resolution(),
            half: self.settings.transparent_half,
            studio: self.settings.studio().is_some(),
            together: self.together,
            request: &mut request,
        };
        panel_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(ui.available_height());
            match state.selected.filter(|&index| index < stage.layers().len()) {
                Some(index) => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        // Room for the scroll bar.
                        ui.set_max_width(ui.available_width() - 10.0);
                        source_details(ui, engine, stage, state, &mut recorder, index, &mut actions);
                    });
                }
                None if state.group.is_some_and(|id| stage.scene().group(id).is_some()) => {
                    let id = state.group.unwrap_or(0);
                    egui::ScrollArea::vertical().id_salt("grupo").auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_max_width(ui.available_width() - 10.0);
                        group_panel::details(ui, stage, state, id, &mut actions);
                    });
                }
                None => {
                    widgets::section(ui, tr("Fuente", "Source"));
                    ui.add_space(4.0);
                    ui.label(small(
                        tr(
                            "Elige una fuente de la lista para ajustarla.",
                            "Choose a source from the list to set it up.",
                        ),
                        theme::TEXTO_SECUNDARIO,
                    ));
                }
            }
        });
        let pointer_down = ui.ctx().input(|input| input.pointer.any_down());
        if let Err(message) = apply_all(engine, stage, state, actions, pointer_down) {
            self.notice = Some(Notice::Failed(message));
        }
        self.transparent_request(request);
    }
}

fn apply_all(
    engine: &Engine,
    stage: &mut Stage,
    state: &mut PanelState,
    actions: Vec<Action>,
    pointer_down: bool,
) -> Result<(), String> {
    let mut result = Ok(());
    for action in actions {
        if let Err(message) = apply(engine, stage, state, action) {
            result = Err(message);
        }
    }
    // Saved once the mouse lets go (not on every step of a value being dragged).
    if !pointer_down {
        stage.save();
    }
    result
}

pub(super) fn heading(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui)) {
    widgets::bar(ui, 28.0, |ui| {
        widgets::section(ui, text);
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

/// The scenes of the collection, which `choose` lets change. With `several`
/// collections, a scene can be copied to another.
fn scenes_list(
    ui: &mut Ui,
    stage: &Stage,
    state: &mut PanelState,
    busy: bool,
    several: bool,
    choose: impl FnOnce(&mut Ui),
    actions: &mut Vec<Action>,
) {
    panel_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        choose(ui);
        ui.add_space(4.0);
        heading(ui, tr("Escenas", "Scenes"), |ui| {
            if widgets::icon_button(ui, "mas", tr("Añadir una escena", "Add a scene"), true).clicked() {
                actions.push(Action::AddScene);
            }
        });
        ui.add_space(2.0);
        // With many scenes, the list scrolls and leaves room for the sources.
        let tallest = (ui.available_height() * 0.4).max(120.0);
        egui::ScrollArea::vertical().id_salt("escenas").max_height(tallest).auto_shrink([false, true]).show(ui, |ui| {
            for (index, scene) in stage.scenes().iter().enumerate() {
                let current = index == stage.current();
                if let Some(renaming) = state.renaming_scene.as_mut().filter(|renaming| renaming.index == index) {
                    match scene_name_box(ui, renaming) {
                        Renaming::Writing => {}
                        Renaming::Done => actions.push(Action::RenameScene(index, renaming.text.clone())),
                        Renaming::Cancelled => state.renaming_scene = None,
                    }
                    continue;
                }
                let response = row_button(ui, current, None, &scene.name, theme::TEXTO);
                if response.clicked() {
                    actions.push(Action::SelectScene(index));
                }
                if response.double_clicked() {
                    state.renaming_scene = Some(SceneName::new(index, &scene.name));
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if widgets::text_button(ui, tr("Cambiar nombre", "Rename"), theme::TEXTO_SECUNDARIO).clicked() {
                state.renaming_scene = Some(SceneName::new(stage.current(), &stage.scenes()[stage.current()].name));
            }
            if stage.scenes().len() > 1
                && widgets::text_button(ui, tr("Eliminar", "Delete"), theme::TEXTO_SECUNDARIO)
                    .on_hover_text(tr("Elimina la escena actual", "Deletes the current scene"))
                    .clicked()
            {
                actions.push(Action::RemoveScene(stage.current()));
            }
            if several {
                let copy = widgets::text_button(ui, tr("Copiar a…", "Copy to…"), theme::TEXTO_SECUNDARIO)
                    .on_hover_text(tr("Copia la escena actual a otra colección", "Copies the current scene to another collection"));
                if copy.clicked() {
                    state.menu_request = Some((MenuRequest::CopyScene, copy.rect.left_bottom()));
                }
            }
        });
        ui.horizontal(|ui| {
            let hint = if busy {
                tr("No durante una grabación o un directo.", "Not during a recording or a stream.")
            } else {
                tr(
                    "Trae escenas de un archivo: las que exportaste, o las de otro programa de streaming. Se añaden a las que ya tienes.",
                    "Brings scenes from a file: the ones you exported, or those of another streaming program. They are added to the ones you have.",
                )
            };
            ui.add_enabled_ui(!busy, |ui| {
                let import = widgets::text_button(ui, tr("Importar escenas", "Import scenes"), theme::TEXTO_SECUNDARIO);
                let below = import.rect.left_bottom();
                if import.on_hover_text(hint).on_disabled_hover_text(hint).clicked() {
                    state.menu_request = Some((MenuRequest::Import, below));
                }
            });
            let export = widgets::text_button(ui, tr("Exportar", "Export"), theme::TEXTO_SECUNDARIO)
                .on_hover_text(tr("Guarda todas tus escenas en un archivo.", "Saves all your scenes into a file."));
            if export.clicked() {
                state.menu_request = Some((MenuRequest::Export, export.rect.left_bottom()));
            }
        });
    });
}

/// How the renaming of a scene goes.
#[derive(Debug, PartialEq, Eq)]
enum Renaming {
    Writing,
    Done,
    Cancelled,
}

/// The box for the new name of a scene. Enter or clicking elsewhere ends it;
/// Escape leaves the name as it was.
fn scene_name_box(ui: &mut Ui, renaming: &mut SceneName) -> Renaming {
    let response = ui.add(
        egui::TextEdit::singleline(&mut renaming.text).align(egui::Align2::LEFT_CENTER).desired_width(f32::INFINITY),
    );
    if !renaming.started {
        response.request_focus();
        renaming.started = true;
        Renaming::Writing
    } else if response.has_focus() {
        Renaming::Writing
    } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        Renaming::Cancelled
    } else {
        Renaming::Done
    }
}

/// The box for the name of a source. Returns the name when it changes; the text
/// stays in `draft` as it is written until the box loses the keyboard.
pub(super) fn source_name_box(
    ui: &mut Ui,
    draft: &mut Option<(usize, String)>,
    index: usize,
    name: &str,
) -> Option<String> {
    let mut text = match draft.take() {
        Some((of, text)) if of == index => text,
        _ => name.to_string(),
    };
    let response =
        ui.add(egui::TextEdit::singleline(&mut text).align(egui::Align2::LEFT_CENTER).desired_width(f32::INFINITY));
    let changed = response.changed().then(|| text.clone());
    if response.has_focus() {
        *draft = Some((index, text));
    }
    changed
}

/// A row of a list: the whole width, highlighted when chosen.
pub(super) fn row_button(
    ui: &mut Ui,
    chosen: bool,
    icon: Option<&str>,
    text: &str,
    color: egui::Color32,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if chosen {
            ui.painter().rect(
                rect,
                theme::RADIO_LISTA,
                theme::PANEL_ELEVADO,
                egui::Stroke::new(1.0, theme::ACENTO),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(rect, theme::RADIO_LISTA, theme::PANEL_ELEVADO);
        }
        let font = if chosen { theme::bold(theme::TAM_TEXTO) } else { theme::body(theme::TAM_TEXTO) };
        let mut text_left = 10.0;
        if let Some(icon) = icon {
            let centre = rect.left_center() + egui::vec2(18.0, 0.0);
            icons::paint(ui.painter(), egui::Rect::from_center_size(centre, egui::vec2(16.0, 16.0)), icon, color);
            text_left = 32.0;
        }
        let text_rect =
            egui::Rect::from_min_max(rect.min + egui::vec2(text_left, 0.0), rect.max - egui::vec2(6.0, 0.0));
        // A long name ends in «…».
        let truncate = Some(egui::TextWrapMode::Truncate);
        let galley = egui::WidgetText::from(text).into_galley(ui, truncate, text_rect.width(), font);
        let origin = egui::pos2(text_rect.left(), text_rect.center().y - galley.size().y / 2.0);
        ui.painter().galley_with_override_text_color(origin, galley, color);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn sources_list(ui: &mut Ui, stage: &Stage, state: &mut PanelState, actions: &mut Vec<Action>) {
    panel_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(ui.available_height());
        let count = stage.layers().len();
        let selected = state.selected.filter(|&index| index < count);
        let group = state.group.filter(|&id| stage.scene().group(id).is_some());
        heading(ui, tr("Fuentes", "Sources"), |ui| {
            // Right to left: add, then the tools for the chosen source.
            let add = widgets::icon_button(ui, "mas", tr("Añadir una fuente", "Add a source"), true);
            if add.clicked() {
                state.menu_request = Some((MenuRequest::AddSource, add.rect.left_bottom()));
            }
            let act = |on_layer: fn(usize) -> Action, on_group: GroupAction| match group {
                Some(id) => Some(Action::Group(id, on_group)),
                None => selected.map(on_layer),
            };
            let can_move = |up| match (group, selected) {
                (Some(id), _) => stage.scene().group_step(id, up).is_some(),
                (None, Some(index)) => stage.scene().layer_step(index, up).is_some(),
                (None, None) => false,
            };
            let has = selected.is_some() || group.is_some();
            let remove = tr("Quitar la fuente elegida (Supr)", "Remove the chosen source (Del)");
            if widgets::icon_button(ui, "quitar", remove, has).clicked() {
                actions.extend(act(Action::RemoveLayer, GroupAction::Remove));
            }
            if widgets::icon_button(ui, "desplegar", tr("Más atrás", "Further back"), can_move(false)).clicked() {
                actions.extend(act(|index| Action::MoveLayer(index, false), GroupAction::Move(false)));
            }
            if widgets::icon_button(ui, "subir", tr("Más adelante", "Further front"), can_move(true)).clicked() {
                actions.extend(act(|index| Action::MoveLayer(index, true), GroupAction::Move(true)));
            }
        });
        ui.label(small(
            tr(
                "H y V: en qué lienzo se ve. La de arriba va delante.",
                "H and V: which canvas shows it. The top one is in front.",
            ),
            theme::TEXTO_SECUNDARIO,
        ));
        ui.add_space(4.0);
        if stage.layers().is_empty() {
            ui.label(small(
                tr("Esta escena está vacía. Añade una fuente con +.", "This scene is empty. Add a source with +."),
                theme::TEXTO_SECUNDARIO,
            ));
        }
        // Every row as wide as the list, measured once.
        let width = ui.available_width();
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            for (index, layer) in stage.layers().iter().enumerate() {
                let group = stage.scene().group_of(index);
                if let Some(group) = group.filter(|group| stage.scene().members(group.id).start == index) {
                    group_panel::row(ui, width, state, group, actions);
                }
                if group.is_none_or(|group| group.open) {
                    source_row(ui, width, stage, state, index, layer, actions);
                }
            }
        });
    });
}

/// The places in a row of the list: the name, the padlock, H and V.
pub(super) struct Row {
    pub name: egui::Rect,
    lock: egui::Rect,
    chips: [egui::Rect; 2],
}

impl Row {
    /// A new row, starting `indent` further in.
    pub(super) fn new(ui: &mut Ui, width: f32, indent: f32) -> Row {
        let (row, _) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::hover());
        // From the right: V, H and the padlock.
        let chip = egui::vec2(24.0, 20.0);
        let v = egui::Rect::from_center_size(egui::pos2(row.right() - chip.x / 2.0, row.center().y), chip);
        let h = v.translate(egui::vec2(-(chip.x + 4.0), 0.0));
        let lock_centre = egui::pos2(h.left() - 4.0 - 14.0, row.center().y);
        let lock = egui::Rect::from_center_size(lock_centre, egui::vec2(28.0, 28.0));
        let start = row.min + egui::vec2(indent, 0.0);
        let name = egui::Rect::from_min_max(start, egui::pos2(lock.left() - 4.0, row.max.y));
        Row { name, lock, chips: [h, v] }
    }

    /// The padlock. Returns whether it was clicked.
    pub(super) fn padlock(&self, ui: &mut Ui, locked: bool) -> bool {
        let (icon, color, hint) = if locked {
            ("candado", theme::ACENTO, tr("Bloqueada: pulsa para soltarla", "Locked: click to unlock"))
        } else {
            let hint = tr("Bloquear para no moverla sin querer", "Lock so it is not moved by mistake");
            ("candadoAbierto", theme::TEXTO_SECUNDARIO, hint)
        };
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(self.lock));
        widgets::icon_button_colored(&mut ui, icon, hint, true, Some(color)).clicked()
    }

    /// The H and V. Returns the canvas whose letter was clicked.
    pub(super) fn letters(&self, ui: &mut Ui, on: impl Fn(Canvas) -> bool) -> Option<Canvas> {
        let mut clicked = None;
        for (canvas, rect) in Canvas::BOTH.into_iter().zip(self.chips) {
            let name = canvas.name().to_lowercase();
            let hint = if on(canvas) {
                trf("Se ve en el lienzo {}: pulsa para ocultarla", "Shown on the {} canvas: click to hide", &[&name])
            } else {
                trf("Oculta en el lienzo {}: pulsa para mostrarla", "Hidden on the {} canvas: click to show", &[&name])
            };
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            if widgets::letter_toggle(&mut ui, canvas.letter(), on(canvas), &hint).clicked() {
                clicked = Some(canvas);
            }
        }
        clicked
    }
}

/// The row of a source: its name, its padlock and its H and V, at fixed places.
fn source_row(
    ui: &mut Ui,
    width: f32,
    stage: &Stage,
    state: &mut PanelState,
    index: usize,
    layer: &Layer,
    actions: &mut Vec<Action>,
) {
    let selected = state.selected == Some(index);
    let works = stage.layer_works(index);
    let row = Row::new(ui, width, if layer.group == 0 { 0.0 } else { 14.0 });
    let text_color = if !works {
        theme::ERROR
    } else if !Canvas::BOTH.into_iter().any(|canvas| stage.shown(index, canvas)) {
        theme::TEXTO_SECUNDARIO
    } else {
        theme::TEXTO
    };
    let mut name_ui = ui.new_child(egui::UiBuilder::new().max_rect(row.name));
    let response =
        row_button(&mut name_ui, selected, Some(icons::of_kind(layer.kind)), &layer.name, text_color).on_hover_text(
            trf("{}\nClic derecho: transformaciones rápidas", "{}\nRight click: quick transformations", &[&layer.name]),
        );
    if response.clicked() {
        state.select(if selected { None } else { Some(index) });
    }
    if response.secondary_clicked() {
        state.select(Some(index));
        if let Some(at) = response.interact_pointer_pos() {
            state.menu_request = Some((MenuRequest::Source(index), at));
        }
    }

    if row.padlock(ui, layer.locked) {
        actions.push(Action::Lock(index, !layer.locked));
    }
    if let Some(canvas) = row.letters(ui, |canvas| layer.visible(canvas)) {
        actions.push(Action::Visible(index, canvas, !layer.visible(canvas)));
    }
}

fn source_details(
    ui: &mut Ui,
    engine: &Engine,
    stage: &Stage,
    state: &mut PanelState,
    recorder: &mut transparent::Section<'_>,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let layer = &stage.layers()[index];
    heading(ui, layer.kind.name(), |ui| {
        if widgets::text_button(ui, tr("Quitar", "Remove"), theme::ERROR).clicked() {
            actions.push(Action::RemoveLayer(index));
        }
    });
    if !stage.layer_works(index) {
        ui.label(small(
            tr(
                "El motor no pudo crear esta fuente. Los detalles están en el registro.",
                "The engine could not create this source. The details are in the log.",
            ),
            theme::ERROR,
        ));
        return;
    }

    widgets::caption(ui, tr("Nombre", "Name"));
    if let Some(name) = source_name_box(ui, &mut state.source_name, index, &layer.name) {
        actions.push(Action::RenameLayer(index, name));
    }
    if let Some(group) = stage.scene().group_of(index) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(small(trf("En el grupo «{}».", "In the group «{}».", &[&group.name]), theme::TEXTO_SECUNDARIO));
            if widgets::text_button(ui, tr("Sacar del grupo", "Take out of the group"), theme::ACENTO).clicked() {
                actions.push(Action::LeaveGroup(index));
            }
        });
    }
    let scenes = stage.also_in(index);
    if !scenes.is_empty() {
        // With many, the first ones and how many more.
        let mut names = scenes.iter().take(4).copied().collect::<Vec<_>>().join(", ");
        if scenes.len() > 4 {
            names += &trf(" y {} más", " and {} more", &[&(scenes.len() - 4).to_string()]);
        }
        ui.add_space(4.0);
        ui.label(small(
            trf(
                "También en: {}. Es la misma fuente: sus ajustes cambian en todas; su sitio, no.",
                "Also in: {}. It is the same source: its settings change in all of them; its place does not.",
                &[&names],
            ),
            theme::TEXTO_SECUNDARIO,
        ));
        if widgets::text_button(ui, tr("Separar en esta escena", "Separate in this scene"), theme::ACENTO)
            .on_hover_text(tr(
                "La de esta escena pasa a ser una copia aparte.",
                "The one of this scene becomes a copy of its own.",
            ))
            .clicked()
        {
            actions.push(Action::Separate(index));
        }
    }
    ui.add_space(6.0);

    // What it shows.
    let mut options = |setting: &'static str| -> Vec<Choice> {
        state.options.entry(setting).or_insert_with(|| stage.options(engine, index, setting)).clone()
    };
    let text = |key: &str| layer.settings.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let flag = |key: &str, default: bool| layer.settings.get(key).and_then(Value::as_bool).unwrap_or(default);
    match layer.kind {
        Kind::Screen => {
            choice(
                ui,
                "monitor_id",
                tr("Monitor", "Monitor"),
                &text("monitor_id"),
                &options("monitor_id"),
                index,
                actions,
            );
            check(
                ui,
                "capture_cursor",
                tr("Mostrar el cursor", "Show the cursor"),
                flag("capture_cursor", true),
                index,
                actions,
            );
        }
        Kind::Window => {
            choice(ui, "window", tr("Ventana", "Window"), &text("window"), &options("window"), index, actions);
            check(ui, "cursor", tr("Mostrar el cursor", "Show the cursor"), flag("cursor", true), index, actions);
            refresh(ui, actions);
        }
        Kind::Game => {
            let modes = [
                Choice {
                    name: tr("Cualquier juego a pantalla completa", "Any full screen game").into(),
                    id: "any_fullscreen".into(),
                },
                Choice { name: tr("Un juego concreto", "A specific game").into(), id: "window".into() },
            ];
            let mode = text("capture_mode");
            choice(ui, "capture_mode", tr("Qué capturar", "What to capture"), &mode, &modes, index, actions);
            if mode == "window" {
                choice(ui, "window", tr("Juego", "Game"), &text("window"), &options("window"), index, actions);
                refresh(ui, actions);
            }
            check(
                ui,
                "capture_cursor",
                tr("Mostrar el cursor", "Show the cursor"),
                flag("capture_cursor", true),
                index,
                actions,
            );
        }
        Kind::Camera => {
            choice(
                ui,
                "video_device_id",
                tr("Cámara", "Camera"),
                &text("video_device_id"),
                &options("video_device_id"),
                index,
                actions,
            );
            refresh(ui, actions);
        }
        Kind::Spout => {
            let mut senders =
                vec![Choice { name: tr("El que esté activo", "The active one").to_string(), id: String::new() }];
            senders.extend(options("sender"));
            choice(ui, "sender", tr("Emisor de Spout2", "Spout2 sender"), &text("sender"), &senders, index, actions);
            ui.label(small(
                tr(
                    "Activa la salida Spout2 en tu app de avatar y elige aquí su emisor.",
                    "Turn on the Spout2 output in your avatar app and choose its sender here.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
            refresh(ui, actions);
        }
        Kind::Browser => {
            web_panel::pages(ui, state, layer, index, actions);
        }
        Kind::Image => {
            let file = text("file");
            let shown = std::path::Path::new(&file)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr("Ninguna todavía", "None yet").to_string());
            widgets::caption(ui, tr("Imagen", "Image"));
            ui.label(small(shown, theme::TEXTO));
            if widgets::text_button(ui, tr("Elegir imagen…", "Choose image…"), theme::ACENTO).clicked() {
                actions.push(Action::ChooseImage(index));
            }
        }
    }

    if layer.kind.takes_effects() {
        effects(ui, layer, index, actions);
        recorder.show(ui, engine, stage, index);
    }

    ui.add_space(10.0);
    ui.label(small(
        tr(
            "Muévela arrastrándola en la vista previa; sus esquinas cambian el tamaño.",
            "Move it by dragging it on the preview; its corners change the size.",
        ),
        theme::TEXTO_SECUNDARIO,
    ));
    ui.add_space(4.0);
    placement(ui, stage, index, state, actions);
}

/// The stroke and the glow around the picture of a source.
fn effects(ui: &mut Ui, layer: &Layer, index: usize, actions: &mut Vec<Action>) {
    let mut effects = layer.effects;
    ui.add_space(6.0);
    widgets::switch(ui, tr("Contorno", "Stroke"), &mut effects.stroke);
    if effects.stroke {
        color_row(ui, &mut effects.stroke_color);
        slider_row(ui, tr("Grosor", "Thickness"), &mut effects.stroke_size, 1.0..=Effects::LARGEST_STROKE, 1.0, " px");
    }
    widgets::switch(ui, tr("Brillo", "Glow"), &mut effects.glow);
    if effects.glow {
        color_row(ui, &mut effects.glow_color);
        slider_row(ui, tr("Tamaño", "Size"), &mut effects.glow_size, 5.0..=Effects::LARGEST_GLOW, 5.0, " px");
        let mut strength = effects.glow_strength * 100.0;
        slider_row(ui, tr("Intensidad", "Intensity"), &mut strength, 5.0..=100.0, 5.0, " %");
        effects.glow_strength = strength / 100.0;
    }
    if effects.stroke || effects.glow {
        ui.label(small(
            tr(
                "Rodean la figura si su fondo es transparente, sin salirse de los bordes de su imagen.",
                "They go around the figure if its background is transparent, within the edges of its picture.",
            ),
            theme::TEXTO_SECUNDARIO,
        ));
    }
    if effects != layer.effects {
        actions.push(Action::Effects(index, effects));
    }
}

/// The name of a row, as wide as the others so what follows lines up.
fn row_name(ui: &mut Ui, name: &str) {
    ui.allocate_ui_with_layout(egui::vec2(78.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(78.0);
        ui.label(widgets::caption_text(name));
    });
}

fn color_row(ui: &mut Ui, color: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        row_name(ui, tr("Color", "Colour"));
        ui.color_edit_button_srgb(color);
    });
}

fn slider_row(ui: &mut Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, step: f32, unit: &str) {
    ui.horizontal(|ui| {
        row_name(ui, name);
        let length = (ui.available_width() - 56.0).max(60.0);
        widgets::slider(ui, value, range, step, length, widgets::Direction::Across);
        ui.label(small(format!("{value:.0}{unit}"), theme::TEXTO));
    });
}

/// A list to choose a text setting from `options`.
fn choice(
    ui: &mut Ui,
    key: &'static str,
    label: &str,
    current: &str,
    options: &[Choice],
    index: usize,
    actions: &mut Vec<Action>,
) {
    widgets::caption(ui, label);
    let selected =
        options.iter().find(|option| option.id == current).map(|option| option.name.clone()).unwrap_or_else(|| {
            if current.is_empty() {
                tr("Elige una…", "Choose one…").to_string()
            } else {
                tr("No está abierta o conectada ahora", "Not open or connected right now").to_string()
            }
        });
    let mut chosen = current.to_string();
    egui::ComboBox::from_id_salt(("ajuste", index, key))
        .width(ui.available_width())
        .selected_text(selected)
        .truncate()
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(&mut chosen, option.id.clone(), &option.name);
            }
        });
    if chosen != current {
        actions.push(Action::Text(index, Canvas::Horizontal, key, chosen));
    }
}

fn check(ui: &mut Ui, key: &'static str, label: &str, value: bool, index: usize, actions: &mut Vec<Action>) {
    let mut value_now = value;
    if widgets::switch(ui, label, &mut value_now).changed() {
        actions.push(Action::Flag(index, Canvas::Horizontal, key, value_now));
    }
}

fn refresh(ui: &mut Ui, actions: &mut Vec<Action>) {
    if widgets::text_button(ui, tr("Buscar otra vez", "Look again"), theme::TEXTO_SECUNDARIO)
        .on_hover_text(tr("Por si abriste o conectaste algo nuevo.", "In case you opened or plugged in something new."))
        .clicked()
    {
        actions.push(Action::RefreshOptions);
    }
}

/// Where the source goes on each canvas: a box, in pixels of that canvas.
fn placement(ui: &mut Ui, stage: &Stage, index: usize, state: &mut PanelState, actions: &mut Vec<Action>) {
    let (layer, locked) = (&stage.layers()[index], stage.locked(index));
    widgets::caption(ui, tr("Colocación en cada lienzo", "Placement on each canvas"));
    ui.horizontal(|ui| {
        for canvas in Canvas::BOTH {
            if widgets::tab(ui, canvas.name(), state.placing == canvas).clicked() {
                state.placing = canvas;
            }
        }
    });
    let canvas = state.placing;
    if !stage.shown(index, canvas) {
        ui.label(small(
            trf(
                "Oculta en el lienzo {}. Enciende su {} en la lista para verla.",
                "Hidden on the {} canvas. Turn on its {} in the list to see it.",
                &[&canvas.name().to_lowercase(), canvas.letter()],
            ),
            theme::AVISO,
        ));
    }
    let (width, height) = canvas_edit::canvas_size(canvas);
    let current = layer.placement(canvas);
    let mut values = [current.x * width, current.y * height, current.w * width, current.h * height];
    let labels = ["X", "Y", tr("Ancho", "Width"), tr("Alto", "Height")];
    let centre = tr("Dónde está el centro de la fuente", "Where the centre of the source is");
    let hints = [centre, centre, "", ""];
    let mut changed = false;
    ui.add_enabled_ui(!locked, |ui| {
        egui::Grid::new(("colocacion", index)).num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
            for (place, ((value, label), hint)) in values.iter_mut().zip(labels).zip(hints).enumerate() {
                widgets::caption(ui, label);
                let mut field = ui.add(egui::DragValue::new(value).speed(4.0).suffix(" px").max_decimals(0));
                if !hint.is_empty() {
                    field = field.on_hover_text(hint);
                }
                changed |= field.changed();
                // Two to a row.
                if place % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if changed {
            let placement =
                Placement { x: values[0] / width, y: values[1] / height, w: values[2] / width, h: values[3] / height };
            actions.push(Action::Place(index, canvas, placement));
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::text_button(ui, tr("Llenar el lienzo", "Fill the canvas"), theme::ACENTO).clicked() {
                actions.push(Action::Place(index, canvas, Placement::FULL));
            }
            if widgets::text_button(ui, tr("Centrar", "Centre"), theme::ACENTO).clicked() {
                actions.push(Action::Place(index, canvas, current.centred()));
            }
        });
        let other = canvas.other();
        let copy = trf("Copiar al lienzo {}", "Copy to the {} canvas", &[&other.name().to_lowercase()]);
        if widgets::text_button(ui, &copy, theme::TEXTO_SECUNDARIO)
            .on_hover_text(tr(
                "Pone la fuente en el mismo sitio del otro lienzo.",
                "Puts the source in the same place of the other canvas.",
            ))
            .clicked()
        {
            actions.push(Action::Place(index, other, current));
        }
        crop(ui, layer, index, canvas, actions);
    });
    if locked {
        ui.label(small(
            tr("Bloqueada: suéltala con el candado para moverla.", "Locked: unlock it with the padlock to move it."),
            theme::TEXTO_SECUNDARIO,
        ));
    }
}

/// What is cut off each side of the picture on one canvas, in pixels of the
/// source.
fn crop(ui: &mut Ui, layer: &Layer, index: usize, canvas: Canvas, actions: &mut Vec<Action>) {
    ui.add_space(6.0);
    widgets::caption(ui, tr("Recorte", "Crop"));
    let current = layer.transform(canvas).crop;
    let mut sides = [current.left, current.top, current.right, current.bottom];
    let labels = [tr("Izquierda", "Left"), tr("Arriba", "Top"), tr("Derecha", "Right"), tr("Abajo", "Bottom")];
    let mut changed = false;
    egui::Grid::new(("recorte", index, canvas.index())).num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        for (value, label) in sides.iter_mut().zip(labels) {
            widgets::caption(ui, label);
            if ui.add(egui::DragValue::new(value).speed(2.0).range(0..=16384).suffix(" px")).changed() {
                changed = true;
            }
            ui.end_row();
        }
    });
    if changed {
        let [left, top, right, bottom] = sides;
        actions.push(Action::Crop(index, canvas, Crop { left, top, right, bottom }));
    }
    if !current.is_empty()
        && widgets::text_button(ui, tr("Quitar recorte", "Remove crop"), theme::TEXTO_SECUNDARIO).clicked()
    {
        actions.push(Action::Crop(index, canvas, Crop::default()));
    }
    ui.label(small(
        tr(
            "Alt + arrastrar una esquina en la vista previa también recorta.",
            "Alt + dragging a corner on the preview crops too.",
        ),
        theme::TEXTO_SECUNDARIO,
    ));
}

/// Crops a source on one canvas keeping the size of its picture on it: what is
/// left stays where it was and the box follows.
fn set_crop(engine: &Engine, stage: &mut Stage, index: usize, canvas: Canvas, crop: Crop) {
    let Some(layer) = stage.layers().get(index) else { return };
    let (placement, transform) = (layer.placement(canvas), layer.transform(canvas));
    match stage.source_size(engine, index, canvas) {
        Some(size) => {
            let crop = crop.limited(size.0, size.1);
            let start = canvas_edit::picture(placement, transform, canvas, Some(size));
            let picture = canvas_edit::recropped(start, transform, size, crop);
            let placement = canvas_edit::placement_of(picture, canvas);
            stage.arrange(engine, index, canvas, placement, Transform { crop, ..transform });
        }
        // Nothing to show yet: the crop waits in the description.
        None => stage.set_transform(engine, index, canvas, Transform { crop, ..transform }),
    }
}

fn apply(engine: &Engine, stage: &mut Stage, state: &mut PanelState, action: Action) -> Result<(), String> {
    match action {
        Action::SelectScene(index) => {
            stage.select_scene(engine, index);
            state.select(None);
        }
        Action::AddScene => {
            stage.add_scene(engine);
            state.select(None);
        }
        Action::RemoveScene(index) => {
            stage.remove_scene(engine, index);
            state.select(None);
            state.renaming_scene = None;
        }
        Action::RenameScene(index, name) => {
            stage.rename_scene(index, &name);
            state.renaming_scene = None;
        }
        Action::RemoveLayer(index) => {
            stage.remove_layer(engine, index);
            state.select(None);
        }
        Action::MoveLayer(index, up) => {
            // The chosen source stays chosen where it went (its options are still good).
            state.selected = Some(stage.move_layer(engine, index, up));
        }
        Action::Visible(index, canvas, visible) => stage.set_visible(engine, index, canvas, visible),
        Action::Lock(index, locked) => stage.set_locked(index, locked),
        Action::RenameLayer(index, name) => stage.rename_layer(index, &name),
        Action::Place(index, canvas, placement) => stage.place(engine, index, canvas, placement),
        Action::Crop(index, canvas, crop) => set_crop(engine, stage, index, canvas, crop),
        Action::Text(index, canvas, key, value) => stage.set_text(engine, index, canvas, key, &value),
        Action::Flag(index, canvas, key, value) => stage.set_flag(engine, index, canvas, key, value),
        Action::Number(index, canvas, key, value) => stage.set_number(engine, index, canvas, key, value),
        Action::Press(index, canvas, button) => stage.press(engine, index, canvas, button),
        Action::VerticalLink(index, link) => stage.set_vertical_link(engine, index, &link)?,
        Action::MoreLinks(index, text) => {
            let id = match stage.scene().group_of(index) {
                Some(group) => group.id,
                None => stage.group_layer(index),
            };
            state.select_group(Some(id));
            stage.add_links(engine, id, &text)?;
        }
        Action::LeaveGroup(index) => {
            let place = stage.leave_group(engine, index);
            state.select(None);
            state.select(Some(place));
        }
        Action::Group(id, action) => group_panel::apply(engine, stage, state, id, action)?,
        Action::ChooseImage(index) => {
            if let Some(file) = pick_image() {
                stage.set_text(engine, index, Canvas::Horizontal, "file", &file);
            }
        }
        Action::Effects(index, effects) => stage.set_effects(engine, index, effects),
        Action::Separate(index) => stage.separate(engine, index)?,
        Action::RefreshOptions => state.options.clear(),
    }
    Ok(())
}

/// Asks for an image file with the dialog of Windows.
#[cfg(windows)]
fn pick_image() -> Option<String> {
    let file = rfd::FileDialog::new()
        .set_title(tr("Elige una imagen", "Choose an image"))
        .add_filter(tr("Imágenes", "Images"), &["png", "jpg", "jpeg", "gif", "bmp", "webp", "tga"])
        .pick_file()?;
    Some(sharkstream::paths::for_engine(&file))
}

#[cfg(not(windows))]
fn pick_image() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Event, Key, Modifiers, PointerButton};

    /// A window without a screen, to write in its boxes.
    struct Window {
        ctx: egui::Context,
        time: f64,
    }

    impl Window {
        fn new() -> Window {
            Window { ctx: egui::Context::default(), time: 0.0 }
        }

        fn frame(&mut self, events: Vec<Event>, content: impl FnMut(&mut Ui)) {
            self.time += 0.05;
            let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
            let input =
                egui::RawInput { events, time: Some(self.time), screen_rect: Some(screen), ..Default::default() };
            let mut output = self.ctx.run_ui(input, content);
            output.textures_delta.clear();
        }
    }

    fn key(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }

    fn click(at: egui::Pos2) -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(at), button(true), button(false)]
    }

    /// Writes « 2» after the name of a scene and then does `events`.
    fn rename_scene(events: Vec<Event>) -> (Renaming, String) {
        let mut window = Window::new();
        let mut renaming = SceneName::new(0, "Escena");
        let steps = [vec![], vec![], vec![key(Key::End)], vec![Event::Text(" 2".into())], events, vec![], vec![]];
        let mut result = Renaming::Writing;
        for events in steps {
            window.frame(events, |ui| {
                if result == Renaming::Writing {
                    result = scene_name_box(ui, &mut renaming);
                }
            });
        }
        (result, renaming.text)
    }

    #[test]
    fn renaming_a_scene_ends() {
        assert_eq!(rename_scene(vec![]).0, Renaming::Writing);
        assert_eq!(rename_scene(vec![key(Key::Enter)]), (Renaming::Done, "Escena 2".into()));
        assert_eq!(rename_scene(click(pos2(300.0, 250.0))), (Renaming::Done, "Escena 2".into()));
        assert_eq!(rename_scene(vec![key(Key::Escape)]).0, Renaming::Cancelled);
    }

    #[test]
    fn the_name_of_a_source_can_have_spaces() {
        let mut window = Window::new();
        let (mut name, mut draft) = (String::from("Mi"), None);
        // The box is clicked first, as it does not take the keyboard by itself.
        let mut steps = vec![vec![], click(pos2(20.0, 10.0)), vec![key(Key::End)]];
        steps.extend(" cam".chars().map(|letter| vec![Event::Text(letter.to_string())]));
        for events in steps {
            window.frame(events, |ui| {
                // As the stage does: the name is kept without the spaces around it.
                if let Some(new) = source_name_box(ui, &mut draft, 0, &name) {
                    name = new.trim().to_string();
                }
            });
        }
        assert_eq!(name, "Mi cam");
        // Another source shows its own name.
        window.frame(vec![], |ui| {
            source_name_box(ui, &mut draft, 1, "Juego");
        });
        assert_eq!(draft, Some((1, "Juego".into())));
    }
}
