//! What the views ask for: the app turns these into requests to the
//! dictation thread or into window changes.

use domain::mode::DictationMode;
use domain::settings::Settings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiIntent {
    SwitchMode(DictationMode),
    OpenSettings,
    SaveSettings(Settings),
    CloseSettings,
    /// A past dictation's Relire button.
    ReadAloud(String),
}
