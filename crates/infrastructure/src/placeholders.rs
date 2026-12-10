//! Stand-ins for the ports that come with milestone 6 (speech synthesis,
//! selection, sounds). They do nothing and say so in the log.

use application::errors::{OutputError, TtsError};
use application::ports::{Cue, KeyboardOutput, SelectionReader, SoundCue, SpeechSynthesizer};
use domain::action::Action;

#[derive(Debug, Default)]
pub struct NoVoice;

impl SpeechSynthesizer for NoVoice {
    fn speak(&mut self, text: &str) -> Result<(), TtsError> {
        log::info!("lecture à voix haute (jalon 6) : {text}");
        Ok(())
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
