//! Stand-ins for a port whose adapter could not start (or, for the sound
//! cues, is not there yet).

use application::errors::{OutputError, TtsError};
use application::ports::{Cue, KeyboardOutput, SelectionReader, SoundCue, SpeechSynthesizer};
use domain::action::Action;

#[derive(Debug, Default)]
pub struct NoVoice;

impl SpeechSynthesizer for NoVoice {
    /// Used when the system has no speech engine: says so.
    fn speak(&mut self, _text: &str) -> Result<(), TtsError> {
        Err(TtsError::NoVoice)
    }

    fn stop(&mut self) {}
}

#[derive(Debug, Default)]
pub struct NoSelection;

impl SelectionReader for NoSelection {
    fn selected_text(&mut self) -> Result<Option<String>, OutputError> {
        Ok(None)
    }
}

#[derive(Debug, Default)]
pub struct NoCues;

impl SoundCue for NoCues {
    fn play(&mut self, cue: Cue) {
        log::debug!("son {cue:?} (jalon 6)");
    }
}

/// When the system refuses simulated typing: every dictation fails with the
/// reason, instead of the application not starting.
#[derive(Debug)]
pub struct NoKeyboard {
    pub reason: String,
}

impl KeyboardOutput for NoKeyboard {
    fn execute(&mut self, _actions: &[Action]) -> Result<(), OutputError> {
        Err(OutputError::Denied(self.reason.clone()))
    }
}
