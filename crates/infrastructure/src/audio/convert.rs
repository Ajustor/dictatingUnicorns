//! From what the microphone gives (often 44.1 or 48 kHz, stereo) to what
//! Whisper wants: mono, 16 kHz.

use application::audio::SAMPLE_RATE;
use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

/// The average of the channels of each frame.
pub fn to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels == 0 {
        return Vec::new();
    }
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Resamples a recording to 16 kHz as it comes, piece by piece, keeping
/// its state between pieces so the joins stay clean.
pub struct StreamResampler {
    /// `None` at 16 kHz already, or if rubato refused the rate.
    inner: Option<Fft<f32>>,
    passthrough: bool,
    rate: u32,
    /// Input waiting for a whole block.
    pending: Vec<f32>,
    /// Input frames received, output frames given, in this recording.
    received: usize,
    given: usize,
    /// The filter's delay, still to drop from the output's start.
    to_skip: usize,
}

/// The input block rubato works on.
const BLOCK: usize = 1024;

impl StreamResampler {
    pub fn new(rate: u32) -> Self {
        let passthrough = rate == SAMPLE_RATE;
        let inner = if passthrough {
            None
        } else {
            Fft::<f32>::new(
                rate as usize,
                SAMPLE_RATE as usize,
                BLOCK,
                1,
                FixedSync::Input,
            )
            .map_err(|e| log::error!("rééchantillonnage impossible de {rate} Hz : {e}"))
            .ok()
        };
        let to_skip = inner.as_ref().map_or(0, |r| r.output_delay());
        Self {
            inner,
            passthrough,
            rate,
            pending: Vec::new(),
            received: 0,
            given: 0,
            to_skip,
        }
    }

    /// More sound at the recording's rate; what is ready at 16 kHz.
    pub fn push(&mut self, mono: &[f32]) -> Vec<f32> {
        if self.passthrough {
            return mono.to_vec();
        }
        self.received += mono.len();
        self.pending.extend_from_slice(mono);
        let mut out = Vec::new();
        while self.pending.len() >= BLOCK {
            let block: Vec<f32> = self.pending.drain(..BLOCK).collect();
            out.extend(self.block(&block));
        }
        out
    }

    /// The end of the recording: the rest at 16 kHz, then a fresh start.
    pub fn finish(&mut self) -> Vec<f32> {
        if self.passthrough {
            return Vec::new();
        }
        let expected =
            (self.received as u64 * u64::from(SAMPLE_RATE)).div_ceil(u64::from(self.rate)) as usize;
        let mut out = Vec::new();
        // Silence pushes the last samples out of the filter.
        for _ in 0..8 {
            if self.given >= expected || self.inner.is_none() {
                break;
            }
            let mut block = std::mem::take(&mut self.pending);
            block.resize(BLOCK, 0.0);
            out.extend(self.block(&block));
        }
        let extra = self.given.saturating_sub(expected);
        out.truncate(out.len().saturating_sub(extra));
        *self = Self::new(self.rate);
        out
    }

    /// One block through rubato, its delay dropped.
    fn block(&mut self, block: &[f32]) -> Vec<f32> {
        let Some(resampler) = &mut self.inner else {
            return Vec::new();
        };
        let resampled = InterleavedSlice::new(block, 1, block.len())
            .map_err(|e| e.to_string())
            .and_then(|input| resampler.process(&input, None).map_err(|e| e.to_string()));
        let mut data = match resampled {
            Ok(output) => output.take_data(),
            Err(e) => {
                log::warn!("rééchantillonnage : {e}");
                return Vec::new();
            }
        };
        let skipped = self.to_skip.min(data.len());
        data.drain(..skipped);
        self.to_skip -= skipped;
        self.given += data.len();
        data
    }
}

/// `mono` at `rate`, resampled to 16 kHz.
pub fn to_whisper_rate(mono: &[f32], rate: u32) -> Vec<f32> {
    let mut resampler = StreamResampler::new(rate);
    let mut out = resampler.push(mono);
    out.extend(resampler.finish());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn stereo_frames_are_averaged() {
        assert_eq!(
            to_mono(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2),
            vec![0.5, 0.5, 0.0]
        );
    }

    #[test]
    fn mono_stays_as_is() {
        assert_eq!(to_mono(&[0.1, 0.2], 1), vec![0.1, 0.2]);
    }

    #[test]
    fn an_incomplete_last_frame_is_dropped() {
        assert_eq!(to_mono(&[1.0, 1.0, 0.5], 2), vec![1.0]);
    }

    #[test]
    fn no_channel_gives_nothing() {
        assert_eq!(to_mono(&[1.0, 1.0], 0), Vec::<f32>::new());
    }

    #[rstest]
    #[case(48_000)]
    #[case(44_100)]
    #[case(32_000)]
    fn one_second_lasts_one_second_at_16_khz(#[case] rate: u32) {
        let second = vec![0.0; rate as usize];
        let out = to_whisper_rate(&second, rate);
        let expected = SAMPLE_RATE as usize;
        assert!(
            out.len().abs_diff(expected) <= expected / 100,
            "{rate} Hz gave {} samples",
            out.len()
        );
    }

    #[test]
    fn sixteen_khz_is_kept_untouched() {
        let samples = vec![0.25; 1600];
        assert_eq!(to_whisper_rate(&samples, SAMPLE_RATE), samples);
    }

    #[test]
    fn a_tone_keeps_its_loudness() {
        // A 440 Hz tone at 48 kHz: still a tone of the same amplitude.
        let tone: Vec<f32> = (0..48_000)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5)
            .collect();
        let out = to_whisper_rate(&tone, 48_000);
        let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!((0.45..=0.55).contains(&peak), "peak {peak}");
    }

    fn tone(rate: u32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5)
            .collect()
    }

    #[rstest]
    #[case(48_000, 4800)]
    #[case(48_000, 333)]
    #[case(44_100, 1000)]
    fn piece_by_piece_gives_the_same_sound_as_at_once(#[case] rate: u32, #[case] piece: usize) {
        let sound = tone(rate, 1.3);
        let mut whole = StreamResampler::new(rate);
        let mut at_once = whole.push(&sound);
        at_once.extend(whole.finish());

        let mut streamed = StreamResampler::new(rate);
        let mut pieces: Vec<f32> = Vec::new();
        for chunk in sound.chunks(piece) {
            pieces.extend(streamed.push(chunk));
        }
        pieces.extend(streamed.finish());
        assert_eq!(pieces.len(), at_once.len());
        let worst = pieces
            .iter()
            .zip(&at_once)
            .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(worst < 1e-4, "worst difference {worst}");
    }

    #[test]
    fn the_stream_keeps_the_length() {
        let mut resampler = StreamResampler::new(48_000);
        let mut out = resampler.push(&tone(48_000, 2.0));
        out.extend(resampler.finish());
        assert_eq!(out.len(), 32_000);
    }

    #[test]
    fn sixteen_khz_streams_through() {
        let mut resampler = StreamResampler::new(SAMPLE_RATE);
        assert_eq!(resampler.push(&[0.1, 0.2]), vec![0.1, 0.2]);
        assert_eq!(resampler.finish(), Vec::<f32>::new());
    }

    #[test]
    fn the_resampler_starts_afresh_after_finish() {
        let mut resampler = StreamResampler::new(48_000);
        let mut first = resampler.push(&tone(48_000, 0.5));
        first.extend(resampler.finish());
        let mut second = resampler.push(&tone(48_000, 0.5));
        second.extend(resampler.finish());
        assert_eq!(first, second);
    }

    #[test]
    fn nothing_recorded_gives_nothing() {
        assert_eq!(to_whisper_rate(&[], 48_000), Vec::<f32>::new());
    }
}
