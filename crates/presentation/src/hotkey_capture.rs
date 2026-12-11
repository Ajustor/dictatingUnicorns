//! A hotkey pressed in the settings window, from egui's key events.

use domain::settings::{HotkeyKey, HotkeyModifiers};

/// What the user did while a hotkey was awaited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Échap: keep the key as it was.
    Cancel,
    Key(HotkeyKey, HotkeyModifiers),
}

/// The first key pressed among `events` that can be a hotkey, or Échap.
/// Modifiers alone, and keys no hotkey can use, are skipped.
pub fn read_press(events: &[egui::Event]) -> Option<Press> {
    events.iter().find_map(|event| match event {
        egui::Event::Key {
            key: egui::Key::Escape,
            pressed: true,
            ..
        } => Some(Press::Cancel),
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            modifiers,
            ..
        } => {
            // The key written on the keyboard (what Windows registers),
            // else the one at its place.
            let key = hotkey_key(*key).or_else(|| physical_key.and_then(hotkey_key))?;
            Some(Press::Key(
                key,
                HotkeyModifiers {
                    primary: modifiers.command,
                    alt: modifiers.alt,
                    shift: modifiers.shift,
                },
            ))
        }
        _ => None,
    })
}

/// The hotkey key of `key`, if a hotkey can use it.
fn hotkey_key(key: egui::Key) -> Option<HotkeyKey> {
    use egui::Key as K;
    const FUNCTIONS: [K; 24] = [
        K::F1,
        K::F2,
        K::F3,
        K::F4,
        K::F5,
        K::F6,
        K::F7,
        K::F8,
        K::F9,
        K::F10,
        K::F11,
        K::F12,
        K::F13,
        K::F14,
        K::F15,
        K::F16,
        K::F17,
        K::F18,
        K::F19,
        K::F20,
        K::F21,
        K::F22,
        K::F23,
        K::F24,
    ];
    const DIGITS: [K; 10] = [
        K::Num0,
        K::Num1,
        K::Num2,
        K::Num3,
        K::Num4,
        K::Num5,
        K::Num6,
        K::Num7,
        K::Num8,
        K::Num9,
    ];
    if let Some(n) = FUNCTIONS.iter().position(|k| *k == key) {
        return u8::try_from(n + 1).ok().map(HotkeyKey::Function);
    }
    if let Some(n) = DIGITS.iter().position(|k| *k == key) {
        return u8::try_from(n).ok().map(HotkeyKey::Digit);
    }
    let name = key.name();
    let mut letters = name.chars();
    if let (Some(c), None) = (letters.next(), letters.next()) {
        if c.is_ascii_alphabetic() {
            return Some(HotkeyKey::Letter(c.to_ascii_lowercase()));
        }
    }
    Some(match key {
        K::Space => HotkeyKey::Space,
        K::Insert => HotkeyKey::Insert,
        K::Home => HotkeyKey::Home,
        K::End => HotkeyKey::End,
        K::PageUp => HotkeyKey::PageUp,
        K::PageDown => HotkeyKey::PageDown,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers};
    use rstest::rstest;

    fn down(key: Key, physical: Option<Key>, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn ctrl_shift() -> Modifiers {
        Modifiers {
            ctrl: true,
            shift: true,
            command: true,
            ..Modifiers::NONE
        }
    }

    #[rstest]
    #[case(Key::F9, HotkeyKey::Function(9))]
    #[case(Key::F24, HotkeyKey::Function(24))]
    #[case(Key::D, HotkeyKey::Letter('d'))]
    #[case(Key::Num5, HotkeyKey::Digit(5))]
    #[case(Key::Space, HotkeyKey::Space)]
    #[case(Key::Insert, HotkeyKey::Insert)]
    #[case(Key::Home, HotkeyKey::Home)]
    #[case(Key::End, HotkeyKey::End)]
    #[case(Key::PageUp, HotkeyKey::PageUp)]
    #[case(Key::PageDown, HotkeyKey::PageDown)]
    fn keys_become_hotkey_keys(#[case] key: Key, #[case] expected: HotkeyKey) {
        assert_eq!(
            read_press(&[down(key, Some(key), Modifiers::NONE)]),
            Some(Press::Key(expected, HotkeyModifiers::NONE))
        );
    }

    #[test]
    fn ctrl_or_cmd_is_the_primary_modifier() {
        assert_eq!(
            read_press(&[down(Key::D, Some(Key::D), ctrl_shift())]),
            Some(Press::Key(
                HotkeyKey::Letter('d'),
                HotkeyModifiers {
                    primary: true,
                    alt: false,
                    shift: true,
                }
            ))
        );
    }

    #[test]
    fn a_letter_is_the_one_written_on_the_key() {
        // AZERTY: the key written A sits where QWERTY has Q.
        assert_eq!(
            read_press(&[down(Key::A, Some(Key::Q), Modifiers::NONE)]),
            Some(Press::Key(HotkeyKey::Letter('a'), HotkeyModifiers::NONE))
        );
    }

    #[test]
    fn a_digit_of_an_azerty_keyboard_is_read_from_its_place() {
        // Without Maj, the key of 1 types « & », which egui names no key:
        // it then gives the key at that place.
        let event = Event::Key {
            key: Key::Num1,
            physical_key: Some(Key::Num1),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(
            read_press(&[event]),
            Some(Press::Key(HotkeyKey::Digit(1), HotkeyModifiers::NONE))
        );
    }

    #[test]
    fn escape_cancels() {
        assert_eq!(
            read_press(&[down(Key::Escape, Some(Key::Escape), Modifiers::NONE)]),
            Some(Press::Cancel)
        );
    }

    #[test]
    fn released_and_unusable_keys_are_skipped() {
        let released = Event::Key {
            key: Key::F9,
            physical_key: Some(Key::F9),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let events = [
            released,
            down(Key::ArrowUp, Some(Key::ArrowUp), Modifiers::NONE),
            Event::Text("d".into()),
            down(Key::F2, Some(Key::F2), Modifiers::NONE),
        ];
        assert_eq!(
            read_press(&events),
            Some(Press::Key(HotkeyKey::Function(2), HotkeyModifiers::NONE))
        );
    }

    #[test]
    fn nothing_pressed_is_nothing() {
        assert_eq!(read_press(&[]), None);
    }
}
