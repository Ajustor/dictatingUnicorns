//! The dictation bubble: it floats over the other apps while the user
//! dictates, without taking the focus from the one they dictate into, and
//! shows what was typed, sentence by sentence. It stays a moment once the
//! dictation is over, so the last sentence can be read.

use std::time::{Duration, Instant};

use domain::action::{Action, Key};
use domain::session::SessionState;

/// How long the bubble stays once the dictation is over.
pub const LINGER: Duration = Duration::from_secs(3);
/// The most characters the bubble shows: the end of what was typed.
pub const SHOWN_CHARS: usize = 140;

/// Which palette color the bubble's title and border take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// Listening.
    Cyan,
    /// Transcribing.
    Accent,
    /// Done: what was typed, for a moment.
    Success,
}

/// What the bubble shows this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BubbleView {
    pub title: &'static str,
    pub tint: Tint,
    /// The end of what this dictation typed; `None` before the first
    /// sentence.
    pub text: Option<String>,
    pub hint: &'static str,
}

/// What this dictation typed, and until when the bubble stays after it.
#[derive(Debug, Default)]
pub struct Bubble {
    text: String,
    linger_until: Option<Instant>,
}

impl Bubble {
    pub fn new() -> Self {
        Self::default()
    }

    /// The session moved: a new dictation starts with an empty bubble; an
    /// ended one keeps it a moment, if something was typed.
    pub fn state_changed(&mut self, state: SessionState, now: Instant) {
        match state {
            SessionState::Listening => {
                self.text.clear();
                self.linger_until = None;
            }
            SessionState::Idle if !self.text.is_empty() => {
                self.linger_until = Some(now + LINGER);
            }
            _ => {}
        }
    }

    /// What went through the keyboard: typed text adds to the bubble,
    /// « efface ça » erases from it.
    pub fn typed(&mut self, actions: &[Action], now: Instant) {
        for action in actions {
            match action {
                Action::Type(text) => self.text.push_str(text),
                Action::Key(Key::Enter) => self.text.push_str(" ↵ "),
                Action::Key(Key::Tab) => self.text.push_str(" → "),
                Action::Backspace(count) => {
                    for _ in 0..*count {
                        self.text.pop();
                    }
                }
                _ => {}
            }
        }
        // Typed after the release (no sentence by sentence): seen too.
        self.linger_until = Some(now + LINGER);
    }

    /// What to show for `state` at `now`; `None` hides the bubble.
    pub fn view(&self, state: SessionState, now: Instant) -> Option<BubbleView> {
        let text = (!self.text.trim().is_empty()).then(|| tail(&self.text, SHOWN_CHARS));
        match state {
            SessionState::Listening => Some(BubbleView {
                title: "Écoute…",
                tint: Tint::Cyan,
                text,
                hint: "Chaque phrase s'écrit à la pause · « efface ça » pour corriger",
            }),
            SessionState::Transcribing => Some(BubbleView {
                title: "Transcription…",
                tint: Tint::Accent,
                text,
                hint: "Encore un instant",
            }),
            SessionState::Idle => {
                let lingers = self.linger_until.is_some_and(|until| now < until);
                (lingers && text.is_some()).then_some(BubbleView {
                    title: "Écrit",
                    tint: Tint::Success,
                    text,
                    hint: "« efface ça » à la prochaine dictée pour le retirer",
                })
            }
            // The preview has a bubble of its own.
            SessionState::Previewing => None,
        }
    }

    /// When the bubble should next be looked at again: the end of its
    /// moment after a dictation.
    pub fn linger_until(&self) -> Option<Instant> {
        self.linger_until
    }
}

/// The last `max` characters of `text`, after « … » when cut.
pub fn tail(text: &str, max: usize) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let kept: String = text.chars().skip(count - max).collect();
    format!("…{}", kept.trim_start())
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

/// The bubble's size, in points.
const SIZE: egui::Vec2 = egui::vec2(460.0, 140.0);
/// Its gap above the bottom of the screen (and the taskbar).
const BOTTOM_GAP: f32 = 96.0;
const BARS: usize = 5;
const PADDING: f32 = 18.0;

/// Draws the bubble in a window of its own, at the bottom of the screen,
/// above every other window. Opened inactive: the app the user dictates
/// into keeps the keyboard. `mode` names the dictation mode; `level` is
/// the microphone's, shown while listening.
pub fn show(ctx: &egui::Context, view: &BubbleView, mode: &str, level: f32) {
    let monitor = ctx.input(|i| i.viewport().monitor_size);
    let mut builder = egui::ViewportBuilder::default()
        .with_title(view.title)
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
    let listening = view.tint == Tint::Cyan;
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("bubble"),
        builder,
        |ctx, _| {
            // The family's night colors whatever the theme: the bubble
            // floats over other apps and reads the same everywhere.
            let palette = unicorns_ui::Palette::of_ctx(ctx, egui::Theme::Dark);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    draw(ui, &palette, view, mode, listening.then_some(level));
                });
        },
    );
    // The meter moves while the user speaks.
    if listening {
        ctx.request_repaint_after(Duration::from_millis(60));
    }
}

/// The bubble: a title line with the meter and the mode, the text typed,
/// then a hint.
fn draw(
    ui: &mut egui::Ui,
    palette: &unicorns_ui::Palette,
    view: &BubbleView,
    mode: &str,
    level: Option<f32>,
) {
    use egui_phosphor::regular as icon;
    let tint = match view.tint {
        Tint::Cyan => palette.cyan,
        Tint::Accent => palette.accent_text,
        Tint::Success => palette.success,
    };
    let rect = ui.max_rect();
    let painter = ui.painter();
    // A plain window: glow cannot make one viewport transparent when the
    // main one is not, so the bubble fills it, its corners barely rounded.
    painter.rect_filled(rect, egui::CornerRadius::ZERO, palette.night_deep);
    painter.rect_stroke(
        rect.shrink(1.0),
        egui::CornerRadius::same(8),
        egui::Stroke::new(2.0_f32, tint),
        egui::StrokeKind::Inside,
    );

    // Title line.
    let line = rect.top() + 26.0;
    let glyph = match view.tint {
        Tint::Success => icon::CHECK_CIRCLE,
        _ => icon::MICROPHONE,
    };
    painter.text(
        egui::pos2(rect.left() + PADDING, line),
        egui::Align2::LEFT_CENTER,
        glyph,
        egui::FontId::proportional(18.0),
        tint,
    );
    let title = painter.text(
        egui::pos2(rect.left() + PADDING + 26.0, line),
        egui::Align2::LEFT_CENTER,
        view.title,
        egui::FontId::proportional(17.0),
        tint,
    );
    if let Some(level) = level {
        let lit = lit_bars(level, BARS);
        for bar in 0..BARS {
            let height = 6.0 + 3.0 * bar as f32;
            let x = title.right() + 14.0 + 7.0 * bar as f32;
            let bar_rect =
                egui::Rect::from_center_size(egui::pos2(x, line), egui::vec2(4.0, height));
            let color = if bar < lit { tint } else { palette.night_hover };
            painter.rect_filled(bar_rect, egui::CornerRadius::same(2), color);
        }
    }
    let chip = painter.layout_no_wrap(
        mode.to_string(),
        egui::FontId::proportional(12.0),
        palette.chrome_text_weak,
    );
    let chip_rect = egui::Rect::from_min_size(
        egui::pos2(
            rect.right() - PADDING - chip.size().x - 20.0,
            line - chip.size().y / 2.0 - 4.0,
        ),
        chip.size() + egui::vec2(20.0, 8.0),
    );
    painter.rect_stroke(
        chip_rect,
        egui::CornerRadius::same(255),
        egui::Stroke::new(1.0_f32, palette.night_hover),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        chip_rect.min + egui::vec2(10.0, 4.0),
        chip,
        palette.chrome_text_weak,
    );

    // What was typed, or what to do.
    let width = rect.width() - 2.0 * PADDING;
    let (text, color) = match &view.text {
        Some(text) => (text.clone(), palette.chrome_text),
        None => (
            "Parlez : le texte apparaît ici à chaque pause.".to_string(),
            palette.chrome_text_weak,
        ),
    };
    let galley = painter.layout(text, egui::FontId::proportional(16.0), color, width);
    let text_top = rect.top() + 48.0;
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + PADDING, text_top),
        egui::pos2(rect.right() - PADDING, rect.bottom() - 30.0),
    );
    painter
        .with_clip_rect(text_rect)
        .galley(text_rect.min, galley, color);

    painter.text(
        egui::pos2(rect.left() + PADDING, rect.bottom() - 16.0),
        egui::Align2::LEFT_CENTER,
        view.hint,
        egui::FontId::proportional(12.0),
        palette.chrome_text_weak,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn typed(bubble: &mut Bubble, text: &str, now: Instant) {
        bubble.typed(&[Action::Type(text.into())], now);
    }

    #[rstest]
    #[case(SessionState::Listening, Some(("Écoute…", Tint::Cyan)))]
    #[case(SessionState::Transcribing, Some(("Transcription…", Tint::Accent)))]
    #[case(SessionState::Idle, None)]
    #[case(SessionState::Previewing, None)]
    fn an_empty_bubble_shows_while_dictating(
        #[case] state: SessionState,
        #[case] expected: Option<(&str, Tint)>,
    ) {
        let view = Bubble::new().view(state, Instant::now());
        assert_eq!(view.as_ref().map(|v| (v.title, v.tint)), expected);
        assert_eq!(view.and_then(|v| v.text), None);
    }

    #[test]
    fn sentences_add_up_while_listening() {
        let now = Instant::now();
        let mut bubble = Bubble::new();
        bubble.state_changed(SessionState::Listening, now);
        typed(&mut bubble, "Bonjour.", now);
        typed(&mut bubble, " Comment allez-vous ?", now);
        let view = bubble.view(SessionState::Listening, now);
        assert_eq!(
            view.and_then(|v| v.text),
            Some("Bonjour. Comment allez-vous ?".into())
        );
    }

    #[test]
    fn efface_ca_erases_from_the_bubble() {
        let now = Instant::now();
        let mut bubble = Bubble::new();
        typed(&mut bubble, "Bonjour. Au revoir.", now);
        bubble.typed(&[Action::Backspace(11)], now);
        let view = bubble.view(SessionState::Listening, now);
        assert_eq!(view.and_then(|v| v.text), Some("Bonjour.".into()));
    }

    #[test]
    fn spreadsheet_keys_show_as_arrows() {
        let now = Instant::now();
        let mut bubble = Bubble::new();
        bubble.typed(
            &[
                Action::Type("12,5".into()),
                Action::Key(Key::Tab),
                Action::Type("8".into()),
                Action::Key(Key::Enter),
            ],
            now,
        );
        let view = bubble.view(SessionState::Listening, now);
        assert_eq!(view.and_then(|v| v.text), Some("12,5 → 8 ↵".into()));
    }

    #[test]
    fn a_new_dictation_starts_empty() {
        let now = Instant::now();
        let mut bubble = Bubble::new();
        typed(&mut bubble, "Bonjour.", now);
        bubble.state_changed(SessionState::Listening, now);
        let view = bubble.view(SessionState::Listening, now);
        assert_eq!(view.and_then(|v| v.text), None);
    }

    #[test]
    fn the_bubble_stays_a_moment_after_the_dictation() {
        let start = Instant::now();
        let mut bubble = Bubble::new();
        bubble.state_changed(SessionState::Listening, start);
        typed(&mut bubble, "Bonjour.", start);
        bubble.state_changed(SessionState::Idle, start);
        let soon = bubble.view(SessionState::Idle, start + Duration::from_secs(1));
        assert_eq!(
            soon.map(|v| (v.title, v.tint, v.text)),
            Some(("Écrit", Tint::Success, Some("Bonjour.".into())))
        );
        assert_eq!(bubble.view(SessionState::Idle, start + LINGER), None);
    }

    #[test]
    fn text_typed_after_the_release_is_seen_too() {
        let start = Instant::now();
        let mut bubble = Bubble::new();
        bubble.state_changed(SessionState::Listening, start);
        bubble.state_changed(SessionState::Idle, start);
        typed(&mut bubble, "Bonjour.", start);
        assert!(bubble
            .view(SessionState::Idle, start + Duration::from_secs(1))
            .is_some());
    }

    #[test]
    fn nothing_typed_leaves_nothing_after_the_dictation() {
        let now = Instant::now();
        let mut bubble = Bubble::new();
        bubble.state_changed(SessionState::Listening, now);
        bubble.state_changed(SessionState::Idle, now);
        assert_eq!(bubble.view(SessionState::Idle, now), None);
    }

    #[rstest]
    #[case("Bonjour.", 20, "Bonjour.")]
    #[case("  Bonjour.  ", 20, "Bonjour.")]
    #[case("Il était une fois", 4, "…fois")]
    #[case("Déjà été", 3, "…été")]
    #[case("un deux", 4, "…deux")]
    fn the_end_of_a_long_text_is_shown(
        #[case] text: &str,
        #[case] max: usize,
        #[case] expected: &str,
    ) {
        assert_eq!(tail(text, max), expected);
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
