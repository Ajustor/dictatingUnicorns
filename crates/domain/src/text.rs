//! Words of a transcript, with the punctuation Whisper put around them.

/// One word of a transcript, as Whisper wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token {
    /// The white space before the word in the transcript (empty for the
    /// first word).
    pub space: String,
    /// The punctuation before the word (« ( », « " »…).
    pub lead: String,
    /// The word itself, from its first to its last letter or digit.
    pub core: String,
    /// The punctuation after the word (« , », « . »…).
    pub trail: String,
    /// `core`, normalized for matching (see [`normalize`]).
    pub norm: String,
}

/// Lower case, typographic apostrophe made straight, accents removed: « À »,
/// « a » and « à » all match the same phrase.
pub(crate) fn normalize(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars().flat_map(char::to_lowercase) {
        match c {
            '’' | 'ʼ' | '‘' => out.push('\''),
            'à' | 'â' | 'ä' | 'á' => out.push('a'),
            'ç' => out.push('c'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'í' => out.push('i'),
            'ô' | 'ö' | 'ó' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'ÿ' => out.push('y'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            other => out.push(other),
        }
    }
    out
}

/// The words of `text`, split on any white space (NBSP included).
pub(crate) fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = text;
    let mut first = true;
    loop {
        let start = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        if start == rest.len() {
            return tokens;
        }
        let space = if first { "" } else { &rest[..start] };
        let word = &rest[start..];
        let end = word.find(char::is_whitespace).unwrap_or(word.len());
        let mut t = token(&word[..end]);
        t.space = space.to_string();
        tokens.push(t);
        rest = &word[end..];
        first = false;
    }
}

/// Splits a word from the punctuation around it.
fn token(raw: &str) -> Token {
    let first = raw.char_indices().find(|(_, c)| c.is_alphanumeric());
    let last = raw.char_indices().rev().find(|(_, c)| c.is_alphanumeric());
    match (first, last) {
        (Some((start, _)), Some((end, c))) => {
            let end = end + c.len_utf8();
            let core = &raw[start..end];
            Token {
                space: String::new(),
                lead: raw[..start].to_string(),
                core: core.to_string(),
                trail: raw[end..].to_string(),
                norm: normalize(core),
            }
        }
        // Punctuation alone (« ? » after a non-breaking space).
        _ => Token {
            space: String::new(),
            lead: String::new(),
            core: String::new(),
            trail: raw.to_string(),
            norm: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("Cellule", "cellule")]
    #[case("À", "a")]
    #[case("précédente", "precedente")]
    #[case("ça", "ca")]
    #[case("d’interrogation", "d'interrogation")]
    #[case("AOÛT", "aout")]
    #[case("zéro", "zero")]
    #[case("Noël", "noel")]
    #[case("cœur", "coeur")]
    fn normalize_folds_case_accents_and_apostrophes(#[case] word: &str, #[case] expected: &str) {
        assert_eq!(normalize(word), expected);
    }

    fn parts(text: &str) -> Vec<(String, String, String)> {
        tokenize(text)
            .into_iter()
            .map(|t| (t.lead, t.core, t.trail))
            .collect()
    }

    fn p(lead: &str, core: &str, trail: &str) -> (String, String, String) {
        (lead.into(), core.into(), trail.into())
    }

    #[test]
    fn tokenize_splits_punctuation_from_words() {
        assert_eq!(
            parts("Cellule suivante."),
            vec![p("", "Cellule", ""), p("", "suivante", ".")]
        );
    }

    #[test]
    fn tokenize_keeps_inner_punctuation_in_the_word() {
        assert_eq!(
            parts("(aujourd'hui, 12,5 €)"),
            vec![
                p("(", "aujourd'hui", ","),
                p("", "12,5", ""),
                p("", "", "€)")
            ]
        );
    }

    #[test]
    fn tokenize_splits_on_non_breaking_spaces() {
        assert_eq!(
            parts("1\u{a0}200\u{202f}?"),
            vec![p("", "1", ""), p("", "200", ""), p("", "", "?")]
        );
    }

    #[test]
    fn tokenize_normalizes_each_word() {
        let norms: Vec<String> = tokenize("Efface ÇA.").into_iter().map(|t| t.norm).collect();
        assert_eq!(norms, ["efface", "ca"]);
    }

    #[test]
    fn tokenize_keeps_the_space_before_each_word() {
        let spaces: Vec<String> = tokenize("  ça va\u{a0}?")
            .into_iter()
            .map(|t| t.space)
            .collect();
        assert_eq!(spaces, ["", " ", "\u{a0}"]);
    }

    #[rstest]
    #[case("")]
    #[case("   \u{a0} ")]
    fn tokenize_of_blank_text_is_empty(#[case] text: &str) {
        assert!(tokenize(text).is_empty());
    }
}
