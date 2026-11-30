//! The panel of scenes and layers, to the right of the preview: choose the
//! scene on the canvas, add and order its layers, and set up the chosen one.

use std::collections::HashMap;

use eframe::egui::{self, Align, Layout, RichText, Ui};
use serde_json::Value;

use sharkstream::i18n::tr;
use sharkstream::scenes::{Kind, Layer, Placement};

use super::{small, Notice, SharkStreamApp};
use crate::engine::{Choice, Engine};
use crate::stage::Stage;
use crate::theme;
use crate::widgets;

/// The width of the panel.
pub const WIDTH: f32 = 290.0;

/// What the panel remembers between frames.
#[derive(Default)]
pub struct PanelState {
    /// The chosen layer of the current scene.
    selected: Option<usize>,
    /// A scene being renamed, with the text so far.
    renaming_scene: Option<(usize, String)>,
    /// The options of the settings of the chosen layer, read when it is chosen
    /// (reading them is slow: windows, cameras…).
    options: HashMap<&'static str, Vec<Choice>>,
}

impl PanelState {
    fn select(&mut self, layer: Option<usize>) {
        if self.selected != layer {
            self.selected = layer;
            self.options.clear();
        }
    }
}

/// A change asked for in the panel, applied after drawing it.
enum Action {
    SelectScene(usize),
    AddScene,
    RemoveScene(usize),
    RenameScene(usize, String),
    AddLayer(Kind),
    RemoveLayer(usize),
    MoveLayer(usize, bool),
    Visible(usize, bool),
    RenameLayer(usize, String),
    Place(usize, Placement),
    Text(usize, &'static str, String),
    Flag(usize, &'static str, bool),
    ChooseImage(usize),
    RefreshOptions,
}

impl SharkStreamApp {
    pub(super) fn scenes_panel(&mut self, ui: &mut Ui) {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        let state = &mut self.panel;
        let mut actions = Vec::new();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            scenes_list(ui, stage, state, &mut actions);
            ui.add_space(14.0);
            layers_list(ui, stage, state, &mut actions);
            if let Some(index) = state.selected.filter(|&index| index < stage.layers().len()) {
                ui.add_space(10.0);
                ui.separator();
                layer_details(ui, engine, stage, state, index, &mut actions);
            }
        });

        for action in actions {
            if let Err(message) = apply(engine, stage, state, action) {
                self.notice = Some(Notice::Failed(message));
            }
        }
        // Saved once the mouse lets go (not on every step of a slider).
        if !ui.ctx().input(|input| input.pointer.any_down()) {
            stage.save();
        }
    }
}

fn title(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).font(theme::bold(15.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

fn scenes_list(ui: &mut Ui, stage: &Stage, state: &mut PanelState, actions: &mut Vec<Action>) {
    title(ui, tr("Escenas", "Scenes"), |ui| {
        if widgets::text_button(ui, tr("+ Escena", "+ Scene"), theme::ACENTO).clicked() {
            actions.push(Action::AddScene);
        }
    });
    for (index, scene) in stage.scenes().iter().enumerate() {
        let current = index == stage.current();
        if let Some((renaming, text)) = &mut state.renaming_scene {
            if *renaming == index {
                let response = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                response.request_focus();
                if response.lost_focus() {
                    actions.push(Action::RenameScene(index, text.clone()));
                }
                continue;
            }
        }
        let response = ui.add_sized([ui.available_width(), 24.0], egui::Button::selectable(current, &scene.name));
        if response.clicked() {
            actions.push(Action::SelectScene(index));
        }
        if response.double_clicked() {
            state.renaming_scene = Some((index, scene.name.clone()));
        }
    }
    ui.horizontal(|ui| {
        if widgets::text_button(ui, tr("Cambiar nombre", "Rename"), theme::TEXTO_SECUNDARIO).clicked() {
            state.renaming_scene = Some((stage.current(), stage.scenes()[stage.current()].name.clone()));
        }
        if stage.scenes().len() > 1
            && widgets::text_button(ui, tr("Eliminar escena", "Delete scene"), theme::TEXTO_SECUNDARIO).clicked()
        {
            actions.push(Action::RemoveScene(stage.current()));
        }
    });
}

fn layers_list(ui: &mut Ui, stage: &Stage, state: &mut PanelState, actions: &mut Vec<Action>) {
    title(ui, tr("Capas", "Layers"), |ui| {
        ui.menu_button(RichText::new(tr("+ Capa", "+ Layer")).color(theme::ACENTO), |ui| {
            for kind in Kind::ALL {
                if ui.button(kind.name()).clicked() {
                    actions.push(Action::AddLayer(kind));
                    ui.close();
                }
            }
        });
    });
    if stage.layers().is_empty() {
        ui.label(small(
            tr(
                "Esta escena está vacía. Añade una capa con «+ Capa».",
                "This scene is empty. Add a layer with «+ Layer».",
            ),
            theme::TEXTO_SECUNDARIO,
        ));
    }
    ui.label(small(tr("La de arriba se ve delante.", "The top one is shown in front."), theme::TEXTO_SECUNDARIO));
    let count = stage.layers().len();
    for (index, layer) in stage.layers().iter().enumerate() {
        ui.horizontal(|ui| {
            let mut visible = layer.visible;
            if ui.checkbox(&mut visible, "").on_hover_text(tr("Mostrar u ocultar", "Show or hide")).changed() {
                actions.push(Action::Visible(index, visible));
            }
            let mut name = RichText::new(&layer.name);
            if !stage.layer_works(index) {
                name = name.color(theme::ERROR);
            } else if !layer.visible {
                name = name.color(theme::TEXTO_SECUNDARIO);
            }
            let selected = state.selected == Some(index);
            let width = (ui.available_width() - 60.0).max(40.0);
            if ui.add_sized([width, 22.0], egui::Button::selectable(selected, name)).clicked() {
                state.select(if selected { None } else { Some(index) });
            }
            if ui.add_enabled(index > 0, egui::Button::new("▲").small()).on_hover_text(tr("Subir", "Up")).clicked() {
                actions.push(Action::MoveLayer(index, true));
            }
            if ui
                .add_enabled(index + 1 < count, egui::Button::new("▼").small())
                .on_hover_text(tr("Bajar", "Down"))
                .clicked()
            {
                actions.push(Action::MoveLayer(index, false));
            }
        });
    }
}

fn layer_details(
    ui: &mut Ui,
    engine: &Engine,
    stage: &Stage,
    state: &mut PanelState,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let layer = &stage.layers()[index];
    title(ui, layer.kind.name(), |ui| {
        if widgets::text_button(ui, tr("Eliminar", "Delete"), theme::ERROR).clicked() {
            actions.push(Action::RemoveLayer(index));
        }
    });
    if !stage.layer_works(index) {
        ui.label(small(
            tr(
                "El motor no pudo crear esta capa. Los detalles están en el registro.",
                "The engine could not create this layer. The details are in the log.",
            ),
            theme::ERROR,
        ));
        return;
    }

    let mut name = layer.name.clone();
    let response = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
    if response.changed() {
        actions.push(Action::RenameLayer(index, name));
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
        Kind::Image => {
            let file = text("file");
            let shown = std::path::Path::new(&file)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr("Ninguna todavía", "None yet").to_string());
            ui.label(small(shown, theme::TEXTO));
            if widgets::text_button(ui, tr("Elegir imagen…", "Choose image…"), theme::ACENTO).clicked() {
                actions.push(Action::ChooseImage(index));
            }
        }
    }

    // Where it goes.
    ui.add_space(8.0);
    placement(ui, layer, index, actions);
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
    ui.label(small(label, theme::TEXTO_SECUNDARIO));
    let selected =
        options.iter().find(|option| option.id == current).map(|option| option.name.clone()).unwrap_or_else(|| {
            if current.is_empty() {
                tr("Elige una…", "Choose one…").to_string()
            } else {
                tr("No está abierta o conectada ahora", "Not open or connected right now").to_string()
            }
        });
    let mut chosen = current.to_string();
    egui::ComboBox::from_id_salt(("ajuste", index, key)).width(ui.available_width()).selected_text(selected).show_ui(
        ui,
        |ui| {
            for option in options {
                ui.selectable_value(&mut chosen, option.id.clone(), &option.name);
            }
        },
    );
    if chosen != current {
        actions.push(Action::Text(index, key, chosen));
    }
}

fn check(ui: &mut Ui, key: &'static str, label: &str, value: bool, index: usize, actions: &mut Vec<Action>) {
    let mut value_now = value;
    if ui.checkbox(&mut value_now, label).changed() {
        actions.push(Action::Flag(index, key, value_now));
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

/// The size of the layer and where it goes: one of nine spots.
fn placement(ui: &mut Ui, layer: &Layer, index: usize, actions: &mut Vec<Action>) {
    let current = layer.placement;
    ui.label(small(tr("Tamaño", "Size"), theme::TEXTO_SECUNDARIO));
    let mut percent = current.size * 100.0;
    let slider = egui::Slider::new(&mut percent, 5.0..=100.0).suffix(" %").fixed_decimals(0);
    if ui.add(slider).changed() {
        // It grows or shrinks around its centre.
        actions.push(Action::Place(index, Placement { size: percent / 100.0, ..current }));
    }
    ui.label(small(tr("Posición", "Position"), theme::TEXTO_SECUNDARIO));
    egui::Grid::new(("posicion", index)).spacing([4.0, 4.0]).show(ui, |ui| {
        for row in 0..3u8 {
            for column in 0..3u8 {
                let spot = current.at_spot(column, row);
                let here = (spot.x - current.x).abs() < 0.001 && (spot.y - current.y).abs() < 0.001;
                if ui.add_sized([28.0, 20.0], egui::Button::selectable(here, "")).clicked() {
                    actions.push(Action::Place(index, spot));
                }
            }
            ui.end_row();
        }
    });
    if widgets::text_button(ui, tr("Llenar la pantalla", "Fill the screen"), theme::ACENTO).clicked() {
        actions.push(Action::Place(index, Placement::FULL));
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
        }
        Action::RenameScene(index, name) => {
            stage.rename_scene(index, &name);
            state.renaming_scene = None;
        }
        Action::AddLayer(kind) => {
            stage.add_layer(engine, kind)?;
            state.selected = None;
            state.select(Some(0));
        }
        Action::RemoveLayer(index) => {
            stage.remove_layer(engine, index);
            state.select(None);
        }
        Action::MoveLayer(index, up) => {
            stage.move_layer(engine, index, up);
            let moved = if up { index.saturating_sub(1) } else { (index + 1).min(stage.layers().len() - 1) };
            // The chosen layer stays chosen where it went (its options are still good).
            state.selected = Some(moved);
        }
        Action::Visible(index, visible) => stage.set_visible(engine, index, visible),
        Action::RenameLayer(index, name) => stage.rename_layer(index, &name),
        Action::Place(index, placement) => stage.place(engine, index, placement),
        Action::Text(index, key, value) => stage.set_text(engine, index, key, &value),
        Action::Flag(index, key, value) => stage.set_flag(engine, index, key, value),
        Action::ChooseImage(index) => {
            if let Some(file) = pick_image() {
                stage.set_text(engine, index, "file", &file);
            }
        }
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
