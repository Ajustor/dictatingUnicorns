//! The speech, written by the engine. Slow (one to two seconds): the
//! worker runs it on a thread of its own, then hands the result to
//! `DictationService::transcribed`.

use std::time::Duration;

use domain::transcript::Transcript;

use crate::errors::SttError;
use crate::ports::{SpeechToText, SttOptions};
use crate::use_cases::stop_dictation::Speech;

/// What was heard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    Speech(Transcript),
}

pub struct TranscribeSpeech<'a> {
    pub engine: &'a dyn SpeechToText,
}

impl TranscribeSpeech<'_> {
    pub fn execute(&self, speech: &Speech, options: &SttOptions) -> Result<Heard, SttError> {
        let mut parts: Vec<String> = Vec::new();
        let mut duration = Duration::ZERO;
        for segment in &speech.segments {
            let transcript = self.engine.transcribe(segment, options)?;
            parts.push(transcript.text.trim().to_string());
            duration += transcript.duration;
        }
        let text = parts.join(" ");
        let text = text.trim();
        if text.is_empty() {
            return Ok(Heard::Nothing);
        }
        Ok(Heard::Speech(Transcript {
            text: text.to_string(),
            language: options.language.clone(),
            duration,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AudioClip;
    use crate::fakes::ScriptedStt;

    fn speech(seconds: &[u64]) -> Speech {
        Speech {
            segments: seconds
                .iter()
                .map(|s| AudioClip::silence(Duration::from_secs(*s)))
                .collect(),
        }
    }

    fn transcribe(engine: &ScriptedStt, speech: &Speech) -> Result<Heard, SttError> {
        TranscribeSpeech { engine }.execute(speech, &SttOptions::default())
    }

    #[test]
    fn it_transcribes_the_speech_in_french() {
        let heard = transcribe(&ScriptedStt::new(["Bonjour."]), &speech(&[1]));
        let Ok(Heard::Speech(transcript)) = heard else {
            panic!("expected speech, got {heard:?}");
        };
        assert_eq!(transcript.text, "Bonjour.");
        assert_eq!(transcript.language, "fr");
        assert_eq!(transcript.duration, Duration::from_secs(1));
    }

    #[test]
    fn segments_are_transcribed_in_order_and_joined() {
        let engine = ScriptedStt::new(["Douze,", " cellule suivante."]);
        let heard = transcribe(&engine, &speech(&[1, 2]));
        let Ok(Heard::Speech(transcript)) = heard else {
            panic!("expected speech, got {heard:?}");
        };
        assert_eq!(transcript.text, "Douze, cellule suivante.");
        assert_eq!(transcript.duration, Duration::from_secs(3));
    }

    #[test]
    fn a_blank_transcript_is_nothing_heard() {
        let heard = transcribe(&ScriptedStt::new(["  "]), &speech(&[1]));
        assert_eq!(heard, Ok(Heard::Nothing));
    }

    #[test]
    fn an_engine_failure_is_reported() {
        let heard = transcribe(
            &ScriptedStt::failing(SttError::ModelNotLoaded),
            &speech(&[1]),
        );
        assert_eq!(heard, Err(SttError::ModelNotLoaded));
    }
}
