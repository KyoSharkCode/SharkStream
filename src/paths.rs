//! Where things are: the installed application and the data of the user.
//!
//! The installed application keeps the layout of its engine:
//!
//! ```text
//! SharkStream/
//!   bin/64bit/SharkStream.exe   the application, next to obs.dll
//!   core/<module>/              the modules of the engine
//!   data/libobs/                the effects of the engine
//! ```

use std::path::{Path, PathBuf};

/// Overrides the data folder (used by the tests of the build).
pub const DATA_VARIABLE: &str = "SHARKSTREAM_DATOS";

/// The folder with the settings and the log of the user: `%APPDATA%\SharkStream`
/// on Windows.
pub fn data_dir() -> PathBuf {
    if let Some(folder) = std::env::var_os(DATA_VARIABLE).filter(|value| !value.is_empty()) {
        return PathBuf::from(folder);
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    base.unwrap_or_else(std::env::temp_dir).join("SharkStream")
}

/// The log of the current run.
pub fn log_file() -> PathBuf {
    data_dir().join("registro.txt")
}

/// Where the recordings go: a `SharkStream` folder inside the Videos folder of
/// the user (wherever Windows has it, even if it was moved).
pub fn recordings_dir() -> PathBuf {
    videos_dir().unwrap_or_else(data_dir).join("SharkStream")
}

#[cfg(windows)]
fn videos_dir() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath};

    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: Windows writes a text ended in zero to `text`, which is freed
    // below whatever the result.
    let result = unsafe { SHGetKnownFolderPath(&FOLDERID_Videos, 0, std::ptr::null_mut(), &mut text) };
    let folder = (result == 0 && !text.is_null()).then(|| {
        // SAFETY: on success `text` is a valid text ended in zero.
        let length = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        // SAFETY: `length` characters were just read.
        let wide = unsafe { std::slice::from_raw_parts(text, length) };
        PathBuf::from(OsString::from_wide(wide))
    });
    // SAFETY: allocated by Windows for this call (freeing null does nothing).
    unsafe { CoTaskMemFree(text as *const std::ffi::c_void) };
    folder
}

#[cfg(not(windows))]
fn videos_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Videos"))
}

/// The folder that holds `bin`, `core` and `data`, given the executable inside
/// `bin/64bit`. `None` if the engine is not around it.
pub fn install_base(executable: &Path) -> Option<PathBuf> {
    let base = executable.parent()?.parent()?.parent()?;
    base.join("data").join("libobs").is_dir().then(|| base.to_path_buf())
}

/// A path as libobs wants it: UTF-8 with forward slashes.
pub fn for_engine(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_engine_around_the_executable() {
        let root = std::env::temp_dir().join(format!("sharkstream-paths-{}", std::process::id()));
        let bin = root.join("bin").join("64bit");
        std::fs::create_dir_all(&bin).unwrap();
        let executable = bin.join("SharkStream.exe");

        assert_eq!(install_base(&executable), None);
        std::fs::create_dir_all(root.join("data").join("libobs")).unwrap();
        assert_eq!(install_base(&executable), Some(root.clone()));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn recordings_go_in_their_own_folder() {
        assert!(recordings_dir().ends_with("SharkStream"));
    }

    #[test]
    fn engine_paths_use_forward_slashes() {
        assert_eq!(for_engine(Path::new("C:\\Programas\\SharkStream")), "C:/Programas/SharkStream");
    }
}
