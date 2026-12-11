//! `settings.toml` in the user's config folder, in Coding Unicorns' format:
//! snake_case keys, any missing key takes its default, so an older or
//! hand-edited file still loads.

use std::fs;
use std::path::PathBuf;

use application::errors::SettingsError;
use application::ports::SettingsRepository;
use domain::action::SpreadsheetApp;
use domain::command::CellLineBreak;
use domain::mode::{DictationMode, TriggerMode};
use domain::settings::{Hotkey, HotkeyKey, HotkeyModifiers, ModelId, Settings};
use domain::update::UpdatePolicy;
use serde::{Deserialize, Serialize};

/// A hotkey as written in the file: `{ key = "F9", primary = true }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct HotkeyFile {
    key: String,
    primary: bool,
    alt: bool,
    shift: bool,
}

impl Default for HotkeyFile {
    fn default() -> Self {
        Self::from(&Hotkey::default())
    }
}

impl From<&Hotkey> for HotkeyFile {
    fn from(hotkey: &Hotkey) -> Self {
        let m = hotkey.modifiers();
        Self {
            key: key_name(hotkey.key()),
            primary: m.primary,
            alt: m.alt,
            shift: m.shift,
        }
    }
}

impl HotkeyFile {
    /// No key at all: `key = ""`.
    fn none() -> Self {
        Self {
            key: String::new(),
            primary: false,
            alt: false,
            shift: false,
        }
    }

    fn to_hotkey(&self) -> Result<Hotkey, SettingsError> {
        let key = parse_key(&self.key)
            .ok_or_else(|| SettingsError::Read(format!("touche inconnue : {}", self.key)))?;
        let modifiers = HotkeyModifiers {
            primary: self.primary,
            alt: self.alt,
            shift: self.shift,
        };
        Hotkey::new(key, modifiers).map_err(|e| SettingsError::Read(e.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct SettingsFile {
    /// "hold" or "toggle".
    trigger: String,
    /// Its name as the system gives it; "" for the system's default one.
    microphone: String,
    dictation_hotkey: HotkeyFile,
    /// Always written, like the mode key: `key = ""` turns it off.
    read_selection_hotkey: HotkeyFile,
    /// Always written: `key = ""` turns it off (left out, it would come
    /// back as the default F8).
    switch_mode_hotkey: HotkeyFile,
    /// "text" or "spreadsheet".
    default_mode: String,
    preview: bool,
    decimal_separator: String,
    /// "alt-enter" or "primary-enter".
    cell_line_break: String,
    /// "excel", "calc" or "google-sheets".
    spreadsheet: String,
    /// "base", "small" or "large-v3-turbo-q5".
    model: String,
    sound_feedback: bool,
    text_scale: u16,
    /// "automatic", "notify" or "off".
    updates: String,
}

impl Default for SettingsFile {
    fn default() -> Self {
        Self::from(&Settings::default())
    }
}

impl From<&Settings> for SettingsFile {
    fn from(settings: &Settings) -> Self {
        Self {
            trigger: match settings.trigger {
                TriggerMode::Hold => "hold",
                TriggerMode::Toggle => "toggle",
            }
            .into(),
            microphone: settings.microphone.clone().unwrap_or_default(),
            dictation_hotkey: HotkeyFile::from(&settings.dictation_hotkey),
            read_selection_hotkey: settings
                .read_selection_hotkey
                .as_ref()
                .map(HotkeyFile::from)
                .unwrap_or_else(HotkeyFile::none),
            switch_mode_hotkey: settings
                .switch_mode_hotkey
                .as_ref()
                .map(HotkeyFile::from)
                .unwrap_or_else(HotkeyFile::none),
            default_mode: match settings.default_mode {
                DictationMode::Text => "text",
                DictationMode::Spreadsheet => "spreadsheet",
            }
            .into(),
            preview: settings.preview,
            decimal_separator: settings.decimal_separator.to_string(),
            cell_line_break: match settings.cell_line_break {
                CellLineBreak::AltEnter => "alt-enter",
                CellLineBreak::PrimaryEnter => "primary-enter",
            }
            .into(),
            spreadsheet: match settings.spreadsheet {
                SpreadsheetApp::Excel => "excel",
                SpreadsheetApp::Calc => "calc",
                SpreadsheetApp::GoogleSheets => "google-sheets",
            }
            .into(),
            model: match settings.model {
                ModelId::Base => "base",
                ModelId::Small => "small",
                ModelId::LargeV3TurboQ5 => "large-v3-turbo-q5",
            }
            .into(),
            sound_feedback: settings.sound_feedback,
            text_scale: settings.text_scale,
            updates: match settings.update_policy {
                UpdatePolicy::Automatic => "automatic",
                UpdatePolicy::NotifyOnly => "notify",
                UpdatePolicy::Off => "off",
            }
            .into(),
        }
    }
}

/// « `field` cannot be `value` ».
fn wrong(field: &str, value: &str) -> SettingsError {
    SettingsError::Read(format!("{field} : valeur inconnue « {value} »"))
}

impl SettingsFile {
    fn to_settings(&self) -> Result<Settings, SettingsError> {
        let mut separator = self.decimal_separator.chars();
        let decimal_separator = match (separator.next(), separator.next()) {
            (Some(c), None) => c,
            _ => return Err(wrong("decimal_separator", &self.decimal_separator)),
        };
        let settings = Settings {
            microphone: match self.microphone.as_str() {
                "" => None,
                name => Some(name.to_string()),
            },
            trigger: match self.trigger.as_str() {
                "hold" => TriggerMode::Hold,
                "toggle" => TriggerMode::Toggle,
                other => return Err(wrong("trigger", other)),
            },
            dictation_hotkey: self.dictation_hotkey.to_hotkey()?,
            read_selection_hotkey: match self.read_selection_hotkey.key.as_str() {
                "" => None,
                _ => Some(self.read_selection_hotkey.to_hotkey()?),
            },
            switch_mode_hotkey: match self.switch_mode_hotkey.key.as_str() {
                "" => None,
                _ => Some(self.switch_mode_hotkey.to_hotkey()?),
            },
            default_mode: match self.default_mode.as_str() {
                "text" => DictationMode::Text,
                "spreadsheet" => DictationMode::Spreadsheet,
                other => return Err(wrong("default_mode", other)),
            },
            preview: self.preview,
            decimal_separator,
            cell_line_break: match self.cell_line_break.as_str() {
                "alt-enter" => CellLineBreak::AltEnter,
                "primary-enter" => CellLineBreak::PrimaryEnter,
                other => return Err(wrong("cell_line_break", other)),
            },
            spreadsheet: match self.spreadsheet.as_str() {
                "excel" => SpreadsheetApp::Excel,
                "calc" => SpreadsheetApp::Calc,
                "google-sheets" => SpreadsheetApp::GoogleSheets,
                other => return Err(wrong("spreadsheet", other)),
            },
            model: match self.model.as_str() {
                "base" => ModelId::Base,
                "small" => ModelId::Small,
                "large-v3-turbo-q5" => ModelId::LargeV3TurboQ5,
                other => return Err(wrong("model", other)),
            },
            sound_feedback: self.sound_feedback,
            text_scale: self.text_scale,
            update_policy: match self.updates.as_str() {
                "automatic" => UpdatePolicy::Automatic,
                "notify" => UpdatePolicy::NotifyOnly,
                "off" => UpdatePolicy::Off,
                other => return Err(wrong("updates", other)),
            },
        };
        settings
            .validate()
            .map_err(|e| SettingsError::Read(e.to_string()))?;
        Ok(settings)
    }
}

/// The keys with a fixed name.
const NAMED: &[(&str, HotkeyKey)] = &[
    ("Pause", HotkeyKey::Pause),
    ("Insert", HotkeyKey::Insert),
    ("ScrollLock", HotkeyKey::ScrollLock),
    ("Home", HotkeyKey::Home),
    ("End", HotkeyKey::End),
    ("PageUp", HotkeyKey::PageUp),
    ("PageDown", HotkeyKey::PageDown),
    ("NumpadEnter", HotkeyKey::NumpadEnter),
    ("NumpadAdd", HotkeyKey::NumpadAdd),
    ("NumpadSubtract", HotkeyKey::NumpadSubtract),
    ("NumpadMultiply", HotkeyKey::NumpadMultiply),
    ("NumpadDivide", HotkeyKey::NumpadDivide),
    ("NumpadDecimal", HotkeyKey::NumpadDecimal),
    ("Space", HotkeyKey::Space),
];

/// A key's name in the file: « F9 », « Numpad3 », « D », « 1 », « Pause ».
fn key_name(key: HotkeyKey) -> String {
    match key {
        HotkeyKey::Function(n) => format!("F{n}"),
        HotkeyKey::Numpad(n) => format!("Numpad{n}"),
        HotkeyKey::Digit(n) => n.to_string(),
        HotkeyKey::Letter(c) => c.to_ascii_uppercase().to_string(),
        other => NAMED
            .iter()
            .find(|(_, k)| *k == other)
            .map_or_else(String::new, |(name, _)| (*name).to_string()),
    }
}

fn parse_key(name: &str) -> Option<HotkeyKey> {
    if let Some((_, key)) = NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        return Some(*key);
    }
    let number = |digits: &str| digits.parse::<u8>().ok();
    if let Some(digits) = name.strip_prefix("Numpad") {
        return number(digits).filter(|n| *n <= 9).map(HotkeyKey::Numpad);
    }
    if let Some(digits) = name.strip_prefix('F') {
        if !digits.is_empty() {
            return number(digits)
                .filter(|n| (1..=24).contains(n))
                .map(HotkeyKey::Function);
        }
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_digit() => number(name).map(HotkeyKey::Digit),
        (Some(c), None) if c.is_ascii_alphabetic() => {
            Some(HotkeyKey::Letter(c.to_ascii_lowercase()))
        }
        _ => None,
    }
}

pub struct TomlSettings {
    path: PathBuf,
}

impl TomlSettings {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Whether the file is there yet.
    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    /// `…/dictatingUnicorns/settings.toml` in the user's config folder.
    pub fn in_config_dir() -> Option<Self> {
        Some(Self::new(
            dirs_next::config_dir()?
                .join("dictatingUnicorns")
                .join("settings.toml"),
        ))
    }
}

impl SettingsRepository for TomlSettings {
    fn load(&self) -> Result<Settings, SettingsError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(SettingsError::Read(e.to_string())),
        };
        let file: SettingsFile =
            toml::from_str(&text).map_err(|e| SettingsError::Read(e.to_string()))?;
        file.to_settings()
    }

    fn save(&self, settings: &Settings) -> Result<(), SettingsError> {
        let write = |e: String| SettingsError::Write(e);
        let text = toml::to_string_pretty(&SettingsFile::from(settings))
            .map_err(|e| write(e.to_string()))?;
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(|e| write(e.to_string()))?;
        }
        fs::write(&self.path, text).map_err(|e| write(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn store(dir: &tempfile::TempDir) -> TomlSettings {
        TomlSettings::new(dir.path().join("dictatingUnicorns").join("settings.toml"))
    }

    fn load_text(text: &str) -> Result<Settings, SettingsError> {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = store(&dir);
        fs::create_dir_all(dir.path().join("dictatingUnicorns")).expect("folder");
        fs::write(&store.path, text).expect("file");
        store.load()
    }

    #[test]
    fn no_file_gives_the_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(store(&dir).load(), Ok(Settings::default()));
    }

    #[test]
    fn a_saved_file_loads_back_the_same() {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = Settings {
            trigger: TriggerMode::Toggle,
            microphone: Some("Casque USB (Realtek)".into()),
            dictation_hotkey: Hotkey::new(
                HotkeyKey::Letter('d'),
                HotkeyModifiers {
                    primary: true,
                    alt: false,
                    shift: true,
                },
            )
            .expect("valid"),
            read_selection_hotkey: Some(
                Hotkey::new(HotkeyKey::Function(10), HotkeyModifiers::NONE).expect("valid"),
            ),
            switch_mode_hotkey: Some(
                Hotkey::new(HotkeyKey::Function(11), HotkeyModifiers::NONE).expect("valid"),
            ),
            default_mode: DictationMode::Spreadsheet,
            preview: true,
            decimal_separator: '.',
            cell_line_break: CellLineBreak::PrimaryEnter,
            spreadsheet: SpreadsheetApp::GoogleSheets,
            model: ModelId::LargeV3TurboQ5,
            sound_feedback: false,
            text_scale: 150,
            update_policy: UpdatePolicy::NotifyOnly,
        };
        store(&dir).save(&settings).expect("saved");
        assert_eq!(store(&dir).load(), Ok(settings));
    }

    #[test]
    fn updates_can_be_turned_off() {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = Settings {
            update_policy: UpdatePolicy::Off,
            ..Settings::default()
        };
        store(&dir).save(&settings).expect("saved");
        assert_eq!(store(&dir).load(), Ok(settings));
    }

    #[test]
    fn the_spreadsheet_is_written_by_name() {
        let settings = load_text("spreadsheet = \"calc\"\n").expect("loads");
        assert_eq!(settings.spreadsheet, SpreadsheetApp::Calc);
        assert!(load_text("spreadsheet = \"numbers\"\n").is_err());
    }

    #[test]
    fn an_older_file_updates_by_itself() {
        let settings = load_text("trigger = \"hold\"\n").expect("loads");
        assert_eq!(settings.update_policy, UpdatePolicy::Automatic);
    }

    #[test]
    fn no_mode_hotkey_stays_none_once_saved() {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = Settings {
            switch_mode_hotkey: None,
            ..Settings::default()
        };
        store(&dir).save(&settings).expect("saved");
        assert_eq!(store(&dir).load(), Ok(settings));
    }

    #[test]
    fn a_partial_file_takes_the_defaults_for_the_rest() {
        let settings = load_text("trigger = \"toggle\"\n").expect("loads");
        assert_eq!(
            settings,
            Settings {
                trigger: TriggerMode::Toggle,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn the_file_is_readable_by_hand() {
        let dir = tempfile::tempdir().expect("temp dir");
        store(&dir).save(&Settings::default()).expect("saved");
        let text = fs::read_to_string(&store(&dir).path).expect("written");
        assert!(text.contains("trigger = \"hold\""), "{text}");
        assert!(text.contains("default_mode = \"text\""), "{text}");
        assert!(text.contains("key = \"F9\""), "{text}");
        assert!(text.contains("[switch_mode_hotkey]"), "{text}");
    }

    #[test]
    fn an_older_file_gets_f8_to_switch_modes() {
        let settings = load_text("trigger = \"hold\"\n").expect("loads");
        assert_eq!(
            settings.switch_mode_hotkey,
            Hotkey::new(HotkeyKey::Function(8), HotkeyModifiers::NONE).ok()
        );
    }

    #[test]
    fn an_older_file_gets_f10_to_read_the_selection() {
        let settings = load_text("trigger = \"hold\"\n").expect("loads");
        assert_eq!(
            settings.read_selection_hotkey,
            Hotkey::new(HotkeyKey::Function(10), HotkeyModifiers::NONE).ok()
        );
    }

    #[rstest]
    #[case("[switch_mode_hotkey]\nkey = \"F9\"")]
    #[case("trigger = \"sometimes\"")]
    #[case("default_mode = \"poetry\"")]
    #[case("model = \"huge\"")]
    #[case("decimal_separator = \";\"")]
    #[case("text_scale = 500")]
    #[case("updates = \"sometimes\"")]
    #[case("[dictation_hotkey]\nkey = \"Banana\"")]
    #[case("[dictation_hotkey]\nkey = \"A\"")]
    #[case("not toml at all = = =")]
    fn a_wrong_value_is_a_read_error(#[case] text: &str) {
        assert!(
            matches!(load_text(text), Err(SettingsError::Read(_))),
            "{text}"
        );
    }

    #[test]
    fn every_hotkey_key_has_a_name_that_reads_back() {
        let mut keys: Vec<HotkeyKey> = (1..=24).map(HotkeyKey::Function).collect();
        keys.extend((0..=9).map(HotkeyKey::Numpad));
        keys.extend((0..=9).map(HotkeyKey::Digit));
        keys.extend(('a'..='z').map(HotkeyKey::Letter));
        keys.extend([
            HotkeyKey::Pause,
            HotkeyKey::Insert,
            HotkeyKey::ScrollLock,
            HotkeyKey::Home,
            HotkeyKey::End,
            HotkeyKey::PageUp,
            HotkeyKey::PageDown,
            HotkeyKey::NumpadEnter,
            HotkeyKey::NumpadAdd,
            HotkeyKey::NumpadSubtract,
            HotkeyKey::NumpadMultiply,
            HotkeyKey::NumpadDivide,
            HotkeyKey::NumpadDecimal,
            HotkeyKey::Space,
        ]);
        for key in keys {
            assert_eq!(parse_key(&key_name(key)), Some(key), "{key:?}");
        }
    }
}
