//! In-memory fakes of every port. A fake that records what it was asked
//! returns a [`Log`] handle, kept by the test after the fake is boxed.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use domain::action::Action;
use domain::settings::{ModelId, Settings};
use domain::transcript::Transcript;

use crate::audio::AudioClip;
use crate::errors::{
    AudioError, HotkeyError, ModelError, OutputError, SettingsError, SttError, TtsError,
    UpdateError,
};
use crate::ports::{
    Applied, AudioRecorder, Cue, HotkeyAction, HotkeyBinding, HotkeyEvent, HotkeySource, KeyState,
    KeyboardOutput, ModelStore, Release, SelectionReader, SettingsRepository, SoundCue,
    SpeechSynthesizer, SpeechToText, SttOptions, Updates, VoiceDetector,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a fake was asked, shared with the test.
#[derive(Debug)]
pub struct Log<T>(Arc<Mutex<Vec<T>>>);

impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Vec::new())))
    }
}

impl<T: Clone> Log<T> {
    pub fn push(&self, item: T) {
        lock(&self.0).push(item);
    }

    /// Everything recorded so far.
    pub fn all(&self) -> Vec<T> {
        lock(&self.0).clone()
    }
}

/// Returns one clip of speech per recording (one second of silence by
/// default), or fails to start.
#[derive(Debug)]
pub struct FakeRecorder {
    /// Given by `stop`.
    clip: AudioClip,
    /// Given one by one by `drain` during each recording.
    chunks: Vec<AudioClip>,
    left: std::collections::VecDeque<AudioClip>,
    recording: bool,
    fail_start: Option<AudioError>,
    microphones: Log<Option<String>>,
}

impl FakeRecorder {
    /// The microphones it was asked to use, in order.
    pub fn microphones(&self) -> Log<Option<String>> {
        self.microphones.clone()
    }

    pub fn new(clip: AudioClip) -> Self {
        Self::streaming(Vec::new(), clip)
    }

    /// Each recording gives `chunks` to successive drains (then nothing),
    /// and `rest` when it stops.
    pub fn streaming(chunks: Vec<AudioClip>, rest: AudioClip) -> Self {
        Self {
            clip: rest,
            chunks,
            left: std::collections::VecDeque::new(),
            recording: false,
            fail_start: None,
            microphones: Log::default(),
        }
    }

    /// A recorder whose start always fails with `error`.
    pub fn failing(error: AudioError) -> Self {
        Self {
            fail_start: Some(error),
            ..Self::default()
        }
    }
}

impl Default for FakeRecorder {
    fn default() -> Self {
        Self::new(AudioClip::silence(Duration::from_secs(1)))
    }
}

impl AudioRecorder for FakeRecorder {
    fn use_microphone(&mut self, name: Option<&str>) {
        lock(&self.microphones.0).push(name.map(str::to_string));
    }

    fn start(&mut self) -> Result<(), AudioError> {
        if let Some(error) = &self.fail_start {
            return Err(error.clone());
        }
        self.recording = true;
        self.left = self.chunks.iter().cloned().collect();
        Ok(())
    }

    fn drain(&mut self) -> Result<AudioClip, AudioError> {
        if !self.recording {
            return Err(AudioError::NotRecording);
        }
        Ok(self.left.pop_front().unwrap_or_default())
    }

    fn stop(&mut self) -> Result<AudioClip, AudioError> {
        if !self.recording {
            return Err(AudioError::NotRecording);
        }
        self.recording = false;
        Ok(self.clip.clone())
    }

    fn level(&self) -> f32 {
        if self.recording {
            0.5
        } else {
            0.0
        }
    }
}

/// Answers each transcription with the next scripted text, then with
/// nothing.
#[derive(Debug, Default)]
pub struct ScriptedStt {
    answers: Mutex<VecDeque<Result<String, SttError>>>,
    /// The `previous` text of each transcription asked.
    prompts: Mutex<Vec<Option<String>>>,
}

impl ScriptedStt {
    pub fn new<S: Into<String>>(texts: impl IntoIterator<Item = S>) -> Self {
        Self {
            answers: Mutex::new(texts.into_iter().map(|t| Ok(t.into())).collect()),
            prompts: Mutex::default(),
        }
    }

    /// The `previous` text given with each transcription, in order.
    pub fn prompts(&self) -> Vec<Option<String>> {
        lock(&self.prompts).clone()
    }

    /// An engine whose next transcription fails with `error`.
    pub fn failing(error: SttError) -> Self {
        Self {
            answers: Mutex::new(VecDeque::from([Err(error)])),
            prompts: Mutex::default(),
        }
    }
}

impl SpeechToText for ScriptedStt {
    fn transcribe(&self, clip: &AudioClip, options: &SttOptions) -> Result<Transcript, SttError> {
        lock(&self.prompts).push(options.previous.clone());
        let text = lock(&self.answers)
            .pop_front()
            .unwrap_or(Ok(String::new()))?;
        Ok(Transcript {
            text,
            language: options.language.clone(),
            duration: clip.duration(),
        })
    }
}

/// The whole clip is speech, unless it is empty.
#[derive(Debug, Default)]
pub struct PassThroughVad;

/// Every sound fed is one segment of speech, ended at once.
impl VoiceDetector for PassThroughVad {
    fn feed(&mut self, sound: &AudioClip) -> Vec<AudioClip> {
        if sound.is_empty() {
            Vec::new()
        } else {
            vec![sound.clone()]
        }
    }

    fn finish(&mut self) -> Vec<AudioClip> {
        Vec::new()
    }
}

/// Records the keyboard actions, or refuses them.
#[derive(Debug, Default)]
pub struct RecordingKeyboard {
    log: Log<Action>,
    fail: Option<OutputError>,
}

impl RecordingKeyboard {
    pub fn new() -> (Self, Log<Action>) {
        let keyboard = Self::default();
        let log = keyboard.log.clone();
        (keyboard, log)
    }

    /// A keyboard that refuses everything with `error`.
    pub fn failing(error: OutputError) -> Self {
        Self {
            fail: Some(error),
            ..Self::default()
        }
    }
}

impl KeyboardOutput for RecordingKeyboard {
    fn execute(&mut self, actions: &[Action]) -> Result<(), OutputError> {
        if let Some(error) = &self.fail {
            return Err(error.clone());
        }
        for action in actions {
            self.log.push(action.clone());
        }
        Ok(())
    }
}

/// Records what it was asked to say.
#[derive(Debug, Default)]
pub struct SilentTts {
    log: Log<String>,
}

impl SilentTts {
    pub fn new() -> (Self, Log<String>) {
        let tts = Self::default();
        let log = tts.log.clone();
        (tts, log)
    }
}

impl SpeechSynthesizer for SilentTts {
    fn speak(&mut self, text: &str) -> Result<(), TtsError> {
        self.log.push(text.to_string());
        Ok(())
    }

    fn stop(&mut self) {}
}

/// Always the same selection.
#[derive(Debug, Default)]
pub struct FixedSelection(pub Option<String>);

impl SelectionReader for FixedSelection {
    fn selected_text(&mut self) -> Result<Option<String>, OutputError> {
        Ok(self.0.clone())
    }
}

/// Hotkeys pressed by the test through the sender it gets.
#[derive(Debug)]
pub struct ManualHotkeys {
    sender: crossbeam_channel::Sender<HotkeyEvent>,
    receiver: crossbeam_channel::Receiver<HotkeyEvent>,
    registered: Log<HotkeyBinding>,
    fail: Option<HotkeyError>,
    /// Refused for this action only.
    refuse: Option<(HotkeyAction, HotkeyError)>,
}

impl ManualHotkeys {
    pub fn new() -> (Self, Log<HotkeyBinding>) {
        let (sender, receiver) = crossbeam_channel::unbounded();
        let hotkeys = Self {
            sender,
            receiver,
            registered: Log::default(),
            fail: None,
            refuse: None,
        };
        let log = hotkeys.registered.clone();
        (hotkeys, log)
    }

    /// Hotkeys that refuse every registration with `error`.
    pub fn failing(error: HotkeyError) -> Self {
        let (mut hotkeys, _) = Self::new();
        hotkeys.fail = Some(error);
        hotkeys
    }

    /// Hotkeys that refuse `action`'s key only, with `error`.
    pub fn refusing(action: HotkeyAction, error: HotkeyError) -> (Self, Log<HotkeyBinding>) {
        let (mut hotkeys, log) = Self::new();
        hotkeys.refuse = Some((action, error));
        (hotkeys, log)
    }

    /// Simulates the user pressing or releasing a hotkey.
    pub fn send(&self, action: HotkeyAction, state: KeyState) {
        let _ = self.sender.send(HotkeyEvent { action, state });
    }
}

impl HotkeySource for ManualHotkeys {
    fn register(&mut self, binding: &HotkeyBinding) -> Result<(), HotkeyError> {
        if let Some(error) = &self.fail {
            return Err(error.clone());
        }
        if let Some((action, error)) = &self.refuse {
            if *action == binding.action {
                return Err(error.clone());
            }
        }
        self.registered.push(*binding);
        Ok(())
    }

    fn unregister(&mut self, _action: HotkeyAction) {}

    fn events(&self) -> crossbeam_channel::Receiver<HotkeyEvent> {
        self.receiver.clone()
    }
}

/// A model already on disk.
#[derive(Debug, Default)]
pub struct LocalModelStore {
    pub path: PathBuf,
}

impl ModelStore for LocalModelStore {
    fn ensure(&self, _model: ModelId, progress: &dyn Fn(f32)) -> Result<PathBuf, ModelError> {
        progress(1.0);
        Ok(self.path.clone())
    }
}

/// Settings kept in memory.
#[derive(Debug, Default)]
pub struct InMemorySettings {
    settings: Mutex<Option<Settings>>,
}

impl InMemorySettings {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings: Mutex::new(Some(settings)),
        }
    }

    /// The last settings saved.
    pub fn saved(&self) -> Option<Settings> {
        lock(&self.settings).clone()
    }
}

impl SettingsRepository for InMemorySettings {
    fn load(&self) -> Result<Settings, SettingsError> {
        Ok(lock(&self.settings).clone().unwrap_or_default())
    }

    fn save(&self, settings: &Settings) -> Result<(), SettingsError> {
        *lock(&self.settings) = Some(settings.clone());
        Ok(())
    }
}

/// Records the sounds it was asked to play.
#[derive(Debug, Default)]
pub struct SilentCues {
    log: Log<Cue>,
}

impl SilentCues {
    pub fn new() -> (Self, Log<Cue>) {
        let cues = Self::default();
        let log = cues.log.clone();
        (cues, log)
    }
}

impl SoundCue for SilentCues {
    fn play(&mut self, cue: Cue) {
        self.log.push(cue);
    }
}

/// What a [`FakeUpdates`] was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCall {
    Latest,
    Download(Release),
    Install,
}

/// A release site with one release (or none); downloads may be refused.
#[derive(Debug)]
pub struct FakeUpdates {
    release: Option<Release>,
    pub refuse_download: Option<UpdateError>,
    calls: Log<UpdateCall>,
}

impl FakeUpdates {
    pub fn new(release: Option<Release>) -> (Self, Log<UpdateCall>) {
        let calls = Log::default();
        (
            Self {
                release,
                refuse_download: None,
                calls: calls.clone(),
            },
            calls,
        )
    }
}

impl Updates for FakeUpdates {
    fn latest(&mut self) -> Result<Option<Release>, UpdateError> {
        self.calls.push(UpdateCall::Latest);
        Ok(self.release.clone())
    }

    fn download(&mut self, release: &Release) -> Result<(), UpdateError> {
        self.calls.push(UpdateCall::Download(release.clone()));
        match &self.refuse_download {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn install(&mut self) -> Result<Applied, UpdateError> {
        self.calls.push(UpdateCall::Install);
        Ok(Applied::NextLaunch)
    }
}
