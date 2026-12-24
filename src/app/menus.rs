//! Menus that float over everything: adding a source, and the quick
//! transformations of a source (right click on a preview or on the list).
//!
//! They are drawn in a small window of their own (an egui viewport), so a long
//! menu can go past the edge of the main window.

use eframe::egui::{self, pos2, vec2, Key, KeyboardShortcut, Modifiers, Pos2, Sense, Stroke, StrokeKind};

use sharkstream::i18n::{tr, trf};
use sharkstream::scenes::{Canvas, Kind, Placement, Transform};

use super::{Notice, SharkStreamApp};
use crate::theme;

/// What a menu entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    AddSource(Kind),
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

enum Outcome {
    Open,
    Closed,
    Chosen(Command),
}

impl OpenMenu {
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
        let builder = egui::ViewportBuilder::default()
            .with_title("SharkStream")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_active(true)
            .with_position(self.at)
            .with_inner_size(self.size(ctx));
        let frames = self.frames;
        let entries = &self.entries;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("menu-flotante"), builder, |ui, _class| {
            let full = ui.max_rect();
            ui.painter().rect(full, 0.0, theme::PANEL_ELEVADO, Stroke::new(1.0, theme::BORDE), StrokeKind::Inside);
            let mut outcome = Outcome::Open;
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
                        ui.painter().hline(
                            full.left() + 8.0..=full.right() - 8.0,
                            middle,
                            Stroke::new(1.0, theme::BORDE),
                        );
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
                        ui.painter().text(
                            rect.left_center() + vec2(8.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            label,
                            theme::body(theme::TAM_TEXTO),
                            color,
                        );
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
                            outcome = Outcome::Chosen(*command);
                        }
                        y += ROW;
                    }
                }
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

fn item(label: &str, shortcut: &'static str, enabled: bool, command: Command) -> Entry {
    Entry::Item { label: label.to_string(), shortcut, enabled, command }
}

impl SharkStreamApp {
    /// Where a point of the window is on the screen.
    fn on_screen(ctx: &egui::Context, point: Pos2) -> Pos2 {
        let window = ctx.input(|input| input.viewport().inner_rect).map(|rect| rect.min).unwrap_or(Pos2::ZERO);
        window + point.to_vec2()
    }

    /// The menu to add a source, opening at `point` of the window.
    pub(super) fn open_add_menu(&mut self, ctx: &egui::Context, point: Pos2) {
        let mut entries = vec![Entry::Title(tr("Añadir fuente", "Add a source").to_string())];
        entries.extend(Kind::ALL.into_iter().map(|kind| item(kind.name(), "", true, Command::AddSource(kind))));
        self.menu = Some(OpenMenu { entries, at: Self::on_screen(ctx, point), target: None, frames: 0 });
    }

    /// The menu of a source on a canvas, opening at `point` of the window.
    pub(super) fn open_source_menu(&mut self, ctx: &egui::Context, point: Pos2, target: Target) {
        let Some(layer) = self.stage.as_ref().and_then(|stage| stage.layers().get(target.index)) else { return };
        let free = !layer.locked;
        let canvas = target.canvas.name().to_lowercase();
        let entries = vec![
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
            item(tr("Traer al frente", "Bring to front"), "", target.index > 0, Command::Front),
            item(tr("Enviar al fondo", "Send to back"), "", true, Command::Back),
            item(&trf("Ocultar en el lienzo {}", "Hide on the {} canvas", &[&canvas]), "", true, Command::Hide),
            item(if free { tr("Bloquear", "Lock") } else { tr("Desbloquear", "Unlock") }, "", true, Command::Lock),
            item(tr("Quitar", "Remove"), tr("Supr", "Del"), true, Command::Remove),
        ];
        self.menu = Some(OpenMenu { entries, at: Self::on_screen(ctx, point), target: Some(target), frames: 0 });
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
        let Some(index) = self.panel.selected else { return };
        let target = Target { index, canvas: self.panel.placing };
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
                self.run(command, Some(target));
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

    fn nudge(&mut self, target: Target, dx: f32, dy: f32) {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        let Some(layer) = stage.layers().get(target.index) else { return };
        if layer.locked {
            return;
        }
        let (width, height) = super::canvas_edit::canvas_size(target.canvas);
        let placement = layer.placement(target.canvas);
        let moved = Placement { x: placement.x + dx / width, y: placement.y + dy / height, ..placement };
        stage.place(engine, target.index, target.canvas, moved);
        stage.save();
    }

    /// Does a command of a menu or a key.
    fn run(&mut self, command: Command, target: Option<Target>) {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return };
        if let Command::AddSource(kind) = command {
            match stage.add_layer(engine, kind) {
                Ok(()) => self.panel.select(Some(0)),
                Err(message) => self.notice = Some(Notice::Failed(message)),
            }
            stage.save();
            return;
        }
        let Some(Target { index, canvas }) = target else { return };
        let Some(layer) = stage.layers().get(index) else { return };
        let (placement, transform, locked) = (layer.placement(canvas), layer.transform(canvas), layer.locked);
        let default_placement = layer.default_placement(canvas);
        let moves = !matches!(
            command,
            Command::CopyTransform | Command::Front | Command::Back | Command::Hide | Command::Lock | Command::Remove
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
                stage.move_layer_to_end(engine, index, true);
                self.panel.selected = Some(0);
            }
            Command::Back => {
                stage.move_layer_to_end(engine, index, false);
                self.panel.selected = Some(stage.layers().len().saturating_sub(1));
            }
            Command::Hide => stage.set_visible(engine, index, canvas, false),
            Command::Lock => stage.set_locked(index, !locked),
            Command::Remove => {
                stage.remove_layer(engine, index);
                self.panel.select(None);
            }
            Command::AddSource(_) => {}
        }
        stage.save();
    }
}
