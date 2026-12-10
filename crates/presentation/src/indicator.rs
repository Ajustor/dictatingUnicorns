//! The listening indicator: a small pill that floats over the other apps
//! while the user dictates, without taking the focus from the one they
//! dictate into.

use domain::session::SessionState;

/// Which palette color fills the pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// Listening.
    Cyan,
    /// Transcribing.
    Accent,
}

/// What the pill says for `state`; `None` hides it.
pub fn indicator(state: SessionState) -> Option<(&'static str, Tint)> {
    match state {
        SessionState::Listening => Some(("Écoute…", Tint::Cyan)),
        SessionState::Transcribing => Some(("Transcription…", Tint::Accent)),
        SessionState::Idle | SessionState::Previewing => None,
    }
}

/// How many of the meter's `bars` light up for the microphone's `level`
/// (0 to 1).
pub fn lit_bars(level: f32, bars: usize) -> usize {
    if level.is_nan() || level <= 0.0 {
        return 0;
    }
    let share = level.min(1.0).sqrt();
    // At most `bars`: the cast cannot overflow nor go below zero.
    ((share * bars as f32).round() as usize).min(bars)
}

/// The pill's size, in points.
const SIZE: egui::Vec2 = egui::vec2(190.0, 40.0);
/// Its gap above the bottom of the screen (and the taskbar).
const BOTTOM_GAP: f32 = 96.0;
const BARS: usize = 5;

/// Draws the pill in a window of its own, at the bottom of the screen,
/// above every other window; nothing when `state` hides it. Opened
/// inactive: the app the user dictates into keeps the keyboard.
pub fn show(ctx: &egui::Context, state: SessionState, level: f32) {
    let Some((text, tint)) = indicator(state) else {
        return;
    };
    let monitor = ctx.input(|i| i.viewport().monitor_size);
    let mut builder = egui::ViewportBuilder::default()
        .with_title(text)
        .with_inner_size(SIZE)
        .with_decorations(false)
        .with_resizable(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_taskbar(false)
        .with_active(false);
    if let Some(monitor) = monitor {
        builder = builder.with_position(egui::pos2(
            (monitor.x - SIZE.x) / 2.0,
            monitor.y - SIZE.y - BOTTOM_GAP,
        ));
    }
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("indicator"),
        builder,
        |ctx, _| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| draw(ui, text, tint, level));
        },
    );
    // The meter moves while the user speaks.
    if state == SessionState::Listening {
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }
}

/// The pill: its text, then the meter's bars.
fn draw(ui: &mut egui::Ui, text: &str, tint: Tint, level: f32) {
    let palette = unicorns_ui::Palette::of(ui);
    let fill = match tint {
        Tint::Cyan => palette.cyan,
        Tint::Accent => palette.accent,
    };
    // The title bar's colors: the pill reads the same in both themes.
    let ink = palette.chrome_text;
    let rect = ui.max_rect();
    let painter = ui.painter();
    // A plain window: glow cannot make one viewport transparent when the
    // main one is not, so the pill fills it, its corners barely rounded.
    painter.rect_filled(rect, egui::CornerRadius::ZERO, palette.night_deep);
    painter.rect_stroke(
        rect.shrink(1.0),
        egui::CornerRadius::same(6),
        egui::Stroke::new(2.0_f32, fill),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.left_center() + egui::vec2(18.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(15.0),
        ink,
    );
    let lit = lit_bars(level, BARS);
    for bar in 0..BARS {
        let height = 6.0 + 3.0 * bar as f32;
        let x = rect.right() - 22.0 - 7.0 * (BARS - 1 - bar) as f32;
        let bar_rect =
            egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(4.0, height));
        let color = if bar < lit { fill } else { palette.night_hover };
        painter.rect_filled(bar_rect, egui::CornerRadius::same(2), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(SessionState::Listening, Some(("Écoute…", Tint::Cyan)))]
    #[case(SessionState::Transcribing, Some(("Transcription…", Tint::Accent)))]
    #[case(SessionState::Idle, None)]
    #[case(SessionState::Previewing, None)]
    fn the_pill_shows_while_dictating(
        #[case] state: SessionState,
        #[case] expected: Option<(&str, Tint)>,
    ) {
        assert_eq!(indicator(state), expected);
    }

    /// Speech is quiet next to the scale's top: a square root spreads it
    /// over the bars.
    #[rstest]
    #[case(0.0, 0)]
    #[case(0.04, 1)]
    #[case(0.25, 3)]
    #[case(1.0, 5)]
    #[case(3.0, 5)]
    #[case(-1.0, 0)]
    #[case(f32::NAN, 0)]
    fn the_meter_follows_the_level(#[case] level: f32, #[case] lit: usize) {
        assert_eq!(lit_bars(level, 5), lit);
    }
}
