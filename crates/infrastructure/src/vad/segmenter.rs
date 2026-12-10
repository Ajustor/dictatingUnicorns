//! Cuts a stream of 32 ms frames into segments of speech, from each frame's
//! probability of being speech (Silero's). Pure: no model here.

/// 512 samples at 16 kHz: the only frame Silero takes.
pub const FRAME: usize = 512;
/// One frame's length, in milliseconds.
const FRAME_MS: usize = 32;

/// When a segment opens and closes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmenterConfig {
    /// Probability from which a frame opens a segment.
    pub open: f32,
    /// Probability under which a frame counts as silence once open.
    pub close: f32,
    /// Silence that ends a segment.
    pub pause_ms: usize,
    /// Kept before the first speech frame and after the last.
    pub padding_ms: usize,
    /// Shorter segments are dropped: a click, a breath.
    pub min_speech_ms: usize,
    /// Longer segments are cut: Whisper reads 30 s at most.
    pub max_ms: usize,
}

impl Default for SegmenterConfig {
    fn default() -> Self {
        Self {
            open: 0.5,
            close: 0.35,
            pause_ms: 700,
            padding_ms: 200,
            min_speech_ms: 250,
            max_ms: 25_000,
        }
    }
}

pub struct Segmenter {
    config: SegmenterConfig,
    /// The last frames of silence, kept as the next segment's padding.
    before: std::collections::VecDeque<Vec<f32>>,
    /// The segment under way.
    open: Option<Open>,
}

struct Open {
    frames: Vec<Vec<f32>>,
    /// Frames of speech in it.
    speech: usize,
    /// Frames of silence since the last speech frame.
    silent: usize,
}

/// Milliseconds, in whole frames.
fn frames(ms: usize) -> usize {
    ms / FRAME_MS
}

impl Segmenter {
    pub fn new(config: SegmenterConfig) -> Self {
        Self {
            config,
            before: std::collections::VecDeque::new(),
            open: None,
        }
    }

    /// One frame and its probability; a segment if this frame ended one.
    pub fn push(&mut self, frame: &[f32], probability: f32) -> Option<Vec<f32>> {
        let padding = frames(self.config.padding_ms);
        let Some(open) = &mut self.open else {
            if probability >= self.config.open {
                let mut frames: Vec<Vec<f32>> = self.before.drain(..).collect();
                frames.push(frame.to_vec());
                self.open = Some(Open {
                    frames,
                    speech: 1,
                    silent: 0,
                });
            } else {
                self.before.push_back(frame.to_vec());
                if self.before.len() > padding {
                    self.before.pop_front();
                }
            }
            return None;
        };
        open.frames.push(frame.to_vec());
        if probability >= self.config.close {
            open.speech += 1;
            open.silent = 0;
        } else {
            open.silent += 1;
        }
        let paused = open.silent >= frames(self.config.pause_ms);
        let too_long = open.frames.len() >= frames(self.config.max_ms);
        if paused || too_long {
            return self.close();
        }
        None
    }

    /// The end of the sound: the segment under way, if long enough.
    pub fn finish(&mut self) -> Option<Vec<f32>> {
        let segment = self.close();
        self.before.clear();
        segment
    }

    /// Ends the segment under way, trimmed to its padding after the last
    /// speech; `None` if there was none or it was too short.
    fn close(&mut self) -> Option<Vec<f32>> {
        let open = self.open.take()?;
        if open.speech < frames(self.config.min_speech_ms) {
            return None;
        }
        let extra = open.silent.saturating_sub(frames(self.config.padding_ms));
        let kept = open.frames.len() - extra;
        Some(open.frames[..kept].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEECH: f32 = 0.9;
    const SILENCE: f32 = 0.05;

    /// Frames of `ms` milliseconds, each filled with its own index so the
    /// segment's content can be checked.
    struct Feed {
        segmenter: Segmenter,
        next: usize,
        out: Vec<Vec<f32>>,
    }

    impl Feed {
        fn new() -> Self {
            Self {
                segmenter: Segmenter::new(SegmenterConfig::default()),
                next: 0,
                out: Vec::new(),
            }
        }

        fn frames(&mut self, ms: usize, probability: f32) -> &mut Self {
            for _ in 0..ms / FRAME_MS {
                let frame = vec![self.next as f32; FRAME];
                self.next += 1;
                self.out.extend(self.segmenter.push(&frame, probability));
            }
            self
        }

        fn finish(&mut self) -> Vec<Vec<f32>> {
            self.out.extend(self.segmenter.finish());
            std::mem::take(&mut self.out)
        }
    }

    /// The frames' indices in a segment.
    fn indices(segment: &[f32]) -> Vec<usize> {
        let mut ids: Vec<usize> = segment.chunks(FRAME).map(|f| f[0] as usize).collect();
        ids.dedup();
        ids
    }

    #[test]
    fn silence_gives_no_segment() {
        assert!(Feed::new().frames(3200, SILENCE).finish().is_empty());
    }

    #[test]
    fn speech_is_kept_with_its_padding() {
        // 32 frames of silence, 32 of speech (1 s), silence to the end.
        let segments = Feed::new()
            .frames(1024, SILENCE)
            .frames(1024, SPEECH)
            .frames(1024, SILENCE)
            .finish();
        assert_eq!(segments.len(), 1);
        // 200 ms of padding: 6 frames on each side.
        assert_eq!(indices(&segments[0]), (26..70).collect::<Vec<_>>());
    }

    #[test]
    fn a_pause_closes_the_segment_at_once() {
        let mut feed = Feed::new();
        feed.frames(1024, SPEECH).frames(800, SILENCE);
        assert_eq!(feed.out.len(), 1, "closed before the sound ends");
    }

    #[test]
    fn a_short_pause_does_not_split() {
        let segments = Feed::new()
            .frames(640, SPEECH)
            .frames(320, SILENCE)
            .frames(640, SPEECH)
            .finish();
        assert_eq!(segments.len(), 1);
    }

    #[test]
    fn two_sentences_make_two_segments() {
        let segments = Feed::new()
            .frames(960, SPEECH)
            .frames(1500, SILENCE)
            .frames(960, SPEECH)
            .finish();
        assert_eq!(segments.len(), 2);
    }

    #[test]
    fn a_click_is_dropped() {
        let segments = Feed::new()
            .frames(64, SPEECH)
            .frames(2000, SILENCE)
            .finish();
        assert!(segments.is_empty());
    }

    #[test]
    fn a_hesitation_between_open_and_close_keeps_the_segment_open() {
        let segments = Feed::new()
            .frames(640, SPEECH)
            .frames(1500, 0.4)
            .frames(640, SPEECH)
            .finish();
        assert_eq!(segments.len(), 1);
    }

    #[test]
    fn a_long_monologue_is_cut_under_thirty_seconds() {
        let segments = Feed::new().frames(40_000, SPEECH).finish();
        assert_eq!(segments.len(), 2);
        assert!(segments.iter().all(|s| s.len() <= 25_000 * 16 + 2 * FRAME));
    }

    #[test]
    fn speech_up_to_the_end_is_kept_by_finish() {
        let segments = Feed::new()
            .frames(320, SILENCE)
            .frames(640, SPEECH)
            .finish();
        assert_eq!(segments.len(), 1);
        assert_eq!(indices(&segments[0]), (4..30).collect::<Vec<_>>());
    }

    #[test]
    fn the_segmenter_starts_afresh_after_finish() {
        let mut feed = Feed::new();
        feed.frames(640, SPEECH);
        assert_eq!(feed.finish().len(), 1);
        assert!(feed.frames(640, SILENCE).finish().is_empty());
    }
}
