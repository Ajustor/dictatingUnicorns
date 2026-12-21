//! whisper.cpp through whisper-rs, run on the computer. The model is loaded
//! once (several seconds), then each transcription gets a fresh state.

use std::path::Path;

use application::audio::AudioClip;
use application::errors::SttError;
use application::ports::{SpeechToText, SttOptions};
use domain::transcript::Transcript;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

pub struct WhisperStt {
    context: WhisperContext,
}

impl WhisperStt {
    /// Loads the model at `path`.
    pub fn load(path: &Path) -> Result<Self, SttError> {
        let path = path
            .to_str()
            .ok_or_else(|| SttError::Engine("chemin du modèle illisible".into()))?;
        log::info!("chargement du modèle : {path}");
        let context = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .map_err(|e| SttError::Engine(e.to_string()))?;
        Ok(Self { context })
    }
}

/// The threads given to whisper.cpp: the cores, at most 8.
fn threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get().min(8) as i32)
        .unwrap_or(4)
}

impl SpeechToText for WhisperStt {
    fn transcribe(&self, clip: &AudioClip, options: &SttOptions) -> Result<Transcript, SttError> {
        log::info!(
            "transcription de {} ms de son sur {} threads",
            clip.duration().as_millis(),
            threads()
        );
        let started = std::time::Instant::now();
        let mut state = self
            .context
            .create_state()
            .map_err(|e| SttError::Engine(e.to_string()))?;
        let prepared = started.elapsed();
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(&options.language));
        params.set_n_threads(threads());
        params.set_no_context(true);
        params.set_no_timestamps(true);
        params.set_suppress_blank(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        if let Some(previous) = &options.previous {
            params.set_initial_prompt(previous);
        }
        log::info!("état prêt, calcul whisper.cpp");
        state
            .full(params, &clip.samples)
            .map_err(|e| SttError::Engine(e.to_string()))?;
        let mut text = String::new();
        for segment in state.as_iter() {
            let part = segment
                .to_str_lossy()
                .map_err(|e| SttError::Engine(e.to_string()))?;
            text.push_str(&part);
        }
        log::info!(
            "transcription : {} ms pour {} ms de son (dont {} ms de préparation)",
            started.elapsed().as_millis(),
            clip.duration().as_millis(),
            prepared.as_millis()
        );
        Ok(Transcript {
            text: text.trim().to_string(),
            language: options.language.clone(),
            duration: clip.duration(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a real model: `DICTATING_UNICORNS_MODEL=…/ggml-small.bin cargo
    /// test -p infrastructure -- --ignored`.
    #[test]
    #[ignore = "needs a Whisper model on disk"]
    fn silence_gives_little_or_no_text() {
        let Ok(path) = std::env::var("DICTATING_UNICORNS_MODEL") else {
            panic!("set DICTATING_UNICORNS_MODEL to a ggml model");
        };
        let stt = WhisperStt::load(Path::new(&path)).expect("model loads");
        let clip = AudioClip::silence(std::time::Duration::from_secs(2));
        let transcript = stt
            .transcribe(&clip, &SttOptions::default())
            .expect("transcribes");
        assert_eq!(transcript.language, "fr");
        assert!(transcript.text.len() < 80, "{:?}", transcript.text);
    }

    /// A sentence recorded as raw 16 kHz mono 16-bit PCM, e.g. by a speech
    /// synthesizer: `DICTATING_UNICORNS_SAMPLE=…/phrase.raw` with the model.
    #[test]
    #[ignore = "needs a Whisper model and a recorded sentence"]
    fn a_french_sentence_is_transcribed() {
        let (Ok(model), Ok(sample)) = (
            std::env::var("DICTATING_UNICORNS_MODEL"),
            std::env::var("DICTATING_UNICORNS_SAMPLE"),
        ) else {
            panic!("set DICTATING_UNICORNS_MODEL and DICTATING_UNICORNS_SAMPLE");
        };
        let bytes = std::fs::read(sample).expect("sample readable");
        let samples = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect();
        let stt = WhisperStt::load(Path::new(&model)).expect("model loads");
        let clip = AudioClip::new(samples);
        // A prompt to try, e.g. a vocabulary: DICTATING_UNICORNS_PROMPT.
        let options = SttOptions {
            previous: std::env::var("DICTATING_UNICORNS_PROMPT").ok(),
            ..SttOptions::default()
        };
        let started = std::time::Instant::now();
        let transcript = stt.transcribe(&clip, &options).expect("transcribes");
        println!("première : {:?}", started.elapsed());
        let started = std::time::Instant::now();
        stt.transcribe(&clip, &SttOptions::default())
            .expect("transcribes");
        println!("seconde : {:?}", started.elapsed());
        println!("transcription : {:?}", transcript.text);
        assert!(
            transcript.text.to_lowercase().contains("licorne"),
            "{:?}",
            transcript.text
        );
    }
}
