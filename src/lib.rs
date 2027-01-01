//! SharkStream: live streaming and recording. This crate holds what neither
//! draws nor touches the engine: texts, folders, settings, the log, the Twitch
//! account, the control from the Stream Deck and the updates. The interface and
//! the engine live in the executable.

pub mod collections;
pub mod control;
pub mod groups;
pub mod i18n;
pub mod import;
pub mod log;
pub mod paths;
pub mod pending;
pub mod photo;
pub mod scenes;
pub mod secret;
pub mod settings;
pub mod twitch;
pub mod update;
