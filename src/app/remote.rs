//! The control from the Stream Deck: what its plugin asks for is done here, by
//! the same ways as the buttons of the window, and its card in the settings.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Ui};
use serde_json::Value;

use sharkstream::control::{self, Canvases, Command, Control, Phase, Progress, Request, State};
use sharkstream::i18n::{tr, trf};
use sharkstream::scenes::Canvas;
use sharkstream::twitch::channel::{parse_tags, Category, Channel, TITLE_LIMIT};
use sharkstream::{log, paths};

use super::live::Live;
use super::settings_page::card;
use super::{small, system_open, Recording, SharkStreamApp};
use crate::engine::Sound;
use crate::theme;
use crate::widgets::{self, ButtonKind};

/// How often the plugin is told what has changed.
const PUBLISH_EVERY: Duration = Duration::from_millis(100);
/// How long before trying again when the control could not start.
const RETRY: Duration = Duration::from_secs(10);
/// The plugin, from the folder of the executable (`bin\64bit`).
const PLUGIN_FILE: &str = "../../streamdeck/SharkStream.streamDeckPlugin";

/// The version of the plugin that comes with this SharkStream.
fn plugin_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        let manifest = include_str!("../../streamdeck/com.kyosumivt.sharkstream.sdPlugin/manifest.json");
        let manifest: Value = serde_json::from_str(manifest).unwrap_or_default();
        manifest.get("Version").and_then(Value::as_str).unwrap_or_default().to_string()
    })
}

#[derive(Default)]
pub(super) struct Remote {
    control: Option<Control>,
    /// It could not start, and when it was tried.
    failed: Option<Instant>,
    published: Option<Instant>,
    /// Asked to change the stream information, until Twitch answers.
    saving: Option<Request>,
    /// Asked to go live, until the stream is on or does not come to be.
    starting: Option<Request>,
    /// On which canvases each source (scene and name) was, when it was hidden
    /// on both: that is where it comes back.
    hidden: HashMap<(String, String), [bool; 2]>,
    /// Why the plugin could not be installed.
    problem: Option<String>,
}

impl Remote {
    /// Twitch answered to the change of the stream information.
    pub(super) fn channel_saved(&mut self, result: Result<(), String>) {
        if let Some(request) = self.saving.take() {
            request.answer(result);
        }
    }

    /// Whether the change being saved was asked from outside.
    pub(super) fn is_saving(&self) -> bool {
        self.saving.is_some()
    }
}

/// `at` in milliseconds since 1970. Always the same for the same instant, or the
/// state would seem to change all the time.
fn since_1970(at: Instant) -> u64 {
    static START: OnceLock<(Instant, u64)> = OnceLock::new();
    let (start, then) = START.get_or_init(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        (Instant::now(), now.as_millis() as u64)
    });
    match at.checked_duration_since(*start) {
        Some(after) => then + after.as_millis() as u64,
        None => then.saturating_sub(start.duration_since(at).as_millis() as u64),
    }
}

/// Where a source has to show after pressing its button: `now` is where it does,
/// `before` where it did when it was hidden.
fn next_places(now: [bool; 2], canvas: Canvases, on: Option<bool>, before: Option<[bool; 2]>) -> [bool; 2] {
    let [h, v] = now;
    match canvas {
        Canvases::Horizontal => [on.unwrap_or(!h), v],
        Canvases::Vertical => [h, on.unwrap_or(!v)],
        Canvases::Both => match on.unwrap_or(!(h || v)) {
            false => [false, false],
            // It already shows somewhere: it stays there.
            true if h || v => now,
            true => before.unwrap_or([true, true]),
        },
    }
}

fn error<T>(spanish: &str, english: &str) -> Result<T, String> {
    Err(tr(spanish, english).to_string())
}

impl Remote {
    /// The scenes changed: where their sources were says nothing of these.
    pub(super) fn forget_hidden(&mut self) {
        self.hidden.clear();
    }
}

impl SharkStreamApp {
    /// Turns the control on and off, does what has been asked and tells how
    /// things are.
    pub(super) fn follow_remote(&mut self, ctx: &egui::Context) {
        if !self.settings.stream_deck {
            self.remote.control = None;
            self.remote.failed = None;
            return;
        }
        if self.remote.control.is_none() && self.remote.failed.is_none_or(|at| at.elapsed() > RETRY) {
            let ctx = ctx.clone();
            match Control::start(&paths::data_dir().join("control.json"), move || ctx.request_repaint()) {
                Ok(control) => {
                    log::info("Control desde Stream Deck: en marcha");
                    self.remote.control = Some(control);
                    self.remote.failed = None;
                }
                Err(error) => {
                    log::warning(&format!("Control desde Stream Deck: no pudo empezar ({error})"));
                    self.remote.failed = Some(Instant::now());
                }
            }
        }
        let Some(control) = &self.remote.control else { return };
        let requests = control.requests();
        let asked = !requests.is_empty();
        for request in requests {
            if let Command::Channel { title, category, tags } = &request.command {
                match self.change_channel(title.as_deref(), category.as_ref(), tags.as_deref()) {
                    Ok(()) => self.remote.saving = Some(request),
                    Err(problem) => request.answer(Err(problem)),
                }
            } else {
                let result = self.perform(&request.command);
                let connecting = matches!(self.live, Live::FetchingKey | Live::Connecting);
                if matches!(request.command, Command::Stream { .. }) && result.is_ok() && connecting {
                    self.remote.starting = Some(request);
                } else {
                    request.answer(result);
                }
            }
        }
        match (&self.live, self.remote.starting.take()) {
            (Live::FetchingKey | Live::Connecting, waiting) => self.remote.starting = waiting,
            (Live::On { .. } | Live::Reconnecting { .. }, Some(request)) => request.answer(Ok(())),
            (_, Some(request)) => request.answer(error("El directo no llegó a empezar.", "The stream did not start.")),
            (_, None) => {}
        }
        if asked || self.remote.published.is_none_or(|at| at.elapsed() >= PUBLISH_EVERY) {
            self.remote.published = Some(Instant::now());
            let state = self.state();
            if let Some(control) = &mut self.remote.control {
                control.publish(state);
            }
        }
    }

    fn perform(&mut self, command: &Command) -> Result<(), String> {
        if self.close_when_done {
            return error("SharkStream se está cerrando.", "SharkStream is closing.");
        }
        match command {
            Command::Scene { name } => self.show_scene_named(name),
            Command::Source { name, canvas, on } => self.toggle_source(name, *canvas, *on),
            Command::Mute { sound, on } => {
                let sound = match sound {
                    control::Sound::Desktop => Sound::Desktop,
                    control::Sound::Microphone => Sound::Microphone,
                };
                let Ok(engine) = &self.engine else { return self.no_engine() };
                let muted = engine.is_muted(sound);
                let on = on.unwrap_or(!muted);
                if on != muted {
                    self.set_muted(sound, on);
                }
                Ok(())
            }
            Command::Record { on } => self.remote_recording(*on),
            Command::Stream { on } => self.remote_stream(*on),
            // Answered later, once Twitch does (`follow_remote`).
            Command::Channel { .. } => Ok(()),
        }
    }

    fn no_engine(&self) -> Result<(), String> {
        error("El motor de video no está en marcha.", "The video engine is not running.")
    }

    fn show_scene_named(&mut self, name: &str) -> Result<(), String> {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return self.no_engine() };
        if stage.scenes().get(stage.current()).is_some_and(|scene| scene.name == name) {
            return Ok(());
        }
        let Some(index) = stage.scenes().iter().position(|scene| scene.name == name) else {
            return Err(trf("No hay ninguna escena «{}».", "There is no scene “{}”.", &[name]));
        };
        stage.select_scene(engine, index);
        stage.save();
        // What was in hand belonged to the scene before.
        self.panel.select(None);
        self.drag = None;
        self.menu = None;
        Ok(())
    }

    fn toggle_source(&mut self, name: &str, canvas: Canvases, on: Option<bool>) -> Result<(), String> {
        let (Some(stage), Ok(engine)) = (&mut self.stage, &self.engine) else { return self.no_engine() };
        let index = stage.layers().iter().position(|layer| layer.name == name);
        let group = stage.scene().groups.iter().find(|group| group.name == name).map(|group| group.id);
        let now = match (index, group) {
            (Some(index), _) => Canvas::BOTH.map(|canvas| stage.layers()[index].visible(canvas)),
            (None, Some(id)) => Canvas::BOTH.map(|canvas| stage.scene().group(id).is_some_and(|g| g.visible(canvas))),
            (None, None) => {
                return Err(trf(
                    "La fuente «{}» no está en esta escena.",
                    "The source “{}” is not in this scene.",
                    &[name],
                ))
            }
        };
        let key = (stage.scenes()[stage.current()].name.clone(), name.to_string());
        let next = next_places(now, canvas, on, self.remote.hidden.get(&key).copied());
        if next == [false, false] && now != next {
            self.remote.hidden.insert(key, now);
        }
        for (slot, canvas) in Canvas::BOTH.into_iter().enumerate() {
            if now[slot] != next[slot] {
                match (index, group) {
                    (Some(index), _) => stage.set_visible(engine, index, canvas, next[slot]),
                    (None, Some(id)) => stage.set_group_visible(engine, id, canvas, next[slot]),
                    (None, None) => {}
                }
            }
        }
        stage.save();
        Ok(())
    }

    fn remote_recording(&mut self, on: Option<bool>) -> Result<(), String> {
        let recording = matches!(self.recording, Recording::On { .. });
        let on = on.unwrap_or(!recording);
        if on == recording {
            return Ok(());
        }
        if !on {
            self.stop_recording();
            return Ok(());
        }
        if matches!(self.recording, Recording::Saving { .. }) {
            return error(
                "La grabación anterior todavía se está guardando.",
                "The recording before is still being saved.",
            );
        }
        if !self.ready() {
            return self.no_engine();
        }
        self.start_recording();
        match &self.recording {
            Recording::On { .. } => Ok(()),
            _ => error("No se pudo empezar a grabar.", "The recording could not start."),
        }
    }

    fn remote_stream(&mut self, on: Option<bool>) -> Result<(), String> {
        let going = !matches!(self.live, Live::Off | Live::Ending { .. });
        let on = on.unwrap_or(!going);
        if on == going {
            return Ok(());
        }
        if !on {
            // Cancelled with the key: it is not a failure of the one that started it.
            if let Some(request) = self.remote.starting.take() {
                request.answer(Ok(()));
            }
            self.stop_stream();
            return Ok(());
        }
        if self.in_studio() {
            return error(
                "Estás en el modo Grabación: cambia a Directo para transmitir.",
                "You are in the Recording mode: change to Stream to go live.",
            );
        }
        if !self.live.is_off() {
            return error("El directo anterior todavía está terminando.", "The stream before is still ending.");
        }
        if !self.ready() {
            return self.no_engine();
        }
        if self.login().is_none() {
            return error("Conecta tu cuenta de Twitch en Ajustes.", "Connect your Twitch account in Settings.");
        }
        self.start_stream();
        Ok(())
    }

    /// Changes on Twitch what is given, leaving the rest as it is there.
    fn change_channel(
        &mut self,
        title: Option<&str>,
        category: Option<&control::Category>,
        tags: Option<&[String]>,
    ) -> Result<(), String> {
        if self.login().is_none() {
            return error("Conecta tu cuenta de Twitch en Ajustes.", "Connect your Twitch account in Settings.");
        }
        let Some(known) = self.info.known() else {
            return error("Todavía no se ha leído tu canal.", "Your channel has not been read yet.");
        };
        let mut channel: Channel = known.clone();
        if let Some(title) = title.map(str::trim).filter(|title| !title.is_empty()) {
            channel.title = title.chars().take(TITLE_LIMIT).collect();
        }
        if let Some(category) = category {
            channel.category = Category { id: category.id.clone(), name: category.name.clone() };
        }
        if let Some(tags) = tags {
            channel.tags = parse_tags(&tags.join(","))?;
        }
        self.save_information(channel)
    }

    fn state(&self) -> State {
        let mut state = State::default();
        if let Some(stage) = &self.stage {
            let scenes = stage.scenes().iter();
            state.scenes = scenes
                .map(|scene| control::Scene {
                    name: scene.name.clone(),
                    // A group is shown and hidden like one more source.
                    sources: scene
                        .groups
                        .iter()
                        .map(|group| (&group.name, Canvas::BOTH.map(|canvas| group.visible(canvas))))
                        .chain(
                            scene
                                .layers
                                .iter()
                                .map(|layer| (&layer.name, Canvas::BOTH.map(|canvas| layer.visible(canvas)))),
                        )
                        .map(|(name, [h, v])| control::Source { name: name.clone(), h, v })
                        .collect(),
                })
                .collect();
            state.scene = stage.scenes().get(stage.current()).map(|scene| scene.name.clone()).unwrap_or_default();
        }
        let progress = |state, since: Option<Instant>| Progress { state, since: since.map(since_1970) };
        state.stream = match &self.live {
            Live::Off => Progress::default(),
            Live::FetchingKey | Live::Connecting => progress(Phase::Starting, None),
            Live::On { since, .. } => progress(Phase::On, Some(*since)),
            Live::Reconnecting { since, .. } => progress(Phase::Reconnecting, Some(*since)),
            Live::Ending { since } => progress(Phase::Ending, *since),
        };
        state.recording = match &self.recording {
            Recording::Off => Progress::default(),
            Recording::On { since, .. } => progress(Phase::On, Some(*since)),
            Recording::Saving { .. } => progress(Phase::Ending, None),
        };
        if let Ok(engine) = &self.engine {
            state.muted = control::Muted {
                desktop: engine.is_muted(Sound::Desktop),
                microphone: engine.is_muted(Sound::Microphone),
            };
        }
        state.channel = self.info.known().map(|channel| control::Channel {
            title: channel.title.clone(),
            category: control::Category { id: channel.category.id.clone(), name: channel.category.name.clone() },
            tags: channel.tags.clone(),
        });
        state
    }

    pub(super) fn stream_deck_section(&mut self, ui: &mut Ui) {
        let plugins = self.remote.control.as_ref().map(Control::plugins).unwrap_or_default();
        let old = plugins.iter().any(|version| version != plugin_version());
        let mut install = false;
        card(ui, "Stream Deck", |ui| {
            ui.label(small(
                tr(
                    "Cambia de escena, transmite, graba, silencia y cambia el título desde los botones de tu Stream Deck.",
                    "Change scenes, go live, record, mute and change the title from the keys of your Stream Deck.",
                ),
                theme::TEXTO,
            ));
            let text = tr("Permitir el control desde Stream Deck", "Allow control from Stream Deck");
            if widgets::switch(ui, text, &mut self.settings.stream_deck).changed() {
                log::info(&format!("Control desde Stream Deck: {}", self.settings.stream_deck));
                self.settings.save();
            }
            if self.settings.stream_deck {
                let (text, color) = if self.remote.failed.is_some() {
                    (
                        tr("No se pudo activar; se vuelve a intentar.", "It could not be turned on; trying again."),
                        theme::ERROR,
                    )
                } else if old {
                    (
                        tr(
                            "Conectado, pero hay una versión nueva del plugin.",
                            "Connected, but there is a new version of the plugin.",
                        ),
                        theme::AVISO,
                    )
                } else if !plugins.is_empty() {
                    (tr("Conectado con el plugin.", "Connected to the plugin."), theme::OK)
                } else {
                    (tr("Esperando al plugin…", "Waiting for the plugin…"), theme::TEXTO_SECUNDARIO)
                };
                ui.label(small(text, color));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let text = if old {
                    tr("Actualizar el plugin", "Update the plugin")
                } else {
                    tr("Instalar el plugin", "Install the plugin")
                };
                let kind = if old || plugins.is_empty() { ButtonKind::Primary } else { ButtonKind::Plain };
                install = widgets::button(ui, text, kind, true).clicked();
            });
            if let Some(problem) = &self.remote.problem {
                ui.label(small(problem, theme::ERROR));
            }
            ui.label(small(
                tr(
                    "Necesita la aplicación Stream Deck 7.1 o posterior. Solo funciona en este PC: nada sale a internet.",
                    "It needs the Stream Deck application 7.1 or later. It only works on this computer: nothing goes out to the internet.",
                ),
                theme::TEXTO_SECUNDARIO,
            ));
        });
        if install {
            self.install_plugin();
        }
    }

    /// Hands the plugin to the application of the Stream Deck, which asks before
    /// installing it.
    fn install_plugin(&mut self) {
        self.remote.problem = None;
        let file = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(PLUGIN_FILE)))
            .and_then(|file| file.canonicalize().ok());
        let Some(file) = file.map(without_prefix) else {
            log::warning("Stream Deck: falta el archivo del plugin");
            self.remote.problem = Some(
                tr(
                    "Falta el archivo del plugin. Vuelve a instalar SharkStream.",
                    "The file of the plugin is missing. Install SharkStream again.",
                )
                .to_string(),
            );
            return;
        };
        if system_open(file.as_os_str()) {
            log::info("Stream Deck: se abre el plugin para instalarlo");
            if !self.settings.stream_deck {
                self.settings.stream_deck = true;
                self.settings.save();
            }
        } else {
            log::warning("Stream Deck: nada abre los plugins");
            self.remote.problem = Some(
                tr(
                    "No se pudo abrir. Instala antes la aplicación Stream Deck y prueba otra vez.",
                    "It could not be opened. Install the Stream Deck application first and try again.",
                )
                .to_string(),
            );
        }
    }
}

/// Windows writes the whole path as `\\?\C:\…`, which not every program takes.
fn without_prefix(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_source_comes_back_where_it_was() {
        let both = Canvases::Both;
        assert_eq!(next_places([true, false], both, None, None), [false, false]);
        assert_eq!(next_places([false, false], both, None, Some([true, false])), [true, false]);
        assert_eq!(next_places([false, false], both, None, None), [true, true]);
        assert_eq!(next_places([true, false], both, Some(true), None), [true, false]);
        assert_eq!(next_places([true, true], Canvases::Vertical, None, None), [true, false]);
        assert_eq!(next_places([false, true], Canvases::Horizontal, Some(true), None), [true, true]);
    }

    #[test]
    fn the_same_instant_is_always_the_same_time() {
        let now = Instant::now();
        let first = since_1970(now);
        std::thread::sleep(Duration::from_millis(3));
        assert_eq!(since_1970(now), first);
        // Give or take the millisecond lost in the rounding.
        assert!(since_1970(now + Duration::from_secs(2)).abs_diff(first + 2000) <= 1);
    }

    #[test]
    fn the_plugin_has_a_version() {
        assert_eq!(plugin_version().split('.').count(), 4);
        assert_eq!(without_prefix(PathBuf::from(r"\\?\C:\a")), PathBuf::from(r"C:\a"));
    }
}
