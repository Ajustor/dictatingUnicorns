//! Carries out the actions of a dictation: keys to the keyboard, speech to
//! the synthesizer, mode changes back to the caller.

use domain::action::Action;
use domain::mode::DictationMode;

use crate::errors::DictationError;
use crate::ports::{KeyboardOutput, SpeechSynthesizer};

/// What was carried out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ran {
    /// The keyboard actions that went through, for the history.
    pub typed: Vec<Action>,
    /// The modes asked for, in order.
    pub modes: Vec<DictationMode>,
    /// What stopped the rest, if anything.
    pub failure: Option<DictationError>,
}

pub struct RunActions<'a> {
    pub keyboard: &'a mut dyn KeyboardOutput,
    pub voice: &'a mut dyn SpeechSynthesizer,
}

impl RunActions<'_> {
    pub fn execute(&mut self, actions: &[Action]) -> Ran {
        let mut ran = Ran::default();
        let mut keys: Vec<Action> = Vec::new();
        for action in actions {
            let result = match action {
                Action::Speak(text) => self
                    .send_keys(&mut keys, &mut ran)
                    .and_then(|()| self.voice.speak(text).map_err(DictationError::from)),
                Action::SetMode(mode) => {
                    let sent = self.send_keys(&mut keys, &mut ran);
                    if sent.is_ok() {
                        ran.modes.push(*mode);
                    }
                    sent
                }
                key => {
                    keys.push(key.clone());
                    Ok(())
                }
            };
            if let Err(error) = result {
                ran.failure = Some(error);
                return ran;
            }
        }
        if let Err(error) = self.send_keys(&mut keys, &mut ran) {
            ran.failure = Some(error);
        }
        ran
    }

    /// Sends the keys gathered so far in one go.
    fn send_keys(&mut self, keys: &mut Vec<Action>, ran: &mut Ran) -> Result<(), DictationError> {
        if keys.is_empty() {
            return Ok(());
        }
        self.keyboard.execute(keys)?;
        ran.typed.append(keys);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::OutputError;
    use crate::fakes::{RecordingKeyboard, SilentTts};
    use domain::action::Key;

    fn typed(text: &str) -> Action {
        Action::Type(text.into())
    }

    #[test]
    fn keyboard_actions_go_to_the_keyboard_in_order() {
        let (mut keyboard, keys) = RecordingKeyboard::new();
        let (mut voice, said) = SilentTts::new();
        let actions = [typed("12,5"), Action::Key(Key::Tab), Action::Backspace(2)];
        let ran = RunActions {
            keyboard: &mut keyboard,
            voice: &mut voice,
        }
        .execute(&actions);
        assert_eq!(keys.all(), actions.to_vec());
        assert_eq!(ran.typed, actions.to_vec());
        assert_eq!(said.all(), Vec::<String>::new());
        assert_eq!(ran.failure, None);
    }

    #[test]
    fn speech_and_modes_never_reach_the_keyboard() {
        let (mut keyboard, keys) = RecordingKeyboard::new();
        let (mut voice, said) = SilentTts::new();
        let ran = RunActions {
            keyboard: &mut keyboard,
            voice: &mut voice,
        }
        .execute(&[
            typed("40"),
            Action::Speak("40".into()),
            Action::SetMode(DictationMode::Text),
            Action::Key(Key::Enter),
        ]);
        assert_eq!(keys.all(), vec![typed("40"), Action::Key(Key::Enter)]);
        assert_eq!(said.all(), vec!["40".to_string()]);
        assert_eq!(ran.modes, vec![DictationMode::Text]);
    }

    #[test]
    fn a_refused_keyboard_stops_and_types_nothing() {
        let mut keyboard = RecordingKeyboard::failing(OutputError::Denied("admin".into()));
        let (mut voice, said) = SilentTts::new();
        let ran = RunActions {
            keyboard: &mut keyboard,
            voice: &mut voice,
        }
        .execute(&[typed("a"), Action::Speak("a".into())]);
        assert_eq!(ran.typed, vec![]);
        assert_eq!(
            ran.failure,
            Some(DictationError::Output(OutputError::Denied("admin".into())))
        );
        assert_eq!(
            said.all(),
            Vec::<String>::new(),
            "nothing after the failure"
        );
    }
}
