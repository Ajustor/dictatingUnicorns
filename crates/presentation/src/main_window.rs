//! The main window, a dashboard: the suite's title bar, then on the left
//! what the dictation is doing, the microphone and the shortcuts, and on
//! the right the last dictations.

use std::time::{Duration, Instant};

use egui_phosphor::regular as icon;

use crate::bubble::lit_bars;
use crate::dashboard::{microphone_line, shortcuts, state_title, Tone};
use crate::i18n;
use crate::intent::UiIntent;
use crate::recent::{ago, Recent};
use crate::status::{headline, mode_label, Status};

/// Height of the title bar, in points.
const TITLE_BAR_HEIGHT: f32 = 36.0;
/// Width of the left column.
const SIDE_WIDTH: f32 = 300.0;
/// The microphone meter's segments.
const METER: usize = 8;

/// What the dashboard shows.
pub struct Dashboard<'a> {
    pub status: &'a Status,
    pub recent: &'a Recent,
    pub now: Instant,
    /// The microphone's level, 0 to 1, while listening.
    pub level: f32,
    /// The microphone in use, as the user reads it.
    pub microphone: &'a str,
    /// The read-selection hotkey, if one is set.
    pub read_key: Option<&'a str>,
    /// Whether closing the window leaves the app in the system tray.
    pub tray: bool,
}

/// Draw the whole window for this frame, `icon` at the title bar's left;
/// returns what the user asked for, if anything.
pub fn show(
    ctx: &egui::Context,
    app_icon: Option<&egui::TextureHandle>,
    view: &Dashboard<'_>,
) -> Option<UiIntent> {
    let mut intent = None;
    let palette = unicorns_ui::Palette::of_ctx(ctx, ctx.theme());

    egui::TopBottomPanel::top("title_bar")
        .exact_height(TITLE_BAR_HEIGHT)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| {
            unicorns_ui::TitleBar::new(&palette)
                .icon(app_icon)
                .height(TITLE_BAR_HEIGHT)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(i18n::APP_NAME)
                            .strong()
                            .color(palette.chrome_text),
                    );
                });
        });

    egui::SidePanel::left("controls")
        .exact_width(SIDE_WIDTH)
        .resizable(false)
        .frame(
            egui::Frame::NONE
                .fill(palette.side)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if let Some(asked) = state_card(ui, &palette, view) {
                    intent = Some(asked);
                }
                ui.add_space(12.0);
                microphone_card(ui, &palette, view);
                ui.add_space(12.0);
                shortcuts_card(ui, view);
                news(ui, view.status);
            });
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(palette.panel)
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            if let Some(asked) = dictations(ui, view) {
                intent = Some(asked);
            }
        });

    // Last, so the edges are sensed over everything else.
    unicorns_ui::window::resize_edges(ctx);
    // « il y a 2 min » moves on by itself.
    if view.recent.dictations().next().is_some() {
        ctx.request_repaint_after(Duration::from_secs(30));
    }
    intent
}

/// The state: a big microphone, what the app does, how to dictate, and
/// the mode.
fn state_card(
    ui: &mut egui::Ui,
    palette: &unicorns_ui::Palette,
    view: &Dashboard<'_>,
) -> Option<UiIntent> {
    let status = view.status;
    let mut intent = None;
    let (title, tone) = state_title(status);
    let color = match tone {
        Tone::Plain => palette.text,
        Tone::Cyan => unicorns_ui::kit::cyan_text(ui),
        Tone::Accent => unicorns_ui::kit::accent_text(ui),
        Tone::Error => palette.error,
    };
    unicorns_ui::kit::card_frame(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(88.0, 88.0), egui::Sense::hover());
            let painter = ui.painter();
            let listening = tone == Tone::Cyan;
            if listening {
                painter.circle_filled(rect.center(), 50.0, palette.cyan.gamma_multiply(0.15));
            }
            painter.circle_filled(rect.center(), 44.0, palette.control);
            painter.circle_stroke(
                rect.center(),
                44.0,
                egui::Stroke::new(
                    2.0_f32,
                    if listening {
                        palette.cyan
                    } else {
                        palette.gradient[1]
                    },
                ),
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                icon::MICROPHONE,
                egui::FontId::proportional(38.0),
                if listening {
                    palette.cyan
                } else {
                    palette.text
                },
            );
            ui.add_space(6.0);
            ui.label(egui::RichText::new(title).size(22.0).strong().color(color));
            ui.label(egui::RichText::new(headline(status).1).weak());
            ui.add_space(8.0);
            let options = [(icon::TEXT_AA, "Texte"), (icon::TABLE, "Tableur")];
            let chosen = match status.mode {
                domain::mode::DictationMode::Text => 0,
                domain::mode::DictationMode::Spreadsheet => 1,
            };
            match unicorns_ui::kit::segmented(ui, &options, chosen) {
                Some(0) if chosen != 0 => {
                    intent = Some(UiIntent::SwitchMode(domain::mode::DictationMode::Text));
                }
                Some(1) if chosen != 1 => {
                    intent = Some(UiIntent::SwitchMode(
                        domain::mode::DictationMode::Spreadsheet,
                    ));
                }
                _ => {}
            }
        });
    });
    intent
}

/// The microphone: its name, its level while listening, and a word on it.
fn microphone_card(ui: &mut egui::Ui, palette: &unicorns_ui::Palette, view: &Dashboard<'_>) {
    let session = view.status.session;
    let listening = session == domain::session::SessionState::Listening;
    unicorns_ui::kit::card_frame(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(format!("{} {}", icon::MICROPHONE, view.microphone)).weak());
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
        let lit = if listening {
            lit_bars(view.level, METER)
        } else {
            0
        };
        let gap = 3.0;
        let width = (rect.width() - gap * (METER - 1) as f32) / METER as f32;
        for segment in 0..METER {
            let x = rect.left() + (width + gap) * segment as f32;
            let segment_rect = egui::Rect::from_min_size(
                egui::pos2(x, rect.top()),
                egui::vec2(width, rect.height()),
            );
            let fill = if segment < lit {
                palette.cyan
            } else {
                palette.field_border
            };
            ui.painter()
                .rect_filled(segment_rect, egui::CornerRadius::same(2), fill);
        }
        ui.label(
            egui::RichText::new(microphone_line(session, view.level))
                .weak()
                .small(),
        );
    });
}

/// The keys, each with what it does.
fn shortcuts_card(ui: &mut egui::Ui, view: &Dashboard<'_>) {
    unicorns_ui::kit::card_frame(ui, |ui| {
        ui.set_width(ui.available_width());
        for (what, key) in shortcuts(view.status, view.read_key) {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(what).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(key).strong());
                });
            });
        }
    });
}

/// The last thing worth telling, and a new version.
fn news(ui: &mut egui::Ui, status: &Status) {
    if let Some(notice) = &status.notice {
        ui.add_space(10.0);
        ui.label(egui::RichText::new(notice).weak());
    }
    if let Some(update) = &status.update {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(format!("{} {}", icon::ARROW_CIRCLE_UP, update.text())).weak(),
        );
    }
}

/// The last dictations, each with Relire and Copier, under the settings
/// button.
fn dictations(ui: &mut egui::Ui, view: &Dashboard<'_>) -> Option<UiIntent> {
    let mut intent = None;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Dernières dictées").strong().size(18.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(format!("{} Réglages", icon::GEAR)).clicked() {
                intent = Some(UiIntent::OpenSettings);
            }
        });
    });
    ui.add_space(8.0);
    // The notes at the bottom, the list above them.
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.label(
            egui::RichText::new(
                "Dictées gardées sur cet ordinateur seulement, effacées à la fermeture.",
            )
            .weak()
            .small(),
        );
        if view.tray {
            ui.label(
                egui::RichText::new(format!(
                    "{} Fermer cette fenêtre la range dans la barre système : {} marche toujours.",
                    icon::INFO,
                    view.status.hotkey
                ))
                .weak()
                .small(),
            );
        }
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if view.recent.dictations().next().is_none() {
                        unicorns_ui::kit::empty_state(
                            ui,
                            icon::CHAT_TEXT,
                            &format!(
                                "Vos dictées apparaîtront ici. Placez le curseur où écrire, puis maintenez {}.",
                                view.status.hotkey
                            ),
                        );
                    }
                    for (index, dictation) in view.recent.dictations().enumerate() {
                        unicorns_ui::kit::card_frame(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {}",
                                        ago(view.now.saturating_duration_since(dictation.at)),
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
                                            intent =
                                                Some(UiIntent::ReadAloud(dictation.text().to_string()));
                                        }
                                    });
                                });
                            });
                            ui.label(egui::RichText::new(dictation.text()).size(15.0));
                        });
                        ui.add_space(8.0);
                    }
                });
        });
    });
    intent
}
