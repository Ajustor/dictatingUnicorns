//! French numbers spoken in words, written in digits (rule 4): « douze
//! virgule cinq » → `12,5`, « mille deux cents » → `1200`, « trois mars » →
//! `03/03`.

use crate::text::{tokenize, Token};

/// A number (or date) read at the start of some words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    /// In digits, with `decimal_separator` for decimals.
    pub digits: String,
    /// How many words it took.
    pub words: usize,
}

/// The number or date that starts `tokens`, if any.
pub(crate) fn read_number(tokens: &[Token], decimal_separator: char) -> Option<Reading> {
    let atoms = atoms(tokens);
    let (integer, used) = read_integer(&atoms)?;

    if let Some(day) = integer.value() {
        if let Some(month) = month_after(&atoms, used) {
            if (1..=31).contains(&day) {
                return Some(Reading {
                    digits: format!("{day:02}/{month:02}"),
                    words: used + 1,
                });
            }
        }
    }
    if integer == Integer::First {
        return month_after(&atoms, used).map(|month| Reading {
            digits: format!("01/{month:02}"),
            words: used + 1,
        });
    }

    let digits = integer.digits()?;
    if let Some((fraction, more)) = read_fraction(&atoms, used) {
        if integer.is_whole() {
            return Some(Reading {
                digits: format!("{digits}{decimal_separator}{fraction}"),
                words: used + more,
            });
        }
    }
    Some(Reading {
        digits,
        words: used,
    })
}

/// One piece of a word: « quatre-vingt-dix » gives three.
#[derive(Debug, Clone, Copy)]
struct Atom<'a> {
    text: &'a str,
    /// Index of its word in the tokens.
    token: usize,
    /// Whether it ends its word.
    ends_word: bool,
}

/// The pieces of the words that can belong to one number: reading stops at
/// punctuation (« douze, cinq » is two numbers) and at a word without letters.
fn atoms(tokens: &[Token]) -> Vec<Atom<'_>> {
    let mut atoms = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if token.norm.is_empty() || (index > 0 && !token.lead.is_empty()) {
            break;
        }
        let pieces: Vec<&str> = if token.norm.chars().any(|c| c.is_ascii_digit()) {
            vec![token.norm.as_str()]
        } else {
            token.norm.split('-').filter(|p| !p.is_empty()).collect()
        };
        let count = pieces.len();
        for (i, text) in pieces.into_iter().enumerate() {
            atoms.push(Atom {
                text,
                token: index,
                ends_word: i + 1 == count,
            });
        }
        if !token.trail.is_empty() {
            break;
        }
    }
    atoms
}

/// The whole part of a number.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Integer {
    Value(u64),
    /// Digits as Whisper wrote them, maybe with a decimal part already.
    Written(String),
    /// « premier », a number only before a month.
    First,
}

impl Integer {
    fn digits(&self) -> Option<String> {
        match self {
            Integer::Value(v) => Some(v.to_string()),
            Integer::Written(s) => Some(s.clone()),
            Integer::First => None,
        }
    }

    /// The value, for a whole number.
    fn value(&self) -> Option<u64> {
        match self {
            Integer::Value(v) => Some(*v),
            Integer::Written(s) if self.is_whole() => s.parse().ok(),
            _ => None,
        }
    }

    fn is_whole(&self) -> bool {
        match self {
            Integer::Value(_) => true,
            Integer::Written(s) => s.chars().all(|c| c.is_ascii_digit()),
            Integer::First => false,
        }
    }
}

/// The integer at the start of `atoms` and how many words it took.
fn read_integer(atoms: &[Atom<'_>]) -> Option<(Integer, usize)> {
    let first = atoms.first()?;
    if first.text == "premier" {
        return Some((Integer::First, 1));
    }
    if first.text.starts_with(|c: char| c.is_ascii_digit()) {
        return read_written(atoms);
    }
    let (value, used) = whole_words(atoms, in_words(atoms)?)?;
    Some((Integer::Value(value), used))
}

/// Digits as Whisper wrote them, the groups of thousands joined: « 1 200 ».
fn read_written(atoms: &[Atom<'_>]) -> Option<(Integer, usize)> {
    let first = atoms.first()?;
    if !first
        .text
        .chars()
        .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
    {
        return None;
    }
    let mut digits = first.text.to_string();
    let mut used = 1;
    let groupable = first.text.len() <= 3 && first.text.chars().all(|c| c.is_ascii_digit());
    if groupable {
        while let Some(next) = atoms.get(used) {
            if next.text.len() == 3 && next.text.chars().all(|c| c.is_ascii_digit()) {
                digits.push_str(next.text);
                used += 1;
            } else {
                break;
            }
        }
    }
    Some((Integer::Written(digits), used))
}

/// The value read in words at the start of `atoms`, and how many atoms it
/// took. Stops where the next word cannot continue the same number, so
/// « deux trois » is two numbers.
fn in_words(atoms: &[Atom<'_>]) -> Option<(u64, usize)> {
    if atoms.first()?.text == "zero" {
        return Some((0, 1));
    }
    let mut total: u64 = 0;
    // The part below the last scale (mille, million…): 0 to 999.
    let mut group: u64 = 0;
    let mut low_set = false;
    let mut hundreds_set = false;
    let mut last_scale = u64::MAX;
    let mut used = 0;
    let mut i = 0;
    while let Some(atom) = atoms.get(i) {
        let word = atom.text;
        let low = group % 100;
        if let Some(v) = small(word) {
            let ok = !low_set
                || ((20..=60).contains(&low) && low.is_multiple_of(10) && (1..=9).contains(&v))
                || (low == 60 && (10..=16).contains(&v))
                || (low == 80 && (1..=16).contains(&v))
                || ((low == 70 || low == 90) && (1..=9).contains(&v))
                || (low == 10 && (7..=9).contains(&v));
            if !ok {
                break;
            }
            group += v;
            low_set = true;
        } else if let Some(t) = tens(word) {
            if !low_set {
                group += t;
            } else if low == 4 && t == 20 {
                group += 76; // quatre-vingt
            } else {
                break;
            }
            low_set = true;
        } else if word == "et" {
            let next = atoms.get(i + 1).map(|a| a.text);
            let before_un = matches!(next, Some("un" | "une"));
            let ok = low_set
                && (((20..=60).contains(&low) && low.is_multiple_of(10) && before_un)
                    || (low == 60 && next == Some("onze")));
            if !ok {
                break;
            }
            i += 1;
            continue;
        } else if word == "cent" || word == "cents" {
            let times = if low_set { group } else { 1 };
            if hundreds_set || times > 9 {
                break;
            }
            group = times * 100;
            low_set = false;
            hundreds_set = true;
        } else if let Some(scale) = scale(word) {
            if scale >= last_scale {
                break;
            }
            let times = if low_set || hundreds_set { group } else { 1 };
            let Some(next) = times.checked_mul(scale).and_then(|v| total.checked_add(v)) else {
                break;
            };
            total = next;
            group = 0;
            low_set = false;
            hundreds_set = false;
            last_scale = scale;
        } else {
            break;
        }
        i += 1;
        used = i;
    }
    if used == 0 {
        return None;
    }
    Some((total.checked_add(group)?, used))
}

/// The value of `in_words`, read again over whole words only: a number never
/// ends inside a hyphenated word. Returns the value and the words taken.
fn whole_words(atoms: &[Atom<'_>], (value, used): (u64, usize)) -> Option<(u64, usize)> {
    let last = atoms.get(used.checked_sub(1)?)?;
    if last.ends_word {
        return Some((value, last.token + 1));
    }
    let words = last.token;
    if words == 0 {
        return None;
    }
    let cut = atoms.iter().position(|a| a.token == words)?;
    let (value, used) = in_words(&atoms[..cut])?;
    whole_words(&atoms[..cut], (value, used))
}

/// The month right after the number, if any.
fn month_after(atoms: &[Atom<'_>], words: usize) -> Option<u32> {
    let atom = atoms.iter().find(|a| a.token == words)?;
    if !atom.ends_word {
        return None;
    }
    month(atom.text)
}

/// The decimal part after « virgule », and how many words it took (« virgule »
/// included): « virgule zéro cinq » → `05`.
fn read_fraction(atoms: &[Atom<'_>], words: usize) -> Option<(String, usize)> {
    let start = atoms.iter().position(|a| a.token == words)?;
    let comma = &atoms[start];
    if comma.text != "virgule" || !comma.ends_word {
        return None;
    }
    let rest = &atoms[start + 1..];

    // Whole words of zeros: « zéro zéro un » → `00` then `1`.
    let mut zeros = String::new();
    let mut zero_words = 0;
    let mut i = 0;
    while let Some(first) = rest.get(i) {
        let word: Vec<&Atom<'_>> = rest[i..]
            .iter()
            .take_while(|a| a.token == first.token)
            .collect();
        if !word.iter().all(|a| a.text == "zero" || a.text == "0") {
            break;
        }
        zeros.push_str(&"0".repeat(word.len()));
        zero_words += 1;
        i += word.len();
    }

    // Then a whole number, its words counted from the first one left.
    let after = &rest[i..];
    let mut fraction = zeros;
    let mut taken = zero_words;
    if let Some(base) = after.first().map(|a| a.token) {
        let rebased: Vec<Atom<'_>> = after
            .iter()
            .map(|a| Atom {
                token: a.token.saturating_sub(base),
                ..*a
            })
            .collect();
        if let Some((integer, used)) = read_integer(&rebased) {
            if let (true, Some(digits)) = (integer.is_whole(), integer.digits()) {
                fraction.push_str(&digits);
                taken += used;
            }
        }
    }
    if fraction.is_empty() {
        return None;
    }
    Some((fraction, taken + 1))
}

fn small(word: &str) -> Option<u64> {
    Some(match word {
        "un" | "une" => 1,
        "deux" => 2,
        "trois" => 3,
        "quatre" => 4,
        "cinq" => 5,
        "six" => 6,
        "sept" => 7,
        "huit" => 8,
        "neuf" => 9,
        "dix" => 10,
        "onze" => 11,
        "douze" => 12,
        "treize" => 13,
        "quatorze" => 14,
        "quinze" => 15,
        "seize" => 16,
        _ => return None,
    })
}

fn tens(word: &str) -> Option<u64> {
    Some(match word {
        "vingt" | "vingts" => 20,
        "trente" => 30,
        "quarante" => 40,
        "cinquante" => 50,
        "soixante" => 60,
        _ => return None,
    })
}

fn scale(word: &str) -> Option<u64> {
    Some(match word {
        "mille" => 1_000,
        "million" | "millions" => 1_000_000,
        "milliard" | "milliards" => 1_000_000_000,
        _ => return None,
    })
}

fn month(word: &str) -> Option<u32> {
    Some(match word {
        "janvier" => 1,
        "fevrier" => 2,
        "mars" => 3,
        "avril" => 4,
        "mai" => 5,
        "juin" => 6,
        "juillet" => 7,
        "aout" => 8,
        "septembre" => 9,
        "octobre" => 10,
        "novembre" => 11,
        "decembre" => 12,
        _ => return None,
    })
}

/// `text` with every number or date in words written in digits, and the
/// spaces between thousands removed (« 1 200 » → `1200`).
pub fn words_to_digits(text: &str, decimal_separator: char) -> String {
    let tokens = tokenize(text);
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if let Some(reading) = read_number(&tokens[i..], decimal_separator) {
            let last = &tokens[i + reading.words - 1];
            out.push(format!(
                "{}{}{}",
                tokens[i].lead, reading.digits, last.trail
            ));
            i += reading.words;
        } else {
            let t = &tokens[i];
            out.push(format!("{}{}{}", t.lead, t.core, t.trail));
            i += 1;
        }
    }
    out.join(" ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rstest::rstest;

    fn fr(text: &str) -> String {
        words_to_digits(text, ',')
    }

    #[rstest]
    #[case("zéro", "0")]
    #[case("un", "1")]
    #[case("une", "1")]
    #[case("Douze", "12")]
    #[case("seize", "16")]
    #[case("dix-sept", "17")]
    #[case("dix sept", "17")]
    #[case("vingt", "20")]
    #[case("vingt et un", "21")]
    #[case("vingt-et-un", "21")]
    #[case("vingt-deux", "22")]
    #[case("trente-trois", "33")]
    #[case("cinquante", "50")]
    #[case("soixante-dix", "70")]
    #[case("soixante et onze", "71")]
    #[case("soixante-dix-neuf", "79")]
    #[case("quatre-vingts", "80")]
    #[case("quatre vingt un", "81")]
    #[case("quatre-vingt-dix", "90")]
    #[case("quatre-vingt-dix-neuf", "99")]
    #[case("cent", "100")]
    #[case("cent un", "101")]
    #[case("deux cents", "200")]
    #[case("deux cent trois", "203")]
    #[case("neuf cent quatre-vingt-dix-neuf", "999")]
    #[case("mille", "1000")]
    #[case("mille deux cents", "1200")]
    #[case("deux mille vingt-six", "2026")]
    #[case("un million", "1000000")]
    #[case("trois millions deux cent mille", "3200000")]
    #[case("un milliard", "1000000000")]
    fn integers_in_words(#[case] words: &str, #[case] digits: &str) {
        assert_eq!(fr(words), digits);
    }

    #[rstest]
    #[case("douze virgule cinq", "12,5")]
    #[case("douze virgule zéro cinq", "12,05")]
    #[case("zéro virgule vingt-cinq", "0,25")]
    #[case("12 virgule 5", "12,5")]
    #[case("mille virgule zéro zéro un", "1000,001")]
    fn decimals_follow_the_locale_separator(#[case] words: &str, #[case] digits: &str) {
        assert_eq!(fr(words), digits);
    }

    #[test]
    fn decimal_separator_is_configurable() {
        assert_eq!(words_to_digits("douze virgule cinq", '.'), "12.5");
    }

    #[rstest]
    #[case("1 200", "1200")]
    #[case("1\u{a0}200", "1200")]
    #[case("1\u{202f}200 000", "1200000")]
    #[case("12,5", "12,5")]
    #[case("2026", "2026")]
    #[case("12 5", "12 5")]
    #[case("1234 567", "1234 567")]
    fn spaces_between_thousands_are_removed(#[case] text: &str, #[case] digits: &str) {
        assert_eq!(fr(text), digits);
    }

    #[rstest]
    #[case("trois mars", "03/03")]
    #[case("premier janvier", "01/01")]
    #[case("14 juillet", "14/07")]
    #[case("vingt-cinq décembre", "25/12")]
    #[case("le trois août", "le 03/08")]
    #[case("Trente et un Octobre.", "31/10.")]
    #[case("trente-deux mars", "32 mars")]
    #[case("zéro mars", "0 mars")]
    #[case("premier", "premier")]
    fn dates_are_day_and_month(#[case] words: &str, #[case] digits: &str) {
        assert_eq!(fr(words), digits);
    }

    #[rstest]
    #[case("deux trois", "2 3")]
    #[case("douze quarante", "12 40")]
    #[case("vingt vingt", "20 20")]
    #[case("cent cent", "100 100")]
    #[case("mille mille", "1000 1000")]
    #[case("dix onze", "10 11")]
    #[case("zéro zéro", "0 0")]
    fn adjacent_numbers_stay_apart(#[case] words: &str, #[case] digits: &str) {
        assert_eq!(fr(words), digits);
    }

    #[rstest]
    #[case("il y a douze pommes", "il y a 12 pommes")]
    #[case("virgule", "virgule")]
    #[case("douze virgule", "12 virgule")]
    #[case("douze virgule pommes", "12 virgule pommes")]
    #[case("et", "et")]
    #[case("vingt et", "20 et")]
    #[case("Douze.", "12.")]
    #[case("", "")]
    fn words_around_numbers_are_kept(#[case] words: &str, #[case] digits: &str) {
        assert_eq!(fr(words), digits);
    }

    #[rstest]
    #[case("douze virgule zéro-cinq")]
    #[case("douze virgule-cinq")]
    #[case("virgule-zéro-zéro")]
    #[case("un virgule zéro zéro-zéro deux")]
    #[case("mille milliards de milliards")]
    #[case("neuf cent quatre-vingt-dix-neuf milliards neuf cent quatre-vingt-dix-neuf millions")]
    #[case("milliard milliard milliard milliard milliard milliard")]
    fn huge_numbers_never_panic(#[case] words: &str) {
        let _ = fr(words);
    }

    /// Every sequence of one to three words from a small vocabulary, joined
    /// by spaces or hyphens: reading numbers never panics.
    #[test]
    fn no_word_sequence_panics() {
        for text in word_sequences() {
            let _ = fr(&text);
        }
    }

    pub(crate) fn word_sequences() -> Vec<String> {
        const WORDS: &[&str] = &[
            "un", "vingt", "zéro", "virgule", "et", "cent", "mille", "premier", "mars", "12",
            "200", "suivant", "point",
        ];
        let mut out = Vec::new();
        for a in WORDS {
            out.push((*a).to_string());
            for b in WORDS {
                for sep in [" ", "-"] {
                    out.push(format!("{a}{sep}{b}"));
                    for c in WORDS {
                        for sep2 in [" ", "-"] {
                            out.push(format!("{a}{sep}{b}{sep2}{c}"));
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn read_number_says_how_many_words_it_took() {
        let tokens = tokenize("douze virgule cinq cellule suivante");
        assert_eq!(
            read_number(&tokens, ','),
            Some(Reading {
                digits: "12,5".into(),
                words: 3
            })
        );
    }

    #[test]
    fn read_number_does_not_split_a_hyphenated_word() {
        // « vingt-trois » is one word: never read only « vingt » of it.
        let tokens = tokenize("dix-vingt-trois");
        assert_eq!(read_number(&tokens, ','), None);
    }
}
