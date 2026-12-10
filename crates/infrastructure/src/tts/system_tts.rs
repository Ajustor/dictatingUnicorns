//! `SpeechSynthesizer` with the `tts` crate: WinRT/SAPI on Windows,
//! AVFoundation on macOS, speech-dispatcher on Linux. A French voice is
//! chosen when the system has one.

use application::errors::TtsError;
use application::ports::SpeechSynthesizer;
use tts::Tts;

/// The voice to use among those whose languages are given (« fr-FR »…):
/// French from France first, then any French; `None` keeps the system's.
pub fn french_voice(languages: &[String]) -> Option<usize> {
    let lower: Vec<String> = languages.iter().map(|l| l.to_lowercase()).collect();
    lower
        .iter()
        .position(|l| l == "fr-fr")
        .or_else(|| lower.iter().position(|l| l == "fr" || l.starts_with("fr-")))
}

pub struct SystemTts {
    tts: Tts,
}

impl SystemTts {
    pub fn new() -> Result<Self, TtsError> {
        let mut tts = Tts::default().map_err(|e| TtsError::Engine(e.to_string()))?;
        match tts.voices() {
            Ok(voices) => {
                let languages: Vec<String> =
                    voices.iter().map(|v| v.language().to_string()).collect();
                match french_voice(&languages).and_then(|i| voices.get(i)) {
                    Some(voice) => {
                        if let Err(e) = tts.set_voice(voice) {
                            log::warn!("voix française refusée : {e}");
                        }
                    }
                    None => log::warn!("aucune voix française : voix du système"),
                }
            }
            Err(e) => log::warn!("voix introuvables : {e}"),
        }
        Ok(Self { tts })
    }
}

impl SpeechSynthesizer for SystemTts {
    fn speak(&mut self, text: &str) -> Result<(), TtsError> {
        log::info!("lecture à voix haute : {} caractères", text.chars().count());
        // Interrupts what was being read: the last request wins.
        self.tts
            .speak(text, true)
            .map(|_| ())
            .map_err(|e| TtsError::Engine(e.to_string()))
    }

    fn stop(&mut self) {
        if let Err(e) = self.tts.stop() {
            log::warn!("arrêt de la lecture : {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn langs(list: &[&str]) -> Vec<String> {
        list.iter().map(|l| (*l).to_string()).collect()
    }

    #[rstest]
    #[case(&["en-US", "fr-CA", "fr-FR"], Some(2))]
    #[case(&["en-US", "fr-CA"], Some(1))]
    #[case(&["en-US", "FR-fr"], Some(1))]
    #[case(&["en-US", "fy-NL"], None)]
    #[case(&[], None)]
    fn a_french_voice_is_preferred(#[case] list: &[&str], #[case] expected: Option<usize>) {
        assert_eq!(french_voice(&langs(list)), expected);
    }

    #[test]
    #[ignore = "parle à voix haute"]
    fn the_system_reads_aloud() {
        let mut tts = SystemTts::new().expect("voix");
        tts.speak("Bonjour, je suis la licorne qui lit.")
            .expect("lu");
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}
