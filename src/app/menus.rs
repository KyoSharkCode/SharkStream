//! Menus that float over everything: adding a source, and the quick
//! transformations of a source (right click on a preview or on the list).
//!
//! They are drawn in a small window of their own (an egui viewport), so a long
//! menu can go past the edge of the main window.

use eframe::egui::{self, pos2, vec2, Key, KeyboardShortcut, Modifiers, Pos2, Sense, Stroke, StrokeKind};

use sharkstream::i18n::{tr, trf};
use sharkstream::scenes::{Canvas, Kind, Placement, Transform};

use super::group_panel::{self, GroupAction};
use super::{canvas_edit, Notice, SharkStreamApp};
use crate::theme;

/// What a menu entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    AddSource(Kind),
    /// A source of another scene, also in this one: its scene and its place there.
    AddShared(usize, usize),
    /// A group with a web source, to give it several links.
    AddWebGroup,
    /// The source in a new group, in one there is, or out of the one it is in.
    NewGroup,
    JoinGroup(u32),
    LeaveGroup,
    /// Something about a whole group.
    Group(u32, GroupCommand),
    /// The scenes to a file, with the addresses of the web pages or without them.
    Export(bool),
    /// Scenes from a file, to the current collection or to a new one.
    Import(bool),
    /// A new collection, empty or a copy of the current one.
    NewCollection(bool),
    RenameCollection,
    RemoveCollection,
    /// The current scene to the collection in that place of the list.
    CopyScene(usize),
    Fit,
    Stretch,
    Centre,
    CentreH,
    CentreV,
    Reset,
    RotateRight,
    RotateLeft,
    Rotate180,
    FlipH,
    FlipV,
    CopyTransform,
    PasteTransform,
    Front,
    Back,
    Hide,
    Lock,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupCommand {
    Centre(Canvas),
    Hide(Canvas),
    Front,
    Back,
    Lock(bool),
    Undo,
    Remove,
}

/// The source a command is about, and on which canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub index: usize,
    pub canvas: Canvas,
}

enum Entry {
    Title(String),
    Item { label: String, shortcut: &'static str, enabled: bool, command: Command },
    Separator,
}

/// A menu on screen.
pub struct OpenMenu {
    entries: Vec<Entry>,
    /// Where it opens, in points of the screen.
    at: Pos2,
    target: Option<Target>,
    /// Frames shown: the first ones do not count for losing the focus.
    frames: u32,
}

/// The narrowest a menu is; its longest text makes it wider.
const WIDTH: f32 = 270.0;
const WIDEST: f32 = 420.0;
const ROW: f32 = 28.0;
const TITLE: f32 = 26.0;
const SEPARATOR: f32 = 9.0;
const PADDING: f32 = 6.0;
/// Taller than this, a menu scrolls.
const TALLEST: f32 = 620.0;

enum Outcome {
    Open,
    Closed,
    Chosen(Command),
}

impl OpenMenu {
    /// The size of everything in it.
    fn size(&self, ctx: &egui::Context) -> egui::Vec2 {
        let measure = |text: &str, font| {
            ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.to_string(), font, theme::TEXTO).size().x)
        };
        let width = self.entries.iter().map(|entry| match entry {
            Entry::Title(text) => measure(text, theme::bold(theme::TAM_TEXTO_PEQUENO)) + 24.0,
            Entry::Item { label, shortcut, .. } => {
                let shortcut = measure(shortcut, theme::body(theme::TAM_TEXTO_PEQUENO));
                measure(label, theme::body(theme::TAM_TEXTO)) + shortcut + 48.0
            }
            Entry::Separator => 0.0,
        });
        let width = width.fold(WIDTH, f32::max).min(WIDEST).ceil();
        let height: f32 = self
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::Title(_) => TITLE,
                Entry::Item { .. } => ROW,
                Entry::Separator => SEPARATOR,
            })
            .sum();
        vec2(width, height + 2.0 * PADDING)
    }

    fn show(&mut self, ctx: &egui::Context) -> Outcome {
        self.frames += 1;
        let content = self.size(ctx);
        let shown = vec2(content.x, content.y.min(TALLEST));
        let builder = egui::ViewportBuilder::default()
            .with_title("SharkStream")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_active(true)
            .with_position(self.at)
            .with_inner_size(shown);
        let frames = self.frames;
        let entries = &self.entries;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("menu-flotante"), builder, |ui, _class| {
            let window = ui.max_rect();
            ui.painter().rect(window, 0.0, theme::PANEL_ELEVADO, Stroke::new(1.0, theme::BORDE), StrokeKind::Inside);
            let mut outcome = Outcome::Open;
            if content.y > shown.y {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let full = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), content.y));
                    // The room it takes, below what can be clicked.
                    ui.allocate_rect(full, Sense::hover());
                    draw_entries(ui, full, entries, &mut outcome);
                });
            } else {
                draw_entries(ui, window, entries, &mut outcome);
            }
            let (escape, close, focused) = ui.input(|input| {
                (input.key_pressed(Key::Escape), input.viewport().close_requested(), input.viewport().focused)
            });
            // Clicking anywhere else takes the focus away: the menu closes.
            if matches!(outcome, Outcome::Open) && (escape || close || (frames > 4 && focused == Some(false))) {
                outcome = Outcome::Closed;
            }
            outcome
        })
    }
}

/// The entries of a menu, one under the other inside `full`.
fn draw_entries(ui: &mut egui::Ui, full: egui::Rect, entries: &[Entry], outcome: &mut Outcome) {
    let mut y = full.top() + PADDING;
    for entry in entries {
        match entry {
            Entry::Title(text) => {
                let rect = egui::Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), TITLE));
                ui.painter().text(
                    rect.left_center() + vec2(12.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    text,
                    theme::bold(theme::TAM_TEXTO_PEQUENO),
                    theme::TEXTO_SECUNDARIO,
                );
                y += TITLE;
            }
            Entry::Separator => {
                let middle = y + SEPARATOR / 2.0;
                ui.painter().hline(full.left() + 8.0..=full.right() - 8.0, middle, Stroke::new(1.0, theme::BORDE));
                y += SEPARATOR;
            }
            Entry::Item { label, shortcut, enabled, command } => {
                let rect = egui::Rect::from_min_size(pos2(full.left() + 4.0, y), vec2(full.width() - 8.0, ROW));
                let sense = if *enabled { Sense::click() } else { Sense::hover() };
                let response = ui.allocate_rect(rect, sense);
                if *enabled && response.hovered() {
                    ui.painter().rect_filled(rect, theme::RADIO_LISTA, theme::BORDE);
                }
                let color = if *enabled { theme::TEXTO } else { theme::TEXTO_DESACTIVADO };
                // The names of sources are as long as their owner wants.
                let galley = egui::WidgetText::from(label.as_str()).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    rect.width() - 16.0,
                    theme::body(theme::TAM_TEXTO),
                );
                let at = pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
                ui.painter().galley_with_override_text_color(at, galley, color);
                if !shortcut.is_empty() {
                    ui.painter().text(
                        rect.right_center() - vec2(8.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        *shortcut,
                        theme::body(theme::TAM_TEXTO_PEQUENO),
                        theme::TEXTO_SECUNDARIO,
                    );
                }
                if response.clicked() {
                    *outcome = Outcome::Chosen(*command);
                }
                y += ROW;
            }
        }
    }
}

fn item(label: &str, shortcut: &'static str, enabled: bool, command: Command) -> Entry {
    Entry::Item { label: label.to_string(), shortcut, enabled, command }
}

impl SharkStreamApp {
    /// Where a point of the window is on the screen.
    fn on_screen(ctx: &egui::Context, point: Pos2) -> Pos2 {
        let window = ctx.input(|input| input.viewport().inner_rect).map(|rect| rect.min).unwrap_or(Pos2::ZERO);
        window + point.to_vec2()
    }

    /// Opens a menu at `point` of the window, higher if it would end below the
    /// window: there may be no more screen.
    fn open_menu(&mut self, ctx: &egui::Context, point: Pos2, entries: Vec<Entry>, target: Option<Target>) {
        let mut menu = OpenMenu { entries, at: Pos2::ZERO, target, frames: 0 };
        let height = menu.size(ctx).y.min(TALLEST);
        let top = point.y.min(ctx.content_rect().bottom() - height).max(0.0);
        menu.at = Self::on_screen(ctx, pos2(point.x, top));
        self.menu = Some(menu);
    }

    /// A menu with a title and commands, each one available or not.
    pub(super) fn open_simple_menu(
        &mut self,
        ctx: &egui::Context,
        point: Pos2,
        title: &str,
        commands: Vec<(String, Command, bool)>,
    ) {
        let commands = commands.into_iter().map(|(label, command, enabled)| item(&label, "", enabled, command));
        let entries = std::iter::once(Entry::Title(title.to_string())).chain(commands).collect();
        self.open_menu(ctx, point, entries, None);
    }

    /// The menu to add a source, opening at `point` of the window.
    pub(super) fn open_add_menu(&mut self, ctx: &egui::Context, point: Pos2) {
        let mut entries = vec![Entry::Title(tr("Añadir fuente", "Add a source").to_string())];
        entries.extend(Kind::ALL.into_iter().map(|kind| item(kind.name(), "", true, Command::AddSource(kind))));
        let several = tr("Varios enlaces web (grupo)", "Several web links (group)");
        entries.push(item(several, "", true, Command::AddWebGroup));
        let others = self.stage.as_ref().map(|stage| (stage, stage.shareable_sources()));
        if let Some((stage, others)) = others.filter(|(_, others)| !others.is_empty()) {
            entries.push(Entry::Separator);
            entries.push(Entry::Title(tr("La misma de otra escena", "The same one of another scene").to_string()));
            entries.extend(others.into_iter().map(|other| {
                let label = format!("{} · {}", other.name, stage.scenes()[other.scene].name);
                item(&label, "", true, Command::AddShared(other.scene, other.index))
            }));
        }
        self.open_menu(ctx, point, entries, None);
    }

    /// The menu to export the scenes, opening at `point` of the window.
    pub(super) fn open_export_menu(&mut self, ctx: &egui::Context, point: Pos2) {
        let entries = vec![
            Entry::Title(tr("Exportar todas las escenas", "Export every scene").to_string()),
            item(
                tr("Para mí: con los enlaces de las fuentes web", "For me: with the links of the web sources"),
                "",
                true,
                Command::Export(true),
            ),
            item(
                tr("Para compartir: sin esos enlaces", "To share: without those links"),
                "",
                true,
                Command::Export(false),
            ),
        ];
        self.open_menu(ctx, point, entries, None);
    }

    /// The menu of a source on a canvas, opening at `point` of the window.
    pub(super) fn open_source_menu(&mut self, ctx: &egui::Context, point: Pos2, target: Target) {
        let Some(stage) = &self.stage else { return };
        let Some(layer) = stage.layers().get(target.index) else { return };
        let free = !stage.locked(target.index);
        let can_move = |up| stage.scene().layer_step(target.index, up).is_some();
        let canvas = target.canvas.name().to_lowercase();
        let mut entries = vec![
            Entry::Title(trf("{} · lienzo {}", "{} · {} canvas", &[&layer.name, &canvas])),
            item(tr("Ajustar a la pantalla", "Fit to screen"), "Ctrl+F", free, Command::Fit),
            item(tr("Estirar a la pantalla", "Stretch to screen"), "Ctrl+S", free, Command::Stretch),
            item(tr("Centrar en la pantalla", "Centre on screen"), "Ctrl+D", free, Command::Centre),
            item(tr("Centrar horizontalmente", "Centre horizontally"), "", free, Command::CentreH),
            item(tr("Centrar verticalmente", "Centre vertically"), "", free, Command::CentreV),
            Entry::Separator,
            item(tr("Girar 90° a la derecha", "Rotate 90° clockwise"), "", free, Command::RotateRight),
            item(tr("Girar 90° a la izquierda", "Rotate 90° counterclockwise"), "", free, Command::RotateLeft),
            item(tr("Girar 180°", "Rotate 180°"), "", free, Command::Rotate180),
            item(tr("Voltear horizontalmente", "Flip horizontally"), "", free, Command::FlipH),
            item(tr("Voltear verticalmente", "Flip vertically"), "", free, Command::FlipV),
            item(tr("Restablecer transformación", "Reset transform"), "Ctrl+R", free, Command::Reset),
            Entry::Separator,
            item(
                tr("Copiar transformación", "Copy transform"),
                tr("Ctrl+Mayús+C", "Ctrl+Shift+C"),
                true,
                Command::CopyTransform,
            ),
            item(
                tr("Pegar transformación", "Paste transform"),
                tr("Ctrl+Mayús+V", "Ctrl+Shift+V"),
                free && self.transform_clipboard.is_some(),
                Command::PasteTransform,
            ),
            Entry::Separator,
            item(tr("Traer al frente", "Bring to front"), "", can_move(true), Command::Front),
            item(tr("Enviar al fondo", "Send to back"), "", can_move(false), Command::Back),
            item(&trf("Ocultar en el lienzo {}", "Hide on the {} canvas", &[&canvas]), "", true, Command::Hide),
            item(
                if layer.locked { tr("Desbloquear", "Unlock") } else { tr("Bloquear", "Lock") },
                "",
                true,
                Command::Lock,
            ),
            Entry::Separator,
        ];
        let own = stage.scene().group_of(target.index);
        if let Some(group) = own {
            let label = trf("Sacar del grupo «{}»", "Take out of the group «{}»", &[&group.name]);
            entries.push(item(&label, "", true, Command::LeaveGroup));
        } else {
            entries.push(item(tr("Meter en un grupo nuevo", "Put in a new group"), "", true, Command::NewGroup));
        }
        for group in stage.scene().groups.iter().filter(|group| own.is_none_or(|own| own.id != group.id)) {
            let label = trf("Meter en el grupo «{}»", "Put in the group «{}»", &[&group.name]);
            entries.push(item(&label, "", true, Command::JoinGroup(group.id)));
        }
        entries.push(Entry::Separator);
        entries.push(item(tr("Quitar", "Remove"), tr("Supr", "Del"), true, Command::Remove));
        self.open_menu(ctx, point, entries, Some(target));
    }

    /// The menu of a group on a canvas, opening at `point` of the window.
    pub(super) fn open_group_menu(&mut self, ctx: &egui::Context, point: Pos2, id: u32, canvas: Canvas) {
        let Some(stage) = &self.stage else { return };
        let Some(group) = stage.scene().group(id) else { return };
        let name = canvas.name().to_lowercase();
        let can_move = |up| stage.scene().group_step(id, up).is_some();
        let on_group =
            |label: &str, shortcut, enabled, command| item(label, shortcut, enabled, Command::Group(id, command));
        let lock = if group.locked { tr("Desbloquear", "Unlock") } else { tr("Bloquear", "Lock") };
        let hide = trf("Ocultar en el lienzo {}", "Hide on the {} canvas", &[&name]);
        let entries = vec![
            Entry::Title(trf("{} · lienzo {}", "{} · {} canvas", &[&group.name, &name])),
            on_group(tr("Centrar en la pantalla", "Centre on screen"), "", !group.locked, GroupCommand::Centre(canvas)),
            Entry::Separator,
            on_group(tr("Traer al frente", "Bring to front"), "", can_move(true), GroupCommand::Front),
            on_group(tr("Enviar al fondo", "Send to back"), "", can_move(false), GroupCommand::Back),
            on_group(&hide, "", group.visible(canvas), GroupCommand::Hide(canvas)),
            on_group(lock, "", true, GroupCommand::Lock(!group.locked)),
            Entry::Separator,
            on_group(tr("Deshacer el grupo", "Ungroup"), "", true, GroupCommand::Undo),
            on_group(
                tr("Quitar con todo lo de dentro", "Remove with everything inside"),
                tr("Supr", "Del"),
                true,
                GroupCommand::Remove,
            ),
        ];
        self.open_menu(ctx, point, entries, None);
    }

    /// Shows the open menu, if any, and does what was chosen.
    pub(super) fn show_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &mut self.menu else { return };
        match menu.show(ctx) {
            Outcome::Open => {}
            Outcome::Closed => self.menu = None,
            Outcome::Chosen(command) => {
                let target = menu.target;
                self.menu = None;
                self.run(command, target);
            }
        }
    }

    /// The keys of the quick transformations, on the chosen source.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let target = self.panel.selected.map(|index| Target { index, canvas: self.panel.placing });
        if target.is_none() && self.panel.group.is_none() {
            return;
        }
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let keys = [
            (KeyboardShortcut::new(ctrl_shift, Key::C), Command::CopyTransform),
            (KeyboardShortcut::new(ctrl_shift, Key::V), Command::PasteTransform),
            (KeyboardShortcut::new(ctrl, Key::F), Command::Fit),
            (KeyboardShortcut::new(ctrl, Key::S), Command::Stretch),
            (KeyboardShortcut::new(ctrl, Key::D), Command::Centre),
            (KeyboardShortcut::new(ctrl, Key::R), Command::Reset),
            (KeyboardShortcut::new(Modifiers::NONE, Key::Delete), Command::Remove),
        ];
        for (shortcut, command) in keys {
            if ctx.input_mut(|input| input.consume_shortcut(&shortcut)) {
                match self.panel.group {
                    Some(id) => {
                        let command = match command {
                            Command::Centre => GroupCommand::Centre(self.panel.placing),
                            Command::Remove => GroupCommand::Remove,
                            // The others are about the picture of one source.
                            _ => continue,
                        };
                        self.run(Command::Group(id, command), None);
                    }
                    None => self.run(command, target),
                }
            }
        }
        // The arrows nudge it a pixel (ten with Shift).
        let (dx, dy) = ctx.input(|input| {
            let step = if input.modifiers.shift { 10.0 } else { 1.0 };
            let mut delta = (0.0, 0.0);
            if input.key_pressed(Key::ArrowLeft) {
                delta.0 -= step;
            }
            if input.key_pressed(Key::ArrowRight) {
                delta.0 += step;
            }
            if input.key_pressed(Key::ArrowUp) {
                delta.1 -= step;
            }
            if input.key_pressed(Key::ArrowDown) {
                delta.1 += step;
            }
            delta
        });
        if dx != 0.0 || dy != 0.0 {
            self.nudge(target, dx, dy);
        }
    }

    /// Moves the chosen source, or the chosen group.
    fn nudge(&mut self, target: Option<Target>, dx: f32, dy: f32) {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        if let Some(id) = self.panel.group {
            canvas_edit::move_group(stage, engine, id, self.panel.placing, [dx, dy]);
            stage.save();
            return;
        }
        let Some(target) = target else { return };
        let Some(layer) = stage.layers().get(target.index) else { return };
        if stage.locked(target.index) {
            return;
        }
        let (width, height) = canvas_edit::canvas_size(target.canvas);
        let placement = layer.placement(target.canvas);
        let moved = Placement { x: placement.x + dx / width, y: placement.y + dy / height, ..placement };
        stage.place(engine, target.index, target.canvas, moved);
        stage.save();
    }

    /// Does a command of a menu or a key.
    fn run(&mut self, command: Command, target: Option<Target>) {
        if let Command::Export(links) = command {
            self.export_scenes(links);
            return;
        }
        match command {
            Command::Import(apart) => return self.import_scenes(apart),
            Command::CopyScene(place) => return self.copy_scene(place),
            Command::NewCollection(_) | Command::RenameCollection | Command::RemoveCollection => {
                return self.ask_about_collection(command)
            }
            _ => {}
        }
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        if let Command::Group(id, command) = command {
            let action = match command {
                GroupCommand::Centre(canvas) => {
                    canvas_edit::centre_group(stage, engine, id, canvas);
                    stage.save();
                    return;
                }
                GroupCommand::Hide(canvas) => GroupAction::Visible(canvas, false),
                GroupCommand::Front => GroupAction::ToEnd(true),
                GroupCommand::Back => GroupAction::ToEnd(false),
                GroupCommand::Lock(locked) => GroupAction::Lock(locked),
                GroupCommand::Undo => GroupAction::Undo,
                GroupCommand::Remove => GroupAction::Remove,
            };
            if let Err(message) = group_panel::apply(engine, stage, &mut self.panel, id, action) {
                self.notice = Some(Notice::Failed(message));
            }
            stage.save();
            return;
        }
        if let Command::AddWebGroup = command {
            match stage.add_web_group(engine) {
                Ok(id) => self.panel.select_group(Some(id)),
                Err(message) => self.notice = Some(Notice::Failed(message)),
            }
            stage.save();
            return;
        }
        if let Command::AddSource(_) | Command::AddShared(..) = command {
            let added = match command {
                Command::AddShared(scene, index) => stage.add_shared(engine, scene, index),
                Command::AddSource(kind) => stage.add_layer(engine, kind),
                _ => return,
            };
            match added {
                Ok(()) => match stage.scene().group_of(0).map(|group| group.id) {
                    Some(id) => self.panel.select_group(Some(id)),
                    None => self.panel.select(Some(0)),
                },
                Err(message) => self.notice = Some(Notice::Failed(message)),
            }
            stage.save();
            return;
        }
        let Some(Target { index, canvas }) = target else { return };
        let Some(layer) = stage.layers().get(index) else { return };
        let (placement, transform, locked) = (layer.placement(canvas), layer.transform(canvas), stage.locked(index));
        let own_lock = layer.locked;
        let default_placement = layer.default_placement(canvas);
        let moves = !matches!(
            command,
            Command::CopyTransform
                | Command::Front
                | Command::Back
                | Command::Hide
                | Command::Lock
                | Command::Remove
                | Command::NewGroup
                | Command::JoinGroup(_)
                | Command::LeaveGroup
        );
        if locked && moves {
            return;
        }
        match command {
            Command::Fit => {
                stage.arrange(engine, index, canvas, Placement::FULL, Transform { stretch: false, ..transform })
            }
            Command::Stretch => {
                stage.arrange(engine, index, canvas, Placement::FULL, Transform { stretch: true, ..transform })
            }
            Command::Centre => stage.place(engine, index, canvas, placement.centred()),
            Command::CentreH => stage.place(engine, index, canvas, Placement { x: 0.5, ..placement }),
            Command::CentreV => stage.place(engine, index, canvas, Placement { y: 0.5, ..placement }),
            Command::Reset => stage.arrange(engine, index, canvas, default_placement, Transform::default()),
            Command::RotateRight => stage.set_transform(engine, index, canvas, transform.rotated(90)),
            Command::RotateLeft => stage.set_transform(engine, index, canvas, transform.rotated(-90)),
            Command::Rotate180 => stage.set_transform(engine, index, canvas, transform.rotated(180)),
            Command::FlipH => {
                stage.set_transform(engine, index, canvas, Transform { flip_h: !transform.flip_h, ..transform })
            }
            Command::FlipV => {
                stage.set_transform(engine, index, canvas, Transform { flip_v: !transform.flip_v, ..transform })
            }
            Command::CopyTransform => self.transform_clipboard = Some((placement, transform)),
            Command::PasteTransform => {
                if let Some((placement, transform)) = self.transform_clipboard {
                    stage.arrange(engine, index, canvas, placement, transform);
                }
            }
            Command::Front => {
                self.panel.selected = Some(stage.move_layer_to_end(engine, index, true));
            }
            Command::Back => {
                self.panel.selected = Some(stage.move_layer_to_end(engine, index, false));
            }
            Command::Hide => stage.set_visible(engine, index, canvas, false),
            Command::Lock => stage.set_locked(index, !own_lock),
            Command::Remove => {
                stage.remove_layer(engine, index);
                self.panel.select(None);
            }
            Command::NewGroup => {
                if stage.scene().group_of(index).is_none() {
                    let id = stage.group_layer(index);
                    self.panel.select_group(Some(id));
                }
            }
            Command::JoinGroup(id) => {
                stage.join_group(engine, index, id);
                stage.open_group(id, true);
                self.panel.select_group(Some(id));
            }
            Command::LeaveGroup => {
                let place = stage.leave_group(engine, index);
                self.panel.select(None);
                self.panel.select(Some(place));
            }
            Command::AddSource(_)
            | Command::AddShared(..)
            | Command::AddWebGroup
            | Command::Group(..)
            | Command::Export(_)
            | Command::Import(_)
            | Command::NewCollection(_)
            | Command::RenameCollection
            | Command::RemoveCollection
            | Command::CopyScene(_) => {}
        }
        stage.save();
    }
}
