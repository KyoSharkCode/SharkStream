//! A group of sources in the panels: its row in the list and, when it is chosen,
//! what the column on the right shows.

use eframe::egui::{self, Ui};

use sharkstream::groups::Group;
use sharkstream::i18n::{tr, trf};
use sharkstream::scenes::Canvas;

use super::scenes_panel::{heading, row_button, source_name_box, Action, PanelState, Row};
use super::{small, web_panel};
use crate::engine::Engine;
use crate::stage::Stage;
use crate::theme;
use crate::widgets;

/// A change to a group.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum GroupAction {
    Rename(String),
    Open(bool),
    Visible(Canvas, bool),
    Lock(bool),
    /// One step to the front (`true`) or to the back.
    Move(bool),
    /// All the way to the front (`true`) or to the back.
    ToEnd(bool),
    AddLinks(String),
    /// Its sources stay, each on its own.
    Undo,
    Remove,
}

/// The row of a group: a click chooses it; the arrow shows its sources.
pub(super) fn row(ui: &mut Ui, width: f32, state: &mut PanelState, group: &Group, actions: &mut Vec<Action>) {
    let id = group.id;
    let row = Row::new(ui, width, 0.0);
    let selected = state.group == Some(id);
    let color = if group.visible_h || group.visible_v { theme::TEXTO } else { theme::TEXTO_SECUNDARIO };
    let (arrow, name) = row.name.split_left_right_at_x(row.name.left() + 24.0);
    let (icon, hint) = if group.open {
        ("subir", tr("Plegar el grupo", "Fold the group"))
    } else {
        ("desplegar", tr("Ver lo que hay en el grupo", "See what is in the group"))
    };
    let mut arrow_ui = ui.new_child(egui::UiBuilder::new().max_rect(arrow));
    if widgets::icon_button_colored(&mut arrow_ui, icon, hint, true, Some(theme::TEXTO_SECUNDARIO)).clicked() {
        actions.push(Action::Group(id, GroupAction::Open(!group.open)));
    }
    let mut name_ui = ui.new_child(egui::UiBuilder::new().max_rect(name));
    let response = row_button(&mut name_ui, selected, Some("carpeta"), &group.name, color).on_hover_text(trf(
        "{}\nTodo lo que hay dentro se mueve, se oculta y se bloquea junto.",
        "{}\nEverything inside moves, hides and locks together.",
        &[&group.name],
    ));
    if response.clicked() {
        state.select_group(if selected { None } else { Some(id) });
    }
    if response.secondary_clicked() {
        state.select_group(Some(id));
        if let Some(at) = response.interact_pointer_pos() {
            state.open_group_menu(id, at);
        }
    }
    if row.padlock(ui, group.locked) {
        actions.push(Action::Group(id, GroupAction::Lock(!group.locked)));
    }
    if let Some(canvas) = row.letters(ui, |canvas| group.visible(canvas)) {
        actions.push(Action::Group(id, GroupAction::Visible(canvas, !group.visible(canvas))));
    }
}

/// The chosen group in the column on the right.
pub(super) fn details(ui: &mut Ui, stage: &Stage, state: &mut PanelState, id: u32, actions: &mut Vec<Action>) {
    let Some(group) = stage.scene().group(id) else { return };
    heading(ui, tr("Grupo", "Group"), |ui| {
        if widgets::text_button(ui, tr("Quitar", "Remove"), theme::ERROR)
            .on_hover_text(tr("Quita el grupo y todo lo que hay dentro.", "Removes the group and everything inside."))
            .clicked()
        {
            actions.push(Action::Group(id, GroupAction::Remove));
        }
    });
    widgets::caption(ui, tr("Nombre", "Name"));
    if let Some(name) = source_name_box(ui, &mut state.group_name, id as usize, &group.name) {
        actions.push(Action::Group(id, GroupAction::Rename(name)));
    }
    ui.add_space(8.0);
    widgets::caption(ui, tr("Añadir enlaces", "Add links"));
    if let Some(text) = web_panel::more_links(ui, &mut state.links) {
        actions.push(Action::Group(id, GroupAction::AddLinks(text)));
    }
    ui.add_space(10.0);
    ui.label(small(
        tr(
            "En la vista previa, arrastra el grupo para moverlo entero y sus esquinas para cambiar su tamaño.",
            "On the preview, drag the group to move it whole and its corners to change its size.",
        ),
        theme::TEXTO_SECUNDARIO,
    ));
    ui.add_space(4.0);
    ui.label(small(
        tr(
            "Para ajustar una sola de sus fuentes, elígela en la lista o haz doble clic sobre ella en la vista previa.",
            "To set up just one of its sources, choose it in the list or double-click it on the preview.",
        ),
        theme::TEXTO_SECUNDARIO,
    ));
    ui.add_space(6.0);
    if widgets::text_button(ui, tr("Deshacer el grupo", "Ungroup"), theme::TEXTO_SECUNDARIO)
        .on_hover_text(tr(
            "Sus fuentes se quedan en la escena, sueltas.",
            "Its sources stay in the scene, on their own.",
        ))
        .clicked()
    {
        actions.push(Action::Group(id, GroupAction::Undo));
    }
}

pub(super) fn apply(
    engine: &Engine,
    stage: &mut Stage,
    state: &mut PanelState,
    id: u32,
    action: GroupAction,
) -> Result<(), String> {
    // The places in the list change with some of these.
    match action {
        GroupAction::Rename(name) => stage.rename_group(id, &name),
        GroupAction::Open(open) => {
            // What is chosen has to be in sight.
            let inside = state.selected.is_some_and(|index| stage.scene().members(id).contains(&index));
            if !open && inside {
                state.select_group(Some(id));
            }
            stage.open_group(id, open);
        }
        GroupAction::Visible(canvas, visible) => stage.set_group_visible(engine, id, canvas, visible),
        GroupAction::Lock(locked) => stage.set_group_locked(id, locked),
        GroupAction::Move(up) => {
            stage.move_group(engine, id, up);
            state.select_group(Some(id));
        }
        GroupAction::ToEnd(front) => {
            while stage.move_group(engine, id, front) {}
            state.select_group(Some(id));
        }
        GroupAction::AddLinks(text) => {
            stage.open_group(id, true);
            stage.add_links(engine, id, &text)?;
        }
        GroupAction::Undo => {
            stage.undo_group(engine, id);
            state.select(None);
        }
        GroupAction::Remove => {
            stage.remove_group(engine, id);
            state.select(None);
        }
    }
    Ok(())
}
