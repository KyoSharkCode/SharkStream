//! Builds the bridge to the engine (`motor/puente/puente.c`), links the
//! application with libobs and embeds its icon. Only for Windows: the engine is
//! not built elsewhere.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=motor/puente/puente.c");
    println!("cargo:rerun-if-changed=motor/puente/spout.c");
    println!("cargo:rerun-if-changed=motor/puente/brillo.c");
    println!("cargo:rerun-if-changed=motor/puente/sin_fondo.c");
    println!("cargo:rerun-if-changed=motor/puente/mov.c");
    println!("cargo:rerun-if-changed=motor/puente/mov.h");
    println!("cargo:rerun-if-changed=motor/puente/pruebas/mirar.c");
    println!("cargo:rerun-if-env-changed=SHARKSTREAM_MOTOR");
    println!("cargo:rerun-if-env-changed=SHARKSTREAM_EXIGIR_MOTOR");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // The icon of the application, inside the executable.
    println!("cargo:rerun-if-changed=assets/icons/sharkstream.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icons/sharkstream.ico");
    resource.compile().expect("no se pudo incrustar el icono");

    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("carpeta del proyecto"));
    let engine = root.join("motor");
    // The engine already built by `motor/compilar.ps1`.
    let built = env::var_os("SHARKSTREAM_MOTOR").map(PathBuf::from).unwrap_or_else(|| engine.join("salida"));
    let import_library = built.join("lib").join("obs.lib");
    println!("cargo:rerun-if-changed={}", import_library.display());

    if !import_library.exists() {
        // Without the engine the code can still be checked (`cargo check`), but
        // not linked. The builds that are handed out must have it.
        if env::var_os("SHARKSTREAM_EXIGIR_MOTOR").is_some() {
            panic!("Falta el motor compilado ({}). Ejecuta motor/compilar.ps1.", import_library.display());
        }
        println!("cargo:warning=Sin el motor compilado: SharkStream no se podrá enlazar (falta {}).", import_library.display());
        return;
    }

    let source = engine.join("obs-studio");
    cc::Build::new()
        .file(engine.join("puente").join("puente.c"))
        .file(engine.join("puente").join("spout.c"))
        .file(engine.join("puente").join("brillo.c"))
        .file(engine.join("puente").join("sin_fondo.c"))
        .file(engine.join("puente").join("mov.c"))
        .file(engine.join("puente").join("pruebas").join("mirar.c"))
        .include(source.join("libobs"))
        .include(source.join("deps").join("w32-pthreads"))
        // `obsconfig.h`, written when the engine is configured, and those of FFmpeg.
        .include(built.join("include"))
        .std("c17")
        // The texts of the bridge are UTF-8 («Micrófono»).
        .flag_if_supported("/utf-8")
        .warnings(false)
        .compile("sharkstream_puente");

    println!("cargo:rustc-link-search=native={}", built.join("lib").display());
    println!("cargo:rustc-link-lib=dylib=obs");
    // The FFmpeg of the engine, for the recording without background.
    for library in ["avcodec", "avformat", "avutil"] {
        println!("cargo:rustc-link-lib=dylib={library}");
    }
}
