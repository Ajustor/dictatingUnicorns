//! « relis » or the Relire button: the last dictation, aloud.

use domain::history::DictationHistory;

use crate::errors::TtsError;
use crate::ports::SpeechSynthesizer;

pub struct ReadBack<'a> {
    pub voice: &'a mut dyn SpeechSynthesizer,
}

impl ReadBack<'_> {
    /// Whether there was something to read.
    pub fn execute(&mut self, history: &DictationHistory) -> Result<bool, TtsError> {
        match history.last_text().map(str::trim).filter(|t| !t.is_empty()) {
            Some(text) => self.voice.speak(text).map(|()| true),
            None => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::SilentTts;
    use domain::action::Action;

    #[test]
    fn it_reads_the_last_dictation() {
        let mut history = DictationHistory::new();
        history.apply(&[Action::Type("Bonjour.".into())]);
        let (mut voice, said) = SilentTts::new();
        let read = ReadBack { voice: &mut voice }.execute(&history);
        assert_eq!(read, Ok(true));
        assert_eq!(said.all(), vec!["Bonjour.".to_string()]);
    }

    #[test]
    fn nothing_dictated_reads_nothing() {
        let (mut voice, said) = SilentTts::new();
        let read = ReadBack { voice: &mut voice }.execute(&DictationHistory::new());
        assert_eq!(read, Ok(false));
        assert_eq!(said.all(), Vec::<String>::new());
    }
}
