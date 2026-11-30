//! The pieces the screens are made of: the buttons, the same as in
//! SharkTools (its `widgets.rs`), so the applications look like one family.

use eframe::egui::{pos2, vec2, Color32, CursorIcon, Response, Sense, Stroke, StrokeKind, Ui};

use crate::theme;

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    /// The main action: raised, with the accent on border and text.
    Primary,
    /// Any other action: transparent with a quiet border.
    #[allow(dead_code)]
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

/// A sound level meter: `level` from 0 (silence) to 1 (the loudest). Grey when
/// the sound is muted.
pub fn meter(ui: &mut Ui, width: f32, level: f32, muted: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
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
            let left = rect.left() + rect.width() * start;
            let right = rect.left() + rect.width() * level.min(end);
            let part = eframe::egui::Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
            painter.rect_filled(part, 2.0, color);
        }
    }
    response
}
