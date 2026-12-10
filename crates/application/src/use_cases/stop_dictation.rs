//! The hotkey went up (push-to-talk) or was pressed again (toggle): stop,
//! and keep the speech for the engine. Transcribing is another step
//! ([`super::transcribe::TranscribeSpeech`]), run off the worker thread so a
//! press meanwhile is still heard (and ignored with a beep).

use std::time::Duration;

use crate::audio::AudioClip;
use crate::errors::AudioError;
use crate::ports::{AudioRecorder, Cue, SoundCue, VoiceDetector};

/// Shorter speech is dropped: Whisper invents text on near silence.
pub const MIN_SPEECH: Duration = Duration::from_millis(300);

/// Speech to transcribe: never empty.
#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub segments: Vec<AudioClip>,
    /// Continues the speech sent just before in the same dictation (it
    /// came after a pause): the engine is told what that one said.
    pub follows: bool,
}

/// What the microphone caught.
#[derive(Debug, Clone, PartialEq)]
pub enum Captured {
    Nothing,
    Speech(Speech),
}

pub struct StopDictation<'a> {
    pub recorder: &'a mut dyn AudioRecorder,
    pub detector: &'a mut dyn VoiceDetector,
    pub cues: &'a mut dyn SoundCue,
    pub sound_feedback: bool,
}

impl StopDictation<'_> {
    pub fn execute(&mut self) -> Result<Captured, AudioError> {
        let clip = self.recorder.stop()?;
        if self.sound_feedback {
            self.cues.play(Cue::Stop);
        }
        let segments: Vec<AudioClip> = self
            .detector
            .segments(&clip)
            .into_iter()
            .filter(|segment| segment.duration() >= MIN_SPEECH)
            .collect();
        if segments.is_empty() {
            return Ok(Captured::Nothing);
        }
        Ok(Captured::Speech(Speech {
            segments,
            follows: false,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeRecorder, PassThroughVad, SilentCues};

    /// A detector that cuts every clip into the given lengths.
    struct Segments(Vec<Duration>);

    impl VoiceDetector for Segments {
        fn feed(&mut self, _sound: &AudioClip) -> Vec<AudioClip> {
            self.0.iter().map(|d| AudioClip::silence(*d)).collect()
        }

        fn finish(&mut self) -> Vec<AudioClip> {
            Vec::new()
        }
    }

    fn stop(detector: &mut dyn VoiceDetector) -> (Result<Captured, AudioError>, Vec<Cue>) {
        let mut recorder = FakeRecorder::default();
        let _ = recorder.start();
        let (mut cues, played) = SilentCues::new();
        let captured = StopDictation {
            recorder: &mut recorder,
            detector,
            cues: &mut cues,
            sound_feedback: true,
        }
        .execute();
        (captured, played.all())
    }

    #[test]
    fn it_keeps_the_speech_with_a_sound() {
        let (captured, cues) = stop(&mut PassThroughVad);
        assert_eq!(
            captured,
            Ok(Captured::Speech(Speech {
                segments: vec![AudioClip::silence(Duration::from_secs(1))],
                follows: false,
            }))
        );
        assert_eq!(cues, vec![Cue::Stop]);
    }

    #[test]
    fn segments_too_short_to_be_speech_are_dropped() {
        let mut detector = Segments(vec![Duration::from_millis(100), Duration::from_secs(1)]);
        let (captured, _) = stop(&mut detector);
        let Ok(Captured::Speech(speech)) = captured else {
            panic!("expected speech, got {captured:?}");
        };
        assert_eq!(speech.segments.len(), 1);
        assert_eq!(speech.segments[0].duration(), Duration::from_secs(1));
    }

    #[test]
    fn silence_is_nothing() {
        let (captured, cues) = stop(&mut Segments(vec![]));
        assert_eq!(captured, Ok(Captured::Nothing));
        assert_eq!(cues, vec![Cue::Stop]);
    }

    #[test]
    fn stopping_without_recording_is_reported() {
        let (mut cues, _) = SilentCues::new();
        let captured = StopDictation {
            recorder: &mut FakeRecorder::default(),
            detector: &mut PassThroughVad,
            cues: &mut cues,
            sound_feedback: true,
        }
        .execute();
        assert_eq!(captured, Err(AudioError::NotRecording));
    }
}
