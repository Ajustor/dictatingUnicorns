//! The errors of each port. Adapters convert their crate's errors into
//! these: whisper, cpal or enigo errors never go further.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AudioError {
    #[error("aucun micro n'est disponible")]
    NoMicrophone,
    #[error("le micro n'a pas pu démarrer : {0}")]
    Device(String),
    #[error("l'enregistrement n'a pas été démarré")]
    NotRecording,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SttError {
    #[error("le modèle de transcription n'est pas chargé")]
    ModelNotLoaded,
    #[error("la transcription a échoué : {0}")]
    Engine(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OutputError {
    #[error("la frappe a été refusée par le système : {0}")]
    Denied(String),
    #[error("le presse-papiers est indisponible : {0}")]
    Clipboard(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TtsError {
    #[error("aucune voix n'est disponible")]
    NoVoice,
    #[error("la lecture à voix haute a échoué : {0}")]
    Engine(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HotkeyError {
    #[error("ce raccourci est déjà pris par une autre application")]
    AlreadyTaken,
    #[error("le raccourci n'a pas pu être enregistré : {0}")]
    System(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    #[error("le téléchargement du modèle a échoué : {0}")]
    Download(String),
    #[error("le modèle téléchargé est corrompu")]
    Checksum,
    #[error("le modèle n'a pas pu être enregistré : {0}")]
    Storage(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    #[error("les réglages n'ont pas pu être lus : {0}")]
    Read(String),
    #[error("les réglages n'ont pas pu être enregistrés : {0}")]
    Write(String),
}

/// What can stop a dictation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DictationError {
    #[error(transparent)]
    Audio(#[from] AudioError),
    #[error(transparent)]
    Stt(#[from] SttError),
    #[error(transparent)]
    Output(#[from] OutputError),
    #[error(transparent)]
    Tts(#[from] TtsError),
}

/// Why new settings were not applied.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateSettingsError {
    #[error(transparent)]
    Invalid(#[from] domain::settings::InvalidSettings),
    #[error(transparent)]
    Hotkey(#[from] HotkeyError),
    #[error(transparent)]
    Settings(#[from] SettingsError),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateError {
    #[error("le site des mises à jour est injoignable : {0}")]
    Network(String),
    /// Signature or checksum wrong: nothing from it is used.
    #[error("mise à jour refusée : {0}")]
    Refused(String),
    #[error("la mise à jour n'a pas pu s'installer : {0}")]
    Install(String),
}
