//! The main window: the suite's title bar over the dictation's status.

use crate::i18n;
use crate::intent::UiIntent;
use crate::status::{headline, mode_line, switch_button, Status};

/// Height of the title bar, in points.
const TITLE_BAR_HEIGHT: f32 = 36.0;

/// Draw the whole window for this frame, `icon` at the title bar's left;
/// returns what the user asked for, if anything.
pub fn show(
    ctx: &egui::Context,
    icon: Option<&egui::TextureHandle>,
    status: &Status,
) -> Option<UiIntent> {
    let mut intent = None;
    let palette = unicorns_ui::Palette::of_ctx(ctx, ctx.theme());

    egui::TopBottomPanel::top("title_bar")
        .exact_height(TITLE_BAR_HEIGHT)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| {
            unicorns_ui::TitleBar::new(&palette)
                .icon(icon)
                .height(TITLE_BAR_HEIGHT)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(i18n::APP_NAME)
                            .strong()
                            .color(palette.chrome_text),
                    );
                });
        });

    egui::CentralPanel::default().show(ctx, |ui| {
        let (glyph, text) = headline(status);
        unicorns_ui::kit::empty_state(ui, glyph, &text);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(mode_line(status)).strong());
            let (text, other) = switch_button(status.mode);
            ui.horizontal(|ui| {
                if ui.button(text).clicked() {
                    intent = Some(UiIntent::SwitchMode(other));
                }
                if ui
                    .button(format!("{} Réglages", egui_phosphor::regular::GEAR))
                    .clicked()
                {
                    intent = Some(UiIntent::OpenSettings);
                }
            });
        });
        if let Some(notice) = &status.notice {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(notice).weak());
            });
        }
        if let Some(update) = &status.update {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}",
                        egui_phosphor::regular::ARROW_CIRCLE_UP,
                        update.text()
                    ))
                    .weak(),
                );
            });
        }
    });

    // Last, so the edges are sensed over everything else.
    unicorns_ui::window::resize_edges(ctx);
    intent
}
