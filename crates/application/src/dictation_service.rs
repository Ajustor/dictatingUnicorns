//! Orchestrates a dictation: the session's state machine (domain) drives
//! the use cases, and what happens goes to the UI as [`ServiceEvent`]s.
//!
//! It runs on the worker thread. Transcribing is slow, so it is not done
//! here: once listening stops, the worker takes the speech with
//! [`DictationService::take_speech`], has the engine transcribe it on
//! another thread, and hands the result back with
//! [`DictationService::transcribed`]. Hotkey presses meanwhile are heard
//! and ignored with a beep.

use domain::action::Action;
use domain::command::CommandGrammar;
use domain::history::DictationHistory;
use domain::interpret::interpret;
use domain::mode::DictationMode;
use domain::session::{Effect, Session, SessionConfig, SessionEvent, SessionState};
use domain::settings::Settings;
use domain::transcript::Transcript;

use crate::errors::{DictationError, SttError};
use crate::ports::{
    AudioRecorder, Cue, HotkeyAction, HotkeyEvent, KeyState, KeyboardOutput, SelectionReader,
    SoundCue, SpeechSynthesizer, VoiceDetector,
};
use crate::use_cases::read_back::ReadBack;
use crate::use_cases::read_selection::ReadSelection;
use crate::use_cases::run_actions::RunActions;
use crate::use_cases::start_dictation::StartDictation;
use crate::use_cases::stop_dictation::{Captured, Speech, StopDictation};
use crate::use_cases::switch_mode::{Announcements, SwitchMode};
use crate::use_cases::transcribe::Heard;

/// The adapters a dictation needs.
pub struct Ports {
    pub recorder: Box<dyn AudioRecorder>,
    pub detector: Box<dyn VoiceDetector>,
    pub keyboard: Box<dyn KeyboardOutput>,
    pub voice: Box<dyn SpeechSynthesizer>,
    pub selection: Box<dyn SelectionReader>,
    pub cues: Box<dyn SoundCue>,
}

/// What the UI is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceEvent {
    /// The session moved (listening pill, transcribing pill, idle).
    State(SessionState),
    /// Show the preview bubble: the text, editable, and what it does.
    Preview {
        text: String,
        actions: Vec<Action>,
    },
    /// Hide the preview bubble.
    PreviewClosed,
    ModeChanged(DictationMode),
    /// A press was ignored: a dictation is under way.
    Busy,
    /// The dictation ended without anything to type.
    NothingHeard,
    Failed(DictationError),
}

pub struct DictationService {
    ports: Ports,
    settings: Settings,
    grammar: CommandGrammar,
    mode: DictationMode,
    session: Session,
    history: DictationHistory,
    /// The speech waiting for the engine.
    speech: Option<Speech>,
    /// The transcript waiting in the preview, or about to be typed.
    pending: Option<Pending>,
    announcements: Announcements,
    events: crossbeam_channel::Sender<ServiceEvent>,
}

/// A transcript understood, not typed yet.
struct Pending {
    text: String,
    actions: Vec<Action>,
}

impl DictationService {
    pub fn new(
        ports: Ports,
        settings: Settings,
        announcements: Announcements,
        events: crossbeam_channel::Sender<ServiceEvent>,
    ) -> Self {
        Self {
            ports,
            grammar: grammar_of(&settings),
            mode: settings.default_mode,
            settings,
            session: Session::new(),
            history: DictationHistory::new(),
            speech: None,
            pending: None,
            announcements,
            events,
        }
    }

    pub fn state(&self) -> SessionState {
        self.session.state()
    }

    /// Whether a dictation is under way (no update is installed then).
    pub fn is_active(&self) -> bool {
        self.session.is_active()
    }

    pub fn mode(&self) -> DictationMode {
        self.mode
    }

    /// A hotkey went down or up.
    pub fn hotkey(&mut self, event: HotkeyEvent) {
        match (event.action, event.state) {
            (HotkeyAction::Dictate, KeyState::Pressed) => self.feed(SessionEvent::HotkeyPressed),
            (HotkeyAction::Dictate, KeyState::Released) => {
                self.feed(SessionEvent::HotkeyReleased);
            }
            (HotkeyAction::ReadSelection, KeyState::Pressed) if !self.is_active() => {
                let read = ReadSelection {
                    selection: &mut *self.ports.selection,
                    voice: &mut *self.ports.voice,
                }
                .execute();
                if let Err(error) = read {
                    self.emit(ServiceEvent::Failed(error));
                }
            }
            (HotkeyAction::ReadSelection, _) => {}
        }
    }

    /// The speech to transcribe, once listening has stopped.
    pub fn take_speech(&mut self) -> Option<Speech> {
        self.speech.take()
    }

    /// The engine's result for the speech taken with `take_speech`.
    pub fn transcribed(&mut self, heard: Result<Heard, SttError>) {
        if self.state() != SessionState::Transcribing {
            return;
        }
        match heard {
            Ok(Heard::Speech(transcript)) => {
                let actions = interpret(&transcript, self.mode, &self.grammar, &self.history);
                if actions.is_empty() {
                    self.nothing_heard();
                } else {
                    self.pending = Some(Pending {
                        text: transcript.text,
                        actions,
                    });
                    self.feed(SessionEvent::TranscriptReady);
                }
            }
            Ok(Heard::Nothing) => self.nothing_heard(),
            Err(error) => {
                self.emit(ServiceEvent::Failed(error.into()));
                self.feed(SessionEvent::Failed);
            }
        }
    }

    /// Entrée in the preview bubble, with its text as edited.
    pub fn confirm_preview(&mut self, text: &str) {
        if self.state() != SessionState::Previewing {
            return;
        }
        self.pending = Some(Pending {
            text: text.to_string(),
            actions: self.preview_actions(text),
        });
        self.feed(SessionEvent::PreviewConfirmed);
    }

    /// Échap in the preview bubble.
    pub fn discard_preview(&mut self) {
        if self.state() != SessionState::Previewing {
            return;
        }
        self.pending = None;
        self.feed(SessionEvent::PreviewDiscarded);
    }

    /// What `text` would do, for the bubble's chips while it is edited.
    pub fn preview_actions(&self, text: &str) -> Vec<Action> {
        interpret(
            &Transcript::french(text),
            self.mode,
            &self.grammar,
            &self.history,
        )
    }

    /// The Relire button.
    pub fn read_back(&mut self) {
        let read = ReadBack {
            voice: &mut *self.ports.voice,
        }
        .execute(&self.history);
        if let Err(error) = read {
            self.emit(ServiceEvent::Failed(error.into()));
        }
    }

    /// The menu, a shortcut or a dictated command chose a mode.
    pub fn switch_mode(&mut self, mode: DictationMode) {
        self.mode = mode;
        self.emit(ServiceEvent::ModeChanged(mode));
        let said = SwitchMode {
            voice: &mut *self.ports.voice,
            announcements: &self.announcements,
        }
        .execute(mode);
        if let Err(error) = said {
            self.emit(ServiceEvent::Failed(error.into()));
        }
    }

    /// New settings, once saved by `UpdateSettings`.
    pub fn apply_settings(&mut self, settings: Settings) {
        self.grammar = grammar_of(&settings);
        if settings.default_mode != self.settings.default_mode {
            self.mode = settings.default_mode;
        }
        self.settings = settings;
    }

    fn config(&self) -> SessionConfig {
        SessionConfig {
            trigger: self.settings.trigger,
            preview: self.settings.preview,
        }
    }

    /// Moves the session on, then carries out what it asks.
    fn feed(&mut self, event: SessionEvent) {
        let before = self.session.state();
        let (session, effects) = self.session.on(event, &self.config());
        self.session = session;
        if session.state() != before {
            self.emit(ServiceEvent::State(session.state()));
        }
        for effect in effects {
            self.run(effect);
        }
    }

    fn run(&mut self, effect: Effect) {
        match effect {
            Effect::StartRecording => self.start(),
            Effect::StopAndTranscribe => self.stop(),
            Effect::ShowPreview => {
                if let Some(pending) = &self.pending {
                    let preview = ServiceEvent::Preview {
                        text: pending.text.clone(),
                        actions: pending.actions.clone(),
                    };
                    self.emit(preview);
                }
            }
            Effect::HidePreview => self.emit(ServiceEvent::PreviewClosed),
            Effect::TypeActions => self.type_pending(),
            Effect::Beep => {
                self.ports.cues.play(Cue::Busy);
                self.emit(ServiceEvent::Busy);
            }
        }
    }

    fn start(&mut self) {
        let started = StartDictation {
            recorder: &mut *self.ports.recorder,
            cues: &mut *self.ports.cues,
            sound_feedback: self.settings.sound_feedback,
        }
        .execute();
        if let Err(error) = started {
            self.emit(ServiceEvent::Failed(error.into()));
            self.feed(SessionEvent::Failed);
        }
    }

    /// Stops listening and keeps the speech for the engine.
    fn stop(&mut self) {
        let captured = StopDictation {
            recorder: &mut *self.ports.recorder,
            detector: &mut *self.ports.detector,
            cues: &mut *self.ports.cues,
            sound_feedback: self.settings.sound_feedback,
        }
        .execute();
        match captured {
            Ok(Captured::Speech(speech)) => self.speech = Some(speech),
            Ok(Captured::Nothing) => self.nothing_heard(),
            Err(error) => {
                self.emit(ServiceEvent::Failed(error.into()));
                self.feed(SessionEvent::Failed);
            }
        }
    }

    fn nothing_heard(&mut self) {
        self.emit(ServiceEvent::NothingHeard);
        self.feed(SessionEvent::NothingHeard);
    }

    /// Types the pending actions and records what went through.
    fn type_pending(&mut self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let ran = RunActions {
            keyboard: &mut *self.ports.keyboard,
            voice: &mut *self.ports.voice,
        }
        .execute(&pending.actions);
        self.history.apply(&ran.typed);
        for mode in ran.modes {
            self.switch_mode(mode);
        }
        if let Some(error) = ran.failure {
            self.emit(ServiceEvent::Failed(error));
        }
    }

    fn emit(&self, event: ServiceEvent) {
        // The UI is gone when it no longer listens: nothing left to tell.
        let _ = self.events.send(event);
    }
}

/// The grammar the settings describe.
fn grammar_of(settings: &Settings) -> CommandGrammar {
    let grammar = CommandGrammar::french().with_cell_line_break(settings.cell_line_break);
    match grammar
        .clone()
        .with_decimal_separator(settings.decimal_separator)
    {
        Ok(grammar) => grammar,
        // Settings are validated before they get here.
        Err(_) => grammar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{AudioError, OutputError};
    use crate::fakes::{
        FakeRecorder, FixedSelection, Log, PassThroughVad, RecordingKeyboard, ScriptedStt,
        SilentCues, SilentTts,
    };
    use crate::ports::SttOptions;
    use crate::use_cases::transcribe::TranscribeSpeech;
    use domain::action::Key;
    use domain::mode::TriggerMode;

    struct Rig {
        service: DictationService,
        engine: ScriptedStt,
        keys: Log<Action>,
        said: Log<String>,
        cues: Log<Cue>,
        events: crossbeam_channel::Receiver<ServiceEvent>,
    }

    impl Rig {
        fn new(settings: Settings, heard: &[&str]) -> Self {
            Self::with(settings, heard, FakeRecorder::default(), None)
        }

        fn with(
            settings: Settings,
            heard: &[&str],
            recorder: FakeRecorder,
            keyboard: Option<RecordingKeyboard>,
        ) -> Self {
            let (recording, keys) = RecordingKeyboard::new();
            let (voice, said) = SilentTts::new();
            let (cues, played) = SilentCues::new();
            let (sender, events) = crossbeam_channel::unbounded();
            let ports = Ports {
                recorder: Box::new(recorder),
                detector: Box::new(PassThroughVad),
                keyboard: Box::new(keyboard.unwrap_or(recording)),
                voice: Box::new(voice),
                selection: Box::new(FixedSelection(Some("Texte choisi".into()))),
                cues: Box::new(cues),
            };
            let announcements = Announcements {
                text_mode: "Mode texte".into(),
                spreadsheet_mode: "Mode tableur".into(),
            };
            Self {
                service: DictationService::new(ports, settings, announcements, sender),
                engine: ScriptedStt::new(heard.iter().copied()),
                keys,
                said,
                cues: played,
                events,
            }
        }

        /// The hotkey, then what the worker does: transcribe any speech
        /// left by it.
        fn key(&mut self, state: KeyState) {
            self.press_only(state);
            self.finish_transcription();
        }

        /// The hotkey alone: a transcription under way stays under way.
        fn press_only(&mut self, state: KeyState) {
            self.service.hotkey(HotkeyEvent {
                action: HotkeyAction::Dictate,
                state,
            });
        }

        fn finish_transcription(&mut self) {
            if let Some(speech) = self.service.take_speech() {
                let heard = TranscribeSpeech {
                    engine: &self.engine,
                }
                .execute(&speech, &SttOptions::default());
                self.service.transcribed(heard);
            }
        }

        /// One push-to-talk dictation.
        fn dictate(&mut self) {
            self.key(KeyState::Pressed);
            self.key(KeyState::Released);
        }

        fn events(&self) -> Vec<ServiceEvent> {
            self.events.try_iter().collect()
        }
    }

    fn settings(mode: DictationMode, trigger: TriggerMode, preview: bool) -> Settings {
        Settings {
            default_mode: mode,
            trigger,
            preview,
            ..Settings::default()
        }
    }

    #[test]
    fn push_to_talk_types_what_was_said() {
        let mut rig = Rig::new(Settings::default(), &["Bonjour tout le monde."]);
        rig.key(KeyState::Pressed);
        assert_eq!(rig.service.state(), SessionState::Listening);
        assert_eq!(
            rig.events(),
            vec![ServiceEvent::State(SessionState::Listening)]
        );
        rig.key(KeyState::Released);
        assert_eq!(
            rig.keys.all(),
            vec![Action::Type("Bonjour tout le monde.".into())]
        );
        assert_eq!(
            rig.events(),
            vec![
                ServiceEvent::State(SessionState::Transcribing),
                ServiceEvent::State(SessionState::Idle),
            ]
        );
        assert_eq!(rig.cues.all(), vec![Cue::Start, Cue::Stop]);
    }

    #[test]
    fn toggle_fills_a_spreadsheet_row() {
        let config = settings(DictationMode::Spreadsheet, TriggerMode::Toggle, false);
        let mut rig = Rig::new(config, &["Douze virgule cinq, cellule suivante, quarante."]);
        rig.key(KeyState::Pressed);
        rig.key(KeyState::Released);
        assert_eq!(rig.service.state(), SessionState::Listening);
        rig.key(KeyState::Pressed);
        assert_eq!(
            rig.keys.all(),
            vec![
                Action::Type("12,5".into()),
                Action::Key(Key::Tab),
                Action::Type("40".into())
            ]
        );
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn the_preview_shows_then_types_the_edited_text() {
        let config = settings(DictationMode::Text, TriggerMode::Hold, true);
        let mut rig = Rig::new(config, &["Bonjour Pol."]);
        rig.dictate();
        assert_eq!(rig.service.state(), SessionState::Previewing);
        assert_eq!(rig.keys.all(), vec![]);
        assert!(rig.events().contains(&ServiceEvent::Preview {
            text: "Bonjour Pol.".into(),
            actions: vec![Action::Type("Bonjour Pol.".into())],
        }));
        rig.service.confirm_preview("Bonjour Paul.");
        assert_eq!(rig.keys.all(), vec![Action::Type("Bonjour Paul.".into())]);
        assert_eq!(rig.service.state(), SessionState::Idle);
        // The state comes first, then what it asks for: the UI shows
        // « Transcription… » before the engine blocks the worker.
        assert_eq!(
            rig.events(),
            vec![
                ServiceEvent::State(SessionState::Idle),
                ServiceEvent::PreviewClosed,
            ]
        );
    }

    #[test]
    fn a_discarded_preview_types_nothing() {
        let config = settings(DictationMode::Text, TriggerMode::Hold, true);
        let mut rig = Rig::new(config, &["Bonjour."]);
        rig.dictate();
        rig.service.discard_preview();
        assert_eq!(rig.keys.all(), vec![]);
        assert_eq!(rig.service.state(), SessionState::Idle);
        assert!(rig.events().contains(&ServiceEvent::PreviewClosed));
    }

    #[test]
    fn a_press_during_the_preview_beeps() {
        let config = settings(DictationMode::Text, TriggerMode::Hold, true);
        let mut rig = Rig::new(config, &["Bonjour."]);
        rig.dictate();
        rig.events();
        rig.key(KeyState::Pressed);
        assert_eq!(rig.service.state(), SessionState::Previewing);
        assert_eq!(rig.events(), vec![ServiceEvent::Busy]);
        assert_eq!(rig.cues.all().last(), Some(&Cue::Busy));
    }

    #[rstest::rstest]
    #[case::hold(TriggerMode::Hold)]
    #[case::toggle(TriggerMode::Toggle)]
    fn a_press_during_the_transcription_beeps_and_starts_nothing(#[case] trigger: TriggerMode) {
        let config = settings(DictationMode::Text, trigger, false);
        let mut rig = Rig::new(config, &["Bonjour."]);
        rig.press_only(KeyState::Pressed);
        rig.press_only(KeyState::Released);
        if trigger == TriggerMode::Toggle {
            rig.press_only(KeyState::Pressed);
            rig.press_only(KeyState::Released);
        }
        assert_eq!(rig.service.state(), SessionState::Transcribing);
        rig.events();

        // The user presses again while the engine works.
        rig.press_only(KeyState::Pressed);
        rig.press_only(KeyState::Released);
        assert_eq!(rig.service.state(), SessionState::Transcribing);
        assert_eq!(rig.events(), vec![ServiceEvent::Busy]);
        assert_eq!(rig.cues.all(), vec![Cue::Start, Cue::Stop, Cue::Busy]);

        rig.finish_transcription();
        assert_eq!(rig.keys.all(), vec![Action::Type("Bonjour.".into())]);
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn a_late_transcript_is_ignored() {
        let mut rig = Rig::new(Settings::default(), &[]);
        rig.service
            .transcribed(Ok(Heard::Speech(Transcript::french("Bonjour."))));
        assert_eq!(rig.keys.all(), vec![]);
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn an_engine_failure_ends_the_dictation() {
        let mut rig = Rig::new(Settings::default(), &[]);
        rig.press_only(KeyState::Pressed);
        rig.press_only(KeyState::Released);
        let _ = rig.service.take_speech();
        rig.service.transcribed(Err(SttError::ModelNotLoaded));
        assert_eq!(rig.service.state(), SessionState::Idle);
        assert!(rig
            .events()
            .contains(&ServiceEvent::Failed(DictationError::Stt(
                SttError::ModelNotLoaded
            ))));
    }

    #[test]
    fn the_service_can_move_to_the_worker_thread() {
        fn is_send<T: Send>() {}
        is_send::<DictationService>();
    }

    #[test]
    fn preview_actions_follow_the_edited_text() {
        let config = settings(DictationMode::Spreadsheet, TriggerMode::Hold, true);
        let rig = Rig::new(config, &[]);
        assert_eq!(
            rig.service.preview_actions("douze suivant"),
            vec![Action::Type("12".into()), Action::Key(Key::Tab)]
        );
    }

    #[test]
    fn silence_types_nothing() {
        let mut rig = Rig::new(Settings::default(), &[" "]);
        rig.dictate();
        assert_eq!(rig.keys.all(), vec![]);
        assert_eq!(rig.service.state(), SessionState::Idle);
        assert!(rig.events().contains(&ServiceEvent::NothingHeard));
    }

    #[test]
    fn a_command_with_nothing_to_do_is_nothing_heard() {
        let mut rig = Rig::new(Settings::default(), &["Efface ça."]);
        rig.dictate();
        assert_eq!(rig.keys.all(), vec![]);
        assert!(rig.events().contains(&ServiceEvent::NothingHeard));
    }

    #[test]
    fn efface_ca_erases_the_previous_dictation() {
        let mut rig = Rig::new(Settings::default(), &["Bonjour.", "Efface ça."]);
        rig.dictate();
        rig.dictate();
        assert_eq!(
            rig.keys.all(),
            vec![Action::Type("Bonjour.".into()), Action::Backspace(8)]
        );
    }

    #[test]
    fn a_dictated_mode_switch_is_announced_and_kept() {
        let mut rig = Rig::new(
            Settings::default(),
            &["Mode tableur.", "douze virgule cinq"],
        );
        rig.dictate();
        assert_eq!(rig.service.mode(), DictationMode::Spreadsheet);
        assert_eq!(rig.said.all(), vec!["Mode tableur".to_string()]);
        assert!(rig
            .events()
            .contains(&ServiceEvent::ModeChanged(DictationMode::Spreadsheet)));
        rig.dictate();
        assert_eq!(rig.keys.all(), vec![Action::Type("12,5".into())]);
    }

    #[test]
    fn the_menu_switches_mode_too() {
        let mut rig = Rig::new(Settings::default(), &[]);
        rig.service.switch_mode(DictationMode::Spreadsheet);
        assert_eq!(rig.service.mode(), DictationMode::Spreadsheet);
        assert_eq!(rig.said.all(), vec!["Mode tableur".to_string()]);
        assert_eq!(
            rig.events(),
            vec![ServiceEvent::ModeChanged(DictationMode::Spreadsheet)]
        );
    }

    #[test]
    fn read_back_reads_the_last_dictation() {
        let mut rig = Rig::new(Settings::default(), &["Bonjour."]);
        rig.dictate();
        rig.service.read_back();
        assert_eq!(rig.said.all(), vec!["Bonjour.".to_string()]);
    }

    #[test]
    fn the_read_selection_hotkey_reads_the_selection() {
        let mut rig = Rig::new(Settings::default(), &[]);
        rig.service.hotkey(HotkeyEvent {
            action: HotkeyAction::ReadSelection,
            state: KeyState::Pressed,
        });
        assert_eq!(rig.said.all(), vec!["Texte choisi".to_string()]);
    }

    #[test]
    fn the_selection_is_not_read_during_a_dictation() {
        let mut rig = Rig::new(Settings::default(), &["Bonjour."]);
        rig.key(KeyState::Pressed);
        rig.service.hotkey(HotkeyEvent {
            action: HotkeyAction::ReadSelection,
            state: KeyState::Pressed,
        });
        assert_eq!(rig.said.all(), Vec::<String>::new());
    }

    #[test]
    fn a_microphone_failure_ends_the_dictation() {
        let mut rig = Rig::with(
            Settings::default(),
            &[],
            FakeRecorder::failing(AudioError::NoMicrophone),
            None,
        );
        rig.key(KeyState::Pressed);
        assert_eq!(rig.service.state(), SessionState::Idle);
        assert!(rig
            .events()
            .contains(&ServiceEvent::Failed(DictationError::Audio(
                AudioError::NoMicrophone
            ))));
    }

    #[test]
    fn refused_keys_are_reported_and_not_remembered() {
        let refusing = RecordingKeyboard::failing(OutputError::Denied("admin".into()));
        let mut rig = Rig::with(
            Settings::default(),
            &["Bonjour.", "Efface ça."],
            FakeRecorder::default(),
            Some(refusing),
        );
        rig.dictate();
        assert!(rig
            .events()
            .contains(&ServiceEvent::Failed(DictationError::Output(
                OutputError::Denied("admin".into())
            ))));
        rig.dictate();
        assert!(
            rig.events().contains(&ServiceEvent::NothingHeard),
            "nothing typed, nothing to erase"
        );
    }

    #[test]
    fn new_settings_apply_to_the_next_dictation() {
        let mut rig = Rig::new(Settings::default(), &["douze virgule cinq"]);
        rig.service.apply_settings(Settings {
            default_mode: DictationMode::Spreadsheet,
            decimal_separator: '.',
            trigger: TriggerMode::Toggle,
            ..Settings::default()
        });
        assert_eq!(rig.service.mode(), DictationMode::Spreadsheet);
        rig.key(KeyState::Pressed);
        rig.key(KeyState::Released);
        rig.key(KeyState::Pressed);
        assert_eq!(rig.keys.all(), vec![Action::Type("12.5".into())]);
    }
}
