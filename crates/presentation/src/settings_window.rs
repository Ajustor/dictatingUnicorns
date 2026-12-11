//! The settings window: one card per subject, drawn with unicorns-ui. It
//! edits the form's draft and returns what the user asked for; the app saves.

use domain::action::SpreadsheetApp;
use domain::mode::{DictationMode, TriggerMode};
use domain::update::UpdatePolicy;

use crate::hotkey_capture::{read_press, Press};
use crate::intent::UiIntent;
use crate::settings_form::{HotkeySlot, SettingsForm, MODELS, TEXT_SCALES};
use crate::status::hotkey_label;

const SIZE: egui::Vec2 = egui::vec2(520.0, 640.0);

/// Draws the window.
pub fn show(ctx: &egui::Context, form: &mut SettingsForm) -> Option<UiIntent> {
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
            capture_hotkey(ctx, form);
            // The buttons stay in sight, under the cards that scroll.
            let intent = egui::TopBottomPanel::bottom("settings_buttons")
                .show(ctx, |ui| buttons(ui, form))
                .inner;
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| cards(ui, form));
            });
            intent
        },
    )
}

/// While a hotkey is awaited, the keys pressed are for it alone: Espace or
/// Entrée must not press a button.
fn capture_hotkey(ctx: &egui::Context, form: &mut SettingsForm) {
    if form.capturing.is_none() {
        return;
    }
    let press = ctx.input_mut(|i| {
        let press = read_press(&i.events);
        i.events.clear();
        press
    });
    match press {
        Some(Press::Cancel) => form.cancel_capture(),
        Some(Press::Key(key, modifiers)) => form.pressed(key, modifiers),
        None => {}
    }
}

/// One hotkey: what it does, its key (a click awaits a new one), and
/// « Aucun » to turn it off when it may be.
fn hotkey_row(ui: &mut egui::Ui, form: &mut SettingsForm, slot: HotkeySlot, what: &str) {
    let capturing = form.capturing == Some(slot);
    ui.horizontal(|ui| {
        ui.label(what);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let optional = slot != HotkeySlot::Dictate;
            if optional && !capturing && form.hotkey(slot).is_some() && ui.button("Aucun").clicked()
            {
                form.clear(slot);
            }
            let text = if capturing {
                "Appuyez sur les touches… (Échap : annuler)".to_string()
            } else {
                form.hotkey(slot).map_or_else(
                    || "Aucun".to_string(),
                    |key| hotkey_label(&key, cfg!(target_os = "macos")),
                )
            };
            let button = ui
                .add(egui::Button::new(text).selected(capturing))
                .on_hover_text("Cliquez, puis appuyez sur le raccourci voulu");
            if button.clicked() {
                if capturing {
                    form.cancel_capture();
                } else {
                    form.capture(slot);
                }
            }
        });
    });
    if capturing {
        if let Some(error) = &form.hotkey_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}

fn cards(ui: &mut egui::Ui, form: &mut SettingsForm) {
    use egui_phosphor::regular as icon;
    use unicorns_ui::kit;

    kit::card(
        ui,
        icon::MICROPHONE,
        "Micro",
        Some("Celui qui écoute votre voix."),
        |ui| {
            let chosen = form
                .microphones
                .iter()
                .position(|c| c.name == form.draft.microphone)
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
                        let selected = choice.name == form.draft.microphone;
                        if ui.selectable_label(selected, &choice.label).clicked() {
                            form.draft.microphone = choice.name.clone();
                        }
                    }
                });
        },
    );

    kit::card(
        ui,
        icon::KEYBOARD,
        "Raccourcis",
        Some("Ils marchent partout, même quand une autre app est au premier plan."),
        |ui| {
            hotkey_row(ui, form, HotkeySlot::Dictate, "Dicter");
            hotkey_row(ui, form, HotkeySlot::SwitchMode, "Changer de mode");
            hotkey_row(ui, form, HotkeySlot::ReadSelection, "Lire la sélection");
        },
    );

    let draft = &mut form.draft;
    kit::card(ui, icon::MICROPHONE_STAGE, "Dictée", None, |ui| {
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
