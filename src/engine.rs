//! The engine: libobs, reached through the bridge (`motor/puente/puente.c`).
//!
//! There is one engine per process. It captures, composes the scene, encodes
//! and sends; the application only tells it what to do.

use std::sync::atomic::{AtomicU32, Ordering};

use sharkstream::i18n::{tr, trf};
use sharkstream::log;
use sharkstream::scenes::{Canvas, Effects, Placement, Transform};
use sharkstream::settings::Resolution;

pub const FPS: u32 = 60;

/// The size of the horizontal canvas; the vertical one is the same the other way
/// round. There is one engine per process, and it is asked all over the window.
static WIDTH: AtomicU32 = AtomicU32::new(1920);
static HEIGHT: AtomicU32 = AtomicU32::new(1080);

/// Width and height of a canvas, in pixels.
pub fn canvas_size(canvas: Canvas) -> (u32, u32) {
    let (width, height) = (WIDTH.load(Ordering::Relaxed), HEIGHT.load(Ordering::Relaxed));
    match canvas {
        Canvas::Horizontal => (width, height),
        Canvas::Vertical => (height, width),
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn set_canvas_size(resolution: Resolution) {
    let (width, height) = resolution.size(Canvas::Horizontal);
    WIDTH.store(width, Ordering::Relaxed);
    HEIGHT.store(height, Ordering::Relaxed);
}

/// Why the engine could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum EngineError {
    /// The engine only exists for Windows.
    #[cfg_attr(windows, allow(dead_code))]
    Unsupported,
    /// The files of the engine are not around the executable.
    NotInstalled,
    Startup,
    Audio,
    /// The graphics could not start: the code of `obs_reset_video`.
    Video(i32),
    /// The capture module did not load.
    Modules,
}

impl EngineError {
    pub fn message(&self) -> String {
        match self {
            EngineError::Unsupported => {
                tr("El motor de SharkStream solo funciona en Windows.", "The SharkStream engine only works on Windows.")
                    .to_string()
            }
            EngineError::NotInstalled => tr(
                "No se encuentran los archivos del motor junto a SharkStream. Vuelve a instalar la aplicación.",
                "The engine files are not next to SharkStream. Install the application again.",
            )
            .to_string(),
            EngineError::Startup => tr("El motor no pudo arrancar.", "The engine could not start.").to_string(),
            EngineError::Audio => {
                tr("El motor no pudo preparar el audio.", "The engine could not set up the audio.").to_string()
            }
            EngineError::Video(code) => {
                let reason = match code {
                    -2 => tr(
                        "la tarjeta gráfica no es compatible (hace falta Direct3D 11)",
                        "the graphics card is not supported (Direct3D 11 is needed)",
                    ),
                    -5 => tr("falta el módulo gráfico del motor", "the graphics module of the engine is missing"),
                    _ => tr("error al iniciar los gráficos", "error starting the graphics"),
                };
                trf(
                    "El motor no pudo preparar el video: {} (código {}).",
                    "The engine could not set up the video: {} (code {}).",
                    &[reason, &code.to_string()],
                )
            }
            EngineError::Modules => tr(
                "El motor arrancó, pero no cargó el módulo de captura.",
                "The engine started, but the capture module did not load.",
            )
            .to_string(),
        }
    }
}

/// A scene built in the engine. Given back with [`Engine::destroy_scene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneHandle(*mut std::ffi::c_void);

/// A layer of a scene built in the engine. Given back with
/// [`Engine::remove_layer`] or [`Engine::release_layer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerHandle(*mut std::ffi::c_void);

/// A source of the engine, shared by its layers in both canvases. Given back
/// with [`Engine::release_source`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceHandle(*mut std::ffi::c_void);

/// How the engine is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Performance {
    /// The share of the processor SharkStream uses, in percent.
    pub cpu: f64,
    /// Frames composed per second.
    pub fps: f64,
    /// Frames the engine could not compose in time, and all of them.
    pub lagged: u32,
    pub total: u32,
}

/// The two sounds every recording and stream carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// What the computer plays: the game, music, alerts.
    Desktop,
    Microphone,
}

impl Sound {
    pub const ALL: [Sound; 2] = [Sound::Desktop, Sound::Microphone];

    pub fn name(self) -> &'static str {
        match self {
            Sound::Desktop => tr("Sonido del equipo", "Computer sound"),
            Sound::Microphone => tr("Micrófono", "Microphone"),
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn index(self) -> i32 {
        match self {
            Sound::Desktop => 0,
            Sound::Microphone => 1,
        }
    }
}

/// The video encoder in use: the one of the graphics card if there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    Nvenc,
    Amf,
    QuickSync,
    /// The processor: works everywhere, but takes it from the game.
    X264,
}

impl Encoder {
    #[cfg_attr(not(windows), allow(dead_code))]
    fn from_id(id: &str) -> Option<Encoder> {
        match id {
            "obs_nvenc_h264_tex" => Some(Encoder::Nvenc),
            "h264_texture_amf" => Some(Encoder::Amf),
            "obs_qsv11_v2" => Some(Encoder::QuickSync),
            "obs_x264" => Some(Encoder::X264),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Encoder::Nvenc => "NVENC",
            Encoder::Amf => "AMF",
            Encoder::QuickSync => "QuickSync",
            Encoder::X264 => tr("x264 (procesador)", "x264 (processor)"),
        }
    }
}

/// What the test of the engine sees in a movie (see [`Engine::look_at_movie`]).
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Movie<const N: usize> {
    pub values: [[u16; 4]; N],
    pub size: (u32, u32),
    pub pictures: u32,
    pub samples: u32,
}

/// Why a recording could not start, or ended badly.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum RecordingError {
    /// The folder of the recordings could not be created.
    Folder(String),
    NoEncoder,
    /// The encoders or the output could not be created.
    NoOutput,
    /// The engine refused to start it; the reason it gave, if any.
    NotStarted(Option<String>),
    /// It stopped by itself: the code of the engine and its reason.
    Stopped(i32, Option<String>),
}

impl RecordingError {
    pub fn message(&self) -> String {
        let with_reason = |text: String, reason: &Option<String>| match reason {
            Some(reason) => format!("{text} ({reason})"),
            None => text,
        };
        match self {
            RecordingError::Folder(folder) => trf(
                "No se pudo crear la carpeta de las grabaciones: {}",
                "The recordings folder could not be created: {}",
                &[folder],
            ),
            RecordingError::NoEncoder => {
                tr("No hay ningún codificador de video disponible.", "There is no video encoder available.").to_string()
            }
            RecordingError::NoOutput => {
                tr("El motor no pudo preparar la grabación.", "The engine could not set up the recording.").to_string()
            }
            RecordingError::NotStarted(reason) => {
                with_reason(tr("La grabación no pudo empezar.", "The recording could not start.").to_string(), reason)
            }
            RecordingError::Stopped(code, reason) => {
                let text = match code {
                    // OBS_OUTPUT_NO_SPACE
                    -7 => tr("Se llenó el disco: la grabación se detuvo.", "The disk is full: the recording stopped."),
                    // OBS_OUTPUT_BAD_PATH
                    -1 => tr(
                        "No se pudo escribir el archivo de la grabación.",
                        "The recording file could not be written.",
                    ),
                    // OBS_OUTPUT_ENCODE_ERROR
                    -8 => tr(
                        "El codificador falló: la grabación se detuvo.",
                        "The encoder failed: the recording stopped.",
                    ),
                    _ => tr("La grabación se detuvo por un error.", "The recording stopped because of an error."),
                };
                with_reason(text.to_string(), reason)
            }
        }
    }
}

/// One of the options of a list (a device, a monitor): its name for people and
/// its identifier for the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub id: String,
}

/// Where the stream is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum StreamState {
    Off,
    Connecting,
    Live,
    /// The connection dropped and it is trying again.
    Reconnecting,
}

/// Why the stream could not start, or ended badly.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum StreamError {
    NoEncoder,
    NoOutput,
    NotStarted(Option<String>),
    Stopped(i32, Option<String>),
}

impl StreamError {
    pub fn message(&self) -> String {
        let with_reason = |text: &str, reason: &Option<String>| match reason {
            Some(reason) => format!("{text} ({reason})"),
            None => text.to_string(),
        };
        match self {
            StreamError::NoEncoder => {
                tr("No hay ningún codificador de video disponible.", "There is no video encoder available.").to_string()
            }
            StreamError::NoOutput => {
                tr("El motor no pudo preparar el directo.", "The engine could not set up the stream.").to_string()
            }
            StreamError::NotStarted(reason) => {
                with_reason(tr("El directo no pudo empezar.", "The stream could not start."), reason)
            }
            StreamError::Stopped(code, reason) => {
                let text = match code {
                    // OBS_OUTPUT_CONNECT_FAILED
                    -2 => tr("No se pudo conectar con Twitch.", "Could not connect to Twitch."),
                    // OBS_OUTPUT_INVALID_STREAM
                    -3 => tr("Twitch rechazó la clave de transmisión.", "Twitch refused the stream key."),
                    // OBS_OUTPUT_DISCONNECTED
                    -5 => tr("Se perdió la conexión con Twitch.", "The connection to Twitch was lost."),
                    // OBS_OUTPUT_ENCODE_ERROR
                    -8 => tr("El codificador falló: el directo se detuvo.", "The encoder failed: the stream stopped."),
                    _ => tr("El directo se detuvo por un error.", "The stream stopped because of an error."),
                };
                with_reason(text, reason)
            }
        }
    }
}

/// The engine, running. Dropping it shuts the engine down.
pub struct Engine {
    version: String,
}

impl Engine {
    /// The version of libobs.
    pub fn version(&self) -> &str {
        &self.version
    }
}

#[cfg(windows)]
mod bridge {
    use std::ffi::{c_char, c_int, c_void};

    pub type LogFn = unsafe extern "C" fn(level: c_int, text: *const c_char, param: *mut c_void);

    pub const OK: c_int = 0;
    pub const STARTUP_FAILED: c_int = 1;
    pub const AUDIO_FAILED: c_int = 2;
    pub const VIDEO_FAILED: c_int = 3;

    pub const RECORDING_NO_ENCODER: c_int = 1;
    pub const RECORDING_NO_OUTPUT: c_int = 2;

    pub const STREAM_NO_ENCODER: c_int = 1;
    pub const STREAM_NO_OUTPUT: c_int = 2;

    pub const STREAM_CONNECTING: c_int = 1;
    pub const STREAM_LIVE: c_int = 2;
    pub const STREAM_RECONNECTING: c_int = 3;

    pub type ItemFn = unsafe extern "C" fn(param: *mut c_void, name: *const c_char, id: *const c_char);

    extern "C" {
        pub fn ss_set_log(log: LogFn, param: *mut c_void);
        pub fn ss_engine_start(
            locale: *const c_char,
            config_dir: *const c_char,
            base_dir: *const c_char,
            width: u32,
            height: u32,
            fps: u32,
            detail: *mut c_int,
        ) -> c_int;
        pub fn ss_canvas_resize(width: u32, height: u32) -> c_int;
        pub fn ss_engine_version() -> *const c_char;
        pub fn ss_type_exists(kind: *const c_char) -> bool;
        pub fn ss_scene_create(canvas: c_int, name: *const c_char) -> *mut c_void;
        pub fn ss_scene_show(canvas: c_int, scene: *mut c_void, instant: bool);
        pub fn ss_transition_configure(
            kind: c_int,
            duration_ms: u32,
            stinger_h: *const c_char,
            stinger_v: *const c_char,
            point: u32,
            in_frames: bool,
        ) -> bool;
        pub fn ss_scene_destroy(canvas: c_int, scene: *mut c_void);
        pub fn ss_source_create(kind: *const c_char, name: *const c_char, settings_json: *const c_char) -> *mut c_void;
        pub fn ss_source_share(source: *mut c_void) -> *mut c_void;
        pub fn ss_source_release(source: *mut c_void);
        pub fn ss_layer_add(scene: *mut c_void, source: *mut c_void) -> *mut c_void;
        pub fn ss_layer_remove(layer: *mut c_void);
        pub fn ss_layer_release(layer: *mut c_void);
        pub fn ss_layer_set_visible(layer: *mut c_void, visible: bool);
        pub fn ss_layer_set_order(layer: *mut c_void, position: c_int);
        pub fn ss_layer_place(
            layer: *mut c_void,
            canvas: c_int,
            x: f32,
            y: f32,
            width: f32,
            height: f32,
            rotation: f32,
            flip_h: bool,
            flip_v: bool,
            stretch: bool,
            crop_left: c_int,
            crop_top: c_int,
            crop_right: c_int,
            crop_bottom: c_int,
        );
        pub fn ss_source_set_string(source: *mut c_void, key: *const c_char, value: *const c_char);
        pub fn ss_source_set_bool(source: *mut c_void, key: *const c_char, value: bool);
        pub fn ss_source_set_int(source: *mut c_void, key: *const c_char, value: i64);
        pub fn ss_source_press(source: *mut c_void, button: *const c_char) -> bool;
        pub fn ss_source_brillo(source: *mut c_void, settings_json: *const c_char) -> bool;
        pub fn ss_source_settings(source: *mut c_void) -> *mut c_char;
        pub fn ss_free(memory: *mut c_void);
        pub fn ss_source_options(source: *mut c_void, setting: *const c_char, item: ItemFn, param: *mut c_void);
        pub fn ss_source_size(source: *mut c_void, width: *mut u32, height: *mut u32);
        pub fn ss_performance(cpu: *mut f64, fps: *mut f64, lagged: *mut u32, total: *mut u32);
        pub fn ss_list(kind: c_int, item: ItemFn, param: *mut c_void);
        pub fn ss_audio_set_device(which: c_int, device_id: *const c_char);
        pub fn ss_stream_start(key: *const c_char, width: u32, height: u32, bitrate: c_int) -> c_int;
        pub fn ss_stream_stop();
        pub fn ss_stream_state() -> c_int;
        pub fn ss_stream_result(error: *mut *const c_char) -> c_int;
        pub fn ss_stream_stats(bytes: *mut u64, dropped: *mut c_int, total: *mut c_int);
        pub fn ss_keep_awake(awake: bool);
        pub fn ss_engine_stop();
        pub fn ss_audio_start(desktop_id: *const c_char, microphone_id: *const c_char) -> c_int;
        pub fn ss_audio_set_muted(which: c_int, muted: bool);
        pub fn ss_audio_set_volume(which: c_int, volume: f32);
        pub fn ss_audio_muted(which: c_int) -> bool;
        pub fn ss_audio_peak(which: c_int, channel: c_int) -> f32;
        pub fn ss_video_encoder() -> *const c_char;
        pub fn ss_recording_start(
            folder: *const c_char,
            canvas: c_int,
            width: u32,
            height: u32,
            tracks: bool,
            all_name: *const c_char,
            microphone_name: *const c_char,
            desktop_name: *const c_char,
            path: *mut c_char,
            path_size: usize,
        ) -> c_int;
        pub fn ss_recording_began() -> u64;
        pub fn ss_file_name(name: *const c_char, extension: *const c_char, out: *mut c_char, size: usize);
        pub fn ss_photo(source: *mut c_void, width: u32, height: u32, out: *mut u8, size: usize) -> bool;
        pub fn ss_recording_stop();
        pub fn ss_recording_active() -> bool;
        pub fn ss_recording_result(error: *mut *const c_char) -> c_int;
        pub fn ss_transparent_start(
            source: *mut c_void,
            folder: *const c_char,
            name: *const c_char,
            width: u32,
            height: u32,
            divisor: u32,
            follow: bool,
            path: *mut c_char,
            path_size: usize,
        ) -> bool;
        pub fn ss_transparent_stop();
        pub fn ss_transparent_began() -> u64;
        pub fn ss_movie_tracks(path: *const c_char) -> c_int;
        pub fn ss_movie_look(
            path: *const c_char,
            wanted: u32,
            points: *const u32,
            count: u32,
            values: *mut u16,
            width: *mut u32,
            height: *mut u32,
            pictures: *mut u32,
            samples: *mut u32,
        ) -> bool;
        pub fn ss_transparent_active() -> bool;
        pub fn ss_transparent_stats(late: *mut u32, total: *mut u32);
        pub fn ss_transparent_result(error: *mut *const c_char) -> c_int;
        pub fn ss_preview_request(canvas: c_int, width: u32, height: u32);
        pub fn ss_preview_frame(
            canvas: c_int,
            seen: std::ffi::c_long,
            out: *mut u8,
            capacity: usize,
            width: *mut u32,
            height: *mut u32,
        ) -> std::ffi::c_long;
    }
}

/// What libobs logs goes to the log of SharkStream.
#[cfg(windows)]
unsafe extern "C" fn on_engine_log(
    level: std::ffi::c_int,
    text: *const std::ffi::c_char,
    _param: *mut std::ffi::c_void,
) {
    if text.is_null() {
        return;
    }
    // SAFETY: the bridge passes a text ended in zero that lives during the call.
    let text = unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy();
    let mut level = log::Level::from_engine(level);
    // The browser source calls the interface of OBS, which SharkStream does not
    // have: those calls do nothing, but the library logs them as errors.
    if text.starts_with("Tried to call obs_frontend_") && level == log::Level::Error {
        level = log::Level::Warning;
    }
    log::write(level, &text);
}

#[cfg(windows)]
impl Engine {
    /// Starts the engine installed around the executable, with its canvases at
    /// `resolution`.
    pub fn start(resolution: Resolution) -> Result<Engine, EngineError> {
        use std::ffi::{CStr, CString};

        use sharkstream::i18n::{language, Language};
        use sharkstream::paths;

        let executable = std::env::current_exe().map_err(|_| EngineError::NotInstalled)?;
        let base = paths::install_base(&executable).ok_or(EngineError::NotInstalled)?;
        // libobs looks for its data relative to the working directory.
        let bin = executable.parent().ok_or(EngineError::NotInstalled)?;
        std::env::set_current_dir(bin).map_err(|_| EngineError::NotInstalled)?;

        let config = paths::data_dir().join("motor");
        let _ = std::fs::create_dir_all(&config);

        let locale = match language() {
            Language::Spanish => "es-ES",
            Language::English => "en-US",
        };
        let text = |value: String| CString::new(value).map_err(|_| EngineError::NotInstalled);
        let locale = text(locale.to_string())?;
        let config = text(paths::for_engine(&config))?;
        let base_text = text(paths::for_engine(&base))?;

        log::info(&format!("Motor en {}", base.display()));
        let mut detail = 0;
        let (width, height) = resolution.size(Canvas::Horizontal);
        // SAFETY: the texts live during the call; the engine is started once,
        // from the main thread, and stopped when `Engine` is dropped.
        let result = unsafe {
            bridge::ss_set_log(on_engine_log, std::ptr::null_mut());
            bridge::ss_engine_start(
                locale.as_ptr(),
                config.as_ptr(),
                base_text.as_ptr(),
                width,
                height,
                FPS,
                &mut detail,
            )
        };
        if result != bridge::OK {
            let error = match result {
                bridge::STARTUP_FAILED => EngineError::Startup,
                bridge::AUDIO_FAILED => EngineError::Audio,
                bridge::VIDEO_FAILED => EngineError::Video(detail),
                _ => EngineError::Modules,
            };
            log::error(&format!("El motor no arrancó: {error:?}"));
            // SAFETY: whatever did start is shut down.
            unsafe { bridge::ss_engine_stop() };
            return Err(error);
        }

        // SAFETY: a static text of libobs, ended in zero.
        let version = unsafe { CStr::from_ptr(bridge::ss_engine_version()) }.to_string_lossy().into_owned();
        log::info(&format!("Motor en marcha: libobs {version}, {width}x{height} a {FPS} fps"));
        set_canvas_size(resolution);
        Ok(Engine { version })
    }

    /// Gives the canvases another size, never during a recording or a stream.
    /// The layers must be placed again afterwards. `false`: they stay as they
    /// were.
    pub fn resize_canvases(&self, resolution: Resolution) -> bool {
        let (width, height) = resolution.size(Canvas::Horizontal);
        if canvas_size(Canvas::Horizontal) == (width, height) {
            return true;
        }
        // SAFETY: the engine is running.
        let result = unsafe { bridge::ss_canvas_resize(width, height) };
        if result != 0 {
            log::error(&format!("No se pudo cambiar el lienzo a {width}x{height}: código {result}"));
            return false;
        }
        log::info(&format!("Lienzo a {width}x{height}"));
        set_canvas_size(resolution);
        true
    }
}

// The scenes, their sources and their layers. The handles come from the
// engine running in `self` and are only used while it runs.
#[cfg(windows)]
impl Engine {
    /// Whether the engine can make sources of type `kind`.
    pub fn has_type(&self, kind: &str) -> bool {
        let kind = text(kind);
        // SAFETY: the engine is running; the text lives during the call.
        unsafe { bridge::ss_type_exists(kind.as_ptr()) }
    }

    pub fn create_scene(&self, canvas: Canvas, name: &str) -> Option<SceneHandle> {
        let name = text(name);
        // SAFETY: the engine is running; the text lives during the call.
        let scene = unsafe { bridge::ss_scene_create(canvas.index(), name.as_ptr()) };
        (!scene.is_null()).then_some(SceneHandle(scene))
    }

    /// Puts `scene` on its canvas (nothing, with `None`): through the
    /// transition, or at once with `instant`.
    pub fn show_scene(&self, canvas: Canvas, scene: Option<SceneHandle>, instant: bool) {
        // SAFETY: a scene of this engine and canvas, or null.
        unsafe { bridge::ss_scene_show(canvas.index(), scene.map_or(std::ptr::null_mut(), |scene| scene.0), instant) };
    }

    /// Changes the transition between scenes, on both canvases.
    pub fn configure_transition(&self, transition: &sharkstream::settings::Transition) -> bool {
        use sharkstream::settings::TransitionKind;
        let kind = match transition.kind {
            TransitionKind::Cut => 0,
            TransitionKind::Fade => 1,
            // Without a video yet, a stinger is a cut.
            TransitionKind::Stinger if transition.stinger_h.is_empty() => 0,
            TransitionKind::Stinger => 2,
        };
        let (horizontal, vertical) = (text(&transition.stinger_h), text(&transition.stinger_v));
        // SAFETY: the engine is running; the texts live during the call.
        let done = unsafe {
            bridge::ss_transition_configure(
                kind,
                transition.duration_ms,
                horizontal.as_ptr(),
                vertical.as_ptr(),
                if transition.point_in_frames { transition.point_frames } else { transition.point_ms },
                transition.point_in_frames,
            )
        };
        log::info(&format!("Transición: {:?}", transition.kind));
        if !done {
            log::error("No se pudo preparar la transición");
        }
        done
    }

    /// Gives the scene back; its layers must have been released.
    pub fn destroy_scene(&self, canvas: Canvas, scene: SceneHandle) {
        // SAFETY: a scene of this engine and canvas, not used again.
        unsafe { bridge::ss_scene_destroy(canvas.index(), scene.0) };
    }

    /// A new source of type `kind`.
    pub fn create_source(&self, kind: &str, name: &str, settings: &serde_json::Value) -> Option<SourceHandle> {
        let (kind, name, settings) = (text(kind), text(name), text(&settings.to_string()));
        // SAFETY: the engine is running; the texts live during the call.
        let source = unsafe { bridge::ss_source_create(kind.as_ptr(), name.as_ptr(), settings.as_ptr()) };
        (!source.is_null()).then_some(SourceHandle(source))
    }

    /// The same source once more, for another scene: each one is given back
    /// with [`Engine::release_source`].
    pub fn share_source(&self, source: SourceHandle) -> Option<SourceHandle> {
        // SAFETY: a source of this engine.
        let source = unsafe { bridge::ss_source_share(source.0) };
        (!source.is_null()).then_some(SourceHandle(source))
    }

    /// The stroke and the glow around the picture of a source.
    pub fn set_effects(&self, source: SourceHandle, effects: &Effects) {
        let settings = effects.settings().map(|settings| text(&settings.to_string()));
        let pointer = settings.as_ref().map_or(std::ptr::null(), |settings| settings.as_ptr());
        // SAFETY: a source of this engine; the text lives during the call.
        if !unsafe { bridge::ss_source_brillo(source.0, pointer) } {
            log::error("No se pudo poner el contorno o el brillo de una fuente");
        }
    }

    /// Gives the source back (its layers keep it while they are in a scene).
    pub fn release_source(&self, source: SourceHandle) {
        // SAFETY: a source of this engine, not used again by the application.
        unsafe { bridge::ss_source_release(source.0) };
    }

    /// Puts `source` on top of `scene`.
    pub fn add_layer(&self, scene: SceneHandle, source: SourceHandle) -> Option<LayerHandle> {
        // SAFETY: a scene and a source of this engine.
        let layer = unsafe { bridge::ss_layer_add(scene.0, source.0) };
        (!layer.is_null()).then_some(LayerHandle(layer))
    }

    /// Takes the layer out of its scene.
    pub fn remove_layer(&self, layer: LayerHandle) {
        // SAFETY: a layer of this engine, not used again.
        unsafe { bridge::ss_layer_remove(layer.0) };
    }

    /// Gives the layer back, leaving it in its scene (which is going too).
    pub fn release_layer(&self, layer: LayerHandle) {
        // SAFETY: a layer of this engine, not used again.
        unsafe { bridge::ss_layer_release(layer.0) };
    }

    pub fn set_layer_visible(&self, layer: LayerHandle, visible: bool) {
        // SAFETY: a layer of this engine.
        unsafe { bridge::ss_layer_set_visible(layer.0, visible) };
    }

    /// The place of the layer in the pile: 0 is the bottom one.
    pub fn set_layer_order(&self, layer: LayerHandle, position: usize) {
        // SAFETY: a layer of this engine.
        unsafe { bridge::ss_layer_set_order(layer.0, position as i32) };
    }

    pub fn place_layer(&self, layer: LayerHandle, canvas: Canvas, placement: Placement, transform: Transform) {
        let placement = placement.clamped();
        let crop = transform.crop;
        let side = |pixels: u32| pixels.min(std::ffi::c_int::MAX as u32) as std::ffi::c_int;
        // SAFETY: a layer of this engine, in a scene of `canvas`.
        unsafe {
            bridge::ss_layer_place(
                layer.0,
                canvas.index(),
                placement.x,
                placement.y,
                placement.w,
                placement.h,
                transform.rotation as f32,
                transform.flip_h,
                transform.flip_v,
                transform.stretch,
                side(crop.left),
                side(crop.top),
                side(crop.right),
                side(crop.bottom),
            )
        };
    }

    pub fn set_source_text(&self, source: SourceHandle, key: &str, value: &str) {
        let (key, value) = (text(key), text(value));
        // SAFETY: a source of this engine; the texts live during the call.
        unsafe { bridge::ss_source_set_string(source.0, key.as_ptr(), value.as_ptr()) };
    }

    pub fn set_source_flag(&self, source: SourceHandle, key: &str, value: bool) {
        let key = text(key);
        // SAFETY: a source of this engine; the text lives during the call.
        unsafe { bridge::ss_source_set_bool(source.0, key.as_ptr(), value) };
    }

    pub fn set_source_number(&self, source: SourceHandle, key: &str, value: i64) {
        let key = text(key);
        // SAFETY: a source of this engine; the text lives during the call.
        unsafe { bridge::ss_source_set_int(source.0, key.as_ptr(), value) };
    }

    /// Presses a button of the source (like the reload of a browser source).
    pub fn press_source_button(&self, source: SourceHandle, button: &str) -> bool {
        let button = text(button);
        // SAFETY: a source of this engine; the text lives during the call.
        unsafe { bridge::ss_source_press(source.0, button.as_ptr()) }
    }

    /// The settings of the source, as the engine keeps them.
    pub fn source_settings(&self, source: SourceHandle) -> serde_json::Value {
        // SAFETY: a source of this engine; the text is copied and given back.
        let json = unsafe { bridge::ss_source_settings(source.0) };
        if json.is_null() {
            return serde_json::Value::Null;
        }
        let value = engine_text(json).and_then(|json| serde_json::from_str(&json).ok());
        // SAFETY: allocated by the engine for this call.
        unsafe { bridge::ss_free(json.cast()) };
        value.unwrap_or(serde_json::Value::Null)
    }

    /// The options the source offers for its setting `setting`.
    pub fn source_options(&self, source: SourceHandle, setting: &str) -> Vec<Choice> {
        let setting = text(setting);
        let mut choices: Vec<Choice> = Vec::new();
        // SAFETY: a source of this engine; `add_choice` only touches `choices`.
        unsafe {
            bridge::ss_source_options(
                source.0,
                setting.as_ptr(),
                add_choice,
                &mut choices as *mut Vec<Choice> as *mut std::ffi::c_void,
            )
        };
        choices
    }

    /// Asks the engine for the pictures of `canvas` at `width` x `height` pixels
    /// (0 x 0: none).
    pub fn preview_request(&self, canvas: Canvas, width: u32, height: u32) {
        // SAFETY: the engine is running.
        unsafe { bridge::ss_preview_request(canvas.index(), width, height) };
    }

    /// The last picture of `canvas` (RGBA), if newer than `seen`: copied into
    /// `pixels`, its number left in `seen`, and its size returned.
    pub fn preview_frame(&self, canvas: Canvas, seen: &mut i64, pixels: &mut Vec<u8>) -> Option<(u32, u32)> {
        let (mut width, mut height) = (0u32, 0u32);
        let last = *seen as std::ffi::c_long;
        // SAFETY: the engine is running; `pixels` has the capacity given.
        let id = unsafe {
            bridge::ss_preview_frame(canvas.index(), last, pixels.as_mut_ptr(), pixels.len(), &mut width, &mut height)
        };
        if id == last {
            // Nothing new; or the picture did not fit, and the next call will have room.
            let needed = width as usize * height as usize * 4;
            if needed > pixels.len() {
                pixels.resize(needed, 0);
            }
            return None;
        }
        *seen = id as i64;
        Some((width, height))
    }

    /// The size of the picture of the source, in pixels (0 while it has none).
    pub fn source_size(&self, source: SourceHandle) -> (u32, u32) {
        let (mut width, mut height) = (0, 0);
        // SAFETY: a source of this engine; the two places are valid.
        unsafe { bridge::ss_source_size(source.0, &mut width, &mut height) };
        (width, height)
    }

    pub fn performance(&self) -> Performance {
        let mut performance = Performance::default();
        // SAFETY: the engine is running; the four places are valid.
        unsafe {
            bridge::ss_performance(
                &mut performance.cpu,
                &mut performance.fps,
                &mut performance.lagged,
                &mut performance.total,
            )
        };
        performance
    }
}

#[cfg(windows)]
impl Engine {
    /// Starts the sound of the computer and the microphone, from the devices
    /// given (empty: the ones chosen in Windows).
    pub fn start_sound(&self, desktop: &str, microphone: &str) {
        let (desktop, microphone) = (text(desktop), text(microphone));
        // SAFETY: the engine is running; the texts live during the call.
        let created = unsafe { bridge::ss_audio_start(desktop.as_ptr(), microphone.as_ptr()) };
        for sound in Sound::ALL {
            if created & (1 << sound.index()) == 0 {
                log::warning(&format!("No se pudo crear la fuente de sonido {sound:?}"));
            }
        }
    }

    /// Changes the device of a sound (empty: the one of Windows).
    pub fn set_device(&self, sound: Sound, device: &str) {
        let device = text(device);
        // SAFETY: the engine is running; the text lives during the call.
        unsafe { bridge::ss_audio_set_device(sound.index(), device.as_ptr()) };
    }

    /// The devices there are for a sound, without the one of Windows.
    pub fn devices(&self, sound: Sound) -> Vec<Choice> {
        let mut devices = list(sound.index());
        // The engine offers it as "default": the window has its own entry for it.
        devices.retain(|device| device.id != "default");
        devices
    }

    /// Goes live on Twitch with `key`: the horizontal canvas at `resolution`
    /// and `bitrate` kbps. Connecting takes a moment: see
    /// [`Engine::stream_state`].
    pub fn start_stream(&self, key: &str, resolution: Resolution, bitrate: u32) -> Result<(), StreamError> {
        let key = text(key);
        let (width, height) = resolution.size(Canvas::Horizontal);
        // SAFETY: the engine is running; the text lives during the call.
        let result = unsafe { bridge::ss_stream_start(key.as_ptr(), width, height, bitrate as i32) };
        match result {
            bridge::OK => {
                log::info(&format!("Conectando con Twitch: {width}x{height} a {bitrate} kbps"));
                Ok(())
            }
            bridge::STREAM_NO_ENCODER => Err(StreamError::NoEncoder),
            bridge::STREAM_NO_OUTPUT => Err(StreamError::NoOutput),
            _ => Err(StreamError::NotStarted(self.stream_result().1)),
        }
        .inspect_err(|error| log::error(&format!("El directo no empezó: {error:?}")))
    }

    pub fn stop_stream(&self) {
        log::info("Terminando el directo");
        // SAFETY: the engine is running.
        unsafe { bridge::ss_stream_stop() };
    }

    pub fn stream_state(&self) -> StreamState {
        // SAFETY: the engine is running.
        match unsafe { bridge::ss_stream_state() } {
            bridge::STREAM_CONNECTING => StreamState::Connecting,
            bridge::STREAM_LIVE => StreamState::Live,
            bridge::STREAM_RECONNECTING => StreamState::Reconnecting,
            _ => StreamState::Off,
        }
    }

    /// How the last stream ended.
    pub fn stream_end(&self) -> Result<(), StreamError> {
        match self.stream_result() {
            (0, _) => Ok(()),
            (code, reason) => {
                log::error(&format!("El directo terminó con el código {code}: {reason:?}"));
                Err(StreamError::Stopped(code, reason))
            }
        }
    }

    fn stream_result(&self) -> (i32, Option<String>) {
        let mut error = std::ptr::null();
        // SAFETY: the engine is running; the text belongs to the engine and is
        // copied right away.
        let code = unsafe { bridge::ss_stream_result(&mut error) };
        (code, engine_text(error))
    }

    /// What the stream has sent: bytes, and frames dropped of the total.
    pub fn stream_stats(&self) -> (u64, i32, i32) {
        let (mut bytes, mut dropped, mut total) = (0, 0, 0);
        // SAFETY: the engine is running; the three places are valid.
        unsafe { bridge::ss_stream_stats(&mut bytes, &mut dropped, &mut total) };
        (bytes, dropped, total)
    }

    pub fn set_muted(&self, sound: Sound, muted: bool) {
        // SAFETY: the engine is running; an unknown sound is ignored.
        unsafe { bridge::ss_audio_set_muted(sound.index(), muted) };
    }

    /// Sets the volume of a sound, in dB (0 as it comes; at -60, silence).
    pub fn set_volume(&self, sound: Sound, db: f32) {
        let factor = if db <= -60.0 { 0.0 } else { 10f32.powf(db.min(0.0) / 20.0) };
        // SAFETY: the engine is running; an unknown sound is ignored.
        unsafe { bridge::ss_audio_set_volume(sound.index(), factor) };
    }

    pub fn is_muted(&self, sound: Sound) -> bool {
        // SAFETY: the engine is running.
        unsafe { bridge::ss_audio_muted(sound.index()) }
    }

    /// The loudest peak of the last moment on the left and on the right, in dB:
    /// from minus infinity (silence) to 0 (the most there can be).
    pub fn peaks(&self, sound: Sound) -> [f32; 2] {
        // SAFETY: the engine is running.
        [0, 1].map(|channel| unsafe { bridge::ss_audio_peak(sound.index(), channel) })
    }

    /// Keeps the computer and its screen from going to sleep, or lets them
    /// again. Always from the thread of the window: Windows keeps it per thread.
    pub fn keep_awake(&self, awake: bool) {
        // SAFETY: the engine is running.
        unsafe { bridge::ss_keep_awake(awake) };
    }

    /// The video encoder that will be used, if there is any.
    pub fn encoder(&self) -> Option<Encoder> {
        // SAFETY: the engine is running; the text is static.
        let id = unsafe { bridge::ss_video_encoder() };
        if id.is_null() {
            return None;
        }
        // SAFETY: a static text ended in zero.
        let id = unsafe { std::ffi::CStr::from_ptr(id) }.to_string_lossy();
        Encoder::from_id(&id)
    }

    /// Starts recording `canvas` at `resolution` into `folder` (created if
    /// missing). With `tracks`, the microphone and the sound of the computer also
    /// go apart, each in its own track. Returns the file.
    pub fn start_recording(
        &self,
        folder: &std::path::Path,
        canvas: Canvas,
        resolution: Resolution,
        tracks: bool,
    ) -> Result<std::path::PathBuf, RecordingError> {
        use std::ffi::{c_char, CStr, CString};

        std::fs::create_dir_all(folder).map_err(|error| {
            log::error(&format!("No se pudo crear {}: {error}", folder.display()));
            RecordingError::Folder(folder.display().to_string())
        })?;
        let folder_text = CString::new(sharkstream::paths::for_engine(folder))
            .map_err(|_| RecordingError::Folder(folder.display().to_string()))?;
        let mut path = vec![0 as c_char; 2048];
        let (width, height) = resolution.size(canvas);
        let names = [tr("Todo", "Everything"), Sound::Microphone.name(), Sound::Desktop.name()]
            .map(|name| CString::new(name).unwrap_or_default());
        // SAFETY: the engine is running; `path` has the size given.
        let result = unsafe {
            bridge::ss_recording_start(
                folder_text.as_ptr(),
                canvas.index(),
                width,
                height,
                tracks,
                names[0].as_ptr(),
                names[1].as_ptr(),
                names[2].as_ptr(),
                path.as_mut_ptr(),
                path.len(),
            )
        };
        match result {
            bridge::OK => {
                // SAFETY: the bridge wrote a text ended in zero.
                let path = unsafe { CStr::from_ptr(path.as_ptr()) }.to_string_lossy().into_owned();
                // The engine writes it with forward slashes: rebuilt the Windows way.
                let file = match std::path::Path::new(&path).file_name() {
                    Some(name) => folder.join(name),
                    None => std::path::PathBuf::from(&path),
                };
                log::info(&format!("Grabando {width}x{height} en {}", file.display()));
                Ok(file)
            }
            bridge::RECORDING_NO_ENCODER => Err(RecordingError::NoEncoder),
            bridge::RECORDING_NO_OUTPUT => Err(RecordingError::NoOutput),
            _ => Err(RecordingError::NotStarted(self.recording_result().1)),
        }
        .inspect_err(|error| log::error(&format!("La grabación no empezó: {error:?}")))
    }

    /// Asks the recording to end; it is over when [`Engine::recording`] says so.
    pub fn stop_recording(&self) {
        log::info("Deteniendo la grabación");
        // SAFETY: the engine is running.
        unsafe { bridge::ss_recording_stop() };
    }

    /// Whether a recording is running or still closing its file.
    pub fn recording(&self) -> bool {
        // SAFETY: the engine is running.
        unsafe { bridge::ss_recording_active() }
    }

    /// Starts recording `source` alone, without background, into a .mov of
    /// `size` pixels in `folder` (created if missing); with `half`, half of the
    /// pictures. With `follow`, a recording of a canvas starts right after and
    /// both begin with the same picture. Returns the file.
    pub fn start_transparent(
        &self,
        source: SourceHandle,
        folder: &std::path::Path,
        size: (u32, u32),
        half: bool,
        follow: bool,
    ) -> Result<std::path::PathBuf, RecordingError> {
        use std::ffi::{c_char, CStr, CString};

        let no_folder = || RecordingError::Folder(folder.display().to_string());
        std::fs::create_dir_all(folder).map_err(|error| {
            log::error(&format!("No se pudo crear {}: {error}", folder.display()));
            no_folder()
        })?;
        let folder_text = CString::new(sharkstream::paths::for_engine(folder)).map_err(|_| no_folder())?;
        let name = CString::new(tr("SharkStream sin fondo", "SharkStream no background")).map_err(|_| no_folder())?;
        let mut path = vec![0 as c_char; 2048];
        // SAFETY: a source of this engine; `path` has the size given.
        let started = unsafe {
            bridge::ss_transparent_start(
                source.0,
                folder_text.as_ptr(),
                name.as_ptr(),
                size.0,
                size.1,
                if half { 2 } else { 1 },
                follow,
                path.as_mut_ptr(),
                path.len(),
            )
        };
        if !started {
            let error = RecordingError::NotStarted(self.transparent_result().1);
            log::error(&format!("La grabación sin fondo no empezó: {error:?}"));
            return Err(error);
        }
        // SAFETY: the bridge wrote a text ended in zero.
        let path = unsafe { CStr::from_ptr(path.as_ptr()) }.to_string_lossy().into_owned();
        // The engine writes it with forward slashes: rebuilt the Windows way.
        let file = match std::path::Path::new(&path).file_name() {
            Some(name) => folder.join(name),
            None => std::path::PathBuf::from(&path),
        };
        log::info(&format!("Grabando sin fondo {}x{} en {}", size.0, size.1, file.display()));
        Ok(file)
    }

    /// A photo of `source` alone, without background: RGBA, 8 bits, with the colour
    /// not multiplied by the opacity. `None` if it has no picture.
    pub fn photo(&self, source: SourceHandle, (width, height): (u32, u32)) -> Option<Vec<u8>> {
        let mut pixels = vec![0; width as usize * height as usize * 4];
        // SAFETY: a source of this engine; `pixels` has the size given.
        let done = unsafe { bridge::ss_photo(source.0, width, height, pixels.as_mut_ptr(), pixels.len()) };
        done.then_some(pixels)
    }

    /// A name for a new file: `name`, the date and the time.
    pub fn file_name(&self, name: &str, extension: &str) -> String {
        use std::ffi::{c_char, CStr, CString};

        let (name, extension) = (CString::new(name).unwrap_or_default(), CString::new(extension).unwrap_or_default());
        let mut out = [0 as c_char; 256];
        // SAFETY: the texts live during the call; the bridge writes a text ended in
        // zero into `out`, which has the size given.
        unsafe {
            bridge::ss_file_name(name.as_ptr(), extension.as_ptr(), out.as_mut_ptr(), out.len());
            CStr::from_ptr(out.as_ptr()).to_string_lossy().into_owned()
        }
    }

    /// How much later the recording without background began than the one of the
    /// canvas, in milliseconds, once both have begun.
    pub fn transparent_delay(&self) -> Option<f64> {
        // SAFETY: the engine is running.
        let (other, this) = unsafe { (bridge::ss_recording_began(), bridge::ss_transparent_began()) };
        (other != 0 && this != 0).then(|| (this as f64 - other as f64) / 1e6)
    }

    /// For the test of the engine: how many tracks of sound a file has.
    pub fn tracks_of(&self, file: &std::path::Path) -> i32 {
        let Ok(path) = std::ffi::CString::new(sharkstream::paths::for_engine(file)) else { return -1 };
        // SAFETY: the text lives during the call.
        unsafe { bridge::ss_movie_tracks(path.as_ptr()) }
    }

    /// Asks it to end; it is over when [`Engine::recording_transparent`] says so.
    pub fn stop_transparent(&self) {
        log::info("Deteniendo la grabación sin fondo");
        // SAFETY: the engine is running.
        unsafe { bridge::ss_transparent_stop() };
    }

    /// Whether it is running or still closing its file. When it ended, it also
    /// gives back what it used.
    pub fn recording_transparent(&self) -> bool {
        // SAFETY: the engine is running.
        unsafe { bridge::ss_transparent_active() }
    }

    /// The share of its pictures (0 to 1) the computer did not record in time.
    pub fn transparent_late(&self) -> f64 {
        let (mut late, mut total) = (0, 0);
        // SAFETY: the engine is running; the two places are valid.
        unsafe { bridge::ss_transparent_stats(&mut late, &mut total) };
        f64::from(late) / f64::from(total.max(1))
    }

    /// How the last one ended.
    pub fn transparent_end(&self) -> Result<(), RecordingError> {
        match self.transparent_result() {
            (0, _) => Ok(()),
            (code, reason) => {
                log::error(&format!("La grabación sin fondo terminó con el código {code}: {reason:?}"));
                Err(RecordingError::Stopped(code, reason))
            }
        }
    }

    /// For the test of the engine: the values (Y, U, V and opacity, of 10 bits) of
    /// `points` in the picture `wanted` of a movie, its size, and how many
    /// pictures and samples of sound it has.
    pub fn look_at_movie<const N: usize>(
        &self,
        file: &std::path::Path,
        wanted: u32,
        points: [[u32; 2]; N],
    ) -> Option<Movie<N>> {
        let path = std::ffi::CString::new(sharkstream::paths::for_engine(file)).ok()?;
        let (mut values, mut size, mut pictures, mut samples) = ([[0; 4]; N], (0, 0), 0, 0);
        // SAFETY: `points` has two numbers for each of the N, and `values` four.
        let found = unsafe {
            bridge::ss_movie_look(
                path.as_ptr(),
                wanted,
                points.as_ptr().cast(),
                N as u32,
                values.as_mut_ptr().cast(),
                &mut size.0,
                &mut size.1,
                &mut pictures,
                &mut samples,
            )
        };
        found.then_some(Movie { values, size, pictures, samples })
    }

    fn transparent_result(&self) -> (i32, Option<String>) {
        let mut error = std::ptr::null();
        // SAFETY: the engine is running; the text belongs to the bridge and is
        // copied right away.
        let code = unsafe { bridge::ss_transparent_result(&mut error) };
        let reason = (!error.is_null())
            .then(|| unsafe { std::ffi::CStr::from_ptr(error) }.to_string_lossy().into_owned())
            .filter(|reason| !reason.is_empty());
        (code, reason)
    }

    /// How the last recording ended.
    pub fn recording_end(&self) -> Result<(), RecordingError> {
        match self.recording_result() {
            (0, _) => Ok(()),
            (code, reason) => {
                log::error(&format!("La grabación terminó con el código {code}: {reason:?}"));
                Err(RecordingError::Stopped(code, reason))
            }
        }
    }

    /// The code of the last stop and the reason the engine gave, if any.
    fn recording_result(&self) -> (i32, Option<String>) {
        let mut error = std::ptr::null();
        // SAFETY: the engine is running; the text belongs to the engine and is
        // copied right away.
        let code = unsafe { bridge::ss_recording_result(&mut error) };
        (code, engine_text(error))
    }
}

/// A text for the engine; one with a zero inside (which cannot come from the
/// interface) goes empty.
#[cfg(windows)]
fn text(value: &str) -> std::ffi::CString {
    std::ffi::CString::new(value).unwrap_or_default()
}

/// A text the engine gave, if there is one and it is not empty.
#[cfg(windows)]
fn engine_text(text: *const std::ffi::c_char) -> Option<String> {
    // SAFETY: a text of the engine ended in zero, read right away.
    (!text.is_null())
        .then(|| unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().into_owned())
        .filter(|text| !text.is_empty())
}

/// Adds an option the engine lists to the vector `param` points to.
#[cfg(windows)]
unsafe extern "C" fn add_choice(
    param: *mut std::ffi::c_void,
    name: *const std::ffi::c_char,
    id: *const std::ffi::c_char,
) {
    // SAFETY: `param` is a vector that lives during the listing.
    let choices = unsafe { &mut *(param as *mut Vec<Choice>) };
    if let (Some(name), Some(id)) = (engine_text(name), engine_text(id)) {
        choices.push(Choice { name, id });
    }
}

/// The options of one of the lists of the engine.
#[cfg(windows)]
fn list(kind: std::ffi::c_int) -> Vec<Choice> {
    let mut choices: Vec<Choice> = Vec::new();
    // SAFETY: the engine is running; `add_choice` only touches `choices`.
    unsafe { bridge::ss_list(kind, add_choice, &mut choices as *mut Vec<Choice> as *mut std::ffi::c_void) };
    choices
}

#[cfg(windows)]
impl Drop for Engine {
    fn drop(&mut self) {
        log::info("Cerrando el motor");
        // SAFETY: the engine was started by `Engine::start`.
        unsafe { bridge::ss_engine_stop() };
    }
}

#[cfg(not(windows))]
impl Engine {
    pub fn start(_resolution: Resolution) -> Result<Engine, EngineError> {
        log::warning("El motor solo existe para Windows");
        Err(EngineError::Unsupported)
    }

    pub fn resize_canvases(&self, _resolution: Resolution) -> bool {
        true
    }

    pub fn start_sound(&self, _desktop: &str, _microphone: &str) {}

    pub fn set_device(&self, _sound: Sound, _device: &str) {}

    pub fn devices(&self, _sound: Sound) -> Vec<Choice> {
        Vec::new()
    }

    pub fn has_type(&self, _kind: &str) -> bool {
        false
    }

    pub fn create_scene(&self, _canvas: Canvas, _name: &str) -> Option<SceneHandle> {
        None
    }

    pub fn show_scene(&self, _canvas: Canvas, _scene: Option<SceneHandle>, _instant: bool) {}

    pub fn configure_transition(&self, _transition: &sharkstream::settings::Transition) -> bool {
        true
    }

    pub fn destroy_scene(&self, _canvas: Canvas, _scene: SceneHandle) {}

    pub fn create_source(&self, _kind: &str, _name: &str, _settings: &serde_json::Value) -> Option<SourceHandle> {
        None
    }

    pub fn share_source(&self, _source: SourceHandle) -> Option<SourceHandle> {
        None
    }

    pub fn set_effects(&self, _source: SourceHandle, _effects: &Effects) {}

    pub fn release_source(&self, _source: SourceHandle) {}

    pub fn add_layer(&self, _scene: SceneHandle, _source: SourceHandle) -> Option<LayerHandle> {
        None
    }

    pub fn remove_layer(&self, _layer: LayerHandle) {}

    pub fn release_layer(&self, _layer: LayerHandle) {}

    pub fn set_layer_visible(&self, _layer: LayerHandle, _visible: bool) {}

    pub fn set_layer_order(&self, _layer: LayerHandle, _position: usize) {}

    pub fn place_layer(&self, _layer: LayerHandle, _canvas: Canvas, _placement: Placement, _transform: Transform) {}

    pub fn set_source_text(&self, _source: SourceHandle, _key: &str, _value: &str) {}

    pub fn set_source_flag(&self, _source: SourceHandle, _key: &str, _value: bool) {}

    pub fn set_source_number(&self, _source: SourceHandle, _key: &str, _value: i64) {}

    pub fn press_source_button(&self, _source: SourceHandle, _button: &str) -> bool {
        false
    }

    pub fn source_settings(&self, _source: SourceHandle) -> serde_json::Value {
        serde_json::Value::Null
    }

    pub fn source_options(&self, _source: SourceHandle, _setting: &str) -> Vec<Choice> {
        Vec::new()
    }

    pub fn source_size(&self, _source: SourceHandle) -> (u32, u32) {
        (0, 0)
    }

    pub fn preview_request(&self, _canvas: Canvas, _width: u32, _height: u32) {}

    pub fn preview_frame(&self, _canvas: Canvas, _seen: &mut i64, _pixels: &mut Vec<u8>) -> Option<(u32, u32)> {
        None
    }

    pub fn performance(&self) -> Performance {
        Performance::default()
    }

    pub fn start_stream(&self, _key: &str, _resolution: Resolution, _bitrate: u32) -> Result<(), StreamError> {
        Err(StreamError::NoEncoder)
    }

    pub fn stop_stream(&self) {}

    pub fn stream_state(&self) -> StreamState {
        StreamState::Off
    }

    pub fn stream_end(&self) -> Result<(), StreamError> {
        Ok(())
    }

    pub fn stream_stats(&self) -> (u64, i32, i32) {
        (0, 0, 0)
    }

    pub fn set_muted(&self, _sound: Sound, _muted: bool) {}

    pub fn is_muted(&self, _sound: Sound) -> bool {
        false
    }

    pub fn set_volume(&self, _sound: Sound, _db: f32) {}

    pub fn peaks(&self, _sound: Sound) -> [f32; 2] {
        [f32::NEG_INFINITY; 2]
    }

    pub fn keep_awake(&self, _awake: bool) {}

    pub fn encoder(&self) -> Option<Encoder> {
        None
    }

    pub fn start_recording(
        &self,
        _folder: &std::path::Path,
        _canvas: Canvas,
        _resolution: Resolution,
        _tracks: bool,
    ) -> Result<std::path::PathBuf, RecordingError> {
        Err(RecordingError::NoEncoder)
    }

    pub fn stop_recording(&self) {}

    pub fn start_transparent(
        &self,
        _source: SourceHandle,
        _folder: &std::path::Path,
        _size: (u32, u32),
        _half: bool,
        _follow: bool,
    ) -> Result<std::path::PathBuf, RecordingError> {
        Err(RecordingError::NotStarted(None))
    }

    pub fn photo(&self, _source: SourceHandle, _size: (u32, u32)) -> Option<Vec<u8>> {
        None
    }

    pub fn file_name(&self, name: &str, extension: &str) -> String {
        format!("{name}.{extension}")
    }

    pub fn transparent_delay(&self) -> Option<f64> {
        None
    }

    pub fn tracks_of(&self, _file: &std::path::Path) -> i32 {
        -1
    }

    pub fn stop_transparent(&self) {}

    pub fn recording_transparent(&self) -> bool {
        false
    }

    pub fn transparent_late(&self) -> f64 {
        0.0
    }

    pub fn transparent_end(&self) -> Result<(), RecordingError> {
        Ok(())
    }

    pub fn look_at_movie<const N: usize>(
        &self,
        _file: &std::path::Path,
        _wanted: u32,
        _points: [[u32; 2]; N],
    ) -> Option<Movie<N>> {
        None
    }

    pub fn recording(&self) -> bool {
        false
    }

    pub fn recording_end(&self) -> Result<(), RecordingError> {
        Ok(())
    }
}
