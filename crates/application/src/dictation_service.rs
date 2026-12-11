//! Orchestrates a dictation: the session's state machine (domain) drives
//! the use cases, and what happens goes to the UI as [`ServiceEvent`]s.
//!
//! It runs on the worker thread. Transcribing is slow, so it is not done
//! here: the worker takes the speech with [`DictationService::take_speech`],
//! has the engine transcribe it on another thread, and hands the result
//! back with [`DictationService::transcribed`]. Hotkey presses meanwhile
//! are heard and ignored with a beep.
//!
//! Sentence by sentence: while listening, the worker calls
//! [`DictationService::tick`], and each sentence ended by a pause goes to
//! the engine and is typed at once, the key still held. Not with the
//! preview (one text to review), nor with a held modifier (Ctrl down would
//! turn the typing into shortcuts): then everything waits for the release.

use std::collections::VecDeque;

use domain::action::Action;
use domain::command::CommandGrammar;
use domain::history::DictationHistory;
use domain::interpret::interpret;
use domain::mode::{DictationMode, TriggerMode};
use domain::session::{Effect, Session, SessionConfig, SessionEvent, SessionState};
use domain::settings::Settings;
use domain::transcript::Transcript;

use crate::audio::AudioClip;
use crate::errors::{DictationError, SttError};
use crate::ports::{
    AudioRecorder, Cue, HotkeyAction, HotkeyEvent, KeyState, KeyboardOutput, SelectionReader,
    SoundCue, SpeechSynthesizer, VoiceDetector,
};
use crate::use_cases::read_back::ReadBack;
use crate::use_cases::read_selection::ReadSelection;
use crate::use_cases::run_actions::RunActions;
use crate::use_cases::start_dictation::StartDictation;
use crate::use_cases::stop_dictation::{Captured, Speech, StopDictation, MIN_SPEECH};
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

/// What the windows ask of the service, through the worker's channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Settings saved by `UpdateSettings`.
    ApplySettings(Settings),
    SwitchMode(DictationMode),
    /// The preview bubble's text, maybe edited.
    ConfirmPreview(String),
    DiscardPreview,
    ReadBack,
    /// A past dictation's Relire button: this text, aloud.
    ReadAloud(String),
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
    /// What went through the keyboard, for the dictation bubble: a
    /// sentence typed, or erased by « efface ça ».
    Typed(Vec<Action>),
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
    /// The speech waiting for the engine, in order.
    queue: VecDeque<Speech>,
    /// Speech handed to the engine (or waiting) whose result is not back.
    in_flight: usize,
    /// Whether this dictation types sentence by sentence.
    streaming: bool,
    /// Whether this dictation sent speech to the engine already.
    sent: bool,
    /// Whether this dictation typed something, or failed.
    typed: bool,
    failed: bool,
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
        let mut ports = ports;
        ports
            .recorder
            .use_microphone(settings.microphone.as_deref());
        Self {
            ports,
            grammar: grammar_of(&settings),
            mode: settings.default_mode,
            settings,
            session: Session::new(),
            history: DictationHistory::new(),
            queue: VecDeque::new(),
            in_flight: 0,
            streaming: false,
            sent: false,
            typed: false,
            failed: false,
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
            (HotkeyAction::SwitchMode, KeyState::Pressed) => {
                let other = match self.mode {
                    DictationMode::Text => DictationMode::Spreadsheet,
                    DictationMode::Spreadsheet => DictationMode::Text,
                };
                self.switch_mode(other);
            }
            (HotkeyAction::SwitchMode, KeyState::Released) => {}
        }
    }

    /// Called often (every 100 ms) by the worker: while listening, the
    /// sentences ended by a pause go to the engine.
    pub fn tick(&mut self) {
        if !self.streaming || self.state() != SessionState::Listening {
            return;
        }
        match self.ports.recorder.drain() {
            Ok(sound) => {
                let segments = self.ports.detector.feed(&sound);
                self.send(segments);
            }
            Err(error) => {
                self.failed = true;
                self.emit(ServiceEvent::Failed(error.into()));
            }
        }
    }

    /// The next speech to transcribe, in order.
    pub fn take_speech(&mut self) -> Option<Speech> {
        self.queue.pop_front()
    }

    /// The engine's result for the oldest speech taken with `take_speech`.
    pub fn transcribed(&mut self, heard: Result<Heard, SttError>) {
        if self.in_flight == 0 {
            return;
        }
        self.in_flight -= 1;
        if self.streaming {
            self.sentence(heard);
            if self.state() == SessionState::Transcribing && self.in_flight == 0 {
                self.conclude();
            }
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

    /// Carries out what a window asked.
    pub fn request(&mut self, request: Request) {
        match request {
            Request::ApplySettings(settings) => self.apply_settings(settings),
            Request::SwitchMode(mode) => self.switch_mode(mode),
            Request::ConfirmPreview(text) => self.confirm_preview(&text),
            Request::DiscardPreview => self.discard_preview(),
            Request::ReadBack => self.read_back(),
            Request::ReadAloud(text) => {
                if let Err(error) = self.ports.voice.speak(&text) {
                    self.emit(ServiceEvent::Failed(error.into()));
                }
            }
        }
    }

    /// New settings, once saved by `UpdateSettings`.
    pub fn apply_settings(&mut self, settings: Settings) {
        if settings.microphone != self.settings.microphone {
            self.ports
                .recorder
                .use_microphone(settings.microphone.as_deref());
        }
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

    /// Sentence by sentence: unless the preview is on, or the hotkey has
    /// a modifier held down during the whole dictation.
    fn streams(&self) -> bool {
        let m = self.settings.dictation_hotkey.modifiers();
        let held = m.primary || m.alt || m.shift;
        !self.settings.preview && (self.settings.trigger == TriggerMode::Toggle || !held)
    }

    /// Segments of speech to the engine, the too-short ones left out.
    fn send(&mut self, segments: Vec<AudioClip>) {
        for segment in segments {
            if segment.duration() >= MIN_SPEECH {
                self.queue.push_back(Speech {
                    segments: vec![segment],
                    follows: self.sent,
                });
                self.sent = true;
                self.in_flight += 1;
            }
        }
    }

    /// One sentence back from the engine: typed at once.
    fn sentence(&mut self, heard: Result<Heard, SttError>) {
        match heard {
            Ok(Heard::Speech(transcript)) => {
                let actions = interpret(&transcript, self.mode, &self.grammar, &self.history);
                if !actions.is_empty() {
                    self.pending = Some(Pending {
                        text: transcript.text,
                        actions,
                    });
                    self.type_pending();
                    self.typed = true;
                }
            }
            Ok(Heard::Nothing) => {}
            Err(error) => {
                self.failed = true;
                self.emit(ServiceEvent::Failed(error.into()));
            }
        }
    }

    /// The released dictation has all its sentences back.
    fn conclude(&mut self) {
        if self.typed {
            // Everything is typed already: nothing pending to type.
            self.feed(SessionEvent::TranscriptReady);
        } else if self.failed {
            self.feed(SessionEvent::Failed);
        } else {
            self.nothing_heard();
        }
    }

    fn start(&mut self) {
        self.streaming = self.streams();
        self.sent = false;
        self.typed = false;
        self.failed = false;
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
        if self.streaming {
            self.stop_streaming();
            return;
        }
        let captured = StopDictation {
            recorder: &mut *self.ports.recorder,
            detector: &mut *self.ports.detector,
            cues: &mut *self.ports.cues,
            sound_feedback: self.settings.sound_feedback,
        }
        .execute();
        match captured {
            Ok(Captured::Speech(speech)) => {
                self.queue.push_back(speech);
                self.in_flight += 1;
            }
            Ok(Captured::Nothing) => self.nothing_heard(),
            Err(error) => {
                self.emit(ServiceEvent::Failed(error.into()));
                self.feed(SessionEvent::Failed);
            }
        }
    }

    /// The release, sentence by sentence: the last sound to the engine.
    fn stop_streaming(&mut self) {
        let rest = self.ports.recorder.stop();
        if self.settings.sound_feedback {
            self.ports.cues.play(Cue::Stop);
        }
        match rest {
            Ok(sound) => {
                let mut segments = self.ports.detector.feed(&sound);
                segments.extend(self.ports.detector.finish());
                self.send(segments);
                if self.in_flight == 0 {
                    self.conclude();
                }
            }
            Err(error) => {
                self.ports.detector.finish();
                self.emit(ServiceEvent::Failed(error.into()));
                self.failed = true;
                if self.in_flight == 0 {
                    self.conclude();
                }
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
        if !ran.typed.is_empty() {
            self.emit(ServiceEvent::Typed(ran.typed));
        }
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
    let grammar = CommandGrammar::french()
        .with_cell_line_break(settings.cell_line_break)
        .with_spreadsheet(settings.spreadsheet);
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
    use crate::audio::AudioClip;
    use crate::errors::{AudioError, OutputError};
    use crate::fakes::{
        FakeRecorder, FixedSelection, Log, PassThroughVad, RecordingKeyboard, ScriptedStt,
        SilentCues, SilentTts,
    };
    use crate::ports::SttOptions;
    use crate::use_cases::transcribe::TranscribeSpeech;
    use domain::action::Key;
    use domain::action::SpreadsheetApp;
    use domain::mode::TriggerMode;
    use domain::settings::{Hotkey, HotkeyKey, HotkeyModifiers};
    use std::time::Duration;

    struct Rig {
        service: DictationService,
        engine: ScriptedStt,
        keys: Log<Action>,
        said: Log<String>,
        cues: Log<Cue>,
        microphones: Log<Option<String>>,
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
            let microphones = recorder.microphones();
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
                microphones,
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
            while let Some(speech) = self.service.take_speech() {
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
                ServiceEvent::Typed(vec![Action::Type("Bonjour tout le monde.".into())]),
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
                ServiceEvent::Typed(vec![Action::Type("Bonjour Paul.".into())]),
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

    /// A recorder whose drains give one sentence each (the fake detector
    /// ends a segment on every sound), and nothing at the release.
    fn sentences(count: usize) -> FakeRecorder {
        FakeRecorder::streaming(
            vec![AudioClip::silence(Duration::from_secs(1)); count],
            AudioClip::default(),
        )
    }

    fn streaming_rig(settings: Settings, heard: &[&str], recorder: FakeRecorder) -> Rig {
        Rig::with(settings, heard, recorder, None)
    }

    #[test]
    fn a_pause_types_the_sentence_while_the_key_is_still_held() {
        let mut rig = streaming_rig(Settings::default(), &["Bonjour."], sentences(1));
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.finish_transcription();
        assert_eq!(rig.keys.all(), vec![Action::Type("Bonjour.".into())]);
        assert_eq!(rig.service.state(), SessionState::Listening);

        rig.key(KeyState::Released);
        assert_eq!(rig.service.state(), SessionState::Idle);
        let events = rig.events();
        assert!(!events.contains(&ServiceEvent::NothingHeard), "{events:?}");
        assert_eq!(
            events.last(),
            Some(&ServiceEvent::State(SessionState::Idle))
        );
    }

    #[test]
    fn sentences_follow_each_other_with_their_space() {
        let mut rig = streaming_rig(
            Settings::default(),
            &["Bonjour.", "Comment allez-vous ?"],
            sentences(2),
        );
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.service.tick();
        rig.finish_transcription();
        rig.key(KeyState::Released);
        assert_eq!(
            rig.keys.all(),
            vec![
                Action::Type("Bonjour.".into()),
                Action::Type(" Comment allez-vous ?".into()),
            ]
        );
    }

    #[test]
    fn a_sentence_after_a_pause_continues_the_previous_one() {
        let mut rig = streaming_rig(Settings::default(), &[], sentences(2));
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.service.tick();
        let first = rig.service.take_speech().expect("first sentence");
        let second = rig.service.take_speech().expect("second sentence");
        assert!(!first.follows);
        assert!(second.follows);
    }

    #[test]
    fn a_command_said_alone_after_a_pause_runs_even_in_text_mode() {
        // « Il faut… valider… le dossier »: the middle segment is a whole
        // utterance, so it presses Entrée: a command alone is a command
        // in every mode (the brief's rule, confirmed on 2026-12-10).
        let mut rig = streaming_rig(
            Settings::default(),
            &["Il faut", "valider", "le dossier."],
            sentences(3),
        );
        rig.key(KeyState::Pressed);
        for _ in 0..3 {
            rig.service.tick();
        }
        rig.finish_transcription();
        assert_eq!(
            rig.keys.all(),
            vec![
                Action::Type("Il faut".into()),
                Action::Key(Key::Enter),
                Action::Type("le dossier.".into()),
            ]
        );
    }

    #[test]
    fn the_release_waits_for_the_last_sentence() {
        let mut rig = streaming_rig(Settings::default(), &["Bonjour."], sentences(1));
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.press_only(KeyState::Released);
        assert_eq!(rig.service.state(), SessionState::Transcribing);

        // A press while the sentence is transcribed: busy.
        rig.press_only(KeyState::Pressed);
        assert!(rig.events().contains(&ServiceEvent::Busy));

        rig.finish_transcription();
        assert_eq!(rig.keys.all(), vec![Action::Type("Bonjour.".into())]);
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn the_sound_left_at_the_release_is_typed_too() {
        let recorder = FakeRecorder::streaming(
            vec![AudioClip::silence(Duration::from_secs(1))],
            AudioClip::silence(Duration::from_secs(1)),
        );
        let mut rig = streaming_rig(Settings::default(), &["Un.", "Deux."], recorder);
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.key(KeyState::Released);
        assert_eq!(
            rig.keys.all(),
            vec![Action::Type("Un.".into()), Action::Type(" Deux.".into())]
        );
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn a_dictation_with_nothing_said_is_nothing_heard() {
        let recorder = FakeRecorder::streaming(Vec::new(), AudioClip::default());
        let mut rig = streaming_rig(Settings::default(), &[], recorder);
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.key(KeyState::Released);
        assert!(rig.events().contains(&ServiceEvent::NothingHeard));
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn a_failed_sentence_does_not_stop_the_next_ones() {
        let mut rig = streaming_rig(Settings::default(), &["Bonjour."], sentences(2));
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.service.tick();
        let _first = rig.service.take_speech();
        rig.service
            .transcribed(Err(SttError::Engine("bruit".into())));
        rig.finish_transcription();
        assert_eq!(rig.keys.all(), vec![Action::Type("Bonjour.".into())]);
        assert!(rig
            .events()
            .contains(&ServiceEvent::Failed(DictationError::Stt(
                SttError::Engine("bruit".into())
            ))));
        rig.key(KeyState::Released);
        assert_eq!(rig.service.state(), SessionState::Idle);
    }

    #[test]
    fn with_the_preview_nothing_is_typed_before_the_release() {
        let mut rig = streaming_rig(
            settings(DictationMode::Text, TriggerMode::Hold, true),
            &["Bonjour."],
            FakeRecorder::streaming(
                vec![AudioClip::silence(Duration::from_secs(1))],
                AudioClip::silence(Duration::from_secs(1)),
            ),
        );
        rig.key(KeyState::Pressed);
        rig.service.tick();
        assert_eq!(rig.service.take_speech(), None);
        rig.key(KeyState::Released);
        assert_eq!(rig.service.state(), SessionState::Previewing);
        assert_eq!(rig.keys.all(), vec![]);
    }

    fn with_hotkey(trigger: TriggerMode, modifiers: HotkeyModifiers) -> Settings {
        Settings {
            trigger,
            dictation_hotkey: Hotkey::new(HotkeyKey::Letter('d'), modifiers).expect("valid hotkey"),
            ..Settings::default()
        }
    }

    const CTRL_SHIFT: HotkeyModifiers = HotkeyModifiers {
        primary: true,
        alt: false,
        shift: true,
    };

    #[test]
    fn a_held_modifier_waits_for_the_release() {
        // Typing while Ctrl is held down would fire the app's shortcuts.
        let mut rig = streaming_rig(
            with_hotkey(TriggerMode::Hold, CTRL_SHIFT),
            &["Bonjour."],
            sentences(1),
        );
        rig.key(KeyState::Pressed);
        rig.service.tick();
        assert_eq!(rig.service.take_speech(), None);
    }

    #[test]
    fn a_toggle_hotkey_with_modifiers_still_types_at_each_pause() {
        let mut rig = streaming_rig(
            with_hotkey(TriggerMode::Toggle, CTRL_SHIFT),
            &["Bonjour."],
            sentences(1),
        );
        rig.key(KeyState::Pressed);
        rig.key(KeyState::Released);
        rig.service.tick();
        rig.finish_transcription();
        assert_eq!(rig.keys.all(), vec![Action::Type("Bonjour.".into())]);
        assert_eq!(rig.service.state(), SessionState::Listening);
    }

    #[test]
    fn a_tick_while_idle_does_nothing() {
        let mut rig = streaming_rig(Settings::default(), &[], sentences(1));
        rig.service.tick();
        assert_eq!(rig.service.take_speech(), None);
        assert_eq!(rig.events(), vec![]);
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

    fn typed(events: Vec<ServiceEvent>) -> Vec<Vec<Action>> {
        events
            .into_iter()
            .filter_map(|event| match event {
                ServiceEvent::Typed(actions) => Some(actions),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn what_was_typed_is_told_to_the_bubble() {
        let mut rig = Rig::new(Settings::default(), &["Bonjour.", "Efface ça."]);
        rig.dictate();
        rig.dictate();
        assert_eq!(
            typed(rig.events()),
            vec![
                vec![Action::Type("Bonjour.".into())],
                vec![Action::Backspace(8)]
            ]
        );
    }

    #[test]
    fn each_sentence_is_told_while_the_key_is_still_held() {
        let mut rig = streaming_rig(Settings::default(), &["Bonjour."], sentences(1));
        rig.key(KeyState::Pressed);
        rig.service.tick();
        rig.finish_transcription();
        assert_eq!(
            typed(rig.events()),
            vec![vec![Action::Type("Bonjour.".into())]]
        );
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
    fn a_past_dictation_is_read_aloud() {
        let mut rig = Rig::new(Settings::default(), &[]);
        rig.service
            .request(Request::ReadAloud("Bonjour Claire.".into()));
        assert_eq!(rig.said.all(), vec!["Bonjour Claire.".to_string()]);
    }

    #[test]
    fn read_back_reads_the_last_dictation() {
        let mut rig = Rig::new(Settings::default(), &["Bonjour."]);
        rig.dictate();
        rig.service.read_back();
        assert_eq!(rig.said.all(), vec!["Bonjour.".to_string()]);
    }

    #[test]
    fn requests_from_the_windows_reach_the_service() {
        let mut rig = Rig::new(Settings::default(), &[]);
        rig.service
            .request(Request::SwitchMode(DictationMode::Spreadsheet));
        assert_eq!(rig.service.mode(), DictationMode::Spreadsheet);
        rig.service.request(Request::ApplySettings(Settings {
            microphone: Some("Casque USB".into()),
            ..Settings::default()
        }));
        assert_eq!(
            rig.microphones.all(),
            vec![None, Some("Casque USB".to_string())]
        );
    }

    #[test]
    fn the_chosen_microphone_goes_to_the_recorder() {
        let headset = Settings {
            microphone: Some("Casque USB".into()),
            ..Settings::default()
        };
        let mut rig = Rig::new(headset.clone(), &[]);
        assert_eq!(rig.microphones.all(), vec![Some("Casque USB".to_string())]);
        rig.service.apply_settings(headset);
        assert_eq!(rig.microphones.all().len(), 1, "unchanged: not given again");
        rig.service.apply_settings(Settings::default());
        assert_eq!(
            rig.microphones.all(),
            vec![Some("Casque USB".to_string()), None]
        );
    }

    #[test]
    fn the_mode_hotkey_switches_between_text_and_spreadsheet() {
        let mut rig = Rig::new(Settings::default(), &[]);
        let switch = HotkeyEvent {
            action: HotkeyAction::SwitchMode,
            state: KeyState::Pressed,
        };
        rig.service.hotkey(switch);
        assert_eq!(rig.service.mode(), DictationMode::Spreadsheet);
        rig.service.hotkey(HotkeyEvent {
            action: HotkeyAction::SwitchMode,
            state: KeyState::Released,
        });
        assert_eq!(rig.service.mode(), DictationMode::Spreadsheet);
        rig.service.hotkey(switch);
        assert_eq!(rig.service.mode(), DictationMode::Text);
        assert_eq!(
            rig.events(),
            vec![
                ServiceEvent::ModeChanged(DictationMode::Spreadsheet),
                ServiceEvent::ModeChanged(DictationMode::Text),
            ]
        );
        assert_eq!(rig.said.all(), vec!["Mode tableur", "Mode texte"]);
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

    #[test]
    fn a_cell_is_reached_with_the_spreadsheet_of_the_settings() {
        let settings = Settings {
            default_mode: DictationMode::Spreadsheet,
            spreadsheet: SpreadsheetApp::GoogleSheets,
            ..Settings::default()
        };
        let mut rig = Rig::new(settings, &["Cellule B12."]);
        rig.dictate();
        assert_eq!(
            rig.keys.all(),
            vec![Action::GoToCell(SpreadsheetApp::GoogleSheets, "B12".into())]
        );
    }
}
