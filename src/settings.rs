//! The choices of the user, kept between runs in `ajustes.json` in the data
//! folder.

use serde::{Deserialize, Serialize};

use crate::i18n::{self, Language};
use crate::scenes::Canvas;
use crate::{log, paths};

/// The bitrates offered for the stream, in kbps. Twitch recommends at most
/// 6000; the higher ones are for 2K.
pub const STREAM_BITRATES: [u32; 6] = [2500, 3500, 4500, 6000, 7500, 9000];

/// The size of a video, by the short side of its picture: the same one serves
/// the horizontal and the vertical canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Resolution {
    #[serde(rename = "1440p")]
    TwoK,
    /// Also for one this version does not have.
    #[default]
    #[serde(rename = "1080p", other)]
    FullHd,
}

impl Resolution {
    /// Width and height of the picture on `canvas`.
    pub fn size(self, canvas: Canvas) -> (u32, u32) {
        let (long, short) = match self {
            Resolution::FullHd => (1920, 1080),
            Resolution::TwoK => (2560, 1440),
        };
        match canvas {
            Canvas::Horizontal => (long, short),
            Canvas::Vertical => (short, long),
        }
    }
}

/// The size of a recording without background: that of the source, or its shape
/// with the short side of a 2K or 4K picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TransparentSize {
    #[serde(rename = "1440p")]
    TwoK,
    #[serde(rename = "2160p")]
    FourK,
    /// Also for one this version does not have.
    #[default]
    #[serde(rename = "original", other)]
    Original,
}

impl TransparentSize {
    /// The longest side of a video, for sources of odd shapes.
    const LONGEST: f64 = 8192.0;

    /// Width and height of the video for a source of `picture` pixels: even
    /// numbers, with its shape.
    pub fn video(self, picture: (u32, u32)) -> (u32, u32) {
        let (width, height) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
        let scale = match self {
            TransparentSize::Original => 1.0,
            TransparentSize::TwoK => 1440.0 / width.min(height),
            TransparentSize::FourK => 2160.0 / width.min(height),
        };
        let scale = scale.min(Self::LONGEST / width.max(height));
        let even = |side: f64| ((side * scale / 2.0).round() as u32 * 2).max(16);
        (even(width), even(height))
    }

    /// About how much a minute takes: measured with a drawn figure that fills a
    /// third of the picture.
    pub fn gigabytes_per_minute(video: (u32, u32), fps: u32) -> f64 {
        const BYTES_PER_PIXEL: f64 = 0.167;
        f64::from(video.0) * f64::from(video.1) * f64::from(fps) * 60.0 * BYTES_PER_PIXEL / 1e9
    }
}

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
    /// The size of the video of the recordings and of the stream.
    pub record_resolution: Resolution,
    pub stream_resolution: Resolution,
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
    /// The recordings of one source without background: their size, and half of
    /// the pictures (30 a second).
    pub transparent_size: TransparentSize,
    pub transparent_half: bool,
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
            record_resolution: Resolution::FullHd,
            stream_resolution: Resolution::FullHd,
            desktop_volume: 0.0,
            microphone_volume: 0.0,
            desktop_muted: false,
            microphone_muted: false,
            record_vertical: false,
            transition: Transition::default(),
            stream_deck: false,
            transparent_size: TransparentSize::Original,
            transparent_half: false,
        }
    }
}

impl Settings {
    /// The size the canvases need: the larger of the recording and the stream.
    /// The other one, if smaller, is scaled down from it.
    pub fn canvas_resolution(&self) -> Resolution {
        if [self.record_resolution, self.stream_resolution].contains(&Resolution::TwoK) {
            Resolution::TwoK
        } else {
            Resolution::FullHd
        }
    }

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
    fn the_canvas_is_as_large_as_the_largest_video() {
        let settings = Settings::parse(r#"{"record_resolution": "1440p"}"#);
        assert_eq!(settings.stream_resolution, Resolution::FullHd);
        assert_eq!(settings.canvas_resolution(), Resolution::TwoK);
        assert_eq!(settings.canvas_resolution().size(Canvas::Vertical), (1440, 2560));
        assert_eq!(Settings::default().canvas_resolution().size(Canvas::Horizontal), (1920, 1080));
        // One of a later version: Full HD, and the rest is kept.
        let settings = Settings::parse(r#"{"stream_resolution": "2160p", "stream_bitrate": 4500}"#);
        assert_eq!((settings.stream_resolution, settings.stream_bitrate), (Resolution::FullHd, 4500));
    }

    #[test]
    fn a_video_without_background_keeps_the_shape_of_the_source() {
        assert_eq!(TransparentSize::Original.video((1921, 1080)), (1922, 1080));
        assert_eq!(TransparentSize::TwoK.video((1920, 1080)), (2560, 1440));
        assert_eq!(TransparentSize::FourK.video((1920, 1080)), (3840, 2160));
        assert_eq!(TransparentSize::FourK.video((1080, 1920)), (2160, 3840));
        assert_eq!(TransparentSize::TwoK.video((3840, 2160)), (2560, 1440));
        // Never longer than the limit.
        assert_eq!(TransparentSize::FourK.video((4000, 100)), (8192, 204));
        let size = TransparentSize::gigabytes_per_minute((3840, 2160), 60);
        assert!((4.5..5.5).contains(&size), "{size}");
        let settings = Settings::parse(r#"{"transparent_size": "2160p"}"#);
        assert_eq!((settings.transparent_size, settings.transparent_half), (TransparentSize::FourK, false));
        assert_eq!(Settings::parse(r#"{"transparent_size": "8K"}"#).transparent_size, TransparentSize::Original);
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
