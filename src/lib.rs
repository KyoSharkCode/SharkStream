//! SharkStream: live streaming and recording. This crate holds what neither
//! draws nor touches the engine: texts, folders, settings, the log, the Twitch
//! account and the updates. The interface and the engine live in the executable.

pub mod i18n;
pub mod log;
pub mod paths;
pub mod scenes;
pub mod secret;
pub mod settings;
pub mod twitch;
pub mod update;
