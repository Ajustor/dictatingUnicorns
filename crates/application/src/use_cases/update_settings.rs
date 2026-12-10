//! The settings window: validate, register the hotkeys, then save.

use domain::settings::Settings;

use crate::errors::{HotkeyError, UpdateSettingsError};
use crate::ports::{HotkeyAction, HotkeyBinding, HotkeySource, SettingsRepository};

/// Settings saved; the mode and reading keys may still be refused (taken
/// by another app), which never blocks saving: only dictation's key must
/// be free, the mode being also switched by voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub mode_key: Result<(), HotkeyError>,
    pub read_key: Result<(), HotkeyError>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            mode_key: Ok(()),
            read_key: Ok(()),
        }
    }
}

pub struct UpdateSettings<'a> {
    pub repository: &'a dyn SettingsRepository,
    pub hotkeys: &'a mut dyn HotkeySource,
}

impl UpdateSettings<'_> {
    pub fn execute(&mut self, settings: &Settings) -> Result<Saved, UpdateSettingsError> {
        settings.validate()?;
        self.hotkeys.register(&HotkeyBinding {
            action: HotkeyAction::Dictate,
            hotkey: settings.dictation_hotkey,
        })?;
        let read_key = match settings.read_selection_hotkey {
            Some(hotkey) => self.hotkeys.register(&HotkeyBinding {
                action: HotkeyAction::ReadSelection,
                hotkey,
            }),
            None => {
                self.hotkeys.unregister(HotkeyAction::ReadSelection);
                Ok(())
            }
        };
        let mode_key = match settings.switch_mode_hotkey {
            Some(hotkey) => self.hotkeys.register(&HotkeyBinding {
                action: HotkeyAction::SwitchMode,
                hotkey,
            }),
            None => {
                self.hotkeys.unregister(HotkeyAction::SwitchMode);
                Ok(())
            }
        };
        self.repository.save(settings)?;
        Ok(Saved { mode_key, read_key })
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
        assert_eq!(result, Ok(Saved::default()));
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
        assert_eq!(result, Ok(Saved::default()));
        assert!(registered.all().contains(&HotkeyBinding {
            action: HotkeyAction::SwitchMode,
            hotkey: Hotkey::new(HotkeyKey::Function(8), HotkeyModifiers::NONE)
                .expect("valid hotkey"),
        }));
    }

    #[test]
    fn a_mode_key_taken_by_another_app_does_not_block_saving() {
        let repository = InMemorySettings::default();
        let (mut hotkeys, _) =
            ManualHotkeys::refusing(HotkeyAction::SwitchMode, HotkeyError::AlreadyTaken);
        let result = UpdateSettings {
            repository: &repository,
            hotkeys: &mut hotkeys,
        }
        .execute(&Settings::default());
        assert_eq!(
            result,
            Ok(Saved {
                mode_key: Err(HotkeyError::AlreadyTaken),
                ..Saved::default()
            })
        );
        assert_eq!(repository.saved(), Some(Settings::default()));
    }

    #[test]
    fn a_read_key_taken_by_another_app_does_not_block_saving() {
        let repository = InMemorySettings::default();
        let (mut hotkeys, _) =
            ManualHotkeys::refusing(HotkeyAction::ReadSelection, HotkeyError::AlreadyTaken);
        let settings = Settings {
            read_selection_hotkey: Hotkey::new(HotkeyKey::Function(10), HotkeyModifiers::NONE).ok(),
            ..Settings::default()
        };
        let result = UpdateSettings {
            repository: &repository,
            hotkeys: &mut hotkeys,
        }
        .execute(&settings);
        assert_eq!(
            result,
            Ok(Saved {
                read_key: Err(HotkeyError::AlreadyTaken),
                ..Saved::default()
            })
        );
        assert_eq!(repository.saved(), Some(settings));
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
