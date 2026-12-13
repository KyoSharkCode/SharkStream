//! The pieces the screens are made of: the buttons, the same as in
//! SharkTools (its `widgets.rs`), so the applications look like one family.

use eframe::egui::{pos2, vec2, Color32, CursorIcon, Response, Sense, Stroke, StrokeKind, Ui};

use crate::icons::{self, Icon};
use crate::theme;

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
    let size = vec2((galley.size().x + 28.0).max(72.0), 32.0);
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
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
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
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Where a level meter turns yellow and red, as a fraction of the bar.
const METER_YELLOW: f32 = 40.0 / 60.0; // -20 dB
const METER_RED: f32 = 51.0 / 60.0; // -9 dB

/// A small square button with a symbol (+, ▲, ▼…) and what it does under the
/// pointer.
pub fn icon_button(ui: &mut Ui, icon: Icon, hint: &str, enabled: bool) -> Response {
    icon_button_colored(ui, icon, hint, enabled, None)
}

/// An icon button whose icon has its own colour while not hovered.
pub fn icon_button_colored(ui: &mut Ui, icon: Icon, hint: &str, enabled: bool, own: Option<Color32>) -> Response {
    let size = vec2(28.0, 28.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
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
        icons::paint(ui.painter(), rect.center(), 14.0, icon, color);
    }
    let response = response.on_hover_text(hint);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A small chip that is on or off (the H and V of each source).
pub fn chip(ui: &mut Ui, text: &str, on: bool, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (fill, border, color) = if on {
            (theme::ACENTO.gamma_multiply(0.18), theme::ACENTO, theme::ACENTO)
        } else {
            (Color32::TRANSPARENT, theme::BORDE, theme::TEXTO_SECUNDARIO.gamma_multiply(0.7))
        };
        ui.painter().rect(rect, 4.0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let font = if on { theme::bold(theme::TAM_TEXTO_PEQUENO) } else { theme::body(theme::TAM_TEXTO_PEQUENO) };
        ui.painter().text(rect.center(), eframe::egui::Align2::CENTER_CENTER, text, font, color);
    }
    response.on_hover_text(hint).on_hover_cursor(CursorIcon::PointingHand)
}

/// A vertical level meter, `level` from 0 (silence) to 1. Grey when muted.
pub fn vertical_meter(ui: &mut Ui, height: f32, level: f32, muted: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(8.0, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, theme::PANEL_ELEVADO);
        let level = level.clamp(0.0, 1.0);
        let segments = [
            (0.0, METER_YELLOW, theme::ACENTO),
            (METER_YELLOW, METER_RED, theme::AVISO),
            (METER_RED, 1.0, theme::ERROR),
        ];
        for (start, end, color) in segments {
            if level <= start {
                break;
            }
            let color = if muted { theme::TEXTO_SECUNDARIO.gamma_multiply(0.5) } else { color };
            let bottom = rect.bottom() - rect.height() * start;
            let top = rect.bottom() - rect.height() * level.min(end);
            let part = eframe::egui::Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), bottom));
            painter.rect_filled(part, 2.0, color);
        }
    }
    response
}
