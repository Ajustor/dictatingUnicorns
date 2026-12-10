//! From what the microphone gives (often 44.1 or 48 kHz, stereo) to what
//! Whisper wants: mono, 16 kHz.

use application::audio::SAMPLE_RATE;
use audioadapter_buffers::owned::InterleavedOwned;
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

/// `mono` at `rate`, resampled to 16 kHz.
pub fn to_whisper_rate(mono: &[f32], rate: u32) -> Vec<f32> {
    if rate == SAMPLE_RATE || mono.is_empty() {
        return mono.to_vec();
    }
    let resampled = Fft::<f32>::new(
        rate as usize,
        SAMPLE_RATE as usize,
        1024,
        1,
        FixedSync::Both,
    )
    .ok()
    .and_then(|mut resampler| {
        let input = InterleavedOwned::new_from(mono.to_vec(), 1, mono.len()).ok()?;
        resampler.process_all(&input, mono.len(), None).ok()
    });
    match resampled {
        Some(output) => output.take_data(),
        None => {
            log::warn!("rééchantillonnage impossible de {rate} Hz, son ignoré");
            Vec::new()
        }
    }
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

    #[test]
    fn nothing_recorded_gives_nothing() {
        assert_eq!(to_whisper_rate(&[], 48_000), Vec::<f32>::new());
    }
}
