//! The dedicated hotkey: the selection of the active app, aloud.

use crate::errors::DictationError;
use crate::ports::{SelectionReader, SpeechSynthesizer};

pub struct ReadSelection<'a> {
    pub selection: &'a mut dyn SelectionReader,
    pub voice: &'a mut dyn SpeechSynthesizer,
}

impl ReadSelection<'_> {
    /// Whether there was something selected.
    pub fn execute(&mut self) -> Result<bool, DictationError> {
        let selected = self.selection.selected_text()?;
        match selected.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(text) => {
                self.voice.speak(text)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FixedSelection, SilentTts};
    use rstest::rstest;

    #[test]
    fn it_reads_the_selection() {
        let (mut voice, said) = SilentTts::new();
        let read = ReadSelection {
            selection: &mut FixedSelection(Some("Bonjour Paul".into())),
            voice: &mut voice,
        }
        .execute();
        assert_eq!(read, Ok(true));
        assert_eq!(said.all(), vec!["Bonjour Paul".to_string()]);
    }

    #[rstest]
    #[case(None)]
    #[case(Some("  \n".to_string()))]
    fn no_selection_reads_nothing(#[case] selected: Option<String>) {
        let (mut voice, said) = SilentTts::new();
        let read = ReadSelection {
            selection: &mut FixedSelection(selected),
            voice: &mut voice,
        }
        .execute();
        assert_eq!(read, Ok(false));
        assert_eq!(said.all(), Vec::<String>::new());
    }
}
