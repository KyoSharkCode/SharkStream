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

use sharkstream::scenes::{Canvas, Collection, Effects, Kind, Placement, Transform};
use sharkstream::settings::Resolution;
use sharkstream::{i18n, import, log, paths};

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

    #[cfg(windows)]
    identify();

    // Before anything is read or written there, the log included.
    let moved = paths::prepare_data_dir();
    log::start(&paths::log_file());
    log::info(&format!("SharkStream {}", app::VERSION));
    match moved {
        paths::DataMove::None => {}
        paths::DataMove::Moved => log::info("Los datos de la versión anterior se copiaron a la carpeta nueva"),
        paths::DataMove::Failed(error) => {
            log::warning(&format!("Los datos siguen en la carpeta de antes: no se pudieron copiar ({error})"))
        }
    }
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
    let after_closing = app::AfterClosing::default();
    let installer = after_closing.clone();
    let create: eframe::AppCreator<'_> = Box::new(|cc| {
        if let Some(instance) = &instance {
            instance.listen(cc.egui_ctx.clone());
        }
        Ok(Box::new(app::SharkStreamApp::new(cc, after_closing)))
    });
    let result = eframe::run_native("SharkStream", options, create);
    // The window has closed and the engine has stopped: its files can be replaced.
    if let Some(installer) = installer.take() {
        log::info("Se instala la versión nueva");
        if let Err(error) = sharkstream::update::start_installer(&installer) {
            log::error(&format!("No se pudo abrir el instalador: {error}"));
            app::open_page(app::WEB);
        }
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(&format!("La ventana no pudo abrirse: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Tells Windows which application this is, as its shortcuts do: that way its
/// window and its pinned shortcut are one in the taskbar.
#[cfg(windows)]
fn identify() {
    let id: Vec<u16> = "KyoSumiVT.SharkStream".encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `id` is a text ended in zero that lives during the call.
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

fn test_engine() -> ExitCode {
    let engine = match engine::Engine::start(Resolution::FullHd) {
        Ok(engine) => engine,
        Err(error) => {
            log::error(&format!("PRUEBA DEL MOTOR: no arrancó ({})", error.message()));
            return ExitCode::from(1);
        }
    };
    log::info(&format!("PRUEBA DEL MOTOR: en marcha, libobs {}", engine.version()));
    // One scene with a layer of each kind, built as the window does (without
    // saving anything).
    let mut stage = stage::Stage::build(&engine, Collection::first(""), None);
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
    test_shared_sources(&engine, &mut stage);
    // A fade, the transition by default (if it cannot be made, the log has the error).
    engine.configure_transition(&sharkstream::settings::Transition::default());
    if let Err(problem) = test_effects(&engine, &mut stage) {
        log::error(&format!("PRUEBA DEL MOTOR: el contorno y el brillo fallaron ({problem})"));
    }
    if let Err(problem) = test_links(&engine, &mut stage) {
        log::error(&format!("PRUEBA DEL MOTOR: los enlaces fallaron ({problem})"));
    }
    // Another collection and back, as when it is changed in the window.
    let scenes = stage.collection().clone();
    for collection in [Collection::first(""), scenes] {
        stage.release(&engine);
        stage = stage::Stage::build(&engine, collection, None);
    }
    log::info(&format!("PRUEBA DEL MOTOR: {} escenas tras cambiar de colección", stage.scenes().len()));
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
    // Changing the size again and again, with the sound running: what is recorded
    // next shows whether the engine is still in one piece.
    for resolution in [Resolution::TwoK, Resolution::FourK, Resolution::FullHd].repeat(4) {
        if !engine.resize_canvases(resolution) {
            log::error(&format!("PRUEBA DEL MOTOR: los lienzos no pasaron a {resolution:?}"));
        }
    }
    stage.place_all(&engine);
    // Each canvas, one after the other; then the canvases go to 2K, recorded as
    // they are and scaled down.
    let recorded = test_recording(&engine, Canvas::Horizontal, Resolution::FullHd)
        .and_then(|()| {
            let done = engine.resize_canvases(Resolution::TwoK);
            stage.place_all(&engine);
            done.then_some(()).ok_or_else(|| "los lienzos no pasaron a 2K".to_string())
        })
        .and_then(|()| test_recording(&engine, Canvas::Horizontal, Resolution::TwoK))
        .and_then(|()| test_recording(&engine, Canvas::Vertical, Resolution::FullHd))
        .and_then(|()| {
            let done = engine.resize_canvases(Resolution::FourK);
            stage.place_all(&engine);
            done.then_some(()).ok_or_else(|| "los lienzos no pasaron a 4K".to_string())
        })
        .and_then(|()| test_recording(&engine, Canvas::Horizontal, Resolution::FourK));
    engine.resize_canvases(Resolution::FullHd);
    stage.place_all(&engine);
    if let Err(problem) = test_transparent(&engine, &mut stage) {
        log::error(&format!("PRUEBA DEL MOTOR: la grabación sin fondo falló ({problem})"));
    }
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

/// One source in two scenes, separated afterwards; and the scenes exported and
/// brought back. Ends in the first scene.
fn test_shared_sources(engine: &engine::Engine, stage: &mut stage::Stage) {
    stage.add_scene(engine);
    let shared = stage.add_shared(engine, 0, 0);
    let scenes = stage.also_in(0).len();
    let separated = shared.and_then(|()| stage.separate(engine, 0));
    if separated.is_err() || scenes != 1 || !stage.also_in(0).is_empty() || !stage.layer_works(0) {
        log::error("PRUEBA DEL MOTOR: una fuente no se pudo compartir entre dos escenas");
    }
    match import::read(&stage.export(true)) {
        Ok(imported) => stage.import(engine, imported.scenes),
        Err(error) => log::error(&format!("PRUEBA DEL MOTOR: {}", error.message())),
    }
    stage.settle(engine);
    log::info(&format!("PRUEBA DEL MOTOR: {} escenas tras exportar e importar", stage.scenes().len()));
    stage.select_scene(engine, 0);
}

/// The icon of the application with a green stroke and a red glow, looked at in
/// the preview. The picture is left in the data folder. Ends in the first scene.
fn test_effects(engine: &engine::Engine, stage: &mut stage::Stage) -> Result<(), String> {
    let file = paths::data_dir().join("prueba-de-imagen.png");
    std::fs::write(&file, include_bytes!("../assets/icons/sharkstream.png")).map_err(|error| error.to_string())?;
    stage.add_scene(engine);
    stage.add_layer(engine, Kind::Image)?;
    stage.set_text(engine, 0, Canvas::Horizontal, "file", &file.to_string_lossy());
    stage.arrange(engine, 0, Canvas::Horizontal, Placement::FULL, Transform::default());
    let effects = Effects {
        stroke: true,
        stroke_color: [0, 255, 0],
        stroke_size: 20.0,
        glow: true,
        glow_color: [255, 0, 0],
        glow_size: 100.0,
        glow_strength: 1.0,
    };
    stage.set_effects(engine, 0, effects);

    // The icon has a margin of about 8 of its 256 pixels: on a canvas 540 high it
    // starts at x = 210, the stroke is around 222 and further out there is glow.
    let (result, picture) = wait_for_picture(engine, Canvas::Horizontal, (960, 540), |at| {
        let (stroke, glow, outside) = (at(222, 270), at(213, 270), at(100, 270));
        let green = stroke[1] > 200 && stroke[0] < 80 && stroke[2] < 80;
        let red = glow[0] > 60 && glow[1] < 60 && glow[2] < 60;
        let good = green && red && outside == [0, 0, 0];
        good.then_some(()).ok_or_else(|| format!("contorno {stroke:?}, brillo {glow:?}, fuera {outside:?}"))
    });
    let _ = std::fs::write(paths::data_dir().join("prueba-de-imagen.bmp"), bitmap(960, 540, &picture));
    // Off again: the filter goes away.
    stage.set_effects(engine, 0, Effects::default());
    stage.select_scene(engine, 0);
    if result.is_ok() {
        log::info("PRUEBA DEL MOTOR: contorno y brillo correctos");
    }
    result
}

/// A figure half opaque and half transparent, recorded without background while
/// the canvas is recorded too: as it is, and with the filter of the stroke, which
/// is mixed in another way. The colours in the file must be those of the figure.
fn test_transparent(engine: &engine::Engine, stage: &mut stage::Stage) -> Result<(), String> {
    use std::time::{Duration, Instant};

    let picture = paths::data_dir().join("prueba-de-figura.png");
    std::fs::write(&picture, include_bytes!("../motor/puente/pruebas/figura.png"))
        .map_err(|error| error.to_string())?;
    stage.add_scene(engine);
    stage.add_layer(engine, Kind::Image)?;
    stage.set_text(engine, 0, Canvas::Horizontal, "file", &picture.to_string_lossy());
    let waiting = Instant::now();
    while stage.source_size(engine, 0, Canvas::Horizontal) != Some((64, 64)) {
        if waiting.elapsed() > Duration::from_secs(10) {
            return Err("la figura no se cargó".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let folder = paths::data_dir().join("prueba-de-grabacion");
    // Y, U, V and opacity (BT.709, 10 bits): orange, half transparent blue, nothing
    // and nothing. With a green stroke, which goes under the figure: orange, the blue
    // over it, the stroke and nothing.
    let (orange, nothing) = ([562, 298, 724, 1023], [64, 512, 512, 0]);
    let plain = [orange, [354, 825, 346, 514], nothing, nothing];
    let stroked = [orange, [522, 497, 226, 1023], [691, 167, 105, 1023], nothing];
    for (stroke, half, resolution, wanted) in
        [(false, false, Resolution::TwoK, plain), (true, true, Resolution::FullHd, stroked)]
    {
        // A little over two pixels of the figure, which is 64 high.
        let effects =
            Effects { stroke, stroke_size: Effects::LARGEST_STROKE, stroke_color: [0, 255, 0], ..Default::default() };
        stage.set_effects(engine, 0, effects);
        // Another shape than that of the figure, which goes whole in the middle.
        let (width, height) = resolution.around((64, 64));
        // The first time as with the button of the recording mode: together.
        let together = !half;
        let file = stage
            .record_transparent(engine, 0, &folder, (width, height), half, together)
            .map_err(|error| error.message())?;
        let whole = engine
            .start_recording(&folder, Canvas::Horizontal, Resolution::FullHd, together)
            .map_err(|error| format!("a la vez que la normal: {}", error.message()))?;
        std::thread::sleep(Duration::from_secs(2));
        let (late, delay) = (engine.transparent_late(), engine.transparent_delay());
        engine.stop_transparent();
        engine.stop_recording();
        let waiting = Instant::now();
        while engine.recording_transparent() || engine.recording() {
            if waiting.elapsed() > Duration::from_secs(20) {
                return Err("no terminó de guardarse".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        engine.transparent_end().map_err(|error| error.message())?;
        if together {
            let tracks = engine.tracks_of(&whole);
            log::info(&format!("PRUEBA DEL MOTOR: juntas, {delay:?} ms entre las dos y {tracks} pistas de sonido"));
            // The same picture: less than half of what one lasts.
            if delay.is_none_or(|delay| delay.abs() > 9.0) {
                return Err(format!("no empezaron en la misma imagen ({delay:?} ms)"));
            }
            if tracks != 3 {
                return Err(format!("la grabación tiene {tracks} pistas de sonido y no 3"));
            }
        }
        // The middle of each half, just beside the figure, and what is left over.
        let scale = f64::from(height) / 64.0;
        let across = |x: f64| (width - height) / 2 + ((x + 0.5) * scale - 0.5) as u32;
        let middle = height / 2;
        let points = [[across(23.5), middle], [across(39.5), middle], [across(14.95), middle], [20, middle]];
        let engine::Movie { values, size, pictures, samples } =
            engine.look_at_movie(&file, 10, points).ok_or("el archivo no se pudo leer")?;
        log::info(&format!(
            "PRUEBA DEL MOTOR: sin fondo, contorno {stroke}: {size:?}, {pictures} imágenes, {samples} muestras, \
             {:.1} % tarde, {values:?}",
            late * 100.0
        ));
        if size != (width, height) {
            return Err(format!("mide {size:?} en vez de {width} x {height}"));
        }
        let near = values.iter().flatten().zip(wanted.iter().flatten()).all(|(&a, &b)| a.abs_diff(b) <= 16);
        if !near {
            return Err(format!("los colores no son los de la figura: {values:?}, se esperaba {wanted:?}"));
        }
        // As long as the sound, within a tenth of a second.
        let length = |count: u32, rate: u32| f64::from(count) / f64::from(rate);
        let (video, sound) = (length(pictures, if half { 30 } else { 60 }), length(samples, 48000));
        if !(1.5..4.0).contains(&video) || (video - sound).abs() > 0.1 {
            return Err(format!("dura {video:.2} s de imagen y {sound:.2} s de sonido"));
        }
    }
    stage.set_effects(engine, 0, Effects::default());
    test_photo(engine, stage, &folder)?;
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_file(&picture);
    stage.select_scene(engine, 0);
    log::info("PRUEBA DEL MOTOR: grabación sin fondo correcta");
    Ok(())
}

/// A photo of the figure of the current scene, hidden on both canvases.
fn test_photo(engine: &engine::Engine, stage: &mut stage::Stage, folder: &std::path::Path) -> Result<(), String> {
    for canvas in Canvas::BOTH {
        stage.set_visible(engine, 0, canvas, false);
    }
    let size = Resolution::TwoK.around((64, 64));
    let pixels = stage.photo(engine, 0, size).ok_or("la foto no salió")?;
    let file = sharkstream::photo::free_file(folder, &engine.file_name("foto", "png"));
    sharkstream::photo::save(&file, &pixels, size).map_err(|error| error.to_string())?;
    let bytes = std::fs::metadata(&file).map(|data| data.len()).unwrap_or_default();
    // The middle of each half and what is left over.
    let wanted = [(1099, [240, 128, 32, 255]), (1459, [10, 90, 250, 128]), (20, [0, 0, 0, 0])];
    for (x, colour) in wanted {
        let start = (720 * size.0 as usize + x) * 4;
        let found = &pixels[start..start + 4];
        if found.iter().zip(colour).any(|(&found, wanted): (&u8, u8)| found.abs_diff(wanted) > 3) {
            return Err(format!("la foto tiene {found:?} en {x} y no {colour:?}"));
        }
    }
    log::info(&format!("PRUEBA DEL MOTOR: foto correcta, {bytes} bytes en {}", file.display()));
    Ok(())
}

/// Looks at the preview of `canvas` until `check` likes it, given how to read the
/// colour of a point; or for a while. Returns what it said last, and the picture.
fn wait_for_picture(
    engine: &engine::Engine,
    canvas: Canvas,
    (width, height): (u32, u32),
    check: impl Fn(&dyn Fn(u32, u32) -> [u8; 3]) -> Result<(), String>,
) -> (Result<(), String>, Vec<u8>) {
    use std::time::{Duration, Instant};

    let mut pixels = vec![0; (width * height * 4) as usize];
    let mut seen = 0;
    let mut result = Err("la vista previa no llegó".to_string());
    let started = Instant::now();
    while result.is_err() && started.elapsed() < Duration::from_secs(12) {
        engine.preview_request(canvas, width, height);
        if engine.preview_frame(canvas, &mut seen, &mut pixels) == Some((width, height)) {
            result = check(&|x, y| {
                let start = ((y * width + x) * 4) as usize;
                [pixels[start], pixels[start + 1], pixels[start + 2]]
            });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    engine.preview_request(canvas, 0, 0);
    (result, pixels)
}

/// A group with two pages, one of them with another for the vertical canvas,
/// looked at in both previews. Ends in the first scene.
fn test_links(engine: &engine::Engine, stage: &mut stage::Stage) -> Result<(), String> {
    let page = |name: &str, color: &str| {
        let file = paths::data_dir().join(format!("prueba-{name}.html"));
        let content = format!("<div style='position:fixed;inset:0;background:{color}'></div>");
        std::fs::write(&file, content).map_err(|error| error.to_string())?;
        Ok::<_, String>(format!("file:///{}", file.to_string_lossy().replace('\\', "/")))
    };
    let (red, green, blue) = (page("roja", "#f00")?, page("verde", "#0f0")?, page("azul", "#00f")?);
    let is = |color: [u8; 3], wanted: usize| (0..3).all(|part| (color[part] > 200) == (part == wanted));
    let look = |canvas, size, what: &str, points: &[(u32, u32, Option<usize>)]| {
        let (result, _) = wait_for_picture(engine, canvas, size, |at| {
            let colors: Vec<_> = points.iter().map(|&(x, y, _)| at(x, y)).collect();
            let good = colors.iter().zip(points).all(|(&color, &(_, _, wanted))| match wanted {
                Some(wanted) => is(color, wanted),
                None => color == [0, 0, 0],
            });
            good.then_some(()).ok_or_else(|| format!("{what}: {colors:?}"))
        });
        result
    };
    let (wide, tall) = ((640, 360), (360, 640));

    stage.add_scene(engine);
    let group = stage.add_web_group(engine)?;
    if stage.add_links(engine, group, &format!("{red}\n{green}"))? != 2 || stage.layers().len() != 2 {
        return Err("los dos enlaces no entraron en el grupo".into());
    }
    // One page on each half of the horizontal canvas.
    let half = |x| Placement { x, y: 0.5, w: 0.5, h: 0.5 };
    stage.place(engine, 0, Canvas::Horizontal, half(0.25));
    stage.place(engine, 1, Canvas::Horizontal, half(0.75));
    stage.set_visible(engine, 1, Canvas::Vertical, false);
    stage.set_vertical_link(engine, 0, &blue)?;
    let (left, right, middle) = ((160, 180), (480, 180), (180, 320));
    look(Canvas::Horizontal, wide, "enlaces", &[(left.0, left.1, Some(0)), (right.0, right.1, Some(1))])?;
    // The one of the vertical canvas fills it.
    look(Canvas::Vertical, tall, "enlace vertical", &[(middle.0, middle.1, Some(2)), (20, 20, Some(2))])?;

    stage.set_group_visible(engine, group, Canvas::Horizontal, false);
    look(Canvas::Horizontal, wide, "grupo oculto", &[(left.0, left.1, None), (right.0, right.1, None)])?;
    stage.set_group_visible(engine, group, Canvas::Horizontal, true);
    stage.set_vertical_link(engine, 0, "")?;
    look(Canvas::Vertical, tall, "sin enlace vertical", &[(middle.0, middle.1, Some(0)), (20, 20, None)])?;

    stage.move_layer(engine, 0, false);
    stage.leave_group(engine, 1);
    stage.remove_group(engine, group);
    look(Canvas::Horizontal, wide, "fuera del grupo", &[(left.0, left.1, Some(0)), (right.0, right.1, None)])?;
    stage.select_scene(engine, 0);
    log::info("PRUEBA DEL MOTOR: varios enlaces en una fuente, correctos");
    Ok(())
}

/// A picture (RGBA) as a file of Windows, to look at it.
fn bitmap(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut file = b"BM".to_vec();
    for number in [54 + pixels.len() as u32, 0, 54, 40, width, height.wrapping_neg(), 1 | 32 << 16] {
        file.extend(number.to_le_bytes());
    }
    file.extend([0; 24]);
    file.extend(pixels.as_chunks::<4>().0.iter().flat_map(|pixel| [pixel[2], pixel[1], pixel[0], 255]));
    file
}

/// Records three seconds of `canvas` into the data folder and checks the file
/// is there.
fn test_recording(engine: &engine::Engine, canvas: Canvas, resolution: Resolution) -> Result<(), String> {
    use std::time::{Duration, Instant};

    let folder = paths::data_dir().join("prueba-de-grabacion");
    let file = engine
        .start_recording(&folder, canvas, resolution, false)
        .map_err(|error| format!("{canvas:?}: {}", error.message()))?;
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
    log::info(&format!("PRUEBA DEL MOTOR: grabación {canvas:?} {resolution:?} de {size} bytes en {}", file.display()));
    let _ = std::fs::remove_dir_all(&folder);
    if size == 0 {
        return Err("el archivo quedó vacío".into());
    }
    Ok(())
}
