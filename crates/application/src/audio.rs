//! Recorded sound, as the engine wants it.

use std::time::Duration;

/// The sample rate of every clip: what Whisper expects.
pub const SAMPLE_RATE: u32 = 16_000;

/// Mono sound at [`SAMPLE_RATE`], samples from -1 to 1.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioClip {
    pub samples: Vec<f32>,
}

impl AudioClip {
    pub fn new(samples: Vec<f32>) -> Self {
        Self { samples }
    }

    /// Silence of `duration`, for tests and fakes.
    pub fn silence(duration: Duration) -> Self {
        let count = duration.as_secs_f64() * f64::from(SAMPLE_RATE);
        Self::new(vec![0.0; count.round() as usize])
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(SAMPLE_RATE))
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}
