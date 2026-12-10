//! A simple detector by loudness, until Silero comes with milestone 5: it
//! trims the silence before and after the speech, and finds none in a
//! silent clip.

use application::audio::{AudioClip, SAMPLE_RATE};
use application::ports::VoiceDetector;

/// Loudness (RMS over 30 ms) above which a window is speech.
const THRESHOLD: f32 = 0.01;
/// Kept around the speech so the first and last sounds are not cut.
const MARGIN_MS: usize = 200;

/// It needs the whole recording: it gives its one segment at the end.
#[derive(Debug, Default)]
pub struct EnergyDetector {
    sound: Vec<f32>,
}

impl VoiceDetector for EnergyDetector {
    fn feed(&mut self, sound: &AudioClip) -> Vec<AudioClip> {
        self.sound.extend_from_slice(&sound.samples);
        Vec::new()
    }

    fn finish(&mut self) -> Vec<AudioClip> {
        let clip = AudioClip::new(std::mem::take(&mut self.sound));
        trimmed(&clip)
    }
}

/// `clip` without the silence before and after the speech.
fn trimmed(clip: &AudioClip) -> Vec<AudioClip> {
    let window = SAMPLE_RATE as usize * 30 / 1000;
    let loud = |chunk: &[f32]| {
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        rms > THRESHOLD
    };
    let windows: Vec<&[f32]> = clip.samples.chunks(window).collect();
    let (Some(first), Some(last)) = (
        windows.iter().position(|w| loud(w)),
        windows.iter().rposition(|w| loud(w)),
    ) else {
        return Vec::new();
    };
    let margin = SAMPLE_RATE as usize * MARGIN_MS / 1000;
    let start = (first * window).saturating_sub(margin);
    let end = ((last + 1) * window + margin).min(clip.samples.len());
    vec![AudioClip::new(clip.samples[start..end].to_vec())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn tone(duration_ms: usize) -> Vec<f32> {
        let count = SAMPLE_RATE as usize * duration_ms / 1000;
        (0..count)
            .map(|i| (i as f32 * 300.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin() * 0.3)
            .collect()
    }

    fn silence(duration_ms: usize) -> Vec<f32> {
        vec![0.0; SAMPLE_RATE as usize * duration_ms / 1000]
    }

    #[test]
    fn a_silent_clip_has_no_speech() {
        let clip = AudioClip::silence(Duration::from_secs(2));
        assert!(EnergyDetector::default().segments(&clip).is_empty());
    }

    #[test]
    fn silence_around_the_speech_is_trimmed_with_a_margin() {
        let mut samples = silence(1000);
        samples.extend(tone(1000));
        samples.extend(silence(1000));
        let segments = EnergyDetector::default().segments(&AudioClip::new(samples));
        assert_eq!(segments.len(), 1);
        let kept = segments[0].duration().as_millis();
        assert!((1300..=1500).contains(&kept), "kept {kept} ms");
    }

    #[test]
    fn speech_from_start_to_end_is_kept_whole() {
        let clip = AudioClip::new(tone(800));
        let segments = EnergyDetector::default().segments(&clip);
        assert_eq!(segments, vec![clip]);
    }

    #[test]
    fn an_empty_clip_has_no_speech() {
        assert!(EnergyDetector::default()
            .segments(&AudioClip::default())
            .is_empty());
    }
}
