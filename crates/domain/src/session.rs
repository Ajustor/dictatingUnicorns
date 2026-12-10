//! The life of a dictation, as a state machine without threads:
//! `Idle` → `Listening` → `Transcribing` → `Previewing` (if the preview is
//! on) → `Idle`.

use crate::mode::TriggerMode;

/// Where the session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionState {
    #[default]
    Idle,
    Listening,
    Transcribing,
    Previewing,
}

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    HotkeyPressed,
    HotkeyReleased,
    /// The engine wrote some text.
    TranscriptReady,
    /// Silence, or nothing worth typing.
    NothingHeard,
    /// The microphone or the engine failed.
    Failed,
    PreviewConfirmed,
    PreviewDiscarded,
}

/// What the application must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    StartRecording,
    /// Stop recording, then transcribe what was heard.
    StopAndTranscribe,
    ShowPreview,
    HidePreview,
    /// Type the actions of the transcript.
    TypeActions,
    /// A short sound: the press was ignored.
    Beep,
}

/// The settings the machine follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionConfig {
    pub trigger: TriggerMode,
    /// Show the transcript before typing it.
    pub preview: bool,
}

/// The session: its state, and whether the hotkey is down (the OS repeats
/// « pressed » while a key is held).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Session {
    state: SessionState,
    key_down: bool,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    /// Whether a dictation is under way (no update is installed then).
    pub fn is_active(&self) -> bool {
        self.state != SessionState::Idle
    }

    /// The session after `event`, and what to do.
    pub fn on(self, event: SessionEvent, config: &SessionConfig) -> (Session, Vec<Effect>) {
        use Effect::*;
        use SessionEvent::*;
        use SessionState::*;

        // A press while the key is already down is the OS repeating it.
        let repeated = event == HotkeyPressed && self.key_down;
        let key_down = match event {
            HotkeyPressed => true,
            HotkeyReleased => false,
            _ => self.key_down,
        };
        let next = |state| Session { state, key_down };

        match (self.state, event) {
            (_, HotkeyPressed) if repeated => (next(self.state), vec![]),
            (Idle, HotkeyPressed) => (next(Listening), vec![StartRecording]),
            (Listening, HotkeyPressed) if config.trigger == TriggerMode::Toggle => {
                (next(Transcribing), vec![StopAndTranscribe])
            }
            (Listening, HotkeyReleased) if config.trigger == TriggerMode::Hold => {
                (next(Transcribing), vec![StopAndTranscribe])
            }
            (Transcribing | Previewing, HotkeyPressed) => (next(self.state), vec![Beep]),
            (Transcribing, TranscriptReady) if config.preview => {
                (next(Previewing), vec![ShowPreview])
            }
            (Transcribing, TranscriptReady) => (next(Idle), vec![TypeActions]),
            (Transcribing, NothingHeard) | (Listening | Transcribing, Failed) => {
                (next(Idle), vec![])
            }
            (Previewing, PreviewConfirmed) => (next(Idle), vec![HidePreview, TypeActions]),
            (Previewing, PreviewDiscarded) => (next(Idle), vec![HidePreview]),
            _ => (next(self.state), vec![]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use Effect::*;
    use SessionEvent::*;
    use SessionState::*;

    const HOLD: SessionConfig = SessionConfig {
        trigger: TriggerMode::Hold,
        preview: false,
    };
    const TOGGLE: SessionConfig = SessionConfig {
        trigger: TriggerMode::Toggle,
        preview: false,
    };
    const HOLD_PREVIEW: SessionConfig = SessionConfig {
        trigger: TriggerMode::Hold,
        preview: true,
    };

    /// The session after `events`, and the effects of the last one.
    fn after(events: &[SessionEvent], config: &SessionConfig) -> (Session, Vec<Effect>) {
        let mut session = Session::new();
        let mut effects = Vec::new();
        for event in events {
            (session, effects) = session.on(*event, config);
        }
        (session, effects)
    }

    #[test]
    fn a_new_session_is_idle() {
        let s = Session::new();
        assert_eq!(s.state(), Idle);
        assert!(!s.is_active());
    }

    #[rstest]
    #[case::hold_press(HOLD, &[HotkeyPressed], Listening, vec![StartRecording])]
    #[case::hold_release(HOLD, &[HotkeyPressed, HotkeyReleased], Transcribing, vec![StopAndTranscribe])]
    #[case::hold_repeat(HOLD, &[HotkeyPressed, HotkeyPressed, HotkeyPressed], Listening, vec![])]
    #[case::hold_release_idle(HOLD, &[HotkeyReleased], Idle, vec![])]
    #[case::toggle_press(TOGGLE, &[HotkeyPressed], Listening, vec![StartRecording])]
    #[case::toggle_release(TOGGLE, &[HotkeyPressed, HotkeyReleased], Listening, vec![])]
    #[case::toggle_second(TOGGLE, &[HotkeyPressed, HotkeyReleased, HotkeyPressed], Transcribing, vec![StopAndTranscribe])]
    #[case::toggle_repeat(TOGGLE, &[HotkeyPressed, HotkeyPressed], Listening, vec![])]
    fn the_hotkey_starts_and_stops_listening(
        #[case] config: SessionConfig,
        #[case] events: &[SessionEvent],
        #[case] state: SessionState,
        #[case] effects: Vec<Effect>,
    ) {
        let (session, last) = after(events, &config);
        assert_eq!(session.state(), state);
        assert_eq!(last, effects);
    }

    #[rstest]
    #[case::direct(HOLD, Idle, vec![TypeActions])]
    #[case::preview(HOLD_PREVIEW, Previewing, vec![ShowPreview])]
    fn a_transcript_is_typed_or_previewed(
        #[case] config: SessionConfig,
        #[case] state: SessionState,
        #[case] effects: Vec<Effect>,
    ) {
        let (session, last) = after(&[HotkeyPressed, HotkeyReleased, TranscriptReady], &config);
        assert_eq!(session.state(), state);
        assert_eq!(last, effects);
    }

    #[rstest]
    #[case::confirmed(PreviewConfirmed, vec![HidePreview, TypeActions])]
    #[case::discarded(PreviewDiscarded, vec![HidePreview])]
    fn the_preview_ends_the_dictation(#[case] event: SessionEvent, #[case] effects: Vec<Effect>) {
        let (session, last) = after(
            &[HotkeyPressed, HotkeyReleased, TranscriptReady, event],
            &HOLD_PREVIEW,
        );
        assert_eq!(session.state(), Idle);
        assert_eq!(last, effects);
    }

    #[rstest]
    #[case::nothing_heard(&[HotkeyPressed, HotkeyReleased, NothingHeard])]
    #[case::engine_failed(&[HotkeyPressed, HotkeyReleased, Failed])]
    #[case::microphone_failed(&[HotkeyPressed, Failed])]
    fn a_dictation_without_text_goes_back_to_idle(#[case] events: &[SessionEvent]) {
        let (session, last) = after(events, &HOLD);
        assert_eq!(session.state(), Idle);
        assert_eq!(last, vec![]);
    }

    #[rstest]
    #[case::transcribing(HOLD, &[HotkeyPressed, HotkeyReleased, HotkeyPressed], Transcribing)]
    #[case::previewing(HOLD_PREVIEW, &[HotkeyPressed, HotkeyReleased, TranscriptReady, HotkeyPressed], Previewing)]
    fn a_press_while_busy_is_ignored_with_a_beep(
        #[case] config: SessionConfig,
        #[case] events: &[SessionEvent],
        #[case] state: SessionState,
    ) {
        let (session, last) = after(events, &config);
        assert_eq!(session.state(), state);
        assert_eq!(last, vec![Beep]);
    }

    #[test]
    fn a_held_key_beeps_only_once_while_busy() {
        let (session, last) = after(
            &[HotkeyPressed, HotkeyReleased, HotkeyPressed, HotkeyPressed],
            &HOLD,
        );
        assert_eq!(session.state(), Transcribing);
        assert_eq!(last, vec![]);
    }

    #[test]
    fn the_key_released_while_transcribing_changes_nothing() {
        let (session, last) = after(
            &[HotkeyPressed, HotkeyReleased, HotkeyPressed, HotkeyReleased],
            &HOLD,
        );
        assert_eq!(session.state(), Transcribing);
        assert_eq!(last, vec![]);
    }

    #[test]
    fn after_a_dictation_the_next_press_starts_another() {
        let (session, last) = after(
            &[
                HotkeyPressed,
                HotkeyReleased,
                TranscriptReady,
                HotkeyPressed,
            ],
            &HOLD,
        );
        assert_eq!(session.state(), Listening);
        assert_eq!(last, vec![StartRecording]);
    }

    #[rstest]
    #[case(Idle, &[TranscriptReady])]
    #[case(Idle, &[PreviewConfirmed])]
    #[case(Idle, &[PreviewDiscarded])]
    #[case(Idle, &[NothingHeard])]
    #[case(Listening, &[HotkeyPressed, TranscriptReady])]
    #[case(Listening, &[HotkeyPressed, PreviewConfirmed])]
    #[case(Transcribing, &[HotkeyPressed, HotkeyReleased, PreviewDiscarded])]
    fn events_out_of_place_change_nothing(
        #[case] state: SessionState,
        #[case] events: &[SessionEvent],
    ) {
        let (session, last) = after(events, &HOLD);
        assert_eq!(session.state(), state);
        assert_eq!(last, vec![]);
    }

    #[rstest]
    #[case(&[], false)]
    #[case(&[HotkeyPressed], true)]
    #[case(&[HotkeyPressed, HotkeyReleased], true)]
    #[case(&[HotkeyPressed, HotkeyReleased, TranscriptReady], true)]
    #[case(&[HotkeyPressed, HotkeyReleased, TranscriptReady, PreviewConfirmed], false)]
    fn a_session_is_active_from_listening_to_the_end_of_the_preview(
        #[case] events: &[SessionEvent],
        #[case] active: bool,
    ) {
        assert_eq!(after(events, &HOLD_PREVIEW).0.is_active(), active);
    }
}
