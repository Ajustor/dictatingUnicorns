//! The speech, written by the engine. Slow (one to two seconds): the
//! worker runs it on a thread of its own, then hands the result to
//! `DictationService::transcribed`. Whisper's known hallucinations are left
//! out here.

use std::time::Duration;

use domain::hallucination::without_hallucinations;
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
        // Each segment follows a pause: the engine is told what came before.
        let mut previous = options.previous.clone();
        for segment in &speech.segments {
            let asked = SttOptions {
                previous: previous.clone(),
                ..options.clone()
            };
            let transcript = self.engine.transcribe(segment, &asked)?;
            // A hallucination is neither typed nor given as context.
            let text = without_hallucinations(&transcript.text);
            let text = text.trim();
            if !text.is_empty() {
                parts.push(text.to_string());
                previous = Some(text.to_string());
            }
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
            follows: false,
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
    fn each_segment_is_told_what_the_previous_one_said() {
        let engine = ScriptedStt::new(["Je voulais", "vous dire."]);
        let _ = transcribe(&engine, &speech(&[1, 1]));
        assert_eq!(engine.prompts(), vec![None, Some("Je voulais".into())]);
    }

    #[test]
    fn the_first_segment_gets_the_previous_speech() {
        let engine = ScriptedStt::new(["vous dire."]);
        let options = SttOptions {
            previous: Some("Je voulais".into()),
            ..SttOptions::default()
        };
        let _ = TranscribeSpeech { engine: &engine }.execute(&speech(&[1]), &options);
        assert_eq!(engine.prompts(), vec![Some("Je voulais".into())]);
    }

    #[test]
    fn a_blank_transcript_is_nothing_heard() {
        let heard = transcribe(&ScriptedStt::new(["  "]), &speech(&[1]));
        assert_eq!(heard, Ok(Heard::Nothing));
    }

    #[test]
    fn a_hallucination_alone_is_nothing_heard() {
        let engine = ScriptedStt::new(["Sous-titres réalisés par la communauté d'Amara.org"]);
        assert_eq!(transcribe(&engine, &speech(&[1])), Ok(Heard::Nothing));
    }

    #[test]
    fn a_hallucinated_segment_is_left_out() {
        let engine = ScriptedStt::new(["Douze.", "Merci d'avoir regardé cette vidéo !"]);
        let heard = transcribe(&engine, &speech(&[1, 1]));
        let Ok(Heard::Speech(transcript)) = heard else {
            panic!("expected speech, got {heard:?}");
        };
        assert_eq!(transcript.text, "Douze.");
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
