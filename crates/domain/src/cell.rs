//! Spreadsheet cells said aloud: « cellule B12 », « va en D4 ».

use crate::numbers::read_number;
use crate::text::Token;

/// The phrases that lead to a cell, normalized (see `text::normalize`).
const TO_A_CELL: &[&[&str]] = &[
    &["cellule"],
    &["va", "en"],
    &["va", "a"],
    &["va", "a", "la", "cellule"],
    &["aller", "en"],
    &["aller", "a"],
    &["aller", "a", "la", "cellule"],
    // What Whisper often writes for « aller ».
    &["allez", "en"],
    &["allez", "a"],
    &["allez", "a", "la", "cellule"],
    &["atteindre"],
];

/// The most letters a column has (`XFD`, the last one in Excel).
const COLUMN_LETTERS: usize = 3;

/// A cell to reach, and how many words said it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Jump {
    /// In capitals: `B12`.
    pub reference: String,
    pub words: usize,
}

/// The jump that starts `tokens`, if any: a phrase of [`TO_A_CELL`], then
/// a cell reference.
pub(crate) fn read_jump(tokens: &[Token]) -> Option<Jump> {
    TO_A_CELL
        .iter()
        .filter_map(|phrase| {
            let lead = phrase.len();
            let said = tokens.get(..lead)?;
            if !said.iter().zip(phrase.iter()).all(|(t, w)| t.norm == *w) {
                return None;
            }
            let (reference, used) = read_reference(&tokens[lead..])?;
            Some(Jump {
                reference,
                words: lead + used,
            })
        })
        .max_by_key(|jump| jump.words)
}

/// The cell reference that starts `tokens` and how many words it took:
/// `B12`, `b12` or `B-12` in one word, `B 12` or `C douze` in two or more.
pub(crate) fn read_reference(tokens: &[Token]) -> Option<(String, usize)> {
    let first = tokens.first()?;
    let core = first.core.replace('-', "");
    let letters: String = core.chars().take_while(char::is_ascii_alphabetic).collect();
    if letters.is_empty() || letters.len() > COLUMN_LETTERS {
        return None;
    }
    let digits = &core[letters.len()..];
    if !digits.is_empty() {
        return reference(&letters, digits).map(|r| (r, 1));
    }
    let row = read_number(&tokens[1..], ',')?;
    reference(&letters, &row.digits).map(|r| (r, 1 + row.words))
}

/// `letters` then `row`, if `row` is a row number (digits, not 0).
fn reference(letters: &str, row: &str) -> Option<String> {
    let is_row =
        !row.is_empty() && row.chars().all(|c| c.is_ascii_digit()) && !row.starts_with('0');
    is_row.then(|| format!("{}{row}", letters.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tokenize;
    use rstest::rstest;

    #[rstest]
    #[case("B12", Some(("B12", 1)))]
    #[case("xfd1048576", Some(("XFD1048576", 1)))]
    #[case("B 12 puis", Some(("B12", 2)))]
    #[case("C vingt-trois", Some(("C23", 2)))]
    #[case("B0", None)]
    #[case("B", None)]
    #[case("12", None)]
    #[case("ABCD4", None)]
    #[case("B12,5", None)]
    #[case("é12", None)]
    fn references_are_read(#[case] said: &str, #[case] expected: Option<(&str, usize)>) {
        let read = read_reference(&tokenize(said));
        assert_eq!(read, expected.map(|(r, n)| (r.to_string(), n)));
    }
}
