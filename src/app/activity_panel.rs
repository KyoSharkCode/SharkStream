//! The activity of the channel, under the vertical canvas: who follows,
//! subscribes, sends bits, raids or redeems channel points.

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::text::LayoutJob;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Rect, Sense, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::twitch::activity::{Activity, Listening, What};

use super::{panel_frame, small, Account, SharkStreamApp};
use crate::widgets::{self, ButtonKind};
use crate::{icons, theme};

/// How many are kept.
const LIMIT: usize = 200;

pub(super) struct ActivityList {
    /// The latest first.
    items: Vec<Activity>,
    pub(super) state: Listening,
}

impl Default for ActivityList {
    fn default() -> Self {
        ActivityList { items: Vec::new(), state: Listening::Connecting }
    }
}

impl ActivityList {
    /// Adds what is new. After a cut the last followers are read again: the ones
    /// already in the list are not repeated.
    pub(super) fn add(&mut self, new: Vec<Activity>) {
        for activity in new {
            // Two equal gifts in the same second are two; a follow is only one.
            if activity.what != What::Follow || !self.items.contains(&activity) {
                self.items.push(activity);
            }
        }
        self.items.sort_by_key(|activity| std::cmp::Reverse(activity.at));
        self.items.truncate(LIMIT);
    }
}

impl SharkStreamApp {
    pub(super) fn activity(&mut self, ui: &mut Ui) {
        let mut allow = false;
        panel_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let connected = self.login().is_some();
            widgets::bar(ui, 14.0, |ui| {
                widgets::section(ui, tr("Actividad", "Activity"));
                let state = match self.activity.state {
                    Listening::Connecting => tr("Conectando…", "Connecting…"),
                    Listening::Retrying => tr("Reconectando…", "Reconnecting…"),
                    Listening::Yes | Listening::NeedsPermission => "",
                };
                if connected && !state.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(small(state, theme::AVISO));
                    });
                }
            });
            ui.add_space(4.0);
            if self.activity.state == Listening::NeedsPermission && connected {
                ui.label(small(
                    tr(
                        "Para verla aquí, Twitch te pide aprobar un permiso nuevo. Solo hace falta una vez.",
                        "To see it here, Twitch asks you to approve a new permission. Only once.",
                    ),
                    theme::TEXTO_SECUNDARIO,
                ));
                ui.add_space(4.0);
                allow = widgets::button(ui, tr("Dar permiso", "Give permission"), ButtonKind::Primary, true).clicked();
            } else if self.activity.items.is_empty() {
                let text = if !connected && !matches!(self.account, Account::Checking) {
                    tr(
                        "Conecta tu cuenta de Twitch para ver aquí seguidores, suscripciones, bits, raids y canjes.",
                        "Connect your Twitch account to see follows, subscriptions, bits, raids and redemptions here.",
                    )
                } else {
                    tr(
                        "Aquí saldrán los seguidores, las suscripciones, los bits, los raids y los canjes.",
                        "Follows, subscriptions, bits, raids and redemptions will show here.",
                    )
                };
                ui.label(small(text, theme::TEXTO_SECUNDARIO));
            } else {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs() as i64);
                egui::ScrollArea::vertical().id_salt("actividad").auto_shrink([false, false]).show(ui, |ui| {
                    // Room for the scroll bar.
                    ui.set_max_width(ui.available_width() - 10.0);
                    for activity in &self.activity.items {
                        row(ui, activity, now);
                    }
                });
            }
        });
        if allow {
            // The code to approve is shown in the settings.
            self.open_account();
            self.account_error = None;
            self.twitch.connect();
        }
    }
}

/// One thing that happened: its icon, what it was and how long ago.
fn row(ui: &mut Ui, activity: &Activity, now: i64) {
    let (icon, color) = look(&activity.what);
    let who = if activity.who.is_empty() { tr("Anónimo", "Anonymous") } else { &activity.who };
    let told = told(&activity.what);
    let message = message(&activity.what);
    for text in [who, &told, message.unwrap_or_default()] {
        theme::prepare_for(ui.ctx(), text);
    }
    let layout = |text: &str, font: FontId, color: Color32, width: f32, rows: usize| {
        let mut job = LayoutJob::simple(text.to_string(), font, color, width);
        job.wrap.max_rows = rows;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let (body, small) = (theme::body(theme::TAM_TEXTO), theme::body(theme::TAM_TEXTO_PEQUENO));

    let width = ui.available_width();
    let left = 24.0;
    let time = layout(&ago(now - activity.at), small.clone(), theme::TEXTO_SECUNDARIO, f32::INFINITY, 1);
    let first_line = width - left - time.size().x - 8.0;
    let name = layout(who, theme::bold(theme::TAM_TEXTO), theme::TEXTO, first_line, 1);
    let mut what = layout(&told, body.clone(), theme::TEXTO, f32::INFINITY, 1);
    // What does not fit after the name goes under it.
    let beside = name.size().x + 5.0 + what.size().x <= first_line;
    if !beside {
        what = layout(&told, body, theme::TEXTO, width - left, 3);
    }
    let message = message.map(|message| layout(message, small, theme::TEXTO_SECUNDARIO, width - left, 3));

    let line = name.size().y;
    let height = line
        + if beside { 0.0 } else { what.size().y }
        + message.as_ref().map_or(0.0, |message| message.size().y + 2.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let middle = rect.top() + line / 2.0;
        let icon_rect = Rect::from_center_size(pos2(rect.left() + 8.0, middle), vec2(16.0, 16.0));
        icons::paint(painter, icon_rect, icon, color);
        painter.galley(pos2(rect.right() - time.size().x, middle - time.size().y / 2.0), time, theme::TEXTO_SECUNDARIO);
        let mut at = rect.min + vec2(left, 0.0);
        let after_name = at + vec2(name.size().x + 5.0, 0.0);
        let elided = name.elided;
        painter.galley(at, name, theme::TEXTO);
        at.y += line;
        if beside {
            painter.galley(after_name, what, theme::TEXTO);
        } else {
            let below = at;
            at.y += what.size().y;
            painter.galley(below, what, theme::TEXTO);
        }
        if let Some(message) = message {
            painter.galley(at + vec2(0.0, 2.0), message, theme::TEXTO_SECUNDARIO);
        }
        if elided {
            response.on_hover_text(who);
        }
    }
}

fn look(what: &What) -> (&'static str, Color32) {
    match what {
        What::Follow => ("corazon", theme::TEXTO_SECUNDARIO),
        What::Subscription { .. } | What::Resubscription { .. } => ("estrella", theme::ACENTO),
        What::Gifts { .. } => ("regalo", theme::ACENTO),
        What::Bits { .. } => ("gema", theme::ACENTO),
        What::Raid { .. } => ("grupo", theme::ACENTO),
        What::Redemption { .. } => ("canje", theme::TEXTO_SECUNDARIO),
    }
}

/// What someone did, to go after their name.
fn told(what: &What) -> String {
    // The first tier is the usual one: it is not said.
    let tier = |tier: &u8| {
        if *tier > 1 {
            trf(" (nivel {})", " (tier {})", &[&tier.to_string()])
        } else {
            String::new()
        }
    };
    match what {
        What::Follow => tr("te sigue", "followed you").to_string(),
        What::Subscription { tier: level } => format!("{}{}", tr("se suscribió", "subscribed"), tier(level)),
        What::Resubscription { tier: level, months, .. } => {
            let text = if *months == 1 {
                tr("lleva 1 mes de suscripción", "has subscribed for 1 month").to_string()
            } else {
                trf("lleva {} meses de suscripción", "has subscribed for {} months", &[&months.to_string()])
            };
            text + &tier(level)
        }
        What::Gifts { tier: level, total } => {
            let text = if *total == 1 {
                tr("regaló una suscripción", "gifted a subscription").to_string()
            } else {
                trf("regaló {} suscripciones", "gifted {} subscriptions", &[&total.to_string()])
            };
            text + &tier(level)
        }
        What::Bits { bits: 1, .. } => tr("envió 1 bit", "sent 1 bit").to_string(),
        What::Bits { bits, .. } => trf("envió {} bits", "sent {} bits", &[&bits.to_string()]),
        What::Raid { viewers: 1 } => tr("llegó en raid con 1 persona", "raided with 1 viewer").to_string(),
        What::Raid { viewers } => {
            trf("llegó en raid con {} personas", "raided with {} viewers", &[&viewers.to_string()])
        }
        What::Redemption { reward, .. } => trf("canjeó «{}»", "redeemed “{}”", &[reward]),
    }
}

fn message(what: &What) -> Option<&str> {
    match what {
        What::Resubscription { message, .. } | What::Bits { message, .. } | What::Redemption { message, .. } => {
            Some(message.as_str()).filter(|message| !message.is_empty())
        }
        _ => None,
    }
}

/// How long ago, short.
fn ago(seconds: i64) -> String {
    match seconds {
        ..60 => tr("ahora", "now").to_string(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn follow(at: i64, who: &str) -> Activity {
        Activity { at, who: who.into(), what: What::Follow }
    }

    #[test]
    fn the_latest_goes_first_and_nobody_twice() {
        let mut list = ActivityList::default();
        list.add(vec![follow(30, "c"), follow(20, "b")]);
        list.add(vec![follow(40, "d"), follow(30, "c"), follow(20, "b"), follow(10, "a")]);
        assert_eq!(list.items.iter().map(|item| item.who.as_str()).collect::<Vec<_>>(), ["d", "c", "b", "a"]);
        let bits = Activity { at: 50, who: "e".into(), what: What::Bits { bits: 1, message: String::new() } };
        list.add(vec![bits.clone(), bits]);
        assert_eq!(list.items.len(), 6);
        list.add((0..300).map(|at| follow(100 + at, "x")).collect());
        assert_eq!((list.items.len(), list.items[0].at), (LIMIT, 399));
    }

    #[test]
    fn says_how_long_ago() {
        assert_eq!(ago(-5), "ahora");
        assert_eq!(ago(59), "ahora");
        assert_eq!(ago(60), "1 min");
        assert_eq!(ago(3 * 3600 + 100), "3 h");
        assert_eq!(ago(2 * 86_400), "2 d");
    }

    #[test]
    fn says_what_happened() {
        assert_eq!(told(&What::Subscription { tier: 1 }), "se suscribió");
        assert_eq!(told(&What::Gifts { tier: 2, total: 5 }), "regaló 5 suscripciones (nivel 2)");
        assert_eq!(
            told(&What::Redemption { reward: "Hidrátate".into(), message: String::new() }),
            "canjeó «Hidrátate»"
        );
    }
}
