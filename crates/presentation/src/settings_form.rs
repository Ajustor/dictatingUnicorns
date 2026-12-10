//! The settings window's state and rules, without egui: what the cards
//! offer and what changed.

use domain::settings::{ModelId, Settings};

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
}

impl SettingsForm {
    pub fn new(saved: Settings, plugged: &[String]) -> Self {
        Self {
            microphones: microphone_choices(saved.microphone.as_deref(), plugged),
            draft: saved.clone(),
            saved,
            message: None,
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

    #[test]
    fn the_text_sizes_are_the_allowed_ones() {
        assert!(TEXT_SCALES
            .iter()
            .all(|s| domain::settings::TEXT_SCALES.contains(s)));
    }
}
