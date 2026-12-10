//! What the speech-to-text engine heard.

use std::time::Duration;

/// The raw text of one utterance, as the engine wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Transcript {
    pub text: String,
    /// ISO 639-1 code, `fr` in v1.
    pub language: String,
    /// Length of the speech it came from.
    pub duration: Duration,
}

impl Transcript {
    /// A French transcript of `text`, of unknown duration.
    pub fn french(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            language: "fr".into(),
            duration: Duration::ZERO,
        }
    }
}
