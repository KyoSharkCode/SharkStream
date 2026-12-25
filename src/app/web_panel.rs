//! The page of a web source in the column on the right: its link, a second one
//! for the vertical canvas if it has its own, and the box to add more links.

use eframe::egui::{self, Ui};
use serde_json::Value;

use sharkstream::groups::links_in;
use sharkstream::i18n::tr;
use sharkstream::scenes::{Canvas, Layer, BROWSER_HEIGHT, BROWSER_WIDTH};

use super::scenes_panel::{Action, PanelState};
use super::small;
use crate::theme;
use crate::widgets;

/// A page while it is written.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct WebDraft {
    index: usize,
    url: String,
    width: i64,
    height: i64,
}

impl WebDraft {
    fn new(index: usize, settings: Option<&Value>) -> WebDraft {
        let setting = |key: &str| settings.and_then(|settings| settings.get(key));
        let number = |key: &str, default: u32| setting(key).and_then(Value::as_i64).unwrap_or(i64::from(default));
        WebDraft {
            index,
            url: setting("url").and_then(Value::as_str).unwrap_or("").to_string(),
            width: number("width", BROWSER_WIDTH),
            height: number("height", BROWSER_HEIGHT),
        }
    }
}

/// The pages of the web source `index`. The changes reach the engine when the
/// text is done or the value is let go, since each one loads the page again.
pub(super) fn pages(ui: &mut Ui, state: &mut PanelState, layer: &Layer, index: usize, actions: &mut Vec<Action>) {
    let own = layer.vertical.is_some();
    widgets::caption(ui, if own { tr("Enlace horizontal", "Horizontal link") } else { tr("Enlace", "Link") });
    if let Some(text) = link_box(ui, state, index, Canvas::Horizontal, Some(&layer.settings)) {
        // Several links pasted at once: the first one is for this source.
        let links = links_in(&text);
        let first = links.first().cloned().unwrap_or(text);
        actions.push(Action::Text(index, Canvas::Horizontal, "url", first));
        if links.len() > 1 {
            actions.push(Action::MoreLinks(index, links[1..].join("\n")));
        }
    }
    if !own {
        ui.label(small(
            tr(
                "Pega el enlace de tu overlay (alertas, chat, metas…). Su fondo transparente se respeta.",
                "Paste the link of your overlay (alerts, chat, goals…). Its transparent background is kept.",
            ),
            theme::TEXTO_SECUNDARIO,
        ));
    }
    size_and_reload(ui, state, index, Canvas::Horizontal, &layer.settings, actions);

    ui.add_space(8.0);
    widgets::caption(ui, tr("Enlace vertical (opcional)", "Vertical link (optional)"));
    if let Some(text) = link_box(ui, state, index, Canvas::Vertical, layer.vertical.as_ref()) {
        let link = links_in(&text).first().cloned().unwrap_or(text);
        // The page starts with a size of its own.
        state.web[1] = None;
        actions.push(Action::VerticalLink(index, link));
    }
    match &layer.vertical {
        Some(settings) => {
            size_and_reload(ui, state, index, Canvas::Vertical, settings, actions);
            // Heard by itself, it does not go through the engine.
            let mut heard = !settings.get("reroute_audio").and_then(Value::as_bool).unwrap_or(false);
            if widgets::switch(ui, tr("Que suene también", "Heard too"), &mut heard)
                .on_hover_text(tr(
                    "Apagado, solo suena la página horizontal: así las alertas no suenan dos veces.",
                    "Off, only the horizontal page is heard: that way the alerts do not sound twice.",
                ))
                .changed()
            {
                actions.push(Action::Flag(index, Canvas::Vertical, "reroute_audio", !heard));
            }
        }
        None => {
            ui.label(small(
                tr(
                    "Si tu overlay tiene versión vertical, pégala aquí. Vacío, los dos lienzos usan el mismo enlace.",
                    "If your overlay has a vertical version, paste it here. Empty, both canvases use the same link.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
        }
    }

    if layer.group == 0 {
        ui.add_space(8.0);
        widgets::caption(ui, tr("Más enlaces en esta fuente", "More links in this source"));
        if let Some(text) = more_links(ui, &mut state.links) {
            actions.push(Action::MoreLinks(index, text));
        }
    }
}

/// What is being written for the page of `canvas`, starting from `settings`.
fn draft<'a>(state: &'a mut PanelState, canvas: Canvas, saved: &WebDraft) -> &'a mut WebDraft {
    let draft = state.web[canvas.index() as usize].get_or_insert_with(|| saved.clone());
    if draft.index != saved.index {
        *draft = saved.clone();
    }
    draft
}

/// The box of a link. Returns the new one when the box is left.
fn link_box(
    ui: &mut Ui,
    state: &mut PanelState,
    index: usize,
    canvas: Canvas,
    settings: Option<&Value>,
) -> Option<String> {
    let saved = WebDraft::new(index, settings);
    let draft = draft(state, canvas, &saved);
    let response = ui.add(
        egui::TextEdit::singleline(&mut draft.url)
            .id_salt(("enlace", canvas.index()))
            .hint_text("https://…")
            .align(egui::Align2::LEFT_CENTER)
            .desired_width(f32::INFINITY),
    );
    let text = draft.url.trim();
    if response.has_focus() || text == saved.url {
        return None;
    }
    let text = text.to_string();
    // From now on the box shows what the source has.
    state.web[canvas.index() as usize] = None;
    Some(text)
}

fn size_and_reload(
    ui: &mut Ui,
    state: &mut PanelState,
    index: usize,
    canvas: Canvas,
    settings: &Value,
    actions: &mut Vec<Action>,
) {
    let saved = WebDraft::new(index, Some(settings));
    let draft = draft(state, canvas, &saved);
    let mut done = true;
    ui.add_space(4.0);
    widgets::caption(ui, tr("Tamaño de la página", "Page size"));
    ui.horizontal(|ui| {
        for (value, end) in [(&mut draft.width, " ×"), (&mut draft.height, " px")] {
            let response = ui.add(egui::DragValue::new(value).range(16..=4096).speed(2.0));
            done &= !response.dragged() && !response.has_focus();
            ui.label(small(end, theme::TEXTO_SECUNDARIO));
        }
    });
    let sizes = match canvas {
        Canvas::Horizontal => [(1920, 1080), (2560, 1440), (1280, 720), (1080, 1920)],
        Canvas::Vertical => [(1080, 1920), (1440, 2560), (720, 1280), (1920, 1080)],
    };
    ui.horizontal_wrapped(|ui| {
        for (width, height) in sizes {
            if widgets::text_button(ui, &format!("{width}×{height}"), theme::ACENTO).clicked() {
                (draft.width, draft.height) = (width, height);
            }
        }
    });
    if done && draft.width != saved.width {
        actions.push(Action::Number(index, canvas, "width", draft.width));
    }
    if done && draft.height != saved.height {
        actions.push(Action::Number(index, canvas, "height", draft.height));
    }
    if widgets::text_button(ui, tr("Recargar la página", "Reload the page"), theme::ACENTO)
        .on_hover_text(tr("Por si el overlay se quedó atascado.", "In case the overlay got stuck."))
        .clicked()
    {
        actions.push(Action::Press(index, canvas, "refreshnocache"));
    }
}

/// The box to add several links at once. Returns them when they are given.
pub(super) fn more_links(ui: &mut Ui, text: &mut String) -> Option<String> {
    ui.add(
        egui::TextEdit::multiline(text)
            .id_salt("mas-enlaces")
            .hint_text(tr("Uno por línea", "One per line"))
            .margin(egui::Margin::symmetric(8, 6))
            .desired_rows(3)
            .desired_width(f32::INFINITY),
    );
    let count = links_in(text).len();
    ui.label(small(
        tr(
            "Cada enlace tendrá su sitio y su tamaño, y en la lista serán una sola fila.",
            "Each link will have its place and its size, and in the list they will be a single row.",
        ),
        theme::TEXTO_SECUNDARIO,
    ));
    let label = match count {
        0 | 1 => tr("Añadir", "Add").to_string(),
        _ => format!("{} ({count})", tr("Añadir", "Add")),
    };
    let added = widgets::button(ui, &label, widgets::ButtonKind::Plain, count > 0).clicked();
    added.then(|| std::mem::take(text))
}
