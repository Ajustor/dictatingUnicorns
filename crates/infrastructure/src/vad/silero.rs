//! Silero VAD v5, run on the computer with ONNX Runtime: the probability
//! of speech of each 32 ms frame, cut into segments by the segmenter.

use application::audio::{AudioClip, SAMPLE_RATE};
use application::ports::VoiceDetector;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

use super::segmenter::{Segmenter, SegmenterConfig, FRAME};

/// The model (MIT, see assets/THIRD_PARTY.md), 2 MB.
const MODEL: &[u8] = include_bytes!("../../../../assets/silero_vad.onnx");
/// The size of the model's recurrent state: 2 × 1 × 128.
const STATE: usize = 2 * 128;

pub struct SileroVad {
    session: Session,
    /// Carried from one frame to the next.
    state: Vec<f32>,
    /// The start of a frame not complete yet.
    leftover: Vec<f32>,
    segmenter: Segmenter,
}

impl SileroVad {
    pub fn new() -> Result<Self, String> {
        let session = Session::builder()
            .and_then(|b| b.with_optimization_level(GraphOptimizationLevel::Level3))
            .and_then(|b| b.with_intra_threads(1))
            .and_then(|b| b.with_inter_threads(1))
            .and_then(|b| b.commit_from_memory(MODEL))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            session,
            state: vec![0.0; STATE],
            leftover: Vec::new(),
            segmenter: Segmenter::new(SegmenterConfig::default()),
        })
    }

    /// The probability that `frame` (at most 512 samples, padded with
    /// silence) is speech.
    fn predict(&mut self, frame: &[f32]) -> Result<f32, ort::Error> {
        let mut input = frame.to_vec();
        input.resize(FRAME, 0.0);
        let inputs = ort::inputs![
            Tensor::from_array(([1_usize, FRAME], input))?,
            Tensor::from_array(([2_usize, 1, 128], self.state.clone()))?,
            Tensor::from_array(([0_usize; 0], vec![i64::from(SAMPLE_RATE)]))?,
        ];
        let outputs = self.session.run(inputs)?;
        let (_, state) = outputs["stateN"].try_extract_tensor::<f32>()?;
        self.state = state.to_vec();
        let (_, probability) = outputs["output"].try_extract_tensor::<f32>()?;
        Ok(probability.first().copied().unwrap_or(0.0))
    }

    /// One frame through the model and the segmenter.
    fn frame(&mut self, frame: &[f32]) -> Option<Vec<f32>> {
        // A frame the model cannot read counts as silence.
        let probability = self.predict(frame).unwrap_or_else(|e| {
            log::warn!("Silero : {e}");
            0.0
        });
        self.segmenter.push(frame, probability)
    }
}

impl VoiceDetector for SileroVad {
    fn feed(&mut self, sound: &AudioClip) -> Vec<AudioClip> {
        let mut samples = std::mem::take(&mut self.leftover);
        samples.extend_from_slice(&sound.samples);
        let (frames, rest) = samples.as_chunks::<FRAME>();
        let mut segments = Vec::new();
        for frame in frames {
            segments.extend(self.frame(frame).map(AudioClip::new));
        }
        self.leftover = rest.to_vec();
        segments
    }

    fn finish(&mut self) -> Vec<AudioClip> {
        let mut segments = Vec::new();
        let last = std::mem::take(&mut self.leftover);
        if !last.is_empty() {
            segments.extend(self.frame(&last).map(AudioClip::new));
        }
        segments.extend(self.segmenter.finish().map(AudioClip::new));
        self.state = vec![0.0; STATE];
        segments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// « Bonjour à tous. », 1.5 s of silence, « Cellule suivante. », said by
    /// a French system voice: raw 16 kHz mono 16-bit PCM.
    const TWO_SENTENCES: &[u8] = include_bytes!("../../tests/fixtures/two_sentences.raw");

    fn clip(bytes: &[u8]) -> AudioClip {
        AudioClip::new(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                .collect(),
        )
    }

    #[test]
    fn two_sentences_apart_give_two_segments() {
        let mut vad = SileroVad::new().expect("Silero loads");
        let segments = vad.segments(&clip(TWO_SENTENCES));
        assert_eq!(
            segments.len(),
            2,
            "{:?}",
            segments.iter().map(AudioClip::duration).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_first_sentence_comes_out_before_the_second_starts() {
        let mut vad = SileroVad::new().expect("Silero loads");
        let sound = clip(TWO_SENTENCES);
        // Where « Cellule suivante » starts: after the first sentence and
        // its 1.5 s of silence.
        let second_starts = 29_520 + 24_000;
        // 100 ms pieces, as the worker drains the microphone.
        let mut fed = 0;
        let mut first_out_at = None;
        let mut segments = Vec::new();
        for piece in sound.samples.chunks(1600) {
            fed += piece.len();
            let out = vad.feed(&AudioClip::new(piece.to_vec()));
            if !out.is_empty() && first_out_at.is_none() {
                first_out_at = Some(fed);
            }
            segments.extend(out);
        }
        segments.extend(vad.finish());
        assert_eq!(segments.len(), 2);
        assert!(
            first_out_at.is_some_and(|at| at <= second_starts),
            "first sentence out at {first_out_at:?}"
        );
    }

    #[test]
    fn a_second_recording_starts_afresh() {
        let mut vad = SileroVad::new().expect("Silero loads");
        let sound = clip(TWO_SENTENCES);
        let first = vad.segments(&sound).len();
        assert_eq!(vad.segments(&sound).len(), first);
    }

    #[test]
    fn silence_has_no_speech() {
        let mut vad = SileroVad::new().expect("Silero loads");
        let silence = AudioClip::silence(std::time::Duration::from_secs(2));
        assert!(vad.segments(&silence).is_empty());
    }

    #[test]
    fn a_pure_tone_is_not_speech() {
        let mut vad = SileroVad::new().expect("Silero loads");
        let tone: Vec<f32> = (0..32_000)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.3)
            .collect();
        assert!(vad.segments(&AudioClip::new(tone)).is_empty());
    }
}
