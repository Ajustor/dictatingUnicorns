//! One struct per use case: it gets its ports by injection and exposes a
//! single `execute`.

pub mod check_for_update;
pub mod prepare_model;
pub mod read_back;
pub mod read_selection;
pub mod run_actions;
pub mod start_dictation;
pub mod stop_dictation;
pub mod switch_mode;
pub mod transcribe;
pub mod update_settings;
