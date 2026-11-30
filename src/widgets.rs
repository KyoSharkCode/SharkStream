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
}

/// A button with the style of the theme.
pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind, enabled: bool) -> Response {
    let accent = match kind {
        ButtonKind::Primary => Some(theme::ACENTO),
        ButtonKind::Plain => None,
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

