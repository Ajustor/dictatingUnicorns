//! The settings, validated by the domain.

use crate::update::UpdatePolicy;
use thiserror::Error;

use crate::action::SpreadsheetApp;
use crate::command::CellLineBreak;
use crate::mode::{DictationMode, TriggerMode};

/// A key that can start a dictation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyKey {
    /// F1 to F24.
    Function(u8),
    Pause,
    Insert,
    ScrollLock,
    Home,
    End,
    PageUp,
    PageDown,
    /// A digit of the numeric keypad, 0 to 9.
    Numpad(u8),
    NumpadEnter,
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    /// A to Z.
    Letter(char),
    /// 0 to 9 of the main keyboard.
    Digit(u8),
    Space,
}

/// The modifiers held with the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HotkeyModifiers {
    /// Ctrl, or Cmd under macOS.
    pub primary: bool,
    pub alt: bool,
    pub shift: bool,
}

impl HotkeyModifiers {
    pub const NONE: Self = Self {
        primary: false,
        alt: false,
        shift: false,
    };
}

/// Why a hotkey was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HotkeyError {
    #[error("cette touche tape du texte : ajoutez Ctrl ou Alt, ou choisissez une touche comme F9")]
    TypesText,
    #[error("cette touche n'existe pas")]
    NoSuchKey,
}

/// A validated hotkey: usable with one hand, and never a key that types
/// text on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    key: HotkeyKey,
    modifiers: HotkeyModifiers,
}

impl Hotkey {
    pub fn new(key: HotkeyKey, modifiers: HotkeyModifiers) -> Result<Self, HotkeyError> {
        let exists = match key {
            HotkeyKey::Function(n) => (1..=24).contains(&n),
            HotkeyKey::Numpad(n) | HotkeyKey::Digit(n) => n <= 9,
            HotkeyKey::Letter(c) => c.is_ascii_alphabetic(),
            _ => true,
        };
        if !exists {
            return Err(HotkeyError::NoSuchKey);
        }
        let types_text = matches!(
            key,
            HotkeyKey::Letter(_) | HotkeyKey::Digit(_) | HotkeyKey::Space
        );
        if types_text && !modifiers.primary && !modifiers.alt {
            return Err(HotkeyError::TypesText);
        }
        Ok(Self { key, modifiers })
    }

    pub fn key(&self) -> HotkeyKey {
        self.key
    }

    pub fn modifiers(&self) -> HotkeyModifiers {
        self.modifiers
    }
}

impl Default for Hotkey {
    /// F9, alone.
    fn default() -> Self {
        Self {
            key: HotkeyKey::Function(9),
            modifiers: HotkeyModifiers::NONE,
        }
    }
}

/// The Whisper model used for transcription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ModelId {
    /// For older computers: faster, less accurate.
    Base,
    /// The default (about 470 MB).
    #[default]
    Small,
    /// More accurate, quantized q5.
    LargeV3TurboQ5,
}

/// The text size of the windows, in percent.
pub const TEXT_SCALES: std::ops::RangeInclusive<u16> = 100..=175;

/// Why settings were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InvalidSettings {
    #[error("la taille du texte doit aller de 100 à 175 %")]
    TextScale,
    #[error("« {0} » ne peut pas servir de séparateur décimal")]
    DecimalSeparator(char),
    #[error("deux actions ont le même raccourci")]
    SameHotkeys,
}

/// Everything the user can set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub trigger: TriggerMode,
    /// The microphone, by the name the system gives it; `None` is the
    /// system's default one.
    pub microphone: Option<String>,
    /// Starts and stops a dictation.
    pub dictation_hotkey: Hotkey,
    /// Reads the selection of the active app aloud, if set.
    pub read_selection_hotkey: Option<Hotkey>,
    /// Switches between text and spreadsheet mode, if set.
    pub switch_mode_hotkey: Option<Hotkey>,
    pub default_mode: DictationMode,
    /// Show the transcript before typing it.
    pub preview: bool,
    pub decimal_separator: char,
    pub cell_line_break: CellLineBreak,
    /// How a cell is reached by voice (« cellule B12 »).
    pub spreadsheet: SpreadsheetApp,
    pub model: ModelId,
    /// A short sound at the start and end of listening.
    pub sound_feedback: bool,
    /// In percent, see [`TEXT_SCALES`].
    pub text_scale: u16,
    pub update_policy: UpdatePolicy,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            trigger: TriggerMode::Hold,
            microphone: None,
            dictation_hotkey: Hotkey::default(),
            read_selection_hotkey: Hotkey::new(HotkeyKey::Function(10), HotkeyModifiers::NONE).ok(),
            switch_mode_hotkey: Hotkey::new(HotkeyKey::Function(8), HotkeyModifiers::NONE).ok(),
            default_mode: DictationMode::Text,
            preview: false,
            decimal_separator: ',',
            cell_line_break: CellLineBreak::AltEnter,
            spreadsheet: SpreadsheetApp::Excel,
            model: ModelId::Small,
            sound_feedback: true,
            text_scale: 100,
            update_policy: UpdatePolicy::Automatic,
        }
    }
}

impl Settings {
    /// Checks the rules the types alone do not hold.
    pub fn validate(&self) -> Result<(), InvalidSettings> {
        if !TEXT_SCALES.contains(&self.text_scale) {
            return Err(InvalidSettings::TextScale);
        }
        if self.decimal_separator != ',' && self.decimal_separator != '.' {
            return Err(InvalidSettings::DecimalSeparator(self.decimal_separator));
        }
        let set: Vec<Hotkey> = [
            Some(self.dictation_hotkey),
            self.read_selection_hotkey,
            self.switch_mode_hotkey,
        ]
        .into_iter()
        .flatten()
        .collect();
        if set
            .iter()
            .enumerate()
            .any(|(i, a)| set[i + 1..].contains(a))
        {
            return Err(InvalidSettings::SameHotkeys);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use HotkeyKey::*;

    #[test]
    fn default_settings_are_valid() {
        let settings = Settings::default();
        assert_eq!(settings.validate(), Ok(()));
        assert_eq!(settings.model, ModelId::Small);
        assert_eq!(settings.decimal_separator, ',');
    }

    #[rstest]
    #[case(99, Err(InvalidSettings::TextScale))]
    #[case(100, Ok(()))]
    #[case(175, Ok(()))]
    #[case(176, Err(InvalidSettings::TextScale))]
    fn text_scale_goes_from_100_to_175(
        #[case] text_scale: u16,
        #[case] expected: Result<(), InvalidSettings>,
    ) {
        let settings = Settings {
            text_scale,
            ..Settings::default()
        };
        assert_eq!(settings.validate(), expected);
    }

    #[rstest]
    #[case(',', Ok(()))]
    #[case('.', Ok(()))]
    #[case(';', Err(InvalidSettings::DecimalSeparator(';')))]
    fn decimal_separator_is_a_comma_or_a_point(
        #[case] decimal_separator: char,
        #[case] expected: Result<(), InvalidSettings>,
    ) {
        let settings = Settings {
            decimal_separator,
            ..Settings::default()
        };
        assert_eq!(settings.validate(), expected);
    }

    fn f8() -> Hotkey {
        Hotkey::new(Function(8), HotkeyModifiers::NONE).expect("valid hotkey")
    }

    #[test]
    fn excel_is_the_spreadsheet_by_default() {
        assert_eq!(Settings::default().spreadsheet, SpreadsheetApp::Excel);
    }

    #[test]
    fn the_system_microphone_is_used_by_default() {
        assert_eq!(Settings::default().microphone, None);
    }

    #[test]
    fn f8_switches_the_mode_by_default() {
        assert_eq!(Settings::default().switch_mode_hotkey, Some(f8()));
    }

    #[test]
    fn f10_reads_the_selection_by_default() {
        assert_eq!(
            Settings::default().read_selection_hotkey,
            Hotkey::new(HotkeyKey::Function(10), HotkeyModifiers::NONE).ok()
        );
    }

    #[test]
    fn the_mode_hotkey_must_differ_from_the_others() {
        let on_dictation = Settings {
            switch_mode_hotkey: Some(Hotkey::default()),
            ..Settings::default()
        };
        assert_eq!(on_dictation.validate(), Err(InvalidSettings::SameHotkeys));
        let on_reading = Settings {
            read_selection_hotkey: Some(f8()),
            ..Settings::default()
        };
        assert_eq!(on_reading.validate(), Err(InvalidSettings::SameHotkeys));
        let none = Settings {
            switch_mode_hotkey: None,
            ..Settings::default()
        };
        assert_eq!(none.validate(), Ok(()));
    }

    #[test]
    fn the_two_hotkeys_must_differ() {
        let same = Settings {
            read_selection_hotkey: Some(Hotkey::default()),
            ..Settings::default()
        };
        assert_eq!(same.validate(), Err(InvalidSettings::SameHotkeys));
        let other = Settings {
            read_selection_hotkey: Some(
                Hotkey::new(Function(10), HotkeyModifiers::NONE).expect("valid hotkey"),
            ),
            ..Settings::default()
        };
        assert_eq!(other.validate(), Ok(()));
    }

    const CTRL: HotkeyModifiers = HotkeyModifiers {
        primary: true,
        alt: false,
        shift: false,
    };
    const ALT: HotkeyModifiers = HotkeyModifiers {
        primary: false,
        alt: true,
        shift: false,
    };
    const SHIFT: HotkeyModifiers = HotkeyModifiers {
        primary: false,
        alt: false,
        shift: true,
    };

    #[test]
    fn the_default_hotkey_is_f9_alone() {
        let hotkey = Hotkey::default();
        assert_eq!(hotkey.key(), Function(9));
        assert_eq!(hotkey.modifiers(), HotkeyModifiers::NONE);
    }

    #[rstest]
    #[case(Function(1))]
    #[case(Function(9))]
    #[case(Function(24))]
    #[case(Pause)]
    #[case(Insert)]
    #[case(ScrollLock)]
    #[case(Numpad(0))]
    #[case(NumpadEnter)]
    #[case(NumpadAdd)]
    fn one_hand_keys_work_alone(#[case] key: HotkeyKey) {
        assert!(Hotkey::new(key, HotkeyModifiers::NONE).is_ok());
    }

    #[rstest]
    #[case(Letter('A'), HotkeyModifiers::NONE)]
    #[case(Letter('z'), SHIFT)]
    #[case(Digit(5), HotkeyModifiers::NONE)]
    #[case(Digit(5), SHIFT)]
    #[case(Space, HotkeyModifiers::NONE)]
    fn keys_that_type_text_are_refused(#[case] key: HotkeyKey, #[case] modifiers: HotkeyModifiers) {
        assert_eq!(Hotkey::new(key, modifiers), Err(HotkeyError::TypesText));
    }

    #[rstest]
    #[case(Letter('D'), CTRL)]
    #[case(Digit(1), ALT)]
    #[case(Space, CTRL)]
    fn keys_that_type_text_work_with_ctrl_or_alt(
        #[case] key: HotkeyKey,
        #[case] modifiers: HotkeyModifiers,
    ) {
        assert_eq!(
            Hotkey::new(key, modifiers).map(|h| (h.key(), h.modifiers())),
            Ok((key, modifiers))
        );
    }

    #[rstest]
    #[case(Function(0))]
    #[case(Function(25))]
    #[case(Numpad(10))]
    #[case(Digit(10))]
    #[case(Letter('é'))]
    #[case(Letter('1'))]
    fn keys_that_do_not_exist_are_refused(#[case] key: HotkeyKey) {
        assert_eq!(Hotkey::new(key, CTRL), Err(HotkeyError::NoSuchKey));
    }
}
