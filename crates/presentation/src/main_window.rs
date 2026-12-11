//! The main window: the suite's title bar over the dictation's status.

use crate::i18n;
use crate::intent::UiIntent;
use crate::recent::{ago, Recent};
use crate::status::{headline, mode_label, mode_line, switch_button, Status};

/// Height of the title bar, in points.
const TITLE_BAR_HEIGHT: f32 = 36.0;

/// Draw the whole window for this frame, `icon` at the title bar's left;
/// returns what the user asked for, if anything.
pub fn show(
    ctx: &egui::Context,
    icon: Option<&egui::TextureHandle>,
    status: &Status,
    recent: &Recent,
    now: std::time::Instant,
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
        if let Some(asked) = dictations(ui, recent, now) {
            intent = Some(asked);
        }
    });

    // Last, so the edges are sensed over everything else.
    unicorns_ui::window::resize_edges(ctx);
    // « il y a 2 min » moves on by itself.
    if recent.dictations().next().is_some() {
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
    }
    intent
}

/// The last dictations, each with Relire and Copier; nothing before the
/// first one.
fn dictations(ui: &mut egui::Ui, recent: &Recent, now: std::time::Instant) -> Option<UiIntent> {
    use egui_phosphor::regular as icon;
    recent.dictations().next()?;
    let mut intent = None;
    ui.add_space(16.0);
    ui.label(egui::RichText::new("Dernières dictées").strong().size(16.0));
    ui.label(
        egui::RichText::new("Gardées sur cet ordinateur, effacées à la fermeture.")
            .weak()
            .small(),
    );
    ui.add_space(6.0);
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (index, dictation) in recent.dictations().enumerate() {
            unicorns_ui::kit::card_frame(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {}",
                            ago(now.saturating_duration_since(dictation.at)),
                            mode_label(dictation.mode)
                        ))
                        .weak()
                        .small(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.push_id(index, |ui| {
                            if ui.button(format!("{} Copier", icon::COPY)).clicked() {
                                ui.ctx().copy_text(dictation.text().to_string());
                            }
                            if ui
                                .button(format!("{} Relire", icon::SPEAKER_HIGH))
                                .clicked()
                            {
                                intent = Some(UiIntent::ReadAloud(dictation.text().to_string()));
                            }
                        });
                    });
                });
                ui.label(egui::RichText::new(dictation.text()).size(15.0));
            });
            ui.add_space(6.0);
        }
    });
    intent
}
