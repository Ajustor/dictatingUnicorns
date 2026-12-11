//! The settings window's state and rules, without egui: what the cards
//! offer and what changed.

use domain::settings::{Hotkey, HotkeyKey, HotkeyModifiers, ModelId, Settings};

use crate::status::hotkey_label;

/// A microphone the user can pick: its label and the name saved for it
/// (`None`: the system's default one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicChoice {
    pub label: String,
    pub name: Option<String>,
}

/// The default microphone first, then those plugged in; the one saved, if
/// unplugged, stays offered (marked so) rather than silently replaced.
pub fn microphone_choices(saved: Option<&str>, plugged: &[String]) -> Vec<MicChoice> {
    let mut choices = vec![MicChoice {
        label: "Micro par défaut du système".into(),
        name: None,
    }];
    choices.extend(plugged.iter().map(|name| MicChoice {
        label: name.clone(),
        name: Some(name.clone()),
    }));
    if let Some(saved) = saved {
        if !plugged.iter().any(|name| name == saved) {
            choices.push(MicChoice {
                label: format!("{saved} (débranché)"),
                name: Some(saved.to_string()),
            });
        }
    }
    choices
}

/// The text sizes offered, in percent.
pub const TEXT_SCALES: [u16; 4] = [100, 125, 150, 175];

/// The models, from the fastest to the most accurate: what the card says.
pub const MODELS: [(ModelId, &str, &str); 3] = [
    (ModelId::Base, "Rapide", "base, 150 Mo"),
    (ModelId::Small, "Équilibré", "small, 490 Mo"),
    (ModelId::LargeV3TurboQ5, "Précis", "large-v3-turbo, 570 Mo"),
];

/// A hotkey the settings window edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeySlot {
    Dictate,
    SwitchMode,
    ReadSelection,
}

impl HotkeySlot {
    /// What the key is for, after « sert déjà ».
    fn purpose(self) -> &'static str {
        match self {
            HotkeySlot::Dictate => "à dicter",
            HotkeySlot::SwitchMode => "à changer de mode",
            HotkeySlot::ReadSelection => "à lire la sélection",
        }
    }
}

/// The settings window while open.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsForm {
    /// What the user is editing.
    pub draft: Settings,
    /// What is saved.
    pub saved: Settings,
    pub microphones: Vec<MicChoice>,
    /// Said under the buttons: saved, or why not.
    pub message: Option<String>,
    /// The hotkey waiting for the user to press one.
    pub capturing: Option<HotkeySlot>,
    /// Why the key pressed was refused.
    pub hotkey_error: Option<String>,
}

impl SettingsForm {
    pub fn new(saved: Settings, plugged: &[String]) -> Self {
        Self {
            microphones: microphone_choices(saved.microphone.as_deref(), plugged),
            draft: saved.clone(),
            saved,
            message: None,
            capturing: None,
            hotkey_error: None,
        }
    }

    /// Waits for the user to press the new key of `slot`.
    pub fn capture(&mut self, slot: HotkeySlot) {
        self.capturing = Some(slot);
        self.hotkey_error = None;
    }

    pub fn cancel_capture(&mut self) {
        self.capturing = None;
        self.hotkey_error = None;
    }

    /// A key pressed while capturing: the new hotkey, unless it types text
    /// or another action has it (then the capture goes on).
    pub fn pressed(&mut self, key: HotkeyKey, modifiers: HotkeyModifiers) {
        let Some(slot) = self.capturing else {
            return;
        };
        let hotkey = match Hotkey::new(key, modifiers) {
            Ok(hotkey) => hotkey,
            Err(error) => {
                self.hotkey_error = Some(error.to_string());
                return;
            }
        };
        let taken = [
            HotkeySlot::Dictate,
            HotkeySlot::SwitchMode,
            HotkeySlot::ReadSelection,
        ]
        .into_iter()
        .find(|other| *other != slot && self.hotkey(*other) == Some(hotkey));
        if let Some(other) = taken {
            self.hotkey_error = Some(format!(
                "{} sert déjà {}",
                hotkey_label(&hotkey, cfg!(target_os = "macos")),
                other.purpose()
            ));
            return;
        }
        match slot {
            HotkeySlot::Dictate => self.draft.dictation_hotkey = hotkey,
            HotkeySlot::SwitchMode => self.draft.switch_mode_hotkey = Some(hotkey),
            HotkeySlot::ReadSelection => self.draft.read_selection_hotkey = Some(hotkey),
        }
        self.cancel_capture();
    }

    /// Turns `slot` off; dictation always keeps a key.
    pub fn clear(&mut self, slot: HotkeySlot) {
        match slot {
            HotkeySlot::Dictate => {}
            HotkeySlot::SwitchMode => self.draft.switch_mode_hotkey = None,
            HotkeySlot::ReadSelection => self.draft.read_selection_hotkey = None,
        }
    }

    /// The key of `slot` in the draft.
    pub fn hotkey(&self, slot: HotkeySlot) -> Option<Hotkey> {
        match slot {
            HotkeySlot::Dictate => Some(self.draft.dictation_hotkey),
            HotkeySlot::SwitchMode => self.draft.switch_mode_hotkey,
            HotkeySlot::ReadSelection => self.draft.read_selection_hotkey,
        }
    }

    /// Something to save.
    pub fn is_changed(&self) -> bool {
        self.draft != self.saved
    }

    /// Saved: the draft becomes the reference.
    pub fn saved_as(&mut self, settings: Settings) {
        self.draft = settings.clone();
        self.saved = settings;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::mode::TriggerMode;

    fn plugged() -> Vec<String> {
        vec!["Micro intégré".into(), "Casque USB".into()]
    }

    fn choice(label: &str, name: Option<&str>) -> MicChoice {
        MicChoice {
            label: label.into(),
            name: name.map(str::to_string),
        }
    }

    #[test]
    fn the_default_microphone_comes_first() {
        assert_eq!(
            microphone_choices(None, &plugged()),
            vec![
                choice("Micro par défaut du système", None),
                choice("Micro intégré", Some("Micro intégré")),
                choice("Casque USB", Some("Casque USB")),
            ]
        );
    }

    #[test]
    fn an_unplugged_microphone_stays_offered() {
        let choices = microphone_choices(Some("Casque Bluetooth"), &plugged());
        assert_eq!(choices.len(), 4);
        assert_eq!(
            choices[3],
            choice("Casque Bluetooth (débranché)", Some("Casque Bluetooth"))
        );
    }

    #[test]
    fn a_plugged_saved_microphone_is_not_listed_twice() {
        assert_eq!(microphone_choices(Some("Casque USB"), &plugged()).len(), 3);
    }

    #[test]
    fn the_form_knows_when_something_changed() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        assert!(!form.is_changed());
        form.draft.trigger = TriggerMode::Toggle;
        assert!(form.is_changed());
        let draft = form.draft.clone();
        form.saved_as(draft);
        assert!(!form.is_changed());
    }

    fn hotkey(key: HotkeyKey, primary: bool, alt: bool, shift: bool) -> Hotkey {
        Hotkey::new(
            key,
            HotkeyModifiers {
                primary,
                alt,
                shift,
            },
        )
        .expect("valid hotkey")
    }

    fn ctrl_shift() -> HotkeyModifiers {
        HotkeyModifiers {
            primary: true,
            alt: false,
            shift: true,
        }
    }

    #[test]
    fn a_pressed_shortcut_becomes_the_dictation_key() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.capture(HotkeySlot::Dictate);
        assert_eq!(form.capturing, Some(HotkeySlot::Dictate));
        form.pressed(HotkeyKey::Letter('d'), ctrl_shift());
        assert_eq!(
            form.draft.dictation_hotkey,
            hotkey(HotkeyKey::Letter('d'), true, false, true)
        );
        assert_eq!(form.capturing, None);
        assert_eq!(form.hotkey_error, None);
    }

    #[test]
    fn each_slot_gets_its_own_key() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.capture(HotkeySlot::SwitchMode);
        form.pressed(HotkeyKey::Function(7), HotkeyModifiers::NONE);
        form.capture(HotkeySlot::ReadSelection);
        form.pressed(HotkeyKey::Function(6), HotkeyModifiers::NONE);
        assert_eq!(
            form.draft.switch_mode_hotkey,
            Some(hotkey(HotkeyKey::Function(7), false, false, false))
        );
        assert_eq!(
            form.draft.read_selection_hotkey,
            Some(hotkey(HotkeyKey::Function(6), false, false, false))
        );
        assert_eq!(form.draft.dictation_hotkey, Hotkey::default());
    }

    #[test]
    fn a_key_that_types_text_is_refused_and_the_capture_goes_on() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.capture(HotkeySlot::Dictate);
        form.pressed(HotkeyKey::Letter('d'), HotkeyModifiers::NONE);
        assert_eq!(form.draft.dictation_hotkey, Hotkey::default());
        assert_eq!(form.capturing, Some(HotkeySlot::Dictate));
        assert!(form
            .hotkey_error
            .as_deref()
            .is_some_and(|e| e.contains("tape du texte")));
    }

    #[test]
    fn a_key_used_by_another_action_is_refused() {
        // F8 switches the mode by default.
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.capture(HotkeySlot::Dictate);
        form.pressed(HotkeyKey::Function(8), HotkeyModifiers::NONE);
        assert_eq!(form.draft.dictation_hotkey, Hotkey::default());
        assert_eq!(form.capturing, Some(HotkeySlot::Dictate));
        assert_eq!(
            form.hotkey_error.as_deref(),
            Some("F8 sert déjà à changer de mode")
        );
    }

    #[test]
    fn pressing_the_same_key_again_keeps_it() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.capture(HotkeySlot::Dictate);
        form.pressed(HotkeyKey::Function(9), HotkeyModifiers::NONE);
        assert_eq!(form.capturing, None);
        assert!(!form.is_changed());
    }

    #[test]
    fn a_capture_can_be_cancelled() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.capture(HotkeySlot::Dictate);
        form.pressed(HotkeyKey::Letter('d'), HotkeyModifiers::NONE);
        form.cancel_capture();
        assert_eq!(form.capturing, None);
        assert_eq!(form.hotkey_error, None);
        assert!(!form.is_changed());
    }

    #[test]
    fn a_key_pressed_without_a_capture_changes_nothing() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.pressed(HotkeyKey::Function(2), HotkeyModifiers::NONE);
        assert!(!form.is_changed());
    }

    #[test]
    fn only_the_optional_keys_can_be_turned_off() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.clear(HotkeySlot::ReadSelection);
        form.clear(HotkeySlot::SwitchMode);
        form.clear(HotkeySlot::Dictate);
        assert_eq!(form.draft.read_selection_hotkey, None);
        assert_eq!(form.draft.switch_mode_hotkey, None);
        assert_eq!(form.draft.dictation_hotkey, Hotkey::default());
    }

    #[test]
    fn a_turned_off_key_is_free_for_another_action() {
        let mut form = SettingsForm::new(Settings::default(), &plugged());
        form.clear(HotkeySlot::SwitchMode);
        form.capture(HotkeySlot::Dictate);
        form.pressed(HotkeyKey::Function(8), HotkeyModifiers::NONE);
        assert_eq!(
            form.draft.dictation_hotkey,
            hotkey(HotkeyKey::Function(8), false, false, false)
        );
    }

    #[test]
    fn the_text_sizes_are_the_allowed_ones() {
        assert!(TEXT_SCALES
            .iter()
            .all(|s| domain::settings::TEXT_SCALES.contains(s)));
    }
}
