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

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Overrides the data folder (used by the tests of the build).
pub const DATA_VARIABLE: &str = "SHARKSTREAM_DATOS";

/// The data folder of this run, once `prepare_data_dir` has chosen it.
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The folder with the settings and the log of the user:
/// `%APPDATA%\KyoSumiVT\SharkStream` on Windows, like the other Shark apps.
pub fn data_dir() -> PathBuf {
    if let Some(folder) = overridden_data_dir() {
        return folder;
    }
    DATA_DIR.get().cloned().unwrap_or_else(|| new_data_dir(&roaming_dir()))
}

/// Where the versions before 0.1.3 kept the data: `%APPDATA%\SharkStream`. It
/// stays there as a copy after the move.
pub fn old_data_dir() -> PathBuf {
    roaming_dir().join("SharkStream")
}

fn new_data_dir(roaming: &Path) -> PathBuf {
    roaming.join("KyoSumiVT").join("SharkStream")
}

fn overridden_data_dir() -> Option<PathBuf> {
    std::env::var_os(DATA_VARIABLE).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// What `prepare_data_dir` did, to leave it in the log (which is in that folder).
#[derive(Debug)]
pub enum DataMove {
    /// Nothing to move: a new user, or it was moved in a previous run.
    None,
    /// The data of an earlier version is now in the new folder.
    Moved,
    /// It could not be copied: this run goes on with the old folder.
    Failed(io::Error),
}

/// Chooses the data folder of this run, bringing the data of the versions
/// before 0.1.3 the first time. Call it once, before anything reads or writes
/// there and with no other copy of SharkStream running.
pub fn prepare_data_dir() -> DataMove {
    if overridden_data_dir().is_some() {
        return DataMove::None;
    }
    let (folder, moved) = bring_data(&roaming_dir());
    let _ = DATA_DIR.set(folder);
    moved
}

/// Copies the old data folder into the new one if only the old one exists. The
/// copy takes its final name once it is complete, so a copy cut short is never
/// taken for the data; the old folder is not touched.
fn bring_data(roaming: &Path) -> (PathBuf, DataMove) {
    let new = new_data_dir(roaming);
    let old = roaming.join("SharkStream");
    if new.exists() || !old.is_dir() {
        return (new, DataMove::None);
    }
    let partial = new.with_file_name("SharkStream.copiando");
    let result = (|| {
        if partial.exists() {
            std::fs::remove_dir_all(&partial)?;
        }
        copy_folder(&old, &partial)?;
        std::fs::rename(&partial, &new)
    })();
    match result {
        Ok(()) => (new, DataMove::Moved),
        Err(error) => {
            let _ = std::fs::remove_dir_all(&partial);
            (old, DataMove::Failed(error))
        }
    }
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The folder of Windows for the data of the applications of the user.
fn roaming_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    base.unwrap_or_else(std::env::temp_dir)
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

/// Where the photos go: the same, inside the Pictures folder.
pub fn photos_dir() -> PathBuf {
    pictures_dir().unwrap_or_else(data_dir).join("SharkStream")
}

#[cfg(windows)]
fn videos_dir() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Videos)
}

#[cfg(windows)]
fn pictures_dir() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Pictures)
}

/// One of the folders of the user, wherever Windows has it.
#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: Windows writes a text ended in zero to `text`, which is freed
    // below whatever the result.
    let result = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut text) };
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

#[cfg(not(windows))]
fn pictures_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Pictures"))
}

/// The bytes free for the user in the disk of `folder`, which may not exist yet.
pub fn free_space(folder: &Path) -> Option<u64> {
    let existing = folder.ancestors().find(|folder| folder.is_dir())?;
    free_space_of(existing)
}

#[cfg(windows)]
fn free_space_of(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;

    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free = 0;
    // SAFETY: the text ends in zero; the two places not wanted may be null.
    let done = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (done != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_space_of(_folder: &Path) -> Option<u64> {
    None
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

    /// An empty folder in the place of `%APPDATA%`.
    fn roaming(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sharkstream-datos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn write(file: PathBuf, text: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    #[test]
    fn the_data_of_earlier_versions_comes_along() {
        let base = roaming("mudanza");
        let (old, new) = (base.join("SharkStream"), base.join("KyoSumiVT").join("SharkStream"));
        write(old.join("escenas.json"), "escenas");
        write(old.join("twitch.dat"), "cuenta");
        write(old.join("motor").join("obs-browser").join("Cookies"), "galletas");
        // What a copy cut short left behind is not kept.
        write(base.join("KyoSumiVT").join("SharkStream.copiando").join("a-medias"), "x");

        let (folder, moved) = bring_data(&base);
        assert_eq!(folder, new);
        assert!(matches!(moved, DataMove::Moved));
        let read = |file: PathBuf| std::fs::read_to_string(file).unwrap();
        assert_eq!(read(new.join("escenas.json")), "escenas");
        assert_eq!(read(new.join("twitch.dat")), "cuenta");
        assert_eq!(read(new.join("motor").join("obs-browser").join("Cookies")), "galletas");
        assert!(!new.join("a-medias").exists());
        assert!(!base.join("KyoSumiVT").join("SharkStream.copiando").exists());
        // The old folder stays as it was.
        assert_eq!(read(old.join("escenas.json")), "escenas");

        // The next run does not copy again over what has changed since.
        write(new.join("escenas.json"), "otras");
        assert!(matches!(bring_data(&base).1, DataMove::None));
        assert_eq!(read(new.join("escenas.json")), "otras");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_new_user_starts_in_the_new_folder() {
        let base = roaming("nueva");
        let (folder, moved) = bring_data(&base);
        assert_eq!(folder, base.join("KyoSumiVT").join("SharkStream"));
        assert!(matches!(moved, DataMove::None));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn without_a_copy_the_old_folder_goes_on() {
        let base = roaming("fallo");
        write(base.join("SharkStream").join("ajustes.json"), "{}");
        // A file where the folder should go: nothing can be copied.
        std::fs::write(base.join("KyoSumiVT"), "").unwrap();
        let (folder, moved) = bring_data(&base);
        assert_eq!(folder, base.join("SharkStream"));
        assert!(matches!(moved, DataMove::Failed(_)));
        assert!(folder.join("ajustes.json").exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn recordings_go_in_their_own_folder() {
        assert!(recordings_dir().ends_with("SharkStream"));
        assert!(photos_dir().ends_with("SharkStream"));
        assert_ne!(recordings_dir(), photos_dir());
    }

    #[test]
    fn engine_paths_use_forward_slashes() {
        assert_eq!(for_engine(Path::new("C:\\Programas\\SharkStream")), "C:/Programas/SharkStream");
    }
}
