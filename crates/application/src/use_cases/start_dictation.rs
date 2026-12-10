//! The hotkey went down (push-to-talk) or was pressed once (toggle).

use crate::errors::AudioError;
use crate::ports::{AudioRecorder, Cue, SoundCue};

pub struct StartDictation<'a> {
    pub recorder: &'a mut dyn AudioRecorder,
    pub cues: &'a mut dyn SoundCue,
    /// Play a short sound when listening starts.
    pub sound_feedback: bool,
}

impl StartDictation<'_> {
    pub fn execute(&mut self) -> Result<(), AudioError> {
        self.recorder.start()?;
        if self.sound_feedback {
            self.cues.play(Cue::Start);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeRecorder, SilentCues};

    #[test]
    fn it_starts_recording_with_a_sound() {
        let mut recorder = FakeRecorder::default();
        let (mut cues, played) = SilentCues::new();
        let result = StartDictation {
            recorder: &mut recorder,
            cues: &mut cues,
            sound_feedback: true,
        }
        .execute();
        assert_eq!(result, Ok(()));
        assert!(recorder.level() > 0.0, "recording");
        assert_eq!(played.all(), vec![Cue::Start]);
    }

    #[test]
    fn the_sound_can_be_turned_off() {
        let (mut cues, played) = SilentCues::new();
        let _ = StartDictation {
            recorder: &mut FakeRecorder::default(),
            cues: &mut cues,
            sound_feedback: false,
        }
        .execute();
        assert_eq!(played.all(), vec![]);
    }

    #[test]
    fn a_microphone_failure_is_reported_without_a_sound() {
        let (mut cues, played) = SilentCues::new();
        let result = StartDictation {
            recorder: &mut FakeRecorder::failing(AudioError::NoMicrophone),
            cues: &mut cues,
            sound_feedback: true,
        }
        .execute();
        assert_eq!(result, Err(AudioError::NoMicrophone));
        assert_eq!(played.all(), vec![]);
    }
}
