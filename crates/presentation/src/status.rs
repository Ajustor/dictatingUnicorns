//! What the main window says: where the model is, what the dictation is
//! doing, and the last thing that went wrong.

use crate::update_news::UpdateNews;
use domain::mode::{DictationMode, TriggerMode};
use domain::session::SessionState;
use domain::settings::{Hotkey, HotkeyKey};

/// Where the transcription model is.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelStatus {
    /// Downloading, from 0.0 to 1.0.
    Downloading(f32),
    Loading,
    Ready,
    Failed(String),
}

/// The main window's view model.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub model: ModelStatus,
    pub session: SessionState,
    /// The dictation hotkey, as the user reads it (« F9 »).
    pub hotkey: String,
    pub trigger: TriggerMode,
    pub mode: DictationMode,
    /// The hotkey that switches the mode, as the user reads it.
    pub switch_hotkey: Option<String>,
    /// The last thing worth telling: nothing heard, a failure.
    pub notice: Option<String>,
    /// A new version, installed or out.
    pub update: Option<UpdateNews>,
}

/// A hotkey as written on the keyboard: « Ctrl+Maj+D », « F9 ».
pub fn hotkey_label(hotkey: &Hotkey, macos: bool) -> String {
    let m = hotkey.modifiers();
    let mut parts: Vec<String> = Vec::new();
    if m.primary {
        parts.push(if macos { "Cmd" } else { "Ctrl" }.into());
    }
    if m.alt {
        parts.push(if macos { "Option" } else { "Alt" }.into());
    }
    if m.shift {
        parts.push("Maj".into());
    }
    parts.push(key_label(hotkey.key()));
    parts.join("+")
}

fn key_label(key: HotkeyKey) -> String {
    match key {
        HotkeyKey::Function(n) => format!("F{n}"),
        HotkeyKey::Numpad(n) => format!("Pavé num. {n}"),
        HotkeyKey::Digit(n) => n.to_string(),
        HotkeyKey::Letter(c) => c.to_ascii_uppercase().to_string(),
        HotkeyKey::Pause => "Pause".into(),
        HotkeyKey::Insert => "Inser".into(),
        HotkeyKey::ScrollLock => "Arrêt défil".into(),
        HotkeyKey::Home => "Début".into(),
        HotkeyKey::End => "Fin".into(),
        HotkeyKey::PageUp => "Page préc.".into(),
        HotkeyKey::PageDown => "Page suiv.".into(),
        HotkeyKey::NumpadEnter => "Entrée (pavé num.)".into(),
        HotkeyKey::NumpadAdd => "+ (pavé num.)".into(),
        HotkeyKey::NumpadSubtract => "- (pavé num.)".into(),
        HotkeyKey::NumpadMultiply => "* (pavé num.)".into(),
        HotkeyKey::NumpadDivide => "/ (pavé num.)".into(),
        HotkeyKey::NumpadDecimal => ". (pavé num.)".into(),
        HotkeyKey::Space => "Espace".into(),
    }
}

/// The mode, as shown under the headline.
pub fn mode_label(mode: DictationMode) -> &'static str {
    match mode {
        DictationMode::Text => "Mode texte",
        DictationMode::Spreadsheet => "Mode tableur",
    }
}

/// The mode, and how to switch it: « Mode texte · F8 pour changer ».
pub fn mode_line(status: &Status) -> String {
    let mode = mode_label(status.mode);
    match &status.switch_hotkey {
        Some(key) => format!("{mode} · {key} pour changer"),
        None => mode.to_string(),
    }
}

/// The button that switches the mode: its text and the mode it picks.
pub fn switch_button(mode: DictationMode) -> (&'static str, DictationMode) {
    match mode {
        DictationMode::Text => ("Passer en mode tableur", DictationMode::Spreadsheet),
        DictationMode::Spreadsheet => ("Passer en mode texte", DictationMode::Text),
    }
}

/// The icon and the sentence that sum up `status`.
pub fn headline(status: &Status) -> (&'static str, String) {
    use egui_phosphor::regular as icon;
    // A dictation under way first: recording starts even before the model.
    match status.session {
        SessionState::Listening => {
            let text = match status.trigger {
                TriggerMode::Hold => "À l'écoute…".to_string(),
                TriggerMode::Toggle => {
                    format!("À l'écoute… Appuyez sur {} pour terminer.", status.hotkey)
                }
            };
            return (icon::WAVEFORM, text);
        }
        SessionState::Transcribing => return (icon::HOURGLASS, "Transcription…".into()),
        SessionState::Previewing => return (icon::CHAT_TEXT, "Relisez l'aperçu.".into()),
        SessionState::Idle => {}
    }
    match &status.model {
        ModelStatus::Downloading(progress) => (
            icon::DOWNLOAD_SIMPLE,
            format!(
                "Téléchargement du modèle de transcription : {}\u{a0}%",
                (progress.clamp(0.0, 1.0) * 100.0).floor()
            ),
        ),
        ModelStatus::Loading => (
            icon::HOURGLASS,
            "Chargement du modèle de transcription…".into(),
        ),
        ModelStatus::Failed(why) => (
            icon::WARNING,
            format!("Le modèle n'a pas pu être préparé : {why}"),
        ),
        ModelStatus::Ready => {
            let how = match status.trigger {
                TriggerMode::Hold => format!("Maintenez {} et parlez", status.hotkey),
                TriggerMode::Toggle => format!(
                    "Appuyez sur {} et parlez, puis appuyez de nouveau",
                    status.hotkey
                ),
            };
            (
                icon::MICROPHONE,
                format!("{how} : le texte s'écrit là où est le curseur."),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::settings::HotkeyModifiers;
    use egui_phosphor::regular as icon;
    use rstest::rstest;

    fn status(model: ModelStatus, session: SessionState) -> Status {
        Status {
            model,
            session,
            hotkey: "F9".into(),
            trigger: TriggerMode::Hold,
            mode: DictationMode::Text,
            switch_hotkey: Some("F8".into()),
            notice: None,
            update: None,
        }
    }

    #[rstest]
    #[case(HotkeyKey::Function(9), HotkeyModifiers::NONE, false, "F9")]
    #[case(HotkeyKey::Pause, HotkeyModifiers::NONE, false, "Pause")]
    #[case(HotkeyKey::Numpad(0), HotkeyModifiers::NONE, false, "Pavé num. 0")]
    #[case(
        HotkeyKey::Letter('d'),
        HotkeyModifiers { primary: true, alt: false, shift: true },
        false,
        "Ctrl+Maj+D"
    )]
    #[case(
        HotkeyKey::Letter('d'),
        HotkeyModifiers { primary: true, alt: true, shift: false },
        true,
        "Cmd+Option+D"
    )]
    #[case(
        HotkeyKey::Digit(1),
        HotkeyModifiers { primary: false, alt: true, shift: false },
        false,
        "Alt+1"
    )]
    fn hotkeys_read_as_on_the_keyboard(
        #[case] key: HotkeyKey,
        #[case] modifiers: HotkeyModifiers,
        #[case] macos: bool,
        #[case] expected: &str,
    ) {
        let hotkey = Hotkey::new(key, modifiers).expect("valid hotkey");
        assert_eq!(hotkey_label(&hotkey, macos), expected);
    }

    #[test]
    fn the_download_shows_its_percentage() {
        let (glyph, text) = headline(&status(ModelStatus::Downloading(0.423), SessionState::Idle));
        assert_eq!(glyph, icon::DOWNLOAD_SIMPLE);
        assert_eq!(
            text,
            "Téléchargement du modèle de transcription : 42\u{a0}%"
        );
    }

    #[test]
    fn a_ready_idle_dictation_tells_which_key_to_hold() {
        let (glyph, text) = headline(&status(ModelStatus::Ready, SessionState::Idle));
        assert_eq!(glyph, icon::MICROPHONE);
        assert_eq!(
            text,
            "Maintenez F9 et parlez : le texte s'écrit là où est le curseur."
        );
    }

    #[rstest]
    #[case(SessionState::Listening, icon::WAVEFORM, "À l'écoute…")]
    #[case(SessionState::Transcribing, icon::HOURGLASS, "Transcription…")]
    #[case(SessionState::Previewing, icon::CHAT_TEXT, "Relisez l'aperçu.")]
    fn the_dictation_shows_what_it_does(
        #[case] session: SessionState,
        #[case] glyph: &str,
        #[case] text: &str,
    ) {
        assert_eq!(
            headline(&status(ModelStatus::Ready, session)),
            (glyph, text.to_string())
        );
    }

    #[test]
    fn a_toggle_dictation_tells_to_press_twice() {
        let mut toggle = status(ModelStatus::Ready, SessionState::Idle);
        toggle.trigger = TriggerMode::Toggle;
        let (_, text) = headline(&toggle);
        assert_eq!(
            text,
            "Appuyez sur F9 et parlez, puis appuyez de nouveau : le texte s'écrit là où est le curseur."
        );
    }

    #[test]
    fn a_toggle_listening_tells_how_to_stop() {
        let mut toggle = status(ModelStatus::Ready, SessionState::Listening);
        toggle.trigger = TriggerMode::Toggle;
        assert_eq!(
            headline(&toggle),
            (
                icon::WAVEFORM,
                "À l'écoute… Appuyez sur F9 pour terminer.".to_string()
            )
        );
    }

    #[rstest]
    #[case(DictationMode::Text, "Mode texte")]
    #[case(DictationMode::Spreadsheet, "Mode tableur")]
    fn modes_have_a_name(#[case] mode: DictationMode, #[case] label: &str) {
        assert_eq!(mode_label(mode), label);
    }

    #[test]
    fn the_switch_button_names_the_other_mode() {
        assert_eq!(
            switch_button(DictationMode::Text),
            ("Passer en mode tableur", DictationMode::Spreadsheet)
        );
        assert_eq!(
            switch_button(DictationMode::Spreadsheet),
            ("Passer en mode texte", DictationMode::Text)
        );
    }

    #[test]
    fn the_mode_line_tells_which_key_switches() {
        let mut ready = status(ModelStatus::Ready, SessionState::Idle);
        assert_eq!(mode_line(&ready), "Mode texte · F8 pour changer");
        ready.mode = DictationMode::Spreadsheet;
        ready.switch_hotkey = None;
        assert_eq!(mode_line(&ready), "Mode tableur");
    }

    #[test]
    fn the_model_loading_comes_first() {
        let (glyph, text) = headline(&status(ModelStatus::Loading, SessionState::Idle));
        assert_eq!(glyph, icon::HOURGLASS);
        assert_eq!(text, "Chargement du modèle de transcription…");
    }

    #[test]
    fn a_model_failure_says_why() {
        let (glyph, text) = headline(&status(
            ModelStatus::Failed("pas de réseau".into()),
            SessionState::Idle,
        ));
        assert_eq!(glyph, icon::WARNING);
        assert_eq!(text, "Le modèle n'a pas pu être préparé : pas de réseau");
    }

    #[test]
    fn recording_shows_even_while_the_model_loads() {
        // The recording starts at once; only the transcription waits.
        let (glyph, _) = headline(&status(ModelStatus::Loading, SessionState::Listening));
        assert_eq!(glyph, icon::WAVEFORM);
    }
}
