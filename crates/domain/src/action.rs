//! What dictatingUnicorns does on the keyboard (or aloud), decided by the
//! domain and carried out by an adapter.

use crate::mode::DictationMode;

/// A key, named by the domain. The keyboard adapter translates it into the
/// OS's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Tab,
    Enter,
    Up,
    Down,
    Left,
    Right,
    Backspace,
    Z,
}

/// A modifier, named by its role rather than by a physical key: the domain
/// knows neither Ctrl nor Cmd (rule 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    /// Ctrl on Windows and Linux, Cmd on macOS (undo, copy, paste).
    Primary,
    Shift,
    Alt,
    /// The word-wise modifier: Ctrl on Windows and Linux, Option on macOS
    /// (erase the previous word).
    Word,
}

/// The spreadsheet dictated into: each one reaches a cell by its own keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SpreadsheetApp {
    /// F5 (« Atteindre »): Ctrl+G is bold in a French Excel.
    #[default]
    Excel,
    /// Ctrl+Maj+F5, to the Name Box (LibreOffice Calc).
    Calc,
    /// Ctrl+G (« Accéder à la plage »), Cmd+G under macOS.
    GoogleSheets,
}

/// One thing to carry out, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Type this text as is. Never empty.
    Type(String),
    Key(Key),
    Combo(Modifier, Key),
    /// Erase this many characters, typed earlier by dictatingUnicorns.
    Backspace(usize),
    /// Read this text aloud.
    Speak(String),
    /// Switch to this dictation mode (announced by the application).
    SetMode(DictationMode),
    /// Select this cell (« B12 ») with the keys of this spreadsheet.
    GoToCell(SpreadsheetApp, String),
}
