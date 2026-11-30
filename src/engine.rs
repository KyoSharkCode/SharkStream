//! The engine: libobs, reached through the bridge (`motor/puente/puente.c`).
//!
//! There is one engine per process. It captures, composes the scene, encodes
//! and sends; the application only tells it what to do.

use sharkstream::i18n::{tr, trf};
use sharkstream::log;

/// The canvas of this first version: Full HD at 60 frames per second.
pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
pub const FPS: u32 = 60;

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

/// Why the screen could not be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum ScreenError {
    NoSource,
    NoMonitor,
}

impl ScreenError {
    pub fn message(self) -> &'static str {
        match self {
            ScreenError::NoSource => {
                tr("No se pudo crear la captura de pantalla.", "The screen capture could not be created.")
            }
            ScreenError::NoMonitor => tr("No se encontró ningún monitor.", "No monitor was found."),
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

    pub const SCREEN_NO_SOURCE: c_int = 1;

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
        pub fn ss_engine_version() -> *const c_char;
        pub fn ss_show_screen() -> c_int;
        pub fn ss_engine_stop();
        pub fn ss_preview_create(hwnd: *mut c_void, cx: u32, cy: u32, background: u32) -> *mut c_void;
        pub fn ss_preview_resize(preview: *mut c_void, cx: u32, cy: u32);
        pub fn ss_preview_destroy(preview: *mut c_void);
    }
}

#[cfg(windows)]
pub use bridge::{ss_preview_create, ss_preview_destroy, ss_preview_resize};

/// What libobs logs goes to the log of SharkStream.
#[cfg(windows)]
unsafe extern "C" fn on_engine_log(level: std::ffi::c_int, text: *const std::ffi::c_char, _param: *mut std::ffi::c_void) {
    if text.is_null() {
        return;
    }
    // SAFETY: the bridge passes a text ended in zero that lives during the call.
    let text = unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy();
    log::write(log::Level::from_engine(level), &text);
}

#[cfg(windows)]
impl Engine {
    /// Starts the engine installed around the executable.
    pub fn start() -> Result<Engine, EngineError> {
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
        // SAFETY: the texts live during the call; the engine is started once,
        // from the main thread, and stopped when `Engine` is dropped.
        let result = unsafe {
            bridge::ss_set_log(on_engine_log, std::ptr::null_mut());
            bridge::ss_engine_start(locale.as_ptr(), config.as_ptr(), base_text.as_ptr(), WIDTH, HEIGHT, FPS, &mut detail)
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
        log::info(&format!("Motor en marcha: libobs {version}, {WIDTH}x{HEIGHT} a {FPS} fps"));
        Ok(Engine { version })
    }

    /// Puts the first monitor on the canvas.
    pub fn show_screen(&self) -> Result<(), ScreenError> {
        // SAFETY: the engine is running (`self` exists).
        match unsafe { bridge::ss_show_screen() } {
            bridge::OK => Ok(()),
            bridge::SCREEN_NO_SOURCE => Err(ScreenError::NoSource),
            _ => Err(ScreenError::NoMonitor),
        }
    }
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
    pub fn start() -> Result<Engine, EngineError> {
        log::warning("El motor solo existe para Windows");
        Err(EngineError::Unsupported)
    }

    pub fn show_screen(&self) -> Result<(), ScreenError> {
        Err(ScreenError::NoSource)
    }
}
