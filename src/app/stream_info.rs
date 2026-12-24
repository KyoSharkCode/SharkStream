//! The stream information on Twitch (title, category and tags), in the column
//! on the right.

use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Key, Modifiers, RichText, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::twitch::channel::{parse_tags, Category, Channel, TITLE_LIMIT};

use super::{panel_frame, small, Account, SharkStreamApp};
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// How long after the last letter the categories are looked for.
const TYPING_PAUSE: Duration = Duration::from_millis(350);
/// Right after a change Twitch may still answer with what there was before.
const SETTLING: Duration = Duration::from_secs(10);

/// What is written in the panel.
#[derive(Debug, Clone, Default, PartialEq)]
struct Draft {
    title: String,
    category: Category,
    /// What is written in the box of the category.
    category_text: String,
    tags: String,
}

impl Draft {
    fn of(channel: &Channel) -> Draft {
        Draft {
            title: channel.title.clone(),
            category: channel.category.clone(),
            category_text: channel.category.name.clone(),
            tags: channel.tags.join(", "),
        }
    }

    /// The channel as written, or what is wrong with it.
    fn channel(&self) -> Result<Channel, String> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(tr("El título no puede quedar vacío.", "The title cannot be empty.").to_string());
        }
        Ok(Channel { title: title.to_string(), category: self.category.clone(), tags: parse_tags(&self.tags)? })
    }
}

/// The list of categories under its box.
#[derive(Default)]
struct Search {
    open: bool,
    /// When the text was last changed, until it is looked for.
    typed: Option<Instant>,
    /// What was asked to Twitch last.
    asked: String,
    found: Option<Result<Vec<Category>, String>>,
    highlighted: usize,
}

#[derive(Default)]
pub(super) struct StreamInfo {
    /// What Twitch has.
    known: Option<Channel>,
    draft: Draft,
    search: Search,
    /// Asked to Twitch, and not answered yet.
    loading: bool,
    saving: bool,
    error: Option<String>,
    saved: Option<Instant>,
    /// It was changed from somewhere else: when to read it again.
    reload: Option<Instant>,
}

impl StreamInfo {
    pub(super) fn on_loaded(&mut self, result: Result<Channel, String>) {
        self.loading = false;
        match result {
            Ok(channel) => {
                // What is being written is not lost.
                if !self.changed() {
                    self.draft = Draft::of(&channel);
                }
                self.known = Some(channel);
                self.error = None;
            }
            Err(message) => self.error = Some(message),
        }
    }

    pub(super) fn on_changed_elsewhere(&mut self) {
        if !self.saving && self.saved.is_none_or(|saved| saved.elapsed() > SETTLING) {
            self.reload = Some(Instant::now() + Duration::from_secs(2));
        }
    }

    /// `from_outside`: it was not asked with the button of the panel.
    pub(super) fn on_saved(&mut self, result: Result<Channel, String>, from_outside: bool) {
        self.saving = false;
        match result {
            Ok(channel) => {
                // What is being written in the panel meanwhile is not lost.
                if !from_outside || !self.changed() {
                    self.draft = Draft::of(&channel);
                }
                self.known = Some(channel);
                self.error = None;
                self.saved = Some(Instant::now());
            }
            Err(message) => self.error = Some(message),
        }
    }

    pub(super) fn on_categories(&mut self, query: &str, found: Result<Vec<Category>, String>) {
        // The answer to something written before is not of use any more.
        if query == self.search.asked {
            self.search.found = Some(found);
            self.search.highlighted = 0;
        }
    }

    /// What Twitch has, once it is read.
    pub(super) fn known(&self) -> Option<&Channel> {
        self.known.as_ref()
    }

    fn changed(&self) -> bool {
        self.known.as_ref().is_some_and(|known| {
            let same = self.draft.channel().as_ref() == Ok(known);
            !same && self.draft != Draft::of(known)
        })
    }
}

impl SharkStreamApp {
    pub(super) fn load_channel(&mut self) {
        self.info.loading = true;
        self.info.error = None;
        self.twitch.request_channel();
    }

    /// Reads the information again when it was changed from somewhere else.
    pub(super) fn follow_channel(&mut self) {
        if self.info.reload.is_some_and(|at| Instant::now() >= at) {
            self.info.reload = None;
            self.load_channel();
        }
    }

    pub(super) fn stream_information(&mut self, ui: &mut Ui) {
        panel_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tr("Información del directo", "Stream information"));
            ui.add_space(4.0);
            match self.account {
                _ if self.login().is_some() => self.channel_fields(ui),
                Account::Checking => {
                    ui.label(small(tr("Comprobando la cuenta…", "Checking the account…"), theme::TEXTO_SECUNDARIO));
                }
                _ => {
                    ui.label(small(
                        tr(
                            "Conecta tu cuenta de Twitch para cambiar desde aquí el título, la categoría y las etiquetas.",
                            "Connect your Twitch account to change the title, the category and the tags from here.",
                        ),
                        theme::TEXTO_SECUNDARIO,
                    ));
                    if widgets::text_button(ui, tr("Conectar la cuenta", "Connect the account"), theme::ACENTO).clicked()
                    {
                        self.open_account();
                    }
                }
            }
        });
    }

    fn channel_fields(&mut self, ui: &mut Ui) {
        let info = &mut self.info;
        if info.known.is_none() {
            match &info.error {
                Some(error) => {
                    ui.label(small(error, theme::ERROR));
                    if widgets::text_button(ui, tr("Reintentar", "Try again"), theme::ACENTO).clicked() {
                        self.load_channel();
                    }
                }
                None => {
                    ui.label(small(tr("Leyendo el canal…", "Reading the channel…"), theme::TEXTO_SECUNDARIO));
                }
            }
            return;
        }

        for text in [&info.draft.title, &info.draft.tags] {
            theme::prepare_for(ui.ctx(), text);
        }
        let left = TITLE_LIMIT.saturating_sub(info.draft.title.chars().count());
        widgets::bar(ui, 14.0, |ui| {
            widgets::caption(ui, tr("Título", "Title"));
            if left <= 20 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(small(left.to_string(), theme::TEXTO_SECUNDARIO))
                        .on_hover_text(tr("Letras que quedan", "Letters left"));
                });
            }
        });
        // The title goes in several rows but is a single line.
        ui.add(
            egui::TextEdit::multiline(&mut info.draft.title)
                .desired_rows(2)
                .return_key(None)
                .char_limit(TITLE_LIMIT)
                .desired_width(f32::INFINITY),
        );
        if info.draft.title.contains(['\n', '\r']) {
            info.draft.title = info.draft.title.split(['\n', '\r']).collect::<Vec<_>>().join(" ");
        }
        ui.add_space(4.0);

        widgets::caption(ui, tr("Categoría", "Category"));
        if let Some(query) = category_box(ui, &mut info.draft, &mut info.search) {
            self.twitch.search_categories(query);
        }
        ui.add_space(4.0);

        widgets::caption(ui, tr("Etiquetas", "Tags"));
        ui.add(
            egui::TextEdit::singleline(&mut info.draft.tags)
                .hint_text(tr("Separadas por comas", "Separated by commas"))
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);

        let changed = info.changed();
        let written = info.draft.channel();
        // While it is right only what Twitch said is shown.
        if let (true, Err(problem)) = (changed, &written) {
            ui.label(small(problem, theme::AVISO));
        } else if let Some(error) = &info.error {
            ui.label(small(error, theme::ERROR));
        }
        let searching = info.search.open;
        let mut save = None;
        widgets::bar(ui, theme::ALTO_BOTON, |ui| {
            let ready = changed && !info.saving && !searching && written.is_ok();
            let text =
                if info.saving { tr("Guardando…", "Saving…") } else { tr("Guardar en Twitch", "Save on Twitch") };
            if widgets::button(ui, text, ButtonKind::Primary, ready).clicked() {
                save = written.ok();
            }
            if changed && !info.saving {
                if widgets::text_button(ui, tr("Deshacer", "Undo"), theme::TEXTO_SECUNDARIO).clicked() {
                    if let Some(known) = &info.known {
                        info.draft = Draft::of(known);
                    }
                    info.search = Search::default();
                    info.error = None;
                }
            } else if info.saved.is_some_and(|saved| saved.elapsed() < Duration::from_secs(4)) {
                ui.label(small(tr("Guardado", "Saved"), theme::OK));
            }
        });
        if let Some(channel) = save {
            let _ = self.save_information(channel);
        }
    }

    /// Changes the information on Twitch. The answer arrives in `on_saved`.
    pub(super) fn save_information(&mut self, channel: Channel) -> Result<(), String> {
        if self.info.saving {
            return Err(tr("Todavía se está guardando otro cambio.", "Another change is still being saved.").into());
        }
        self.info.saving = true;
        self.info.error = None;
        self.twitch.save_channel(channel);
        Ok(())
    }
}

/// The box of the category, with the ones Twitch has under it while something
/// is written. Returns what to look for, once the writing pauses.
fn category_box(ui: &mut Ui, draft: &mut Draft, search: &mut Search) -> Option<String> {
    // The arrows go over the list, not over the text.
    let mut step = 0;
    if search.open {
        ui.input_mut(|input| {
            step += input.consume_key(Modifiers::NONE, Key::ArrowDown) as isize;
            step -= input.consume_key(Modifiers::NONE, Key::ArrowUp) as isize;
        });
    }
    let field = ui.add(
        egui::TextEdit::singleline(&mut draft.category_text)
            .hint_text(tr("Busca un juego o una categoría", "Look for a game or a category"))
            .align(egui::Align2::LEFT_CENTER)
            .desired_width(f32::INFINITY),
    );
    let mut query = None;
    if field.changed() {
        search.open = !draft.category_text.trim().is_empty();
        search.typed = search.open.then(Instant::now);
        if !search.open {
            // An empty box: no category.
            draft.category = Category::default();
        }
    }
    if search.typed.is_some_and(|typed| typed.elapsed() >= TYPING_PAUSE) {
        search.typed = None;
        let text = draft.category_text.trim().to_string();
        if text != search.asked || !matches!(search.found, Some(Ok(_))) {
            search.asked = text.clone();
            search.found = None;
            query = Some(text);
        }
    }
    if !search.open {
        return query;
    }

    let found: &[Category] = match &search.found {
        Some(Ok(found)) if search.typed.is_none() => found,
        _ => &[],
    };
    let last = found.len().saturating_sub(1);
    search.highlighted = search.highlighted.saturating_add_signed(step).min(last);
    let mut chosen = None;
    let popup = egui::Popup::from_response(&field)
        .open(true)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .width(field.rect.width())
        .show(|ui| {
            ui.set_width(field.rect.width() - 14.0);
            if found.is_empty() {
                let (text, color) = match &search.found {
                    Some(Err(error)) if search.typed.is_none() => (error.clone(), theme::ERROR),
                    Some(Ok(_)) if search.typed.is_none() => (
                        trf("No hay ninguna categoría «{}».", "There is no category “{}”.", &[&search.asked]),
                        theme::TEXTO_SECUNDARIO,
                    ),
                    _ => (tr("Buscando…", "Searching…").to_string(), theme::TEXTO_SECUNDARIO),
                };
                ui.label(small(text, color));
                return;
            }
            let height = (found.len() as f32 * 28.0).min(224.0);
            egui::ScrollArea::vertical().id_salt("categorias").min_scrolled_height(height).max_height(height).show(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (index, category) in found.iter().enumerate() {
                        let response = category_row(ui, &category.name, index == search.highlighted);
                        if index == search.highlighted && step != 0 {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            chosen = Some(category.clone());
                        }
                    }
                },
            );
        });
    let (enter, escape, pressed, pointer) = ui.input(|input| {
        let pointer = &input.pointer;
        (input.key_pressed(Key::Enter), input.key_pressed(Key::Escape), pointer.any_pressed(), pointer.interact_pos())
    });
    if field.lost_focus() && enter {
        chosen = chosen.or_else(|| found.get(search.highlighted).cloned());
    }
    let on_list = popup.is_some_and(|popup| pointer.is_some_and(|at| popup.response.rect.contains(at)));
    let left = field.lost_focus() && !on_list && !ui.input(|input| input.pointer.any_down());
    let elsewhere = pressed && !on_list && !field.contains_pointer();
    if let Some(category) = chosen {
        draft.category_text = category.name.clone();
        draft.category = category;
        search.open = false;
    } else if escape || elsewhere || left {
        // Nothing was chosen: the one there was.
        draft.category_text = draft.category.name.clone();
        search.open = false;
    }
    if !search.open {
        search.typed = None;
    }
    query
}

fn category_row(ui: &mut Ui, name: &str, highlighted: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if highlighted || response.hovered() {
            ui.painter().rect_filled(rect, theme::RADIO_LISTA, theme::BORDE);
        }
        let mut text = egui::text::LayoutJob::simple_singleline(
            name.to_string(),
            theme::body(theme::TAM_TEXTO),
            if highlighted { theme::ACENTO } else { theme::TEXTO },
        );
        text.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 16.0);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(text));
        let origin = egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(origin, galley, theme::TEXTO);
    }
    response.on_hover_text(RichText::new(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(title: &str) -> Channel {
        Channel {
            title: title.into(),
            category: Category { id: "1".into(), name: "Portal".into() },
            tags: vec!["VTuber".into(), "Español".into()],
        }
    }

    #[test]
    fn what_twitch_has_is_not_a_change() {
        let mut info = StreamInfo::default();
        assert!(!info.changed());
        info.on_loaded(Ok(channel("Hola")));
        assert_eq!(info.draft.tags, "VTuber, Español");
        assert!(!info.changed());
        // Written in another way, it is still the same.
        info.draft.tags = "VTuber Español,".into();
        info.draft.title = "Hola ".into();
        assert!(!info.changed());
        info.draft.title = "Hola a todos".into();
        assert!(info.changed());
    }

    #[test]
    fn what_is_being_written_is_not_lost() {
        let mut info = StreamInfo::default();
        info.on_loaded(Ok(channel("Uno")));
        info.draft.title = "Mío".into();
        info.on_loaded(Ok(channel("Dos")));
        assert_eq!(info.draft.title, "Mío");
        info.on_saved(Ok(channel("Mío")), false);
        assert!(!info.changed());
        // What Twitch says of the change just made is not read again.
        info.on_changed_elsewhere();
        assert!(info.reload.is_none());
    }

    #[test]
    fn a_change_from_outside_does_not_lose_what_is_being_written() {
        let mut info = StreamInfo::default();
        info.on_loaded(Ok(channel("Uno")));
        info.on_saved(Ok(channel("Dos")), true);
        assert_eq!(info.draft.title, "Dos");
        info.draft.title = "Mío".into();
        info.on_saved(Ok(channel("Tres")), true);
        assert_eq!(info.draft.title, "Mío");
        assert!(info.changed());
    }

    #[test]
    fn an_empty_title_is_not_sent() {
        let mut info = StreamInfo::default();
        info.on_loaded(Ok(channel("Uno")));
        info.draft.title = "  ".into();
        assert!(info.changed());
        assert!(info.draft.channel().is_err());
    }

    #[test]
    fn a_late_answer_is_ignored() {
        let mut info = StreamInfo::default();
        info.search.asked = "portal".into();
        info.on_categories("por", Ok(Vec::new()));
        assert!(info.search.found.is_none());
        info.on_categories("portal", Ok(Vec::new()));
        assert!(info.search.found.is_some());
    }
}
