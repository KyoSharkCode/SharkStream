//! The stream on Twitch and the account it goes out with.

use std::time::{Duration, Instant};

use eframe::egui::{RichText, Ui};

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::twitch::Event;

use super::activity_panel::ActivityList;
use super::stream_info::StreamInfo;
use super::{clock, decimal, open_page, Notice, Page, SharkStreamApp};
use crate::engine::StreamState;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// The Twitch account, as far as the window knows.
pub enum Account {
    /// Looking at the saved session.
    Checking,
    NotConnected,
    /// Waiting for the person to approve `code` on the Twitch website.
    Waiting {
        code: String,
        page: String,
    },
    Connected {
        login: String,
    },
}

/// Where the stream is.
pub enum Live {
    Off,
    /// Asking Twitch for the stream key.
    FetchingKey,
    Connecting,
    On {
        since: Instant,
        speed: Speed,
    },
    Reconnecting {
        since: Instant,
        speed: Speed,
    },
    /// Asked to end, while the engine closes the connection.
    Ending {
        since: Option<Instant>,
    },
}

impl Live {
    pub fn is_off(&self) -> bool {
        matches!(self, Live::Off)
    }
}

/// How fast the stream goes out, measured every second.
pub struct Speed {
    sample: (Instant, u64),
    kbps: u64,
}

impl Speed {
    fn new() -> Speed {
        Speed { sample: (Instant::now(), 0), kbps: 0 }
    }

    fn update(&mut self, bytes: u64) {
        let elapsed = self.sample.0.elapsed();
        if elapsed >= Duration::from_secs(1) {
            let sent = bytes.saturating_sub(self.sample.1);
            self.kbps = (sent as f64 * 8.0 / 1000.0 / elapsed.as_secs_f64()) as u64;
            self.sample = (Instant::now(), bytes);
        }
    }
}

impl SharkStreamApp {
    /// Takes in what the Twitch threads have found out.
    pub(super) fn follow_account(&mut self) {
        for event in self.twitch.events() {
            match event {
                Event::Code { code, page } => {
                    // The page already carries the code: usually there is only a button to press.
                    open_page(&page);
                    self.account = Account::Waiting { code, page };
                    self.show_account = true;
                }
                Event::Connected { login } => {
                    self.account_error = None;
                    if self.session_of.as_ref() != Some(&login) {
                        self.forget_channel();
                        self.session_of = Some(login.clone());
                    }
                    self.account = Account::Connected { login };
                    self.load_channel();
                }
                Event::NotConnected => {
                    self.forget_channel();
                    self.account = Account::NotConnected;
                }
                Event::Failed(message) => {
                    self.account_error = Some(message);
                    self.back_to_account();
                }
                Event::StreamKey(result) => self.on_stream_key(result),
                Event::Channel(result) => self.info.on_loaded(result),
                Event::ChannelChanged => self.info.on_changed_elsewhere(),
                Event::ChannelSaved(result) => {
                    let from_outside = self.remote.is_saving();
                    self.remote.channel_saved(result.as_ref().map(|_| ()).map_err(String::clone));
                    self.info.on_saved(result, from_outside);
                }
                Event::Categories { query, found } => self.info.on_categories(&query, found),
                Event::Listening(state) => self.activity.state = state,
                Event::Activity(new) => self.activity.add(new),
            }
        }
    }

    /// Connecting did not go ahead: the account there was, if any (it was only
    /// being given a new permission).
    pub(super) fn back_to_account(&mut self) {
        self.account = match &self.session_of {
            Some(login) => Account::Connected { login: login.clone() },
            None => Account::NotConnected,
        };
    }

    /// What was known of the channel goes away with its account.
    fn forget_channel(&mut self) {
        self.remote.channel_saved(Err(tr("La cuenta se desconectó.", "The account was disconnected.").into()));
        self.info = StreamInfo::default();
        self.activity = ActivityList::default();
        self.session_of = None;
    }

    /// The account that can be used. While a new permission is being approved it
    /// is still the one there was.
    pub(super) fn login(&self) -> Option<&str> {
        self.session_of.as_deref()
    }

    /// Opens the settings at the account.
    pub(super) fn open_account(&mut self) {
        self.page = Page::Settings;
        self.show_account = true;
        self.refresh_lists();
    }

    pub(super) fn start_stream(&mut self) {
        if self.login().is_none() {
            // Without an account there is no key: the settings say how to connect it.
            self.open_account();
            return;
        }
        self.notice = None;
        self.live = Live::FetchingKey;
        self.twitch.request_stream_key();
    }

    fn on_stream_key(&mut self, result: Result<String, String>) {
        // A key that arrives after cancelling is not used.
        if !matches!(self.live, Live::FetchingKey) {
            return;
        }
        let Ok(engine) = &self.engine else { return };
        let started = result.and_then(|key| {
            let settings = &self.settings;
            engine
                .start_stream(&key, settings.stream_resolution, settings.stream_bitrate)
                .map_err(|error| error.message())
        });
        match started {
            Ok(()) => self.live = Live::Connecting,
            Err(message) => {
                self.live = Live::Off;
                self.notice = Some(Notice::Failed(message));
            }
        }
    }

    pub(super) fn stop_stream(&mut self) {
        let Ok(engine) = &self.engine else { return };
        self.live = match std::mem::replace(&mut self.live, Live::Off) {
            Live::Off | Live::FetchingKey => Live::Off,
            Live::Connecting => {
                engine.stop_stream();
                Live::Ending { since: None }
            }
            Live::On { since, .. } | Live::Reconnecting { since, .. } => {
                engine.stop_stream();
                Live::Ending { since: Some(since) }
            }
            ending @ Live::Ending { .. } => ending,
        };
    }

    /// Follows the connection of the engine.
    pub(super) fn follow_stream(&mut self) {
        let Ok(engine) = &self.engine else { return };
        if matches!(self.live, Live::Off | Live::FetchingKey) {
            return;
        }
        let state = engine.stream_state();
        let (bytes, _, _) = engine.stream_stats();
        self.live = match (std::mem::replace(&mut self.live, Live::Off), state) {
            (Live::Connecting, StreamState::Live) => {
                log::info("En directo");
                Live::On { since: Instant::now(), speed: Speed::new() }
            }
            (Live::On { since, speed } | Live::Reconnecting { since, speed }, StreamState::Reconnecting) => {
                Live::Reconnecting { since, speed }
            }
            (Live::On { since, mut speed } | Live::Reconnecting { since, mut speed }, StreamState::Live) => {
                speed.update(bytes);
                Live::On { since, speed }
            }
            // Ended: asked, cancelled, failed to connect or dropped for good.
            (previous, StreamState::Off) => {
                let since = match &previous {
                    Live::On { since, .. } | Live::Reconnecting { since, .. } => Some(*since),
                    Live::Ending { since } => *since,
                    _ => None,
                };
                self.notice = Some(match engine.stream_end() {
                    Ok(()) => {
                        let text = match since {
                            Some(since) => {
                                trf("Directo terminado ({}).", "Stream ended ({}).", &[&clock(since.elapsed())])
                            }
                            None => tr("Directo cancelado.", "Stream cancelled.").to_string(),
                        };
                        log::info(&text);
                        Notice::Info(text)
                    }
                    Err(error) => Notice::Failed(error.message()),
                });
                Live::Off
            }
            (previous, _) => previous,
        };
    }

    /// The button of the stream and how it is going.
    pub(super) fn live_controls(&mut self, ui: &mut Ui) {
        let ready = self.ready();
        let connected = self.login().is_some();
        let engine = self.engine.as_ref().ok();
        match &self.live {
            Live::Off if !connected => {
                let hint = tr(
                    "Conecta tu cuenta de Twitch en Ajustes para transmitir.",
                    "Connect your Twitch account in Settings to go live.",
                );
                if widgets::button(ui, tr("Conectar Twitch", "Connect Twitch"), ButtonKind::Primary, ready)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.start_stream();
                }
            }
            Live::Off => {
                if widgets::button(ui, tr("Iniciar directo", "Go live"), ButtonKind::Primary, ready).clicked() {
                    self.start_stream();
                }
            }
            Live::FetchingKey | Live::Connecting => {
                if widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Stop, true).clicked() {
                    self.stop_stream();
                }
                ui.label(small_bold(tr("Conectando con Twitch…", "Connecting to Twitch…"), theme::AVISO));
            }
            Live::On { since, speed } => {
                let mut text = trf("EN DIRECTO {}", "LIVE {}", &[&clock(since.elapsed())]);
                if speed.kbps > 0 {
                    text = format!("{text} · {} kbps", speed.kbps);
                }
                let dropped = engine.map(dropped_share).unwrap_or(0.0);
                let stop = widgets::button(ui, tr("Terminar directo", "End stream"), ButtonKind::Stop, true).clicked();
                if dropped >= 0.5 {
                    let warning = trf("{} % perdido", "{} % dropped", &[&decimal(dropped, 1)]);
                    ui.label(small_bold(&warning, theme::AVISO)).on_hover_text(tr(
                        "Fotogramas que no llegaron a salir: la conexión o la tarjeta van justas.",
                        "Frames that could not go out: the connection or the graphics card are struggling.",
                    ));
                }
                widgets::status(ui, &text, theme::TAM_TEXTO, theme::ERROR);
                if stop {
                    self.stop_stream();
                }
            }
            Live::Reconnecting { .. } => {
                if widgets::button(ui, tr("Terminar directo", "End stream"), ButtonKind::Stop, true).clicked() {
                    self.stop_stream();
                }
                ui.label(small_bold(tr("Reconectando…", "Reconnecting…"), theme::AVISO));
            }
            Live::Ending { .. } => {
                widgets::button(ui, tr("Terminando…", "Ending…"), ButtonKind::Plain, false);
            }
        }
    }
}

/// The share of frames dropped, in percent.
fn dropped_share(engine: &crate::engine::Engine) -> f64 {
    let (_, dropped, total) = engine.stream_stats();
    if total > 0 {
        dropped as f64 * 100.0 / total as f64
    } else {
        0.0
    }
}

fn small_bold(text: &str, color: eframe::egui::Color32) -> RichText {
    RichText::new(text).font(theme::bold(theme::TAM_TEXTO)).color(color)
}
