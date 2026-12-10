//! Whisper's hallucinations: sentences it invents on silence or noise,
//! learned from the subtitles it was trained on. A sentence is dropped only
//! when it is one of them as a whole, never because it contains one.

/// Known inventions, as Whisper writes them in French.
const KNOWN: &[&str] = &[
    "Sous-titres réalisés par la communauté d'Amara.org",
    "Sous-titres réalisés para la communauté d'Amara.org",
    "Sous-titres par la communauté d'Amara.org",
    "Sous-titrage ST' 501",
    "Sous-titrage Société Radio-Canada",
    "Sous-titrage MFP",
    "Merci d'avoir regardé cette vidéo",
    "Merci d'avoir regardé",
    "Abonnez-vous à la chaîne",
    "N'oubliez pas de vous abonner",
];

/// `text` without the sentences that are known hallucinations.
pub fn without_hallucinations(text: &str) -> String {
    let sentences = sentences(text);
    let kept: Vec<&str> = sentences
        .iter()
        .copied()
        .filter(|sentence| !is_known(sentence))
        .collect();
    if kept.len() == sentences.len() {
        return text.to_string();
    }
    kept.concat().trim().to_string()
}

/// `text` cut after each run of `.`, `!`, `?` or `…` followed by a space
/// or the end, each sentence keeping the spaces before it. « Amara.org »
/// stays whole.
fn sentences(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        match chars.peek() {
            Some((next, n)) if n.is_whitespace() => {
                sentences.push(&text[start..*next]);
                start = *next;
            }
            None => {
                sentences.push(&text[start..]);
                start = text.len();
            }
            Some(_) => {}
        }
    }
    if start < text.len() {
        sentences.push(&text[start..]);
    }
    sentences
}

/// Letters and digits only, folded: what is left once punctuation, music
/// notes and brackets are gone.
fn key(text: &str) -> String {
    let folded = crate::text::normalize(text);
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_known(sentence: &str) -> bool {
    let key = key(sentence);
    !key.is_empty() && KNOWN.iter().any(|known| self::key(known) == key) || is_sound_label(sentence)
}

/// What Whisper writes for a sound instead of words: « [Musique] »,
/// « (Rires) », « ♪ … ♪ ». Nobody dictates brackets around a whole
/// sentence or music notes.
fn is_sound_label(sentence: &str) -> bool {
    let trimmed = sentence.trim().trim_end_matches(['.', '!', '?', '…']);
    let notes = |c: char| matches!(c, '♪' | '♫' | '♬');
    let bracketed = |open: char, close: char| {
        trimmed.starts_with(open)
            && trimmed.ends_with(close)
            && trimmed[open.len_utf8()..].find([close])
                == Some(trimmed.len() - open.len_utf8() - close.len_utf8())
    };
    !trimmed.is_empty()
        && (trimmed.starts_with(notes)
            || trimmed.chars().all(|c| notes(c) || c.is_whitespace())
            || bracketed('[', ']')
            || bracketed('(', ')'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("Sous-titres réalisés par la communauté d'Amara.org")]
    #[case("Sous-titres réalisés par la communauté d'Amara.org.")]
    #[case(" sous-titres réalisés par la communauté d’Amara.org")]
    #[case("Sous-titrage ST' 501")]
    #[case("Merci d'avoir regardé cette vidéo !")]
    #[case("[Musique]")]
    #[case("♪ Musique ♪")]
    #[case("(Rires)")]
    #[case("♪♪")]
    fn a_lone_hallucination_leaves_nothing(#[case] text: &str) {
        assert_eq!(without_hallucinations(text), "");
    }

    #[test]
    fn a_trailing_hallucination_is_dropped() {
        assert_eq!(
            without_hallucinations(
                "Bonjour à tous. Sous-titres réalisés par la communauté d'Amara.org"
            ),
            "Bonjour à tous."
        );
    }

    #[rstest]
    #[case("Merci d'avoir regardé le dossier de Martin.")]
    #[case("La musique adoucit les mœurs.")]
    #[case("Abonnez-vous à la chaîne, dit-il.")]
    #[case("Bonjour, cellule suivante, douze virgule cinq")]
    #[case("Musique")]
    #[case("Musique (classique)")]
    fn real_sentences_are_kept_whole(#[case] text: &str) {
        assert_eq!(without_hallucinations(text), text);
    }

    #[test]
    fn sentences_around_a_hallucination_keep_their_spacing() {
        assert_eq!(
            without_hallucinations("Un. Merci d'avoir regardé ! Deux."),
            "Un. Deux."
        );
    }

    #[test]
    fn every_known_hallucination_is_dropped() {
        for known in KNOWN {
            assert_eq!(without_hallucinations(known), "", "{known}");
        }
    }
}
