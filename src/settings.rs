//! The choices of the user, kept between runs in `ajustes.json` in the data
//! folder.

use serde::{Deserialize, Serialize};

use crate::i18n::{self, Language};
use crate::{log, paths};

/// The bitrates offered for the stream, in kbps. Twitch recommends at most
/// 6000.
pub const STREAM_BITRATES: [u32; 4] = [2500, 3500, 4500, 6000];

/// The language the user chose for the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LanguageChoice {
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "en")]
    English,
    /// The one of Windows; also for a language this version does not have.
    #[default]
    #[serde(rename = "auto", other)]
    Auto,
}

impl LanguageChoice {
    pub fn language(self) -> Language {
        match self {
            LanguageChoice::Auto => i18n::system_language(),
            LanguageChoice::Spanish => Language::Spanish,
            LanguageChoice::English => Language::English,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The language of the interface.
    pub language: LanguageChoice,
    /// The device for the sound of the computer; empty: the one of Windows.
    pub desktop_device: String,
    /// The microphone; empty: the one of Windows.
    pub microphone_device: String,
    /// The monitor of the first versions, before scenes: only used to build
    /// the first scene.
    pub monitor: String,
    /// The bitrate of the stream, in kbps.
    pub stream_bitrate: u32,
    /// The volume of the sound of the computer and of the microphone, in dB.
    pub desktop_volume: f32,
    pub microphone_volume: f32,
    /// Whether each of them is muted: it stays so the next time.
    pub desktop_muted: bool,
    pub microphone_muted: bool,
    /// The canvas recorded: the vertical one instead of the horizontal one.
    pub record_vertical: bool,
    /// How the scenes change.
    pub transition: Transition,
    /// Whether the plugin of the Stream Deck can control SharkStream.
    pub stream_deck: bool,
}

/// How a scene gives way to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    /// At once.
    Cut,
    /// One fades into the other.
    Fade,
    /// A video plays over both and the scene changes under it.
    Stinger,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    pub kind: TransitionKind,
    /// How long a fade lasts, in milliseconds.
    pub duration_ms: u32,
    /// The stinger videos (with transparency: .webm or .mov) for each canvas;
    /// without a vertical one, the vertical canvas uses the horizontal one.
    pub stinger_h: String,
    pub stinger_v: String,
    /// When, in the video, the scene changes under it: in milliseconds, or
    /// in frames of the video if `point_in_frames`.
    pub point_ms: u32,
    pub point_frames: u32,
    pub point_in_frames: bool,
}

impl Default for Transition {
    fn default() -> Self {
        Transition {
            kind: TransitionKind::Fade,
            duration_ms: 300,
            stinger_h: String::new(),
            stinger_v: String::new(),
            point_ms: 500,
            point_frames: 30,
            point_in_frames: false,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: LanguageChoice::Auto,
            desktop_device: String::new(),
            microphone_device: String::new(),
            monitor: String::new(),
            stream_bitrate: 6000,
            desktop_volume: 0.0,
            microphone_volume: 0.0,
            desktop_muted: false,
            microphone_muted: false,
            record_vertical: false,
            transition: Transition::default(),
            stream_deck: false,
        }
    }
}

impl Settings {
    fn file() -> std::path::PathBuf {
        paths::data_dir().join("ajustes.json")
    }

    /// The saved settings, or the defaults if there are none or they cannot be
    /// read.
    pub fn load() -> Settings {
        match std::fs::read_to_string(Self::file()) {
            Ok(text) => Self::parse(&text),
            Err(_) => Settings::default(),
        }
    }

    fn parse(text: &str) -> Settings {
        serde_json::from_str(text).unwrap_or_else(|error| {
            log::warning(&format!("Ajustes ilegibles, se usan los de siempre: {error}"));
            Settings::default()
        })
    }

    pub fn save(&self) {
        let file = Self::file();
        let result = (|| {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
            // Written aside and then put in place, so a cut never leaves half a file.
            let temporary = file.with_extension("json.tmp");
            std::fs::write(&temporary, text)?;
            std::fs::rename(&temporary, &file)
        })();
        if let Err(error) = result {
            log::warning(&format!("No se pudieron guardar los ajustes: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_their_defaults() {
        let settings = Settings::parse(r#"{"monitor": "pantalla-2"}"#);
        assert_eq!(settings.monitor, "pantalla-2");
        assert_eq!(settings.stream_bitrate, 6000);
        assert_eq!(settings.desktop_device, "");
        assert!(!settings.microphone_muted);
    }

    #[test]
    fn the_transition_is_kept() {
        let settings = Settings::parse(r#"{"transition": {"kind": "stinger", "stinger_h": "C:/olas.webm"}}"#);
        assert_eq!(settings.transition.kind, TransitionKind::Stinger);
        assert_eq!(settings.transition.stinger_h, "C:/olas.webm");
        assert_eq!(settings.transition.duration_ms, 300);
        // Saved before the point could be in frames: it stays in milliseconds.
        assert!(!settings.transition.point_in_frames);
        assert_eq!(settings.transition.point_ms, 500);
    }

    #[test]
    fn the_language_is_kept() {
        assert_eq!(Settings::parse("{}").language, LanguageChoice::Auto);
        for choice in [LanguageChoice::Auto, LanguageChoice::Spanish, LanguageChoice::English] {
            let text = serde_json::to_string(&Settings { language: choice, ..Default::default() }).unwrap();
            assert_eq!(Settings::parse(&text).language, choice);
        }
        assert!(serde_json::to_string(&LanguageChoice::English).unwrap().contains("en"));
        // One of a later version: the one of Windows, and the rest is kept.
        let settings = Settings::parse(r#"{"language": "ja", "stream_bitrate": 4500}"#);
        assert_eq!((settings.language, settings.stream_bitrate), (LanguageChoice::Auto, 4500));
    }

    #[test]
    fn damaged_files_give_the_defaults() {
        assert_eq!(Settings::parse("{ no es json"), Settings::default());
    }

    #[test]
    fn round_trip() {
        let settings = Settings {
            microphone_device: "{mic}".into(),
            microphone_muted: true,
            stream_bitrate: 4500,
            ..Default::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(Settings::parse(&text), settings);
    }
}
