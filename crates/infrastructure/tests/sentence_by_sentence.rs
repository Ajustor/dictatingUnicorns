//! Silero then Whisper on a real recording, segment by segment, as the
//! dictation does: `DICTATING_UNICORNS_MODEL=…/ggml-small.bin
//! DICTATING_UNICORNS_SAMPLE=…/phrase.raw cargo test -p infrastructure
//! --test sentence_by_sentence -- --ignored --nocapture`.

use std::path::Path;

use application::audio::AudioClip;
use application::ports::{SpeechToText, SttOptions, VoiceDetector};
use infrastructure::stt::whisper_stt::WhisperStt;
use infrastructure::vad::silero::SileroVad;

#[test]
#[ignore = "needs a Whisper model and a recording"]
fn each_pause_gives_one_transcript() {
    let (Ok(model), Ok(sample)) = (
        std::env::var("DICTATING_UNICORNS_MODEL"),
        std::env::var("DICTATING_UNICORNS_SAMPLE"),
    ) else {
        panic!("set DICTATING_UNICORNS_MODEL and DICTATING_UNICORNS_SAMPLE");
    };
    let bytes = std::fs::read(sample).expect("recording readable");
    let samples: Vec<f32> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
        .collect();
    let mut vad = SileroVad::new().expect("Silero loads");
    let stt = WhisperStt::load(Path::new(&model)).expect("model loads");
    let mut segments = Vec::new();
    for piece in samples.chunks(1600) {
        segments.extend(vad.feed(&AudioClip::new(piece.to_vec())));
    }
    segments.extend(vad.finish());
    assert!(!segments.is_empty());
    let mut previous: Option<String> = None;
    for segment in &segments {
        let options = SttOptions {
            previous: previous.clone(),
            ..SttOptions::default()
        };
        let transcript = stt.transcribe(segment, &options).expect("transcribes");
        println!("{:?} → {:?}", segment.duration(), transcript.text);
        previous = Some(transcript.text);
    }
}
