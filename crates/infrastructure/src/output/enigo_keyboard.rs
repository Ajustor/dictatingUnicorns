//! Simulated typing with enigo: text with `text()`, keys with `key()`.

use application::errors::OutputError;
use application::ports::KeyboardOutput;
use domain::action::{Action, Key, Modifier};
use enigo::{Direction, Enigo, Keyboard, Settings};

/// The operating systems whose keys differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    MacOs,
    Linux,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }
}

/// One thing to send to enigo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stroke {
    Text(String),
    Click(enigo::Key),
    /// Hold the first key, click the second, release the first.
    Chord(enigo::Key, enigo::Key),
}

/// The strokes of a domain action under `os`.
pub fn strokes(action: &Action, os: Os) -> Vec<Stroke> {
    match action {
        Action::Type(text) => vec![Stroke::Text(text.clone())],
        Action::Key(key) => vec![Stroke::Click(key_of(*key))],
        Action::Combo(modifier, key) => {
            vec![Stroke::Chord(modifier_of(*modifier, os), key_of(*key))]
        }
        Action::Backspace(count) => vec![Stroke::Click(enigo::Key::Backspace); *count],
        // Not keyboard actions: the application handles them.
        Action::Speak(_) | Action::SetMode(_) => Vec::new(),
    }
}

fn key_of(key: Key) -> enigo::Key {
    match key {
        Key::Tab => enigo::Key::Tab,
        Key::Enter => enigo::Key::Return,
        Key::Up => enigo::Key::UpArrow,
        Key::Down => enigo::Key::DownArrow,
        Key::Left => enigo::Key::LeftArrow,
        Key::Right => enigo::Key::RightArrow,
        Key::Backspace => enigo::Key::Backspace,
        Key::Z => enigo::Key::Unicode('z'),
    }
}

/// Rule 7: the domain says « primary », the OS decides Ctrl or Cmd.
fn modifier_of(modifier: Modifier, os: Os) -> enigo::Key {
    match (modifier, os) {
        (Modifier::Primary, Os::MacOs) => enigo::Key::Meta,
        (Modifier::Word | Modifier::Alt, Os::MacOs) => enigo::Key::Option,
        (Modifier::Primary | Modifier::Word, _) => enigo::Key::Control,
        (Modifier::Alt, _) => enigo::Key::Alt,
        (Modifier::Shift, _) => enigo::Key::Shift,
    }
}

/// Types with enigo into whatever has the focus.
pub struct EnigoKeyboard {
    enigo: Enigo,
    os: Os,
}

impl EnigoKeyboard {
    pub fn new() -> Result<Self, OutputError> {
        let enigo =
            Enigo::new(&Settings::default()).map_err(|e| OutputError::Denied(e.to_string()))?;
        Ok(Self {
            enigo,
            os: Os::current(),
        })
    }

    fn send(&mut self, stroke: &Stroke) -> Result<(), enigo::InputError> {
        match stroke {
            Stroke::Text(text) => self.enigo.text(text),
            Stroke::Click(key) => self.enigo.key(*key, Direction::Click),
            Stroke::Chord(held, key) => {
                self.enigo.key(*held, Direction::Press)?;
                let clicked = self.enigo.key(*key, Direction::Click);
                // Always release the modifier, even if the click failed.
                self.enigo.key(*held, Direction::Release)?;
                clicked
            }
        }
    }
}

impl KeyboardOutput for EnigoKeyboard {
    fn execute(&mut self, actions: &[Action]) -> Result<(), OutputError> {
        for action in actions {
            for stroke in strokes(action, self.os) {
                self.send(&stroke)
                    .map_err(|e| OutputError::Denied(e.to_string()))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enigo::Key as K;
    use rstest::rstest;

    #[rstest]
    #[case(Action::Key(Key::Tab), vec![Stroke::Click(K::Tab)])]
    #[case(Action::Key(Key::Enter), vec![Stroke::Click(K::Return)])]
    #[case(Action::Key(Key::Up), vec![Stroke::Click(K::UpArrow)])]
    #[case(Action::Key(Key::Down), vec![Stroke::Click(K::DownArrow)])]
    #[case(Action::Key(Key::Left), vec![Stroke::Click(K::LeftArrow)])]
    #[case(Action::Key(Key::Right), vec![Stroke::Click(K::RightArrow)])]
    #[case(Action::Combo(Modifier::Shift, Key::Tab), vec![Stroke::Chord(K::Shift, K::Tab)])]
    #[case(Action::Type("12,5".into()), vec![Stroke::Text("12,5".into())])]
    #[case(Action::Backspace(3), vec![Stroke::Click(K::Backspace); 3])]
    #[case(Action::Backspace(0), vec![])]
    #[case(Action::Speak("non".into()), vec![])]
    #[case(Action::SetMode(domain::mode::DictationMode::Text), vec![])]
    fn actions_become_strokes(#[case] action: Action, #[case] expected: Vec<Stroke>) {
        for os in [Os::Windows, Os::MacOs, Os::Linux] {
            assert_eq!(strokes(&action, os), expected, "{os:?}");
        }
    }

    #[rstest]
    #[case(Os::Windows, K::Control)]
    #[case(Os::Linux, K::Control)]
    #[case(Os::MacOs, K::Meta)]
    fn undo_uses_ctrl_or_cmd(#[case] os: Os, #[case] held: K) {
        assert_eq!(
            strokes(&Action::Combo(Modifier::Primary, Key::Z), os),
            vec![Stroke::Chord(held, K::Unicode('z'))]
        );
    }

    #[rstest]
    #[case(Os::Windows, K::Control)]
    #[case(Os::Linux, K::Control)]
    #[case(Os::MacOs, K::Option)]
    fn erasing_a_word_uses_ctrl_or_option(#[case] os: Os, #[case] held: K) {
        assert_eq!(
            strokes(&Action::Combo(Modifier::Word, Key::Backspace), os),
            vec![Stroke::Chord(held, K::Backspace)]
        );
    }

    #[test]
    fn a_line_break_in_a_cell_uses_alt() {
        assert_eq!(
            strokes(&Action::Combo(Modifier::Alt, Key::Enter), Os::Windows),
            vec![Stroke::Chord(K::Alt, K::Return)]
        );
        assert_eq!(
            strokes(&Action::Combo(Modifier::Alt, Key::Enter), Os::MacOs),
            vec![Stroke::Chord(K::Option, K::Return)]
        );
    }
}
