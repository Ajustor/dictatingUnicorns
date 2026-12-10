//! The adapters: one implementation of an application port per technology
//! (whisper-rs, cpal, enigo…). External crates are used here and nowhere
//! else, and their errors are converted before leaving the adapter.
