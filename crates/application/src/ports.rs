//! Every dependency on the outside world, as a trait. The infrastructure
//! implements each one per technology; tests use the fakes.

use std::path::PathBuf;

use domain::action::Action;
use domain::settings::{Hotkey, ModelId, Settings};
use domain::transcript::Transcript;

use crate::audio::AudioClip;
use crate::errors::{
    AudioError, HotkeyError, ModelError, OutputError, SettingsError, SttError, TtsError,
};

pub trait AudioRecorder: Send {
    fn start(&mut self) -> Result<(), AudioError>;
    /// Stops and returns the sound, mono 16 kHz f32.
    fn stop(&mut self) -> Result<AudioClip, AudioError>;
    /// The current level, 0 to 1, for the meter.
    fn level(&self) -> f32;
}

/// How to transcribe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttOptions {
    /// ISO 639-1 code, forced to `fr` in v1.
    pub language: String,
}

impl Default for SttOptions {
    fn default() -> Self {
        Self {
            language: "fr".into(),
        }
    }
}

pub trait SpeechToText: Send + Sync {
    fn transcribe(&self, clip: &AudioClip, options: &SttOptions) -> Result<Transcript, SttError>;
}

pub trait VoiceDetector: Send {
    /// Splits a clip into segments of speech, without the silences.
    fn segments(&mut self, clip: &AudioClip) -> Vec<AudioClip>;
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
