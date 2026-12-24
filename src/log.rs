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

/// The log of the previous run, kept beside the current one: after a crash, it
/// is the one that tells what happened.
fn previous(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{name}-anterior.txt"))
}

/// Leaves the web links of a text with their site only: the address of an
/// overlay carries the private key of its owner, and people share their log.
fn without_links(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        clean.push_str(before);
        let scheme = before[..at].rsplit(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or("");
        let end = after.find(|c: char| c.is_whitespace() || "'\"<>()`".contains(c)).unwrap_or(after.len());
        let (link, following) = after.split_at(end);
        if ["http", "https", "ws", "wss"].iter().any(|web| scheme.eq_ignore_ascii_case(web)) {
            let site = &link[..link.find(['/', '?', '#']).unwrap_or(link.len())];
            // A user and a password before the site do not stay either.
            clean.push_str(site.rsplit('@').next().unwrap_or(site));
            if site.len() < link.len() {
                clean.push_str("/…");
            }
        } else {
            clean.push_str(link);
        }
        rest = following;
    }
    clean.push_str(rest);
    clean
}

/// Starts a new log file at `path`, setting aside the one of the previous run.
/// Without a file (it could not be created), the log stays in memory.
pub fn start(path: &Path) {
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::rename(path, previous(path));
    let file = File::create(path).ok();
    with_state(|state| {
        state.path = file.is_some().then(|| path.to_path_buf());
        state.file = file;
    });
}

/// Adds a line to the log, without the private part of the links in it.
pub fn write(level: Level, text: &str) {
    let text = without_links(text);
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
    fn links_lose_their_private_part() {
        assert_eq!(
            without_links("[web] Error: falla (https://alertas.example/caja/CLAVE?token=abc:12) y sigue"),
            "[web] Error: falla (https://alertas.example/…) y sigue"
        );
        assert_eq!(
            without_links("wss://yo:clave@sitio.example/x 'HTTPS://otro.example'"),
            "wss://sitio.example/… 'HTTPS://otro.example'"
        );
        assert_eq!(without_links("rtmp://servidor/app y file:///C:/a.png"), "rtmp://servidor/app y file:///C:/a.png");
        assert_eq!(without_links("sin enlaces: ñandú"), "sin enlaces: ñandú");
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
        assert_eq!(path(), Some(file.clone()));

        // The next run keeps this log aside.
        start(&file);
        let kept = std::fs::read_to_string(folder.join("registro-anterior.txt")).expect("registro anterior");
        assert!(kept.contains("ERROR fallo"));
        let _ = std::fs::remove_dir_all(folder);
    }
}
