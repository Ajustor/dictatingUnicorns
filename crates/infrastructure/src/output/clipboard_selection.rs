//! `SelectionReader`: copies the active app's selection (Ctrl/Cmd+C),
//! reads it from the clipboard, then puts the clipboard back as it was.

use std::thread;
use std::time::{Duration, Instant};

use application::errors::OutputError;
use application::ports::SelectionReader;
use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

/// How long the app gets to fill the clipboard.
const WAIT: Duration = Duration::from_millis(400);

/// A marker no app would copy: still there, nothing was selected.
const MARKER: &str = "\u{2063}dictatingUnicorns\u{2063}";

/// What the copy gave: `None` if the clipboard kept the marker (nothing
/// selected) or holds only blanks.
pub fn copied(text: Option<String>) -> Option<String> {
    text.filter(|t| t != MARKER && !t.trim().is_empty())
}

pub struct ClipboardSelection {
    /// Kept alive: on X11 the clipboard's content goes with its owner.
    clipboard: Clipboard,
    enigo: Enigo,
}

impl ClipboardSelection {
    pub fn new() -> Result<Self, OutputError> {
        Ok(Self {
            clipboard: Clipboard::new().map_err(|e| OutputError::Clipboard(e.to_string()))?,
            enigo: Enigo::new(&Settings::default())
                .map_err(|e| OutputError::Denied(e.to_string()))?,
        })
    }

    fn copy(&mut self) -> Result<(), OutputError> {
        let primary = if cfg!(target_os = "macos") {
            Key::Meta
        } else {
            Key::Control
        };
        let denied = |e: enigo::InputError| OutputError::Denied(e.to_string());
        self.enigo.key(primary, Direction::Press).map_err(denied)?;
        let clicked = self.enigo.key(Key::Unicode('c'), Direction::Click);
        self.enigo
            .key(primary, Direction::Release)
            .map_err(denied)?;
        clicked.map_err(denied)
    }
}

impl SelectionReader for ClipboardSelection {
    fn selected_text(&mut self) -> Result<Option<String>, OutputError> {
        let clip = |e: arboard::Error| OutputError::Clipboard(e.to_string());
        let before = self.clipboard.get_text().ok();
        self.clipboard.set_text(MARKER).map_err(clip)?;
        let copy = self.copy();
        let start = Instant::now();
        let mut text = None;
        while copy.is_ok() && start.elapsed() < WAIT {
            thread::sleep(Duration::from_millis(30));
            text = copied(self.clipboard.get_text().ok());
            if text.is_some() {
                break;
            }
        }
        // Put back what the user had, even if the copy failed.
        let restored = match before {
            Some(before) => self.clipboard.set_text(before),
            None => self.clipboard.clear(),
        };
        if let Err(e) = restored {
            log::warn!("presse-papiers non restauré : {e}");
        }
        copy?;
        log::info!(
            "sélection copiée : {}",
            text.as_ref().map_or("rien".into(), |t| format!(
                "{} caractères",
                t.chars().count()
            ))
        );
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(Some("Bonjour".into()), Some("Bonjour".into()))]
    #[case(Some(MARKER.into()), None)]
    #[case(Some("  \n".into()), None)]
    #[case(None, None)]
    fn only_a_real_copy_counts(#[case] text: Option<String>, #[case] expected: Option<String>) {
        assert_eq!(copied(text), expected);
    }
}
