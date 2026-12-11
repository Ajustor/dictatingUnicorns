//! Spreadsheet formulas said aloud: « égal somme de A1 à A5 » →
//! `=SOMME(A1:A5)`.
//!
//! Whisper often writes part of it already (« = B2 + C2 », « =C5-D5 »):
//! the words left are read, the symbols kept, and the spaces removed so the
//! spreadsheet reads a formula.

use crate::numbers::words_to_digits;
use crate::text::{normalize, Token};

/// The functions understood, by their French names (those of a French
/// Excel, LibreOffice Calc or Google Sheets).
const FUNCTIONS: &[(&str, &str)] = &[
    ("somme", "SOMME"),
    ("moyenne", "MOYENNE"),
    // Whisper's spelling, now and then.
    ("moyene", "MOYENNE"),
    ("max", "MAX"),
    ("maximum", "MAX"),
    ("min", "MIN"),
    ("minimum", "MIN"),
    ("nb", "NB"),
    ("nombre", "NB"),
    ("produit", "PRODUIT"),
    ("arrondi", "ARRONDI"),
];

/// The words that open a formula.
const EQUALS: &[&str] = &["egal", "egale", "egaux", "egales"];

/// The most letters a column has (`XFD`).
const COLUMN_LETTERS: usize = 3;

/// Whether `token` opens a formula: « = » or « égal ».
pub(crate) fn opens_formula(token: &Token) -> bool {
    token.lead.starts_with('=')
        || (token.core.is_empty() && token.trail.starts_with('='))
        || EQUALS.contains(&token.norm.as_str())
}

/// The formula said over `tokens`, which open with « = » or « égal ».
pub(crate) fn formula(tokens: &[Token], decimal_separator: char) -> String {
    let said: String = tokens
        .iter()
        .map(|t| format!("{}{}{}{}", t.space, t.lead, t.core, t.trail))
        .collect();
    let said = words_to_digits(&said, decimal_separator);
    let mut writer = Writer::default();
    let pieces = lex(&said);
    let mut k = 0;
    while k < pieces.len() {
        k += writer.piece(&pieces[k..]);
    }
    writer.finish()
}

/// A piece of what was said.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    /// Letters, as written.
    Word(String),
    /// Letters then digits, in one word: `A1`.
    Reference(String),
    /// Digits, with a decimal separator maybe.
    Number(String),
    Symbol(char),
}

fn lex(text: &str) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut pieces = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_alphabetic() {
            let start = i;
            while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '\'') {
                i += 1;
            }
            let letters: String = chars[start..i].iter().collect();
            let digits_end = (i..chars.len())
                .find(|&j| !chars[j].is_ascii_digit())
                .unwrap_or(chars.len());
            let is_column =
                letters.len() <= COLUMN_LETTERS && letters.chars().all(|c| c.is_ascii_alphabetic());
            if digits_end > i && is_column {
                let digits: String = chars[i..digits_end].iter().collect();
                pieces.push(Piece::Reference(format!(
                    "{}{digits}",
                    letters.to_ascii_uppercase()
                )));
                i = digits_end;
            } else {
                pieces.push(Piece::Word(letters));
            }
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let decimal = i + 1 < chars.len()
                && (chars[i] == ',' || chars[i] == '.')
                && chars[i + 1].is_ascii_digit();
            if decimal {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            pieces.push(Piece::Number(chars[start..i].iter().collect()));
        } else {
            pieces.push(Piece::Symbol(c));
            i += 1;
        }
    }
    pieces
}

/// The formula, written piece by piece.
#[derive(Default)]
struct Writer {
    text: String,
    /// Parentheses opened and not closed yet.
    open: usize,
    /// A function's parenthesis was just opened: a written « ( » is the
    /// same one.
    after_function: bool,
    /// Inside the arguments of a function said aloud: an operator closes
    /// them (« somme de A1 à A5 divisé par 2 »).
    in_arguments: bool,
}

impl Writer {
    /// Writes the first of `pieces`, and says how many it used.
    fn piece(&mut self, pieces: &[Piece]) -> usize {
        let after_function = std::mem::take(&mut self.after_function);
        match &pieces[0] {
            Piece::Reference(reference) => self.text.push_str(reference),
            Piece::Number(number) => self.text.push_str(number),
            Piece::Word(word) => return self.word(word, pieces.get(1)),
            Piece::Symbol(symbol) => match symbol {
                '+' | '-' | '*' | '/' => self.operator(*symbol),
                '×' => self.operator('*'),
                '÷' => self.operator('/'),
                '(' if after_function => {}
                '(' => {
                    self.text.push('(');
                    self.open += 1;
                }
                ')' if self.open > 0 => {
                    self.text.push(')');
                    self.open -= 1;
                    self.in_arguments = false;
                }
                ':' => self.text.push(':'),
                ';' => self.text.push(';'),
                ',' if self.open > 0 => self.text.push(';'),
                // « = », the final period, and the rest.
                _ => {}
            },
        }
        1
    }

    /// Writes `word`, maybe with `next`; says how many pieces it used.
    fn word(&mut self, word: &str, next: Option<&Piece>) -> usize {
        let norm = normalize(word);
        if let Some((_, name)) = FUNCTIONS.iter().find(|(said, _)| *said == norm) {
            self.text.push_str(name);
            self.text.push('(');
            self.open += 1;
            self.after_function = true;
            self.in_arguments = true;
            return 1;
        }
        match norm.as_str() {
            "plus" => self.operator('+'),
            "moins" => self.operator('-'),
            "fois" | "x" | "multiplie" | "multiplies" | "multipliee" => self.operator('*'),
            "divise" | "divises" | "divisee" | "sur" => self.operator('/'),
            "et" if self.open > 0 => self.text.push(';'),
            // « à » between two cells: a range. « A » before a number is a
            // column, written apart (« A 5 »).
            "a" | "au" | "jusqu'a" if word != "a" && word != "A" => self.text.push(':'),
            "a" | "au" if !matches!(next, Some(Piece::Number(_))) => self.text.push(':'),
            "de" | "du" | "des" | "d'" | "par" | "et" => {}
            _ if EQUALS.contains(&norm.as_str()) => {}
            _ => {
                if let Some(Piece::Number(row)) = next {
                    let is_column = word.len() <= COLUMN_LETTERS
                        && word.chars().all(|c| c.is_ascii_alphabetic());
                    if is_column {
                        self.text.push_str(&word.to_ascii_uppercase());
                        self.text.push_str(row);
                        return 2;
                    }
                }
                self.text.push_str(&word.to_uppercase());
            }
        }
        1
    }

    /// An operator, after the arguments of a function said aloud.
    fn operator(&mut self, symbol: char) {
        if self.in_arguments && self.open > 0 {
            self.text.push(')');
            self.open -= 1;
            self.in_arguments = false;
        }
        self.text.push(symbol);
    }

    fn finish(mut self) -> String {
        for _ in 0..self.open {
            self.text.push(')');
        }
        format!("={}", self.text)
    }
}
