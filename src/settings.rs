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
    /// Only for the recordings.
    #[serde(rename = "2160p")]
    FourK,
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
            Resolution::FourK => (3840, 2160),
        };
        match canvas {
            Canvas::Horizontal => (long, short),
            Canvas::Vertical => (short, long),
        }
    }

    /// The video of a recording without background: exactly this size, standing
    /// if the source (of `picture` pixels) is taller than wide.
    pub fn around(self, picture: (u32, u32)) -> (u32, u32) {
        self.size(if picture.1 > picture.0 { Canvas::Vertical } else { Canvas::Horizontal })
    }
}

/// About how many gigabytes a minute without background takes: measured with a
/// drawn figure that fills a third of the picture.
pub fn transparent_gigabytes(video: (u32, u32), fps: u32) -> f64 {
    const BYTES_PER_PIXEL: f64 = 0.167;
    f64::from(video.0) * f64::from(video.1) * f64::from(fps) * 60.0 * BYTES_PER_PIXEL / 1e9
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
    /// The recordings of one source without background keep half of the pictures
    /// (30 a second). Their size is that of the recordings.
    pub transparent_half: bool,
    /// The recordings made while streaming also carry each sound in its own track.
    pub record_tracks: bool,
    pub mode: Mode,
    /// The collection of scenes of each mode: its file (see [`crate::collections`]).
    /// Empty, none yet.
    pub stream_collection: String,
    pub studio_collection: String,
    /// How the recording mode records (none until it is used the first time).
    pub studio: Option<Studio>,
}

/// What the program is being used for: each mode has its scenes, its way of
/// recording and its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mode {
    /// To record videos that will be edited.
    #[serde(rename = "grabacion")]
    Studio,
    /// To stream (and record meanwhile). Also for one this version does not have.
    #[default]
    #[serde(rename = "directo", other)]
    Stream,
}

/// How the recording mode records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Studio {
    pub resolution: Resolution,
    pub vertical: bool,
    /// Each sound also in its own track.
    pub tracks: bool,
    /// A source also apart, without background, at the same time.
    pub apart: bool,
    /// Its name; empty, the avatar of the scene.
    pub source: String,
}

impl Default for Studio {
    fn default() -> Self {
        Studio { resolution: Resolution::FullHd, vertical: false, tracks: true, apart: true, source: String::new() }
    }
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
            transparent_half: false,
            record_tracks: false,
            mode: Mode::Stream,
            stream_collection: String::new(),
            studio_collection: String::new(),
            studio: None,
        }
    }
}

impl Settings {
    /// The recording mode, if it is the one in use.
    pub fn studio(&self) -> Option<&Studio> {
        self.studio.as_ref().filter(|_| self.mode == Mode::Studio)
    }

    fn studio_mut(&mut self) -> Option<&mut Studio> {
        let mode = self.mode;
        self.studio.as_mut().filter(|_| mode == Mode::Studio)
    }

    /// The resolution of the recordings in the mode in use.
    pub fn recording_resolution(&self) -> Resolution {
        self.studio().map_or(self.record_resolution, |studio| studio.resolution)
    }

    pub fn set_recording_resolution(&mut self, resolution: Resolution) {
        match self.studio_mut() {
            Some(studio) => studio.resolution = resolution,
            None => self.record_resolution = resolution,
        }
    }

    /// The canvas they record.
    pub fn recording_canvas(&self) -> Canvas {
        if self.studio().map_or(self.record_vertical, |studio| studio.vertical) {
            Canvas::Vertical
        } else {
            Canvas::Horizontal
        }
    }

    pub fn set_recording_canvas(&mut self, canvas: Canvas) {
        let vertical = canvas == Canvas::Vertical;
        match self.studio_mut() {
            Some(studio) => studio.vertical = vertical,
            None => self.record_vertical = vertical,
        }
    }

    /// Whether they carry each sound in its own track.
    pub fn recording_tracks(&self) -> bool {
        self.studio().map_or(self.record_tracks, |studio| studio.tracks)
    }

    pub fn set_recording_tracks(&mut self, tracks: bool) {
        match self.studio_mut() {
            Some(studio) => studio.tracks = tracks,
            None => self.record_tracks = tracks,
        }
    }

    /// Changes the mode. The first time, the recording one starts with the
    /// resolution and the canvas of the other.
    pub fn enter(&mut self, mode: Mode) {
        if mode == Mode::Studio && self.studio.is_none() {
            let (resolution, vertical) = (self.record_resolution, self.record_vertical);
            self.studio = Some(Studio { resolution, vertical, ..Studio::default() });
        }
        self.mode = mode;
    }

    /// The collection of the mode in use.
    pub fn collection(&self) -> &str {
        match self.mode {
            Mode::Stream => &self.stream_collection,
            Mode::Studio => &self.studio_collection,
        }
    }

    pub fn set_collection(&mut self, file: &str) {
        match self.mode {
            Mode::Stream => self.stream_collection = file.to_string(),
            Mode::Studio => self.studio_collection = file.to_string(),
        }
    }

    /// The size the canvases need: the larger of the recording and the stream.
    /// The other one, if smaller, is scaled down from it. In the recording mode
    /// there is no stream.
    pub fn canvas_resolution(&self) -> Resolution {
        if let Some(studio) = self.studio() {
            return studio.resolution;
        }
        let (record, stream) = (self.record_resolution, self.stream_resolution);
        if record.size(Canvas::Horizontal) >= stream.size(Canvas::Horizontal) {
            record
        } else {
            stream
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
        let mut settings: Settings = serde_json::from_str(text).unwrap_or_else(|error| {
            log::warning(&format!("Ajustes ilegibles, se usan los de siempre: {error}"));
            Settings::default()
        });
        if settings.mode == Mode::Studio {
            settings.enter(Mode::Studio);
        }
        // The streams do not go in 4K.
        if settings.stream_resolution == Resolution::FourK {
            settings.stream_resolution = Resolution::FullHd;
        }
        settings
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
        // In 4K, only the recording.
        let settings = Settings::parse(r#"{"record_resolution": "2160p", "stream_resolution": "1440p"}"#);
        assert_eq!(settings.canvas_resolution().size(Canvas::Vertical), (2160, 3840));
        assert_eq!(Settings::parse(r#"{"stream_resolution": "2160p"}"#).stream_resolution, Resolution::FullHd);
        // One of a later version: Full HD, and the rest is kept.
        let settings = Settings::parse(r#"{"stream_resolution": "4320p", "stream_bitrate": 4500}"#);
        assert_eq!((settings.stream_resolution, settings.stream_bitrate), (Resolution::FullHd, 4500));
    }

    #[test]
    fn a_video_without_background_is_as_large_as_the_recordings() {
        // Windows of an avatar application, never quite 16:9.
        for picture in [(1920, 1058), (1920, 1010), (640, 640)] {
            assert_eq!(Resolution::FullHd.around(picture), (1920, 1080));
            assert_eq!(Resolution::TwoK.around(picture), (2560, 1440));
            assert_eq!(Resolution::FourK.around(picture), (3840, 2160));
        }
        assert_eq!(Resolution::TwoK.around((1080, 1920)), (1440, 2560));
        let size = transparent_gigabytes((3840, 2160), 60);
        assert!((4.5..5.5).contains(&size), "{size}");
        // The size it had of its own in the 0.1.7 is no longer looked at.
        let settings = Settings::parse(r#"{"transparent_size": "original", "record_resolution": "1440p"}"#);
        assert_eq!(settings.record_resolution, Resolution::TwoK);
    }

    #[test]
    fn each_mode_records_in_its_own_way() {
        let mut settings = Settings::parse(r#"{"record_resolution": "1440p", "stream_collection": "escenas.json"}"#);
        assert_eq!((settings.mode, settings.studio()), (Mode::Stream, None));
        assert!(!settings.recording_tracks());

        // It begins as the other one records, with its sounds apart.
        settings.enter(Mode::Studio);
        assert_eq!(settings.recording_resolution(), Resolution::TwoK);
        assert!(settings.recording_tracks() && settings.studio().unwrap().apart);
        assert_eq!(settings.collection(), "");
        settings.set_collection("colecciones/1.json");
        settings.set_recording_resolution(Resolution::FourK);
        settings.set_recording_canvas(Canvas::Vertical);
        assert_eq!(settings.canvas_resolution(), Resolution::FourK);

        // And what is changed there does not touch the other one.
        settings.enter(Mode::Stream);
        assert_eq!(settings.recording_resolution(), Resolution::TwoK);
        assert_eq!(settings.recording_canvas(), Canvas::Horizontal);
        assert_eq!((settings.canvas_resolution(), settings.collection()), (Resolution::TwoK, "escenas.json"));
        settings.enter(Mode::Studio);
        let read = Settings::parse(&serde_json::to_string(&settings).unwrap());
        assert_eq!(read, settings);
        assert_eq!(read.recording_canvas(), Canvas::Vertical);

        // Of a later version, or cut short.
        assert_eq!(Settings::parse(r#"{"mode": "podcast"}"#).mode, Mode::Stream);
        assert!(Settings::parse(r#"{"mode": "grabacion"}"#).studio().is_some());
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
