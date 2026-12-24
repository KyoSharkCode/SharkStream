//! The pieces the screens are made of, with the look of SharkCut's own
//! (`Boton.qml`, `Pestana.qml`, `Deslizador.qml`…), as in the other applications
//! of the family.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Key, Layout, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, Ui,
};

use crate::icons;
use crate::theme;

/// Around whatever has the keyboard (reached with Tab): where Enter goes.
fn focus_ring(ui: &Ui, response: &Response) {
    if response.has_focus() {
        let ring = Stroke::new(1.0, theme::ACENTO);
        ui.painter().rect_stroke(response.rect.expand(2.0), theme::RADIO + 2.0, ring, StrokeKind::Inside);
    }
}

/// The pointer turns into a hand over what can be pressed.
fn pressable(response: Response, enabled: bool) -> Response {
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A row `height` tall as wide as there is room for, with everything centred on
/// the same line whatever its size.
pub fn bar<R>(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        content(ui)
    })
    .inner
}

/// The title of a block, in small capitals.
pub fn section(ui: &mut Ui, text: &str) -> Response {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme::bold(theme::TAM_TEXTO_PEQUENO))
            .color(theme::TEXTO_SECUNDARIO)
            .extra_letter_spacing(1.0),
    )
}

/// The label of a control, in small capitals.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    ui.label(caption_text(text))
}

pub fn caption_text(text: &str) -> RichText {
    RichText::new(text.to_uppercase())
        .font(theme::body(theme::TAM_TEXTO_PEQUENO))
        .color(theme::TEXTO_SECUNDARIO)
        .extra_letter_spacing(0.6)
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// The main action: raised, with the accent on border and text.
    Primary,
    /// Any other action: transparent with a quiet border.
    Plain,
    /// Ends something that is running (a recording, a stream).
    Stop,
}

/// A button with the style of the theme.
pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind, enabled: bool) -> Response {
    let accent = match kind {
        ButtonKind::Primary => Some(theme::ACENTO),
        ButtonKind::Plain => None,
        ButtonKind::Stop => Some(theme::ERROR),
    };
    let color = accent.unwrap_or(theme::TEXTO);
    let font = if accent.is_some() { theme::bold(theme::TAM_TEXTO) } else { theme::body(theme::TAM_TEXTO) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = vec2((galley.size().x + 28.0).max(72.0), theme::ALTO_BOTON);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let fade = if enabled { 1.0 } else { 0.4 };
        let fill = if enabled && response.is_pointer_button_down_on() {
            theme::BORDE
        } else if (enabled && response.hovered()) || accent.is_some() {
            theme::PANEL_ELEVADO
        } else {
            Color32::TRANSPARENT
        };
        let border = accent.unwrap_or(theme::BORDE).gamma_multiply(fade);
        ui.painter().rect(rect, theme::RADIO, fill.gamma_multiply(fade), Stroke::new(1.0, border), StrokeKind::Inside);
        let origin = rect.center() - galley.size() / 2.0;
        ui.painter().galley_with_override_text_color(origin, galley, color.gamma_multiply(fade));
    }
    focus_ring(ui, &response);
    pressable(response, enabled)
}

/// A quiet action written as text, underlined under the pointer.
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::body(theme::TAM_TEXTO), color);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(4.0, 8.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let origin = rect.center() - galley.size() / 2.0;
        let (width, height) = (galley.size().x, galley.size().y);
        ui.painter().galley(origin, galley, color);
        if response.hovered() {
            let y = origin.y + height + 0.5;
            ui.painter().line_segment([pos2(origin.x, y), pos2(origin.x + width, y)], Stroke::new(1.0, color));
        }
    }
    focus_ring(ui, &response);
    pressable(response, true)
}

/// A square button with only an icon, and what it does under the pointer.
pub fn icon_button(ui: &mut Ui, icon: &str, hint: &str, enabled: bool) -> Response {
    icon_button_colored(ui, icon, hint, enabled, None)
}

/// An icon button whose icon has its own colour while not hovered.
pub fn icon_button_colored(ui: &mut Ui, icon: &str, hint: &str, enabled: bool, own: Option<Color32>) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), sense);
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        if hovered {
            ui.painter().rect_filled(rect, theme::RADIO, theme::PANEL_ELEVADO);
        }
        let color = if !enabled {
            theme::TEXTO_SECUNDARIO.gamma_multiply(0.4)
        } else if hovered {
            theme::TEXTO
        } else {
            own.unwrap_or(theme::TEXTO_SECUNDARIO)
        };
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, color);
    }
    focus_ring(ui, &response);
    pressable(response.on_hover_text(hint), enabled)
}

/// A button with a border and only an icon, in the accent while it is `active`.
pub fn framed_icon_button(ui: &mut Ui, icon: &str, hint: &str, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(34.0, theme::ALTO_BOTON), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if response.is_pointer_button_down_on() {
            theme::BORDE
        } else if active || response.hovered() {
            theme::PANEL_ELEVADO
        } else {
            Color32::TRANSPARENT
        };
        let (border, color) = if active {
            (theme::ACENTO, theme::ACENTO)
        } else if response.hovered() {
            (theme::BORDE, theme::TEXTO)
        } else {
            (theme::BORDE, theme::TEXTO_SECUNDARIO)
        };
        ui.painter().rect(rect, theme::RADIO, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, color);
    }
    focus_ring(ui, &response);
    pressable(response.on_hover_text(hint), true)
}

/// A letter that is on or off (the H and V of each source).
pub fn letter_toggle(ui: &mut Ui, text: &str, on: bool, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (fill, border, color) = if on {
            (theme::ACENTO.gamma_multiply(0.18), theme::ACENTO, theme::ACENTO)
        } else {
            (Color32::TRANSPARENT, theme::BORDE, theme::TEXTO_DESACTIVADO)
        };
        ui.painter().rect(rect, theme::RADIO_MENU, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let font = if on { theme::bold(theme::TAM_TEXTO_PEQUENO) } else { theme::body(theme::TAM_TEXTO_PEQUENO) };
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font, color);
    }
    focus_ring(ui, &response);
    pressable(response.on_hover_text(hint), true)
}

/// A tab: one choice among a few.
pub fn tab(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (font, color) = if selected {
        (theme::bold(theme::TAM_TEXTO), theme::TEXTO)
    } else {
        (theme::body(theme::TAM_TEXTO), theme::TEXTO_SECUNDARIO)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, theme::ALTO_BOTON), Sense::click());
    if ui.is_rect_visible(rect) {
        if selected {
            let border = Stroke::new(1.0, theme::ACENTO);
            ui.painter().rect(rect, theme::RADIO, theme::PANEL_ELEVADO, border, StrokeKind::Inside);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, theme::RADIO, theme::PANEL_ELEVADO);
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    }
    focus_ring(ui, &response);
    pressable(response, true)
}

/// An on/off switch with its text to the left; both can be pressed.
pub fn switch(ui: &mut Ui, text: &str, on: &mut bool) -> Response {
    let (row, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, text));
    if ui.is_rect_visible(row) {
        let font = theme::body(theme::TAM_TEXTO);
        ui.painter().text(row.left_center(), egui::Align2::LEFT_CENTER, text, font, theme::TEXTO);
        let rect = Rect::from_center_size(pos2(row.right() - 19.0, row.center().y), vec2(38.0, 20.0));
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let (track, border, knob) = if *on {
            (theme::ACENTO.gamma_multiply(0.3), theme::ACENTO, theme::ACENTO)
        } else {
            (theme::FONDO, theme::BORDE, theme::TEXTO_SECUNDARIO)
        };
        let radius = CornerRadius::from(rect.height() / 2.0);
        ui.painter().rect(rect, radius, track, Stroke::new(1.0, border), StrokeKind::Inside);
        let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), how_on);
        ui.painter().circle_filled(pos2(x, rect.center().y), 6.0, knob);
    }
    focus_ring(ui, &response);
    pressable(response, true)
}

/// Which way a slider or a meter goes.
#[derive(Clone, Copy, PartialEq)]
pub enum Direction {
    /// From left to right.
    Across,
    /// From bottom to top.
    Up,
}

/// A slider `length` long. It moves with the mouse and, with the keyboard on it,
/// with the arrows, a `step` at a time.
pub fn slider(
    ui: &mut Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    length: f32,
    direction: Direction,
) -> Response {
    const KNOB: f32 = 7.0;
    let size = if direction == Direction::Up { vec2(18.0, length) } else { vec2(length, 22.0) };
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let (min, max) = (*range.start(), *range.end());
    // Where the knob is at each end.
    let (start, end) = if direction == Direction::Up {
        (pos2(rect.center().x, rect.bottom() - KNOB), pos2(rect.center().x, rect.top() + KNOB))
    } else {
        (pos2(rect.left() + KNOB, rect.center().y), pos2(rect.right() - KNOB, rect.center().y))
    };
    let mut new = *value;
    if let Some(pointer) = response.interact_pointer_pos() {
        let along = (pointer - start).dot((end - start).normalized()) / (end - start).length();
        new = ((min + (max - min) * along) / step).round() * step;
    }
    if response.has_focus() {
        // The arrows are for the slider, not for moving to the next control.
        let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
        ui.input(|input| {
            let presses = |key| input.num_presses(key) as f32;
            new += step * (presses(Key::ArrowUp) + presses(Key::ArrowRight));
            new -= step * (presses(Key::ArrowDown) + presses(Key::ArrowLeft));
        });
    }
    let new = new.clamp(min, max);
    if new != *value {
        *value = new;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), ""));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let along = if max > min { ((*value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
        let knob = start + (end - start) * along;
        painter.rect_filled(Rect::from_two_pos(start, end).expand(2.0), 2.0, theme::PANEL_ELEVADO);
        painter.rect_filled(Rect::from_two_pos(start, knob).expand(2.0), 2.0, theme::ACENTO);
        let color = if response.is_pointer_button_down_on() { theme::CABEZAL } else { theme::TEXTO };
        painter.circle(knob, KNOB, color, Stroke::new(1.0, theme::FONDO));
    }
    focus_ring(ui, &response);
    pressable(response, true)
}

/// Where a level meter turns yellow and red, as a fraction of the bar.
const METER_YELLOW: f32 = 40.0 / 60.0; // -20 dB
const METER_RED: f32 = 51.0 / 60.0; // -9 dB

/// A level meter, `level` from 0 (silence) to 1. Grey when muted.
pub fn meter(ui: &mut Ui, length: f32, thickness: f32, direction: Direction, level: f32, muted: bool) -> Response {
    let size = if direction == Direction::Up { vec2(thickness, length) } else { vec2(length, thickness) };
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, theme::RADIO_LISTA, theme::PANEL_ELEVADO);
        let level = level.clamp(0.0, 1.0);
        let segments = [
            (0.0, METER_YELLOW, theme::ACENTO),
            (METER_YELLOW, METER_RED, theme::AVISO),
            (METER_RED, 1.0, theme::ERROR),
        ];
        for (from, to, color) in segments {
            if level <= from {
                break;
            }
            let color = if muted { theme::TEXTO_DESACTIVADO } else { color };
            let to = level.min(to);
            let part = if direction == Direction::Up {
                let y = |fraction: f32| rect.bottom() - rect.height() * fraction;
                Rect::from_min_max(pos2(rect.left(), y(to)), pos2(rect.right(), y(from)))
            } else {
                let x = |fraction: f32| rect.left() + rect.width() * fraction;
                Rect::from_min_max(pos2(x(from), rect.top()), pos2(x(to), rect.bottom()))
            };
            painter.rect_filled(part, 2.0, color);
        }
    }
    response
}

/// Something going on now (live, recording): a dot and what it is, in bold.
pub fn status(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::bold(size), color);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(14.0, 0.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().circle_filled(pos2(rect.left() + 4.0, rect.center().y), 4.0, color);
        ui.painter().galley(pos2(rect.left() + 14.0, rect.top()), galley, color);
    }
    response
}
