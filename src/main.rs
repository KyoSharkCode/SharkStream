// Release builds on Windows run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod icons;
mod instance;
mod stage;
mod theme;
mod widgets;

use std::process::ExitCode;

use sharkstream::scenes::{Canvas, Collection, Kind};
use sharkstream::{i18n, log, paths};

/// Starts the engine without a window, shows the screen, records a few seconds
/// and closes: the test the build runs to know the engine works. The result is
/// the exit code and the details are in the log.
const TEST_ENGINE_ARG: &str = "--probar-motor";

fn main() -> ExitCode {
    let testing = std::env::args().any(|arg| arg == TEST_ENGINE_ARG);
    // Before the log, which belongs to the copy already running.
    let instance = if testing { None } else { instance::single() };
    if !testing && instance.is_none() {
        return ExitCode::SUCCESS;
    }

    log::start(&paths::log_file());
    log::info(&format!("SharkStream {}", app::VERSION));
    std::panic::set_hook(Box::new(|panic| log::error(&format!("Fallo interno: {panic}"))));
    i18n::set_language(i18n::system_language());

    if testing {
        return test_engine();
    }

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/sharkstream.png"))
        .expect("icono incrustado válido");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("SharkStream")
            .with_icon(icon)
            .with_app_id("sharkstream")
            .with_inner_size([1600.0, 900.0])
            .with_min_inner_size([1280.0, 720.0]),
        ..Default::default()
    };
    let create: eframe::AppCreator<'_> = Box::new(|cc| {
        if let Some(instance) = &instance {
            instance.listen(cc.egui_ctx.clone());
        }
        Ok(Box::new(app::SharkStreamApp::new(cc)))
    });
    let result = eframe::run_native("SharkStream", options, create);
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
    // One scene with a layer of each kind, built as the window does (without
    // saving anything).
    let mut stage = stage::Stage::build(&engine, Collection::first("")).without_saving();
    for kind in Kind::ALL {
        if !engine.has_type(kind.engine_type()) {
            log::error(&format!("PRUEBA DEL MOTOR: falta el tipo de fuente {}", kind.engine_type()));
        } else if let Err(problem) = stage.add_layer(&engine, kind) {
            log::error(&format!("PRUEBA DEL MOTOR: {problem}"));
        }
    }
    log::info(&format!("PRUEBA DEL MOTOR: escena con {} capas", stage.layers().len()));
    // The first one cropped and turned on the vertical canvas, as an avatar can be.
    if let Some(layer) = stage.layers().first() {
        let placement = layer.placement(Canvas::Vertical);
        let crop = sharkstream::scenes::Crop { left: 400, top: 0, right: 400, bottom: 60 };
        let transform = sharkstream::scenes::Transform { crop, flip_h: true, ..Default::default() };
        stage.arrange(&engine, 0, Canvas::Vertical, placement, transform);
    }
    // A fade, the transition by default (if it cannot be made, the log has the error).
    engine.configure_transition(&sharkstream::settings::Transition::default());
    engine.start_sound("", "");
    log::info(&format!(
        "PRUEBA DEL MOTOR: {} salidas de sonido, {} micrófonos",
        engine.devices(engine::Sound::Desktop).len(),
        engine.devices(engine::Sound::Microphone).len()
    ));
    match engine.encoder() {
        Some(encoder) => log::info(&format!("PRUEBA DEL MOTOR: codificador {}", encoder.name())),
        None => log::error("PRUEBA DEL MOTOR: sin codificador de video"),
    }
    // Each canvas, one after the other.
    let recorded = test_recording(&engine, Canvas::Horizontal).and_then(|()| test_recording(&engine, Canvas::Vertical));
    stage.release(&engine);
    drop(engine);
    if let Err(problem) = recorded {
        log::error(&format!("PRUEBA DEL MOTOR: la grabación falló ({problem})"));
        return ExitCode::from(3);
    }
    // An error of the engine that did not stop it is still something to fix.
    if log::errors() > 0 {
        log::warning(&format!("PRUEBA DEL MOTOR: terminó con {} errores en el registro", log::errors()));
        return ExitCode::from(2);
    }
    log::info("PRUEBA DEL MOTOR: correcta");
    ExitCode::SUCCESS
}

/// Records three seconds of `canvas` into the data folder and checks the file
/// is there.
fn test_recording(engine: &engine::Engine, canvas: Canvas) -> Result<(), String> {
    use std::time::{Duration, Instant};

    let folder = paths::data_dir().join("prueba-de-grabacion");
    let file = engine.start_recording(&folder, canvas).map_err(|error| format!("{canvas:?}: {}", error.message()))?;
    std::thread::sleep(Duration::from_secs(3));
    engine.stop_recording();
    let waiting = Instant::now();
    while engine.recording() {
        if waiting.elapsed() > Duration::from_secs(20) {
            return Err("no terminó de guardarse".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    engine.recording_end().map_err(|error| error.message())?;
    let size =
        std::fs::metadata(&file).map(|data| data.len()).map_err(|error| format!("{}: {error}", file.display()))?;
    log::info(&format!("PRUEBA DEL MOTOR: grabación {canvas:?} de {size} bytes en {}", file.display()));
    let _ = std::fs::remove_dir_all(&folder);
    if size == 0 {
        return Err("el archivo quedó vacío".into());
    }
    Ok(())
}
