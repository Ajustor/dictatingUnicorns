//! The adapters: one implementation of an application port per technology
//! (whisper-rs, cpal, enigo…). External crates are used here and nowhere
//! else, and their errors are converted before leaving the adapter.

pub mod audio;
pub mod hotkeys;
pub mod logging;
pub mod models;
pub mod output;
pub mod placeholders;
pub mod settings;
pub mod single_instance;
pub mod stt;
pub mod tts;
pub mod update;
pub mod vad;
