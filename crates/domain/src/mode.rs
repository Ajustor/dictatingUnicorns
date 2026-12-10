//! How an utterance is understood, and how the hotkey starts it.

/// How an utterance is understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DictationMode {
    /// Everything is typed, except dictated punctuation, « à la ligne » and
    /// commands spoken alone.
    #[default]
    Text,
    /// Numbers and navigation commands are understood anywhere.
    Spreadsheet,
}

/// How the hotkey drives a dictation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TriggerMode {
    /// Push-to-talk: listening while the key is held.
    #[default]
    Hold,
    /// One press starts, the next one stops.
    Toggle,
}
