//! The last dictations, newest first, for the main window: what each one
//! typed, in which mode, and how long ago. Kept in memory only: they are
//! gone when the app quits.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::action::{Action, Key};
use domain::mode::DictationMode;

/// How many dictations are kept.
pub const KEPT: usize = 20;

/// One dictation: what it typed, as it stands after any « efface ça ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dictation {
    text: String,
    pub mode: DictationMode,
    pub at: Instant,
}

impl Dictation {
    /// The text, without the space that joined it to the one before.
    pub fn text(&self) -> &str {
        self.text.trim()
    }
}

/// The last dictations. The newest one is open while it is dictated, and
/// stays open for what is typed after the release (with the preview, or a
/// held modifier, the text comes once the session is over).
#[derive(Debug, Default)]
pub struct Recent {
    /// Newest first; the first may be empty while it starts.
    dictations: VecDeque<Dictation>,
}

impl Recent {
    pub fn new() -> Self {
        Self::default()
    }

    /// A dictation starts, in `mode`.
    pub fn started(&mut self, mode: DictationMode, now: Instant) {
        // The one before typed nothing: not worth a line.
        if self.dictations.front().is_some_and(|d| d.text.is_empty()) {
            self.dictations.pop_front();
        }
        self.dictations.push_front(Dictation {
            text: String::new(),
            mode,
            at: now,
        });
        self.dictations.truncate(KEPT);
    }

    /// What went through the keyboard: typed text adds to the newest
    /// dictation; « efface ça » erases from it, then from the ones before.
    pub fn typed(&mut self, actions: &[Action]) {
        for action in actions {
            if let Action::Backspace(count) = action {
                self.erase(*count);
            } else if let (Some(text), Some(newest)) = (shown(action), self.dictations.front_mut())
            {
                newest.text.push_str(text);
            }
        }
    }

    /// Erases `count` characters, from the newest dictation backwards; a
    /// past dictation erased whole leaves the list.
    fn erase(&mut self, mut count: usize) {
        let mut index = 0;
        while count > 0 && index < self.dictations.len() {
            let text = &mut self.dictations[index].text;
            while count > 0 && text.pop().is_some() {
                count -= 1;
            }
            if text.is_empty() && index > 0 {
                self.dictations.remove(index);
            } else {
                index += 1;
            }
        }
    }

    /// The dictations that typed something, newest first.
    pub fn dictations(&self) -> impl Iterator<Item = &Dictation> {
        self.dictations.iter().filter(|d| !d.text().is_empty())
    }
}

/// How long ago, as the main window says it.
pub fn ago(elapsed: Duration) -> String {
    let minutes = elapsed.as_secs() / 60;
    match minutes {
        0 => "à l'instant".into(),
        1..=59 => format!("il y a {minutes} min"),
        _ => format!("il y a {} h", minutes / 60),
    }
}

/// What an action shows on screen: the text typed, or an arrow for the
/// spreadsheet's keys; `None` for the rest.
pub(crate) fn shown(action: &Action) -> Option<&str> {
    match action {
        Action::Type(text) => Some(text),
        Action::Key(Key::Enter) => Some(" ↵ "),
        Action::Key(Key::Tab) => Some(" → "),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn texts(recent: &Recent) -> Vec<&str> {
        recent.dictations().map(Dictation::text).collect()
    }

    fn dictate(recent: &mut Recent, text: &str, now: Instant) {
        recent.started(DictationMode::Text, now);
        recent.typed(&[Action::Type(text.into())]);
    }

    #[test]
    fn a_dictation_becomes_an_entry() {
        let now = Instant::now();
        let mut recent = Recent::new();
        recent.started(DictationMode::Spreadsheet, now);
        recent.typed(&[Action::Type("12,5".into()), Action::Key(Key::Tab)]);
        recent.typed(&[Action::Type("8".into())]);
        let first = recent.dictations().next();
        assert_eq!(first.map(Dictation::text), Some("12,5 → 8"));
        assert_eq!(first.map(|d| d.mode), Some(DictationMode::Spreadsheet));
        assert_eq!(first.map(|d| d.at), Some(now));
    }

    #[test]
    fn the_newest_comes_first() {
        let now = Instant::now();
        let mut recent = Recent::new();
        dictate(&mut recent, "Bonjour.", now);
        dictate(&mut recent, "Au revoir.", now);
        assert_eq!(texts(&recent), vec!["Au revoir.", "Bonjour."]);
    }

    #[test]
    fn a_dictation_that_typed_nothing_is_not_listed() {
        let now = Instant::now();
        let mut recent = Recent::new();
        dictate(&mut recent, "Bonjour.", now);
        recent.started(DictationMode::Text, now);
        recent.started(DictationMode::Text, now);
        assert_eq!(texts(&recent), vec!["Bonjour."]);
    }

    #[test]
    fn sentences_join_their_dictation() {
        let now = Instant::now();
        let mut recent = Recent::new();
        dictate(&mut recent, "Bonjour.", now);
        recent.typed(&[Action::Type(" Comment allez-vous ?".into())]);
        assert_eq!(texts(&recent), vec!["Bonjour. Comment allez-vous ?"]);
    }

    #[test]
    fn efface_ca_erases_within_the_dictation() {
        let now = Instant::now();
        let mut recent = Recent::new();
        dictate(&mut recent, "Bonjour. Au revoir.", now);
        recent.typed(&[Action::Backspace(11)]);
        assert_eq!(texts(&recent), vec!["Bonjour."]);
    }

    #[test]
    fn efface_ca_alone_erases_the_dictation_before() {
        let now = Instant::now();
        let mut recent = Recent::new();
        dictate(&mut recent, "Bonjour.", now);
        dictate(&mut recent, "Merci.", now);
        recent.started(DictationMode::Text, now);
        recent.typed(&[Action::Backspace(6)]);
        assert_eq!(texts(&recent), vec!["Bonjour."]);
    }

    #[test]
    fn only_the_last_dictations_are_kept() {
        let now = Instant::now();
        let mut recent = Recent::new();
        for n in 0..KEPT + 5 {
            dictate(&mut recent, &n.to_string(), now);
        }
        assert_eq!(recent.dictations().count(), KEPT);
        assert_eq!(texts(&recent).first(), Some(&"24"));
    }

    #[rstest]
    #[case(0, "à l'instant")]
    #[case(59, "à l'instant")]
    #[case(60, "il y a 1 min")]
    #[case(59 * 60, "il y a 59 min")]
    #[case(3600, "il y a 1 h")]
    #[case(5 * 3600 + 1800, "il y a 5 h")]
    fn how_long_ago(#[case] seconds: u64, #[case] expected: &str) {
        assert_eq!(ago(Duration::from_secs(seconds)), expected);
    }
}
