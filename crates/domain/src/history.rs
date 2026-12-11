//! What dictatingUnicorns typed during the session, so that « efface ça »
//! erases its own text and never beyond (rule 6).

use crate::action::Action;

/// The segments typed during the session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DictationHistory {
    erasable: Vec<String>,
    last_text: Option<String>,
}

impl DictationHistory {
    pub fn new() -> Self {
        Self::default()
    }

    /// The last segment that can still be erased with backspaces.
    pub fn last_erasable(&self) -> Option<&str> {
        self.erasable.last().map(String::as_str)
    }

    /// The last text typed, for « relis », even after the cursor moved.
    pub fn last_text(&self) -> Option<&str> {
        self.last_text.as_deref()
    }

    /// Record the actions that were actually carried out (after the
    /// preview, which may have edited them).
    pub fn apply(&mut self, actions: &[Action]) {
        for action in actions {
            match action {
                Action::Type(text) => {
                    self.erasable.push(text.clone());
                    self.last_text = Some(text.clone());
                }
                Action::Backspace(count) => {
                    let matches = self
                        .last_erasable()
                        .is_some_and(|last| last.chars().count() == *count);
                    if matches {
                        self.erasable.pop();
                    } else {
                        self.erasable.clear();
                    }
                    self.last_text = self.erasable.last().cloned();
                }
                // The cursor moved, or the target app changed the text: what
                // was typed before is no longer right behind the cursor.
                Action::Key(_) | Action::Combo(..) | Action::GoToCell(..) => {
                    self.erasable.clear();
                }
                Action::Speak(_) | Action::SetMode(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Key, Modifier, SpreadsheetApp};
    use crate::mode::DictationMode;
    use rstest::rstest;

    fn typed(texts: &[&str]) -> DictationHistory {
        let mut h = DictationHistory::new();
        for t in texts {
            h.apply(&[Action::Type((*t).to_string())]);
        }
        h
    }

    #[test]
    fn a_new_history_has_nothing_to_erase_or_read() {
        let h = DictationHistory::new();
        assert_eq!(h.last_erasable(), None);
        assert_eq!(h.last_text(), None);
    }

    #[test]
    fn typed_text_becomes_the_last_segment() {
        let h = typed(&["Bonjour", " ça va"]);
        assert_eq!(h.last_erasable(), Some(" ça va"));
        assert_eq!(h.last_text(), Some(" ça va"));
    }

    #[test]
    fn a_backspace_removes_the_last_segment_only() {
        let mut h = typed(&["Bonjour", " ça va"]);
        h.apply(&[Action::Backspace(6)]);
        assert_eq!(h.last_erasable(), Some("Bonjour"));
        h.apply(&[Action::Backspace(7)]);
        assert_eq!(h.last_erasable(), None);
    }

    #[test]
    fn a_backspace_of_another_length_forgets_everything() {
        // The text no longer matches what was typed: erasing again could go
        // beyond dictatingUnicorns' own text.
        let mut h = typed(&["Bonjour", " ça va"]);
        h.apply(&[Action::Backspace(3)]);
        assert_eq!(h.last_erasable(), None);
    }

    #[rstest]
    #[case::tab(Action::Key(Key::Tab))]
    #[case::enter(Action::Key(Key::Enter))]
    #[case::arrow(Action::Key(Key::Up))]
    #[case::undo(Action::Combo(Modifier::Primary, Key::Z))]
    #[case::erase_word(Action::Combo(Modifier::Word, Key::Backspace))]
    #[case::go_to(Action::GoToCell(SpreadsheetApp::Excel, "B12".into()))]
    fn moving_the_cursor_forgets_what_can_be_erased(#[case] action: Action) {
        let mut h = typed(&["12,5"]);
        h.apply(&[action]);
        assert_eq!(h.last_erasable(), None);
        assert_eq!(h.last_text(), Some("12,5"), "« relis » still reads it");
    }

    #[rstest]
    #[case::speak(Action::Speak("Bonjour".into()))]
    #[case::mode(Action::SetMode(DictationMode::Spreadsheet))]
    fn speaking_or_switching_mode_keeps_the_history(#[case] action: Action) {
        let mut h = typed(&["Bonjour"]);
        h.apply(&[action]);
        assert_eq!(h.last_erasable(), Some("Bonjour"));
    }

    #[test]
    fn a_line_break_then_text_keeps_only_the_new_text_erasable() {
        let mut h = DictationHistory::new();
        h.apply(&[
            Action::Type("Bonjour".into()),
            Action::Key(Key::Enter),
            Action::Type("Merci".into()),
        ]);
        assert_eq!(h.last_erasable(), Some("Merci"));
    }

    #[test]
    fn erased_text_is_no_longer_read_back() {
        let mut h = typed(&["Bonjour", " ça va"]);
        h.apply(&[Action::Backspace(6)]);
        assert_eq!(h.last_text(), Some("Bonjour"));
    }
}
