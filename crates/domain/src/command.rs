//! The voice commands and the phrases that say them.

use thiserror::Error;

use crate::action::SpreadsheetApp;
use crate::mode::DictationMode;
use crate::text::{tokenize, Token};

/// A punctuation mark said aloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Punctuation {
    Comma,
    Period,
    Semicolon,
    Colon,
    Question,
    Exclamation,
    Ellipsis,
}

impl Punctuation {
    /// The mark as typed, with the French non-breaking space before « ; : ? ! ».
    pub fn text(self) -> &'static str {
        match self {
            Punctuation::Comma => ",",
            Punctuation::Period => ".",
            Punctuation::Semicolon => "\u{a0};",
            Punctuation::Colon => "\u{a0}:",
            Punctuation::Question => "\u{a0}?",
            Punctuation::Exclamation => "\u{a0}!",
            Punctuation::Ellipsis => "…",
        }
    }

    /// Whether the next word starts a sentence.
    pub fn ends_sentence(self) -> bool {
        matches!(
            self,
            Punctuation::Period
                | Punctuation::Question
                | Punctuation::Exclamation
                | Punctuation::Ellipsis
        )
    }
}

/// What a phrase asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceCommand {
    NextCell,
    PreviousCell,
    NextRow,
    Up,
    Down,
    NewLine,
    NewParagraph,
    DeleteLast,
    DeleteWord,
    Undo,
    ReadBack,
    SwitchMode(DictationMode),
    Punctuation(Punctuation),
}

/// The keys of « à la ligne » inside a spreadsheet cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CellLineBreak {
    /// Alt+Entrée (Excel under Windows).
    #[default]
    AltEnter,
    /// Ctrl+Entrée, or Cmd+Entrée under macOS (LibreOffice Calc).
    PrimaryEnter,
}

/// Why a grammar was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GrammarError {
    #[error("une phrase de commande est vide")]
    EmptyPhrase,
    #[error("« {phrase} » désigne deux commandes différentes")]
    Conflict { phrase: String },
    #[error("« {0} » ne peut pas servir de séparateur décimal")]
    InvalidDecimalSeparator(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Phrase {
    words: Vec<String>,
    command: VoiceCommand,
}

/// The phrases understood as commands, with their synonyms, and how numbers
/// and line breaks are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandGrammar {
    phrases: Vec<Phrase>,
    decimal_separator: char,
    cell_line_break: CellLineBreak,
    spreadsheet: SpreadsheetApp,
}

impl CommandGrammar {
    /// The default French phrases (brief, « Grammaire par défaut »).
    pub fn french() -> Self {
        use Punctuation as P;
        use VoiceCommand as C;
        let entries = [
            ("cellule suivante", C::NextCell),
            ("suivant", C::NextCell),
            ("cellule précédente", C::PreviousCell),
            ("ligne suivante", C::NextRow),
            // The plural Whisper hears now and then.
            ("cellules suivantes", C::NextCell),
            ("cellules précédentes", C::PreviousCell),
            ("lignes suivantes", C::NextRow),
            ("valider", C::NextRow),
            ("remonter", C::Up),
            ("descendre", C::Down),
            ("à la ligne", C::NewLine),
            ("nouveau paragraphe", C::NewParagraph),
            ("efface ça", C::DeleteLast),
            ("efface le mot", C::DeleteWord),
            ("annule", C::Undo),
            ("relis", C::ReadBack),
            ("mode tableur", C::SwitchMode(DictationMode::Spreadsheet)),
            ("mode texte", C::SwitchMode(DictationMode::Text)),
            ("virgule", C::Punctuation(P::Comma)),
            ("point", C::Punctuation(P::Period)),
            ("point virgule", C::Punctuation(P::Semicolon)),
            ("deux points", C::Punctuation(P::Colon)),
            ("point d'interrogation", C::Punctuation(P::Question)),
            ("point d'exclamation", C::Punctuation(P::Exclamation)),
            ("points de suspension", C::Punctuation(P::Ellipsis)),
        ];
        let phrases = entries
            .into_iter()
            .map(|(text, command)| Phrase {
                words: words_of(text),
                command,
            })
            .collect();
        Self {
            phrases,
            decimal_separator: ',',
            cell_line_break: CellLineBreak::default(),
            spreadsheet: SpreadsheetApp::default(),
        }
    }

    /// A grammar from phrases, as loaded from the settings.
    pub fn new<P: AsRef<str>>(
        entries: impl IntoIterator<Item = (P, VoiceCommand)>,
    ) -> Result<Self, GrammarError> {
        let mut phrases: Vec<Phrase> = Vec::new();
        for (text, command) in entries {
            let words = words_of(text.as_ref());
            if words.is_empty() {
                return Err(GrammarError::EmptyPhrase);
            }
            match phrases.iter().find(|p| p.words == words) {
                Some(known) if known.command == command => {}
                Some(_) => {
                    return Err(GrammarError::Conflict {
                        phrase: words.join(" "),
                    })
                }
                None => phrases.push(Phrase { words, command }),
            }
        }
        Ok(Self {
            phrases,
            ..Self::french()
        })
    }

    /// The same grammar with this decimal separator (rule 5).
    pub fn with_decimal_separator(self, separator: char) -> Result<Self, GrammarError> {
        if separator != ',' && separator != '.' {
            return Err(GrammarError::InvalidDecimalSeparator(separator));
        }
        Ok(Self {
            decimal_separator: separator,
            ..self
        })
    }

    /// The same grammar with these keys for « à la ligne » in a cell.
    pub fn with_cell_line_break(self, keys: CellLineBreak) -> Self {
        Self {
            cell_line_break: keys,
            ..self
        }
    }

    /// The same grammar for this spreadsheet (how to reach a cell).
    pub fn with_spreadsheet(self, spreadsheet: SpreadsheetApp) -> Self {
        Self {
            spreadsheet,
            ..self
        }
    }

    pub fn spreadsheet(&self) -> SpreadsheetApp {
        self.spreadsheet
    }

    pub fn decimal_separator(&self) -> char {
        self.decimal_separator
    }

    pub fn cell_line_break(&self) -> CellLineBreak {
        self.cell_line_break
    }

    /// The longest phrase that starts `tokens`, and how many tokens it took:
    /// punctuation alone right after it (« ! » after a non-breaking space)
    /// belongs to the command (rule 1).
    pub(crate) fn match_at(&self, tokens: &[Token]) -> Option<(VoiceCommand, usize)> {
        if tokens.first().is_none_or(|t| t.norm.is_empty()) {
            return None;
        }
        self.phrases
            .iter()
            .filter_map(|phrase| matched_len(tokens, &phrase.words).map(|n| (phrase, n)))
            .max_by_key(|(phrase, _)| phrase.words.len())
            .map(|(phrase, n)| (phrase.command, n))
    }
}

/// The normalized words of a phrase, without punctuation.
fn words_of(text: &str) -> Vec<String> {
    tokenize(text)
        .into_iter()
        .filter(|t| !t.norm.is_empty())
        .map(|t| t.norm)
        .collect()
}

/// How many tokens `words` take at the start of `tokens`, punctuation alone
/// inside or right after them included; `None` if they are not there.
fn matched_len(tokens: &[Token], words: &[String]) -> Option<usize> {
    let mut i = 0;
    for word in words {
        while tokens.get(i)?.norm.is_empty() {
            i += 1;
        }
        if &tokens[i].norm != word {
            return None;
        }
        i += 1;
    }
    while tokens.get(i).is_some_and(|t| t.norm.is_empty()) {
        i += 1;
    }
    Some(i)
}

impl Default for CommandGrammar {
    fn default() -> Self {
        Self::french()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use DictationMode::{Spreadsheet, Text};
    use VoiceCommand::{
        DeleteLast, DeleteWord, Down, NewLine, NewParagraph, NextCell, NextRow, PreviousCell,
        ReadBack, SwitchMode, Undo, Up,
    };

    /// The command that `text` is entirely, if any.
    fn whole(grammar: &CommandGrammar, text: &str) -> Option<VoiceCommand> {
        let tokens = tokenize(text);
        match grammar.match_at(&tokens) {
            Some((command, words)) if words == tokens.len() => Some(command),
            _ => None,
        }
    }

    #[rstest]
    #[case("cellule suivante", NextCell)]
    #[case("suivant", NextCell)]
    #[case("cellule précédente", PreviousCell)]
    #[case("ligne suivante", NextRow)]
    #[case("valider", NextRow)]
    #[case("remonter", Up)]
    #[case("descendre", Down)]
    #[case("à la ligne", NewLine)]
    #[case("nouveau paragraphe", NewParagraph)]
    #[case("efface ça", DeleteLast)]
    #[case("efface le mot", DeleteWord)]
    #[case("annule", Undo)]
    #[case("relis", ReadBack)]
    #[case("mode tableur", SwitchMode(Spreadsheet))]
    #[case("mode texte", SwitchMode(Text))]
    #[case("virgule", VoiceCommand::Punctuation(Punctuation::Comma))]
    #[case("point", VoiceCommand::Punctuation(Punctuation::Period))]
    #[case("point virgule", VoiceCommand::Punctuation(Punctuation::Semicolon))]
    #[case("deux points", VoiceCommand::Punctuation(Punctuation::Colon))]
    #[case(
        "point d'interrogation",
        VoiceCommand::Punctuation(Punctuation::Question)
    )]
    #[case(
        "point d'exclamation",
        VoiceCommand::Punctuation(Punctuation::Exclamation)
    )]
    #[case(
        "points de suspension",
        VoiceCommand::Punctuation(Punctuation::Ellipsis)
    )]
    fn the_french_grammar_knows_the_default_phrases(
        #[case] phrase: &str,
        #[case] command: VoiceCommand,
    ) {
        assert_eq!(whole(&CommandGrammar::french(), phrase), Some(command));
    }

    #[rstest]
    #[case("Cellule suivante.", NextCell)]
    #[case("CELLULE PRÉCÉDENTE !", PreviousCell)]
    #[case("Efface ca", DeleteLast)]
    #[case("A la ligne", NewLine)]
    #[case(
        "Point d’interrogation",
        VoiceCommand::Punctuation(Punctuation::Question)
    )]
    #[case("cellule, suivante", NextCell)]
    fn matching_ignores_case_accents_and_punctuation(
        #[case] text: &str,
        #[case] command: VoiceCommand,
    ) {
        assert_eq!(whole(&CommandGrammar::french(), text), Some(command));
    }

    #[test]
    fn the_longest_phrase_wins() {
        let tokens = tokenize("point virgule merci");
        assert_eq!(
            CommandGrammar::french().match_at(&tokens),
            Some((VoiceCommand::Punctuation(Punctuation::Semicolon), 2))
        );
    }

    #[rstest]
    #[case("cellule")]
    #[case("suivante")]
    #[case("efface")]
    #[case("passe à la cellule suivante")]
    #[case("")]
    fn other_words_are_no_command(#[case] text: &str) {
        let tokens = tokenize(text);
        assert_eq!(CommandGrammar::french().match_at(&tokens), None);
    }

    #[test]
    fn a_grammar_from_settings_accepts_synonyms() {
        let grammar = CommandGrammar::new([
            ("cellule suivante", NextCell),
            ("à droite", NextCell),
            ("Annuler", Undo),
        ])
        .expect("valid grammar");
        assert_eq!(whole(&grammar, "à droite"), Some(NextCell));
        assert_eq!(whole(&grammar, "annuler"), Some(Undo));
        assert_eq!(whole(&grammar, "suivant"), None, "only its own phrases");
    }

    #[test]
    fn the_same_phrase_twice_for_one_command_is_fine() {
        let grammar = CommandGrammar::new([("annule", Undo), ("Annule.", Undo)]);
        assert!(grammar.is_ok());
    }

    #[rstest]
    #[case("")]
    #[case("  ")]
    #[case("?!")]
    fn an_empty_phrase_is_refused(#[case] phrase: &str) {
        assert_eq!(
            CommandGrammar::new([(phrase, Undo)]),
            Err(GrammarError::EmptyPhrase)
        );
    }

    #[test]
    fn one_phrase_for_two_commands_is_refused() {
        assert_eq!(
            CommandGrammar::new([("suivant", NextCell), ("Suivant", NextRow)]),
            Err(GrammarError::Conflict {
                phrase: "suivant".into()
            })
        );
    }

    #[rstest]
    #[case(',')]
    #[case('.')]
    fn a_decimal_separator_is_a_comma_or_a_point(#[case] separator: char) {
        let grammar = CommandGrammar::french().with_decimal_separator(separator);
        assert_eq!(grammar.map(|g| g.decimal_separator()), Ok(separator));
    }

    #[rstest]
    #[case('5')]
    #[case(' ')]
    #[case('a')]
    fn other_decimal_separators_are_refused(#[case] separator: char) {
        assert_eq!(
            CommandGrammar::french().with_decimal_separator(separator),
            Err(GrammarError::InvalidDecimalSeparator(separator))
        );
    }

    #[test]
    fn the_cell_line_break_is_configurable() {
        let grammar = CommandGrammar::french().with_cell_line_break(CellLineBreak::PrimaryEnter);
        assert_eq!(grammar.cell_line_break(), CellLineBreak::PrimaryEnter);
        assert_eq!(
            CommandGrammar::french().cell_line_break(),
            CellLineBreak::AltEnter
        );
    }

    #[rstest]
    #[case(Punctuation::Comma, ",", false)]
    #[case(Punctuation::Period, ".", true)]
    #[case(Punctuation::Semicolon, "\u{a0};", false)]
    #[case(Punctuation::Colon, "\u{a0}:", false)]
    #[case(Punctuation::Question, "\u{a0}?", true)]
    #[case(Punctuation::Exclamation, "\u{a0}!", true)]
    #[case(Punctuation::Ellipsis, "…", true)]
    fn punctuation_is_typed_the_french_way(
        #[case] mark: Punctuation,
        #[case] text: &str,
        #[case] ends_sentence: bool,
    ) {
        assert_eq!(mark.text(), text);
        assert_eq!(mark.ends_sentence(), ends_sentence);
    }
}
