//! Global hotkeys with the global-hotkey crate, which gives the « pressed »
//! and « released » events push-to-talk needs.
//!
//! Create it on the thread of the window's event loop (the main thread):
//! global-hotkey needs it there on Windows and macOS.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use application::errors::HotkeyError;
use application::ports::{HotkeyAction, HotkeyBinding, HotkeyEvent, HotkeySource, KeyState};
use domain::settings::{Hotkey, HotkeyKey};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// The global-hotkey key for a domain hotkey; `primary` is Ctrl, or Cmd
/// under macOS.
pub fn to_hotkey(hotkey: &Hotkey, macos: bool) -> Option<HotKey> {
    let m = hotkey.modifiers();
    let mut modifiers = Modifiers::empty();
    if m.primary {
        modifiers |= if macos {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        };
    }
    if m.alt {
        modifiers |= Modifiers::ALT;
    }
    if m.shift {
        modifiers |= Modifiers::SHIFT;
    }
    let modifiers = (!modifiers.is_empty()).then_some(modifiers);
    Some(HotKey::new(modifiers, code(hotkey.key())?))
}

fn code(key: HotkeyKey) -> Option<Code> {
    const FUNCTIONS: [Code; 24] = [
        Code::F1,
        Code::F2,
        Code::F3,
        Code::F4,
        Code::F5,
        Code::F6,
        Code::F7,
        Code::F8,
        Code::F9,
        Code::F10,
        Code::F11,
        Code::F12,
        Code::F13,
        Code::F14,
        Code::F15,
        Code::F16,
        Code::F17,
        Code::F18,
        Code::F19,
        Code::F20,
        Code::F21,
        Code::F22,
        Code::F23,
        Code::F24,
    ];
    const NUMPAD: [Code; 10] = [
        Code::Numpad0,
        Code::Numpad1,
        Code::Numpad2,
        Code::Numpad3,
        Code::Numpad4,
        Code::Numpad5,
        Code::Numpad6,
        Code::Numpad7,
        Code::Numpad8,
        Code::Numpad9,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit0,
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
    ];
    const LETTERS: [Code; 26] = [
        Code::KeyA,
        Code::KeyB,
        Code::KeyC,
        Code::KeyD,
        Code::KeyE,
        Code::KeyF,
        Code::KeyG,
        Code::KeyH,
        Code::KeyI,
        Code::KeyJ,
        Code::KeyK,
        Code::KeyL,
        Code::KeyM,
        Code::KeyN,
        Code::KeyO,
        Code::KeyP,
        Code::KeyQ,
        Code::KeyR,
        Code::KeyS,
        Code::KeyT,
        Code::KeyU,
        Code::KeyV,
        Code::KeyW,
        Code::KeyX,
        Code::KeyY,
        Code::KeyZ,
    ];
    Some(match key {
        HotkeyKey::Function(n) => *FUNCTIONS.get(usize::from(n).checked_sub(1)?)?,
        HotkeyKey::Numpad(n) => *NUMPAD.get(usize::from(n))?,
        HotkeyKey::Digit(n) => *DIGITS.get(usize::from(n))?,
        HotkeyKey::Letter(c) => {
            let index = c.to_ascii_lowercase() as usize;
            *LETTERS.get(index.checked_sub('a' as usize)?)?
        }
        HotkeyKey::Pause => Code::Pause,
        HotkeyKey::Insert => Code::Insert,
        HotkeyKey::ScrollLock => Code::ScrollLock,
        HotkeyKey::Home => Code::Home,
        HotkeyKey::End => Code::End,
        HotkeyKey::PageUp => Code::PageUp,
        HotkeyKey::PageDown => Code::PageDown,
        HotkeyKey::NumpadEnter => Code::NumpadEnter,
        HotkeyKey::NumpadAdd => Code::NumpadAdd,
        HotkeyKey::NumpadSubtract => Code::NumpadSubtract,
        HotkeyKey::NumpadMultiply => Code::NumpadMultiply,
        HotkeyKey::NumpadDivide => Code::NumpadDivide,
        HotkeyKey::NumpadDecimal => Code::NumpadDecimal,
        HotkeyKey::Space => Code::Space,
    })
}

pub struct GlobalHotkeys {
    manager: GlobalHotKeyManager,
    /// What each registered hotkey's id is for, read by the event handler.
    actions: Arc<Mutex<HashMap<u32, HotkeyAction>>>,
    registered: HashMap<HotkeyAction, HotKey>,
    receiver: crossbeam_channel::Receiver<HotkeyEvent>,
}

impl GlobalHotkeys {
    pub fn new() -> Result<Self, HotkeyError> {
        let manager = GlobalHotKeyManager::new().map_err(|e| HotkeyError::System(e.to_string()))?;
        let (sender, receiver) = crossbeam_channel::unbounded();
        let actions: Arc<Mutex<HashMap<u32, HotkeyAction>>> = Arc::default();
        let known = Arc::clone(&actions);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let action = known
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&event.id())
                .copied();
            if let Some(action) = action {
                let state = match event.state() {
                    HotKeyState::Pressed => KeyState::Pressed,
                    HotKeyState::Released => KeyState::Released,
                };
                let _ = sender.send(HotkeyEvent { action, state });
            }
        }));
        Ok(Self {
            manager,
            actions,
            registered: HashMap::new(),
            receiver,
        })
    }
}

impl HotkeySource for GlobalHotkeys {
    fn register(&mut self, binding: &HotkeyBinding) -> Result<(), HotkeyError> {
        let hotkey = to_hotkey(&binding.hotkey, cfg!(target_os = "macos"))
            .ok_or_else(|| HotkeyError::System("touche non prise en charge".into()))?;
        if self.registered.get(&binding.action) == Some(&hotkey) {
            return Ok(());
        }
        // The new key first: refused, the action keeps its old one.
        self.manager.register(hotkey).map_err(|e| match e {
            global_hotkey::Error::AlreadyRegistered(_) => HotkeyError::AlreadyTaken,
            other => HotkeyError::System(other.to_string()),
        })?;
        self.unregister(binding.action);
        self.actions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(hotkey.id(), binding.action);
        self.registered.insert(binding.action, hotkey);
        Ok(())
    }

    fn unregister(&mut self, action: HotkeyAction) {
        if let Some(hotkey) = self.registered.remove(&action) {
            let _ = self.manager.unregister(hotkey);
            self.actions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&hotkey.id());
        }
    }

    fn events(&self) -> crossbeam_channel::Receiver<HotkeyEvent> {
        self.receiver.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::settings::HotkeyModifiers;
    use rstest::rstest;

    fn hotkey(key: HotkeyKey, modifiers: HotkeyModifiers) -> Hotkey {
        Hotkey::new(key, modifiers).expect("valid hotkey")
    }

    #[rstest]
    #[case(HotkeyKey::Function(9), Code::F9)]
    #[case(HotkeyKey::Function(24), Code::F24)]
    #[case(HotkeyKey::Pause, Code::Pause)]
    #[case(HotkeyKey::Insert, Code::Insert)]
    #[case(HotkeyKey::ScrollLock, Code::ScrollLock)]
    #[case(HotkeyKey::Numpad(0), Code::Numpad0)]
    #[case(HotkeyKey::Numpad(9), Code::Numpad9)]
    #[case(HotkeyKey::NumpadEnter, Code::NumpadEnter)]
    #[case(HotkeyKey::NumpadAdd, Code::NumpadAdd)]
    fn one_hand_keys_map_alone(#[case] key: HotkeyKey, #[case] code: Code) {
        let mapped = to_hotkey(&hotkey(key, HotkeyModifiers::NONE), false);
        assert_eq!(mapped, Some(HotKey::new(None, code)));
    }

    #[rstest]
    #[case(false, Modifiers::CONTROL)]
    #[case(true, Modifiers::META)]
    fn primary_is_ctrl_or_cmd(#[case] macos: bool, #[case] modifier: Modifiers) {
        let modifiers = HotkeyModifiers {
            primary: true,
            alt: false,
            shift: true,
        };
        let mapped = to_hotkey(&hotkey(HotkeyKey::Letter('d'), modifiers), macos);
        assert_eq!(
            mapped,
            Some(HotKey::new(Some(modifier | Modifiers::SHIFT), Code::KeyD))
        );
    }

    #[test]
    fn digits_and_alt_map() {
        let alt = HotkeyModifiers {
            primary: false,
            alt: true,
            shift: false,
        };
        assert_eq!(
            to_hotkey(&hotkey(HotkeyKey::Digit(1), alt), false),
            Some(HotKey::new(Some(Modifiers::ALT), Code::Digit1))
        );
    }
}
