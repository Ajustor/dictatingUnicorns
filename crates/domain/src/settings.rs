//! Settings the domain validates. The rest of the settings come with the
//! milestones that use them.

use thiserror::Error;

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

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use HotkeyKey::*;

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
