//! Milestone 3's goal: hotkey → fake audio → fake engine → recorded actions,
//! in memory, through the hotkey channel as the worker thread will use it.

use application::dictation_service::{DictationService, Ports, ServiceEvent};
use application::fakes::{
    FakeRecorder, FixedSelection, ManualHotkeys, PassThroughVad, RecordingKeyboard, ScriptedStt,
    SilentCues, SilentTts,
};
use application::ports::{HotkeyAction, HotkeySource, KeyState, SttOptions};
use application::use_cases::switch_mode::Announcements;
use application::use_cases::transcribe::TranscribeSpeech;
use domain::action::{Action, Key};
use domain::mode::DictationMode;
use domain::session::SessionState;
use domain::settings::Settings;

#[test]
fn a_spreadsheet_row_dictated_with_the_hotkey_is_typed() {
    let (hotkeys, _) = ManualHotkeys::new();
    let (keyboard, keys) = RecordingKeyboard::new();
    let (voice, _) = SilentTts::new();
    let (cues, _) = SilentCues::new();
    let (sender, events) = crossbeam_channel::unbounded();
    let ports = Ports {
        recorder: Box::new(FakeRecorder::default()),
        detector: Box::new(PassThroughVad),
        keyboard: Box::new(keyboard),
        voice: Box::new(voice),
        selection: Box::new(FixedSelection(None)),
        cues: Box::new(cues),
    };
    let settings = Settings {
        default_mode: DictationMode::Spreadsheet,
        ..Settings::default()
    };
    let announcements = Announcements {
        text_mode: "Mode texte".into(),
        spreadsheet_mode: "Mode tableur".into(),
    };
    let mut service = DictationService::new(ports, settings, announcements, sender);
    let engine = ScriptedStt::new([
        "Dupont, cellule suivante, douze virgule cinq,",
        "cellule suivante, trois mars, ligne suivante.",
    ]);

    // Two push-to-talk dictations, as the user presses F9.
    for _ in 0..2 {
        hotkeys.send(HotkeyAction::Dictate, KeyState::Pressed);
        hotkeys.send(HotkeyAction::Dictate, KeyState::Released);
    }
    // The worker's loop: each hotkey event, then the engine on any speech.
    for event in hotkeys.events().try_iter() {
        service.hotkey(event);
        if let Some(speech) = service.take_speech() {
            let heard =
                TranscribeSpeech { engine: &engine }.execute(&speech, &SttOptions::default());
            service.transcribed(heard);
        }
    }

    assert_eq!(
        keys.all(),
        vec![
            Action::Type("Dupont".into()),
            Action::Key(Key::Tab),
            Action::Type("12,5".into()),
            Action::Key(Key::Tab),
            Action::Type("03/03".into()),
            Action::Key(Key::Enter),
        ]
    );
    assert_eq!(service.state(), SessionState::Idle);
    let states: Vec<ServiceEvent> = events
        .try_iter()
        .filter(|e| matches!(e, ServiceEvent::State(_)))
        .collect();
    assert_eq!(
        states,
        [
            SessionState::Listening,
            SessionState::Transcribing,
            SessionState::Idle
        ]
        .repeat(2)
        .into_iter()
        .map(ServiceEvent::State)
        .collect::<Vec<_>>()
    );
}
