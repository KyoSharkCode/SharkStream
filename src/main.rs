// Release builds on Windows run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
#[cfg(windows)]
mod preview;
mod theme;
mod widgets;

use std::process::ExitCode;

use sharkstream::{i18n, log, paths};

/// Starts the engine without a window, shows the screen for a moment and
/// closes: the test the build runs to know the engine works. The result is the
/// exit code and the details are in the log.
const TEST_ENGINE_ARG: &str = "--probar-motor";

fn main() -> ExitCode {
    log::start(&paths::log_file());
    log::info(&format!("SharkStream {}", app::VERSION));
    std::panic::set_hook(Box::new(|panic| log::error(&format!("Fallo interno: {panic}"))));
    i18n::set_language(i18n::system_language());

    if std::env::args().any(|arg| arg == TEST_ENGINE_ARG) {
        return test_engine();
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("SharkStream")
            .with_app_id("sharkstream")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };
    let result =
        eframe::run_native("SharkStream", options, Box::new(|cc| Ok(Box::new(app::SharkStreamApp::new(cc)))));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(&format!("La ventana no pudo abrirse: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn test_engine() -> ExitCode {
    let engine = match engine::Engine::start() {
        Ok(engine) => engine,
        Err(error) => {
            log::error(&format!("PRUEBA DEL MOTOR: no arrancó ({})", error.message()));
            return ExitCode::from(1);
        }
    };
    log::info(&format!("PRUEBA DEL MOTOR: en marcha, libobs {}", engine.version()));
    // A machine without a monitor (the build server) is not a failure of the engine.
    match engine.show_screen() {
        Ok(()) => log::info("PRUEBA DEL MOTOR: pantalla en la escena"),
        Err(error) => log::warning(&format!("PRUEBA DEL MOTOR: sin pantalla ({})", error.message())),
    }
    // Long enough for the engine to compose some frames.
    std::thread::sleep(std::time::Duration::from_secs(2));
    drop(engine);
    // An error of the engine that did not stop it is still something to fix.
    if log::errors() > 0 {
        log::warning(&format!("PRUEBA DEL MOTOR: terminó con {} errores en el registro", log::errors()));
        return ExitCode::from(2);
    }
    log::info("PRUEBA DEL MOTOR: correcta");
    ExitCode::SUCCESS
}
