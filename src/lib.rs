//! SharkStream: live streaming and recording. This crate holds what neither
//! draws nor touches the engine: texts, folders, settings, the log and the
//! Twitch account. The interface and the engine live in the executable.

pub mod i18n;
pub mod log;
pub mod paths;
pub mod scenes;
pub mod secret;
pub mod settings;
pub mod twitch;
