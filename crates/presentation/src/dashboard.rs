//! What the main window's dashboard says, apart from the drawing: the
//! state's title, the microphone's line, the shortcuts.

use domain::session::SessionState;

use crate::status::{ModelStatus, Status};

/// Which palette color a title takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Nothing special: ready.
    Plain,
    Cyan,
    Accent,
    Error,
}

/// The big word under the microphone: what the app is doing.
pub fn state_title(status: &Status) -> (&'static str, Tone) {
    // A dictation under way first: recording starts even before the model.
    match status.session {
        SessionState::Listening => return ("Écoute…", Tone::Cyan),
        SessionState::Transcribing => return ("Transcription…", Tone::Accent),
        SessionState::Previewing => return ("Aperçu", Tone::Accent),
        SessionState::Idle => {}
    }
    match status.model {
        ModelStatus::Ready => ("Prêt", Tone::Plain),
        ModelStatus::Downloading(_) | ModelStatus::Loading => ("Préparation…", Tone::Accent),
        ModelStatus::Failed(_) => ("Indisponible", Tone::Error),
    }
}

/// What the microphone's level says: shown while listening only, as the
/// microphone is open then.
pub fn microphone_line(session: SessionState, level: f32) -> &'static str {
    if session != SessionState::Listening {
        "Le niveau s'affiche pendant la dictée"
    } else if level < QUIET {
        "Je n'entends rien : parlez plus près du micro"
    } else {
        "Votre voix est bien captée"
    }
}

/// The shortcuts card: what each key does, as the user reads it.
pub fn shortcuts(status: &Status, read_key: Option<&str>) -> Vec<(&'static str, String)> {
    let mut keys = vec![("Dicter", status.hotkey.clone())];
    if let Some(key) = &status.switch_hotkey {
        keys.push(("Changer de mode", key.clone()));
    }
    if let Some(key) = read_key {
        keys.push(("Lire la sélection", key.to_string()));
    }
    keys
}

/// Below this level, the microphone hears nothing worth a word.
pub const QUIET: f32 = 0.01;

#[cfg(test)]
mod tests {
    use super::*;
    use domain::mode::{DictationMode, TriggerMode};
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
    #[case(ModelStatus::Ready, SessionState::Idle, "Prêt", Tone::Plain)]
    #[case(ModelStatus::Ready, SessionState::Listening, "Écoute…", Tone::Cyan)]
    #[case(ModelStatus::Loading, SessionState::Listening, "Écoute…", Tone::Cyan)]
    #[case(
        ModelStatus::Ready,
        SessionState::Transcribing,
        "Transcription…",
        Tone::Accent
    )]
    #[case(ModelStatus::Ready, SessionState::Previewing, "Aperçu", Tone::Accent)]
    #[case(ModelStatus::Loading, SessionState::Idle, "Préparation…", Tone::Accent)]
    #[case(
        ModelStatus::Downloading(0.5),
        SessionState::Idle,
        "Préparation…",
        Tone::Accent
    )]
    #[case(
        ModelStatus::Failed("disque plein".into()),
        SessionState::Idle,
        "Indisponible",
        Tone::Error
    )]
    fn the_title_says_what_the_app_does(
        #[case] model: ModelStatus,
        #[case] session: SessionState,
        #[case] title: &str,
        #[case] tone: Tone,
    ) {
        assert_eq!(state_title(&status(model, session)), (title, tone));
    }

    #[rstest]
    #[case(SessionState::Idle, 0.5, "Le niveau s'affiche pendant la dictée")]
    #[case(
        SessionState::Listening,
        0.0,
        "Je n'entends rien : parlez plus près du micro"
    )]
    #[case(SessionState::Listening, 0.2, "Votre voix est bien captée")]
    #[case(
        SessionState::Transcribing,
        0.2,
        "Le niveau s'affiche pendant la dictée"
    )]
    fn the_microphone_line_follows_the_level(
        #[case] session: SessionState,
        #[case] level: f32,
        #[case] expected: &str,
    ) {
        assert_eq!(microphone_line(session, level), expected);
    }

    #[test]
    fn every_key_set_is_listed() {
        let ready = status(ModelStatus::Ready, SessionState::Idle);
        assert_eq!(
            shortcuts(&ready, Some("F10")),
            vec![
                ("Dicter", "F9".to_string()),
                ("Changer de mode", "F8".to_string()),
                ("Lire la sélection", "F10".to_string()),
            ]
        );
    }

    #[test]
    fn a_key_left_unset_is_not_listed() {
        let mut ready = status(ModelStatus::Ready, SessionState::Idle);
        ready.switch_hotkey = None;
        assert_eq!(shortcuts(&ready, None), vec![("Dicter", "F9".to_string())]);
    }
}
