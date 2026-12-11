//! The settings window: one card per subject, drawn with unicorns-ui. It
//! edits the form's draft and returns what the user asked for; the app saves.

use domain::action::SpreadsheetApp;
use domain::mode::{DictationMode, TriggerMode};
use domain::update::UpdatePolicy;

use crate::intent::UiIntent;
use crate::settings_form::{SettingsForm, MODELS, TEXT_SCALES};

const SIZE: egui::Vec2 = egui::vec2(520.0, 640.0);

/// Draws the window; `keys` sums up the hotkeys (« F9 · F8 pour changer de
/// mode »), set in settings.toml for now.
pub fn show(ctx: &egui::Context, form: &mut SettingsForm, keys: &str) -> Option<UiIntent> {
    let builder = egui::ViewportBuilder::default()
        .with_title("Réglages — dictatingUnicorns")
        .with_inner_size(SIZE)
        .with_min_inner_size(egui::vec2(420.0, 420.0));
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("settings"),
        builder,
        |ctx, _| {
            if ctx.input(|i| i.viewport().close_requested()) {
                return Some(UiIntent::CloseSettings);
            }
            // The buttons stay in sight, under the cards that scroll.
            let intent = egui::TopBottomPanel::bottom("settings_buttons")
                .show(ctx, |ui| buttons(ui, form))
                .inner;
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| cards(ui, form, keys));
            });
            intent
        },
    )
}

fn cards(ui: &mut egui::Ui, form: &mut SettingsForm, keys: &str) {
    use egui_phosphor::regular as icon;
    use unicorns_ui::kit;
    let draft = &mut form.draft;

    kit::card(
        ui,
        icon::MICROPHONE,
        "Micro",
        Some("Celui qui écoute votre voix."),
        |ui| {
            let chosen = form
                .microphones
                .iter()
                .position(|c| c.name == draft.microphone)
                .unwrap_or(0);
            let label = form
                .microphones
                .get(chosen)
                .map_or_else(String::new, |c| c.label.clone());
            egui::ComboBox::from_id_salt("microphone")
                .selected_text(label)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for choice in &form.microphones {
                        let selected = choice.name == draft.microphone;
                        if ui.selectable_label(selected, &choice.label).clicked() {
                            draft.microphone = choice.name.clone();
                        }
                    }
                });
        },
    );

    kit::card(ui, icon::KEYBOARD, "Dictée", Some(keys), |ui| {
        let options = [("", "Maintenir la touche"), ("", "Appuyer, puis réappuyer")];
        let chosen = match draft.trigger {
            TriggerMode::Hold => 0,
            TriggerMode::Toggle => 1,
        };
        match kit::segmented(ui, &options, chosen) {
            Some(0) => draft.trigger = TriggerMode::Hold,
            Some(_) => draft.trigger = TriggerMode::Toggle,
            None => {}
        }
    });

    kit::card(
        ui,
        icon::TABLE,
        "Mode au démarrage",
        Some("Texte : phrases et ponctuation. Tableur : une valeur par cellule."),
        |ui| {
            let options = [("", "Texte"), ("", "Tableur")];
            let chosen = match draft.default_mode {
                DictationMode::Text => 0,
                DictationMode::Spreadsheet => 1,
            };
            match kit::segmented(ui, &options, chosen) {
                Some(0) => draft.default_mode = DictationMode::Text,
                Some(_) => draft.default_mode = DictationMode::Spreadsheet,
                None => {}
            }
        },
    );

    kit::card(
        ui,
        icon::GRID_FOUR,
        "Tableur",
        Some("Pour aller à une cellule en la nommant : « cellule B12 »."),
        |ui| {
            let options = [
                ("", "Excel"),
                ("", "LibreOffice Calc"),
                ("", "Google Sheets"),
            ];
            let chosen = match draft.spreadsheet {
                SpreadsheetApp::Excel => 0,
                SpreadsheetApp::Calc => 1,
                SpreadsheetApp::GoogleSheets => 2,
            };
            match kit::segmented(ui, &options, chosen) {
                Some(0) => draft.spreadsheet = SpreadsheetApp::Excel,
                Some(1) => draft.spreadsheet = SpreadsheetApp::Calc,
                Some(_) => draft.spreadsheet = SpreadsheetApp::GoogleSheets,
                None => {}
            }
        },
    );

    kit::card(
        ui,
        icon::BRAIN,
        "Modèle de transcription",
        Some("Pris en compte au prochain lancement ; téléchargé une seule fois."),
        |ui| {
            let options: Vec<(&str, &str)> =
                MODELS.iter().map(|(_, name, _)| ("", *name)).collect();
            let chosen = MODELS
                .iter()
                .position(|(id, _, _)| *id == draft.model)
                .unwrap_or(1);
            if let Some(i) = kit::segmented(ui, &options, chosen) {
                if let Some((id, _, _)) = MODELS.get(i) {
                    draft.model = *id;
                }
            }
            if let Some((_, _, detail)) = MODELS.get(chosen) {
                ui.label(egui::RichText::new(*detail).weak());
            }
        },
    );

    kit::card(ui, icon::TEXT_AA, "Taille du texte", None, |ui| {
        let labels: Vec<String> = TEXT_SCALES.iter().map(|s| format!("{s} %")).collect();
        let options: Vec<(&str, &str)> = labels.iter().map(|l| ("", l.as_str())).collect();
        let chosen = TEXT_SCALES
            .iter()
            .position(|s| *s == draft.text_scale)
            .unwrap_or(0);
        if let Some(i) = kit::segmented(ui, &options, chosen) {
            if let Some(scale) = TEXT_SCALES.get(i) {
                draft.text_scale = *scale;
            }
        }
    });

    let version = format!("Version actuelle : {}", env!("CARGO_PKG_VERSION"));
    kit::card(
        ui,
        icon::ARROW_CIRCLE_UP,
        "Mises à jour",
        Some(&version),
        |ui| {
            let options = [("", "Automatiques"), ("", "Me prévenir"), ("", "Jamais")];
            let chosen = match draft.update_policy {
                UpdatePolicy::Automatic => 0,
                UpdatePolicy::NotifyOnly => 1,
                UpdatePolicy::Off => 2,
            };
            match kit::segmented(ui, &options, chosen) {
                Some(0) => draft.update_policy = UpdatePolicy::Automatic,
                Some(1) => draft.update_policy = UpdatePolicy::NotifyOnly,
                Some(_) => draft.update_policy = UpdatePolicy::Off,
                None => {}
            }
            ui.label(
                egui::RichText::new(
                    "Vérifiées au lancement puis chaque jour, installées hors dictée.",
                )
                .weak(),
            );
        },
    );
}

/// Save and close, and what the last save said.
fn buttons(ui: &mut egui::Ui, form: &SettingsForm) -> Option<UiIntent> {
    let mut intent = None;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if unicorns_ui::kit::primary_button(ui, "Enregistrer", form.is_changed()).clicked() {
            intent = Some(UiIntent::SaveSettings(form.draft.clone()));
        }
        if ui.button("Fermer").clicked() {
            intent = Some(UiIntent::CloseSettings);
        }
        if let Some(message) = &form.message {
            ui.label(egui::RichText::new(message).weak());
        }
    });
    ui.add_space(6.0);
    intent
}
