//! Every dependency on the outside world, as a trait. The infrastructure
//! implements each one per technology; tests use the fakes.

use std::path::PathBuf;

use domain::action::Action;
use domain::settings::{Hotkey, ModelId, Settings};
use domain::transcript::Transcript;

use crate::audio::AudioClip;
use domain::update::Version;

use crate::errors::{
    AudioError, HotkeyError, ModelError, OutputError, SettingsError, SttError, TtsError,
    UpdateError,
};

pub trait AudioRecorder: Send {
    /// The microphone of the next recordings, by name; `None` is the
    /// system's default one. A name it cannot find falls back to it.
    fn use_microphone(&mut self, name: Option<&str>);
    fn start(&mut self) -> Result<(), AudioError>;
    /// The sound recorded since the start or the last drain, mono 16 kHz
    /// f32, while the recording goes on.
    fn drain(&mut self) -> Result<AudioClip, AudioError>;
    /// Stops and returns the sound not drained yet.
    fn stop(&mut self) -> Result<AudioClip, AudioError>;
    /// The current level, 0 to 1, for the meter.
    fn level(&self) -> f32;
}

/// How to transcribe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttOptions {
    /// ISO 639-1 code, forced to `fr` in v1.
    pub language: String,
    /// What was said just before, when this speech continues it (a pause
    /// in the middle of a sentence): the engine then carries on instead
    /// of starting a new sentence.
    pub previous: Option<String>,
}

impl Default for SttOptions {
    fn default() -> Self {
        Self {
            language: "fr".into(),
            previous: None,
        }
    }
}

/// The microphones plugged in, for the settings window.
pub trait MicrophoneList: Send + Sync {
    /// Their names, as `AudioRecorder::use_microphone` takes them.
    fn names(&self) -> Result<Vec<String>, AudioError>;
}

pub trait SpeechToText: Send + Sync {
    fn transcribe(&self, clip: &AudioClip, options: &SttOptions) -> Result<Transcript, SttError>;
}

pub trait VoiceDetector: Send {
    /// More sound of the recording under way; the segments of speech it
    /// ended (a pause), without the silences.
    fn feed(&mut self, sound: &AudioClip) -> Vec<AudioClip>;
    /// The end of the recording: the segment under way, if any. The next
    /// feed starts a new recording.
    fn finish(&mut self) -> Vec<AudioClip>;

    /// A whole clip at once.
    fn segments(&mut self, clip: &AudioClip) -> Vec<AudioClip> {
        let mut segments = self.feed(clip);
        segments.extend(self.finish());
        segments
    }
}

pub trait KeyboardOutput: Send {
    /// Carries out keyboard actions: `Type`, `Key`, `Combo` and `Backspace`
    /// (the others never reach it).
    fn execute(&mut self, actions: &[Action]) -> Result<(), OutputError>;
}

pub trait SpeechSynthesizer: Send {
    fn speak(&mut self, text: &str) -> Result<(), TtsError>;
    fn stop(&mut self);
}

pub trait SelectionReader: Send {
    /// The text selected in the active app (copy, then read the clipboard).
    fn selected_text(&mut self) -> Result<Option<String>, OutputError>;
}

/// What a hotkey is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    Dictate,
    ReadSelection,
    /// Text mode ↔ spreadsheet mode.
    SwitchMode,
}

/// A hotkey and what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeyBinding {
    pub action: HotkeyAction,
    pub hotkey: Hotkey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState {
    Pressed,
    Released,
}

/// A hotkey went down or up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeyEvent {
    pub action: HotkeyAction,
    pub state: KeyState,
}

/// Lives on the thread of the window's event loop, which global hotkeys
/// need (the main thread on macOS): not `Send`.
pub trait HotkeySource {
    /// Registers `binding`, replacing the hotkey of the same action.
    fn register(&mut self, binding: &HotkeyBinding) -> Result<(), HotkeyError>;
    /// Removes the hotkey of `action`, if any.
    fn unregister(&mut self, action: HotkeyAction);
    fn events(&self) -> crossbeam_channel::Receiver<HotkeyEvent>;
}

pub trait ModelStore: Send + Sync {
    /// The model on disk, downloaded and checked first if needed.
    fn ensure(&self, model: ModelId, progress: &dyn Fn(f32)) -> Result<PathBuf, ModelError>;
}

pub trait SettingsRepository: Send + Sync {
    fn load(&self) -> Result<Settings, SettingsError>;
    fn save(&self, settings: &Settings) -> Result<(), SettingsError>;
}

/// A short sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// Listening starts.
    Start,
    /// Listening ends.
    Stop,
    /// A press was ignored: a dictation is under way.
    Busy,
}

pub trait SoundCue: Send {
    fn play(&mut self, cue: Cue);
}

/// A release newer than the running app, read from a manifest whose
/// signature checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Its CHANGELOG section.
    pub notes: String,
}

/// When an installed update takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The executable was replaced: at the next launch.
    NextLaunch,
    /// The installer runs when the app quits (Windows .msi).
    OnQuit,
}

/// The release site: what is out, its download (checked) and its install.
pub trait Updates: Send {
    /// The newer release for this platform, if any.
    fn latest(&mut self) -> Result<Option<Release>, UpdateError>;
    /// Downloads `release` and checks its SHA-256; kept for [`Self::install`].
    fn download(&mut self, release: &Release) -> Result<(), UpdateError>;
    /// Installs what was downloaded.
    fn install(&mut self) -> Result<Applied, UpdateError>;
}
