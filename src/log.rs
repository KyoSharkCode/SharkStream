//! The log: what SharkStream and its engine did, in a text file the user can
//! send when something fails (`registro.txt` in the data folder), with the last
//! lines also kept in memory.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Lines kept in memory.
const RECENT: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
    Info,
    Debug,
}

impl Level {
    /// The level of a message of libobs (`LOG_ERROR` = 100 … `LOG_DEBUG` = 400).
    pub fn from_engine(level: i32) -> Self {
        match level {
            i32::MIN..=100 => Level::Error,
            101..=200 => Level::Warning,
            201..=300 => Level::Info,
            _ => Level::Debug,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warning => "AVISO",
            Level::Info => "info",
            Level::Debug => "debug",
        }
    }
}

struct State {
    start: Instant,
    file: Option<File>,
    path: Option<PathBuf>,
    recent: VecDeque<String>,
    errors: usize,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<R>(action: impl FnOnce(&mut State) -> R) -> R {
    // A panic while logging must not silence the log for good.
    let mut guard = STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = guard.get_or_insert_with(|| State {
        start: Instant::now(),
        file: None,
        path: None,
        recent: VecDeque::new(),
        errors: 0,
    });
    action(state)
}

/// Starts a new log file at `path`, replacing the one of the previous run.
/// Without a file (it could not be created), the log stays in memory.
pub fn start(path: &Path) {
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let file = File::create(path).ok();
    with_state(|state| {
        state.path = file.is_some().then(|| path.to_path_buf());
        state.file = file;
    });
}

/// Adds a line to the log.
pub fn write(level: Level, text: &str) {
    with_state(|state| {
        let seconds = state.start.elapsed().as_secs_f64();
        if level == Level::Error {
            state.errors += 1;
        }
        for part in text.lines() {
            let line = format!("[{seconds:9.3}] {:5} {part}", level.label());
            if let Some(file) = &mut state.file {
                let _ = writeln!(file, "{line}");
            }
            if state.recent.len() == RECENT {
                state.recent.pop_front();
            }
            state.recent.push_back(line);
        }
        if let Some(file) = &mut state.file {
            let _ = file.flush();
        }
    });
}

pub fn info(text: &str) {
    write(Level::Info, text);
}

pub fn warning(text: &str) {
    write(Level::Warning, text);
}

pub fn error(text: &str) {
    write(Level::Error, text);
}

/// The last lines, oldest first.
pub fn recent() -> Vec<String> {
    with_state(|state| state.recent.iter().cloned().collect())
}

/// How many errors have been logged.
pub fn errors() -> usize {
    with_state(|state| state.errors)
}

/// The log file, if there is one.
pub fn path() -> Option<PathBuf> {
    with_state(|state| state.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_levels() {
        assert_eq!(Level::from_engine(100), Level::Error);
        assert_eq!(Level::from_engine(200), Level::Warning);
        assert_eq!(Level::from_engine(300), Level::Info);
        assert_eq!(Level::from_engine(400), Level::Debug);
    }

    #[test]
    fn writes_to_file_and_memory() {
        let folder = std::env::temp_dir().join(format!("sharkstream-log-{}", std::process::id()));
        let file = folder.join("registro.txt");
        start(&file);
        info("primera\nsegunda");
        error("fallo");

        let lines = recent();
        assert!(lines.iter().any(|line| line.ends_with("info  primera")));
        assert!(lines.iter().any(|line| line.ends_with("info  segunda")));
        assert!(lines.iter().any(|line| line.ends_with("ERROR fallo")));
        assert!(errors() >= 1);

        let saved = std::fs::read_to_string(&file).expect("registro escrito");
        assert!(saved.contains("ERROR fallo"));
        assert_eq!(path(), Some(file));
        let _ = std::fs::remove_dir_all(folder);
    }
}
