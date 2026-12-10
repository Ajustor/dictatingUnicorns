//! Text or spreadsheet: switch, and say it aloud.

use domain::mode::DictationMode;

use crate::errors::TtsError;
use crate::ports::SpeechSynthesizer;

/// What is said when the mode changes, from the presentation's i18n.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcements {
    pub text_mode: String,
    pub spreadsheet_mode: String,
}

pub struct SwitchMode<'a> {
    pub voice: &'a mut dyn SpeechSynthesizer,
    pub announcements: &'a Announcements,
}

impl SwitchMode<'_> {
    /// The new mode, once announced.
    pub fn execute(&mut self, mode: DictationMode) -> Result<DictationMode, TtsError> {
        let announcement = match mode {
            DictationMode::Text => &self.announcements.text_mode,
            DictationMode::Spreadsheet => &self.announcements.spreadsheet_mode,
        };
        self.voice.speak(announcement)?;
        Ok(mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::SilentTts;
    use rstest::rstest;

    #[rstest]
    #[case(DictationMode::Spreadsheet, "Mode tableur")]
    #[case(DictationMode::Text, "Mode texte")]
    fn the_new_mode_is_announced(#[case] mode: DictationMode, #[case] said: &str) {
        let announcements = Announcements {
            text_mode: "Mode texte".into(),
            spreadsheet_mode: "Mode tableur".into(),
        };
        let (mut voice, log) = SilentTts::new();
        let result = SwitchMode {
            voice: &mut voice,
            announcements: &announcements,
        }
        .execute(mode);
        assert_eq!(result, Ok(mode));
        assert_eq!(log.all(), vec![said.to_string()]);
    }
}
