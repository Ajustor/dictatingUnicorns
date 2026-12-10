//! The settings window: validate, register the hotkeys, then save.

use domain::settings::Settings;

use crate::errors::UpdateSettingsError;
use crate::ports::{HotkeyAction, HotkeyBinding, HotkeySource, SettingsRepository};

pub struct UpdateSettings<'a> {
    pub repository: &'a dyn SettingsRepository,
    pub hotkeys: &'a mut dyn HotkeySource,
}

impl UpdateSettings<'_> {
    pub fn execute(&mut self, settings: &Settings) -> Result<(), UpdateSettingsError> {
        settings.validate()?;
        self.hotkeys.register(&HotkeyBinding {
            action: HotkeyAction::Dictate,
            hotkey: settings.dictation_hotkey,
        })?;
        match settings.read_selection_hotkey {
            Some(hotkey) => self.hotkeys.register(&HotkeyBinding {
                action: HotkeyAction::ReadSelection,
                hotkey,
            })?,
            None => self.hotkeys.unregister(HotkeyAction::ReadSelection),
        }
        match settings.switch_mode_hotkey {
            Some(hotkey) => self.hotkeys.register(&HotkeyBinding {
                action: HotkeyAction::SwitchMode,
                hotkey,
            })?,
            None => self.hotkeys.unregister(HotkeyAction::SwitchMode),
        }
        self.repository.save(settings)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::HotkeyError;
    use crate::fakes::{InMemorySettings, ManualHotkeys};
    use crate::ports::{HotkeyAction, HotkeyBinding};
    use domain::settings::{Hotkey, HotkeyKey, HotkeyModifiers, InvalidSettings};

    fn f10() -> Hotkey {
        Hotkey::new(HotkeyKey::Function(10), HotkeyModifiers::NONE).expect("valid hotkey")
    }

    #[test]
    fn valid_settings_register_the_hotkeys_then_are_saved() {
        let repository = InMemorySettings::default();
        let (mut hotkeys, registered) = ManualHotkeys::new();
        let settings = Settings {
            read_selection_hotkey: Some(f10()),
            switch_mode_hotkey: None,
            ..Settings::default()
        };
        let result = UpdateSettings {
            repository: &repository,
            hotkeys: &mut hotkeys,
        }
        .execute(&settings);
        assert_eq!(result, Ok(()));
        assert_eq!(
            registered.all(),
            vec![
                HotkeyBinding {
                    action: HotkeyAction::Dictate,
                    hotkey: Hotkey::default()
                },
                HotkeyBinding {
                    action: HotkeyAction::ReadSelection,
                    hotkey: f10()
                },
            ]
        );
        assert_eq!(repository.saved(), Some(settings));
    }

    #[test]
    fn the_mode_hotkey_is_registered_too() {
        let repository = InMemorySettings::default();
        let (mut hotkeys, registered) = ManualHotkeys::new();
        let result = UpdateSettings {
            repository: &repository,
            hotkeys: &mut hotkeys,
        }
        .execute(&Settings::default());
        assert_eq!(result, Ok(()));
        assert!(registered.all().contains(&HotkeyBinding {
            action: HotkeyAction::SwitchMode,
            hotkey: Hotkey::new(HotkeyKey::Function(8), HotkeyModifiers::NONE)
                .expect("valid hotkey"),
        }));
    }

    #[test]
    fn invalid_settings_are_neither_registered_nor_saved() {
        let repository = InMemorySettings::default();
        let (mut hotkeys, registered) = ManualHotkeys::new();
        let settings = Settings {
            text_scale: 300,
            ..Settings::default()
        };
        let result = UpdateSettings {
            repository: &repository,
            hotkeys: &mut hotkeys,
        }
        .execute(&settings);
        assert_eq!(
            result,
            Err(UpdateSettingsError::Invalid(InvalidSettings::TextScale))
        );
        assert_eq!(registered.all(), vec![]);
        assert_eq!(repository.saved(), None);
    }

    #[test]
    fn a_hotkey_taken_by_another_app_is_not_saved() {
        let repository = InMemorySettings::default();
        let mut hotkeys = ManualHotkeys::failing(HotkeyError::AlreadyTaken);
        let result = UpdateSettings {
            repository: &repository,
            hotkeys: &mut hotkeys,
        }
        .execute(&Settings::default());
        assert_eq!(
            result,
            Err(UpdateSettingsError::Hotkey(HotkeyError::AlreadyTaken))
        );
        assert_eq!(repository.saved(), None);
    }
}
