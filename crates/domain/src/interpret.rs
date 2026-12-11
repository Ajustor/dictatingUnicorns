//! From what the engine heard to what to type: the heart of the domain.

use crate::action::{Action, Key, Modifier};
use crate::cell::read_jump;
use crate::command::{CellLineBreak, CommandGrammar, Punctuation, VoiceCommand};
use crate::formula::{formula, opens_formula};
use crate::history::DictationHistory;
use crate::mode::DictationMode;
use crate::numbers::read_number;
use crate::text::{tokenize, Token};
use crate::transcript::Transcript;

/// Punctuation Whisper puts around words, removed around a dictated mark
/// and at the ends of a spreadsheet cell.
const SENTENCE_MARKS: &str = ".,;:!?…";

/// Words after which « point » or « deux points » are nouns, not
/// punctuation: « le point », « mise au point », « à point ».
const BEFORE_A_NOUN: &[&str] = &[
    "le", "la", "les", "l'", "un", "une", "au", "aux", "du", "des", "ce", "cet", "mon", "ton",
    "son", "notre", "votre", "leur", "leurs", "chaque", "quel", "quelle", "a", "en", "sur", "bon",
    "mauvais", "premier", "dernier", "meme", "tel", "ces", "mes", "tes", "ses", "nos", "vos",
];

/// The actions that carry out `transcript`, said in `mode`.
///
/// Pure: it knows nothing of the microphone, the engine or the OS. The
/// caller records the actions actually carried out in `history`.
pub fn interpret(
    transcript: &Transcript,
    mode: DictationMode,
    grammar: &CommandGrammar,
    history: &DictationHistory,
) -> Vec<Action> {
    let tokens = tokenize(&transcript.text);
    if tokens.iter().all(|t| t.norm.is_empty()) {
        return Vec::new();
    }
    let mut out = Output::new(mode, grammar, history);

    // A command said alone is understood in any mode (rule 2).
    if let Some((command, used)) = grammar.match_at(&tokens) {
        if used == tokens.len() {
            out.command(command);
            return out.finish();
        }
    }

    let mut i = 0;
    while i < tokens.len() {
        let rest = &tokens[i..];
        if mode == DictationMode::Spreadsheet {
            if let Some(jump) = read_jump(rest) {
                out.go_to(jump.reference);
                i += jump.words;
                continue;
            }
            // « égal … » opening a cell: a formula, up to the next command.
            if out.buffer.is_empty() && opens_formula(&tokens[i]) {
                let end = (i + 1..tokens.len())
                    .find(|&k| ends_formula(&tokens[k..], grammar))
                    .unwrap_or(tokens.len());
                let said = formula(&tokens[i..end], grammar.decimal_separator());
                out.keys(&[Action::Type(said)]);
                i = end;
                continue;
            }
        }
        let command = grammar
            .match_at(rest)
            .filter(|(command, _)| allowed_inside(*command, mode))
            .filter(|(command, used)| !is_a_noun_here(*command, &tokens, i, *used));
        let number = match mode {
            DictationMode::Spreadsheet => read_number(rest, grammar.decimal_separator()),
            DictationMode::Text => None,
        };
        // The longest reading wins; a command wins a tie (rule 3).
        match (command, number) {
            (Some((command, used)), number) if number.as_ref().is_none_or(|n| used >= n.words) => {
                out.command(command);
                i += used;
            }
            (_, Some(number)) => {
                out.number(&rest[..number.words], &number.digits);
                i += number.words;
            }
            _ => {
                out.word(&tokens[i]);
                i += 1;
            }
        }
    }
    out.finish()
}

/// Whether `tokens` start with what ends a formula: a command other than
/// punctuation, or a jump to a cell.
fn ends_formula(tokens: &[Token], grammar: &CommandGrammar) -> bool {
    let command = grammar
        .match_at(tokens)
        .is_some_and(|(command, _)| !matches!(command, VoiceCommand::Punctuation(_)));
    command || read_jump(tokens).is_some()
}

/// Whether `command` is understood inside a sentence (rule 2): in text mode,
/// only dictated punctuation and « à la ligne ».
fn allowed_inside(command: VoiceCommand, mode: DictationMode) -> bool {
    match mode {
        DictationMode::Spreadsheet => true,
        DictationMode::Text => matches!(
            command,
            VoiceCommand::Punctuation(_) | VoiceCommand::NewLine
        ),
    }
}

/// Whether « point » or « deux points », at `tokens[at..at + used]`, are
/// ordinary words here: after an article or a preposition (« mon point de
/// vue », « mise au point »), before « de » (« point de départ », « deux
/// points d'avance »), « point » opening a sentence, « deux points » closing
/// it (« j'ai marqué deux points »).
fn is_a_noun_here(command: VoiceCommand, tokens: &[Token], at: usize, used: usize) -> bool {
    let VoiceCommand::Punctuation(mark @ (Punctuation::Period | Punctuation::Colon)) = command
    else {
        return false;
    };
    let previous = tokens[..at]
        .iter()
        .rev()
        .find(|t| !t.norm.is_empty())
        .map(|t| t.norm.as_str());
    let next = tokens[at + used..]
        .iter()
        .find(|t| !t.norm.is_empty())
        .map(|t| t.norm.as_str());
    if previous.is_some_and(|w| BEFORE_A_NOUN.contains(&w)) {
        return true;
    }
    if next.is_some_and(|w| w == "de" || w == "du" || w.starts_with("d'")) {
        return true;
    }
    match mark {
        Punctuation::Period => previous.is_none() && next.is_some(),
        _ => previous.is_some() && next.is_none(),
    }
}

/// The actions of one utterance, built word by word.
struct Output<'a> {
    mode: DictationMode,
    grammar: &'a CommandGrammar,
    history: &'a DictationHistory,
    actions: Vec<Action>,
    /// Text not typed yet.
    buffer: String,
    /// The next word starts a sentence (after a dictated « point »).
    capitalize: bool,
    /// The buffer ends with a word of the transcript, so the next one keeps
    /// the space Whisper wrote before it (a non-breaking one before « ? »).
    contiguous: bool,
}

impl<'a> Output<'a> {
    fn new(
        mode: DictationMode,
        grammar: &'a CommandGrammar,
        history: &'a DictationHistory,
    ) -> Self {
        Self {
            mode,
            grammar,
            history,
            actions: Vec::new(),
            buffer: String::new(),
            capitalize: false,
            contiguous: false,
        }
    }

    /// A word typed as heard (text mode), or without the sentence marks
    /// around it (spreadsheet mode: « Paris. » → `Paris`).
    fn word(&mut self, token: &Token) {
        let piece = format!("{}{}{}", token.lead, token.core, token.trail);
        self.append(&piece, &token.space);
    }

    /// A number read over `tokens`, written `digits`.
    fn number(&mut self, tokens: &[Token], digits: &str) {
        let (Some(first), Some(last)) = (tokens.first(), tokens.last()) else {
            return;
        };
        let piece = format!("{}{digits}{}", first.lead, last.trail);
        self.append(&piece, &first.space);
    }

    fn append(&mut self, piece: &str, space: &str) {
        let piece = match self.mode {
            DictationMode::Text => piece,
            DictationMode::Spreadsheet => {
                piece.trim_matches(|c: char| c.is_whitespace() || SENTENCE_MARKS.contains(c))
            }
        };
        if piece.is_empty() {
            return;
        }
        if !self.buffer.is_empty() && !self.buffer.ends_with(char::is_whitespace) {
            let space = if self.contiguous && !space.is_empty() {
                space
            } else {
                " "
            };
            self.buffer.push_str(space);
        }
        if self.capitalize {
            self.buffer.push_str(&capitalized(piece));
            self.capitalize = false;
        } else {
            self.buffer.push_str(piece);
        }
        self.contiguous = true;
    }

    fn command(&mut self, command: VoiceCommand) {
        match command {
            VoiceCommand::Punctuation(mark) => {
                // Whisper's own marks give way to the dictated one (rule 1).
                trim_end(&mut self.buffer, |c| {
                    c.is_whitespace() || SENTENCE_MARKS.contains(c)
                });
                self.buffer.push_str(mark.text());
                self.capitalize = mark.ends_sentence();
                self.contiguous = false;
            }
            VoiceCommand::NewLine => {
                trim_end(&mut self.buffer, |c| c.is_whitespace() || c == ',');
                self.flush();
                let line_break = self.line_break();
                self.actions.push(line_break);
            }
            VoiceCommand::NewParagraph => {
                self.keys(&[Action::Key(Key::Enter), Action::Key(Key::Enter)]);
            }
            VoiceCommand::NextCell => self.keys(&[Action::Key(Key::Tab)]),
            VoiceCommand::PreviousCell => self.keys(&[Action::Combo(Modifier::Shift, Key::Tab)]),
            VoiceCommand::NextRow => self.keys(&[Action::Key(Key::Enter)]),
            VoiceCommand::Up => self.keys(&[Action::Key(Key::Up)]),
            VoiceCommand::Down => self.keys(&[Action::Key(Key::Down)]),
            VoiceCommand::DeleteWord => {
                self.keys(&[Action::Combo(Modifier::Word, Key::Backspace)]);
            }
            VoiceCommand::Undo => self.keys(&[Action::Combo(Modifier::Primary, Key::Z)]),
            VoiceCommand::SwitchMode(mode) => self.keys(&[Action::SetMode(mode)]),
            VoiceCommand::DeleteLast => self.delete_last(),
            VoiceCommand::ReadBack => self.read_back(),
        }
    }

    /// The keys of « à la ligne »: Entrée in text, a line break inside the
    /// cell in a spreadsheet.
    fn line_break(&self) -> Action {
        match (self.mode, self.grammar.cell_line_break()) {
            (DictationMode::Text, _) => Action::Key(Key::Enter),
            (DictationMode::Spreadsheet, CellLineBreak::AltEnter) => {
                Action::Combo(Modifier::Alt, Key::Enter)
            }
            (DictationMode::Spreadsheet, CellLineBreak::PrimaryEnter) => {
                Action::Combo(Modifier::Primary, Key::Enter)
            }
        }
    }

    /// « cellule B12 »: there, with the keys of the configured spreadsheet.
    fn go_to(&mut self, reference: String) {
        let spreadsheet = self.grammar.spreadsheet();
        self.keys(&[Action::GoToCell(spreadsheet, reference)]);
    }

    fn keys(&mut self, actions: &[Action]) {
        self.flush();
        self.actions.extend_from_slice(actions);
    }

    /// « efface ça »: drops what this utterance has not typed yet, else the
    /// last segment typed, and never more (rule 6).
    fn delete_last(&mut self) {
        if !self.buffer.is_empty() {
            self.buffer.clear();
            self.contiguous = false;
            return;
        }
        if matches!(self.actions.last(), Some(Action::Type(_))) {
            self.actions.pop();
            return;
        }
        let mut after = self.history.clone();
        after.apply(&self.actions);
        if let Some(count) = after.last_erasable().map(|s| s.chars().count()) {
            if count > 0 {
                self.actions.push(Action::Backspace(count));
            }
        }
    }

    /// « relis »: the last text of this utterance, else of the session.
    fn read_back(&mut self) {
        self.flush();
        let own = self.actions.iter().rev().find_map(|a| match a {
            Action::Type(text) => Some(text.as_str()),
            _ => None,
        });
        let text = own.or(self.history.last_text()).map(str::trim);
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            self.actions.push(Action::Speak(text.to_string()));
        }
    }

    fn flush(&mut self) {
        trim_end(&mut self.buffer, char::is_whitespace);
        if !self.buffer.is_empty() {
            self.actions
                .push(Action::Type(std::mem::take(&mut self.buffer)));
        }
        self.contiguous = false;
    }

    /// The actions, the first text spaced from the previous dictation.
    fn finish(mut self) -> Vec<Action> {
        self.flush();
        let after_text = self
            .history
            .last_erasable()
            .is_some_and(|last| !last.ends_with(char::is_whitespace));
        if let Some(Action::Type(first)) = self.actions.first_mut() {
            let opens = first.chars().next().is_some_and(|c| {
                !c.is_whitespace() && !SENTENCE_MARKS.contains(c) && !")]»".contains(c)
            });
            if after_text && opens {
                first.insert(0, ' ');
            }
        }
        self.actions
    }
}

/// `text` with its first letter in upper case.
fn capitalized(text: &str) -> String {
    match text.char_indices().find(|(_, c)| c.is_alphabetic()) {
        Some((at, c)) => {
            let mut out = String::with_capacity(text.len());
            out.push_str(&text[..at]);
            out.extend(c.to_uppercase());
            out.push_str(&text[at + c.len_utf8()..]);
            out
        }
        None => text.to_string(),
    }
}

/// Removes the characters matching `drop` from the end of `text`.
fn trim_end(text: &mut String, drop: impl Fn(char) -> bool) {
    let kept = text.trim_end_matches(drop).len();
    text.truncate(kept);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Key, Modifier, SpreadsheetApp};
    use crate::command::CellLineBreak;
    use rstest::rstest;
    use Action::{Backspace, Combo, SetMode, Speak, Type};
    use DictationMode::{Spreadsheet, Text};

    const NBSP: char = '\u{a0}';

    fn run(text: &str, mode: DictationMode) -> Vec<Action> {
        run_after(text, mode, &[])
    }

    /// `text` interpreted after `typed` was typed in the session.
    fn run_after(text: &str, mode: DictationMode, typed: &[&str]) -> Vec<Action> {
        let mut history = DictationHistory::new();
        for t in typed {
            history.apply(&[Type((*t).into())]);
        }
        interpret(
            &Transcript::french(text),
            mode,
            &CommandGrammar::french(),
            &history,
        )
    }

    fn key(k: Key) -> Action {
        Action::Key(k)
    }

    fn typed(text: &str) -> Action {
        Type(text.into())
    }

    // --- Mode texte ------------------------------------------------------

    #[rstest]
    #[case("Bonjour tout le monde.")]
    #[case("Passe à la cellule suivante du rapport.")]
    #[case("J'ai douze ans.")]
    #[case("Le suivant arrive demain.")]
    #[case("Il faut annuler la réunion.")]
    #[case("Fin nouveau paragraphe début.")]
    #[case("C'est mon point de vue.")]
    #[case("Le projet est au point.")]
    #[case("Un point important : la date.")]
    #[case("La viande est à point.")]
    #[case("J'ai marqué deux points.")]
    #[case("Il a deux points d'avance.")]
    fn text_mode_types_sentences_as_heard(#[case] text: &str) {
        assert_eq!(run(text, Text), vec![typed(text)]);
    }

    #[rstest]
    #[case("Cellule suivante.", vec![key(Key::Tab)])]
    #[case("cellule précédente", vec![Combo(Modifier::Shift, Key::Tab)])]
    #[case("Ligne suivante !", vec![key(Key::Enter)])]
    #[case("Valider.", vec![key(Key::Enter)])]
    #[case("Remonter.", vec![key(Key::Up)])]
    #[case("Descendre.", vec![key(Key::Down)])]
    #[case("À la ligne.", vec![key(Key::Enter)])]
    #[case("Nouveau paragraphe.", vec![key(Key::Enter), key(Key::Enter)])]
    #[case("Efface le mot.", vec![Combo(Modifier::Word, Key::Backspace)])]
    #[case("Annule.", vec![Combo(Modifier::Primary, Key::Z)])]
    #[case("Mode tableur.", vec![SetMode(Spreadsheet)])]
    #[case("Mode texte.", vec![SetMode(Text)])]
    #[case("Virgule.", vec![typed(",")])]
    #[case("Point.", vec![typed(".")])]
    fn text_mode_understands_a_command_said_alone(
        #[case] text: &str,
        #[case] actions: Vec<Action>,
    ) {
        assert_eq!(run(text, Text), actions);
    }

    #[rstest]
    #[case("Bonjour virgule ça va point d'interrogation", "Bonjour, ça va\u{a0}?")]
    #[case(
        "Bonjour, virgule, ça va ? Point d'interrogation.",
        "Bonjour, ça va\u{a0}?"
    )]
    #[case("Attention point d'exclamation", "Attention\u{a0}!")]
    #[case(
        "Voici la liste deux points des pommes",
        "Voici la liste\u{a0}: des pommes"
    )]
    #[case("Il pleut point il fait froid", "Il pleut. Il fait froid")]
    #[case("Il pleut. Point. Il fait froid.", "Il pleut. Il fait froid.")]
    #[case("Il pleut point", "Il pleut.")]
    #[case("Oui point virgule non", "Oui\u{a0}; non")]
    #[case("Et alors points de suspension", "Et alors…")]
    fn text_mode_types_dictated_punctuation(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(run(text, Text), vec![typed(expected)]);
    }

    #[rstest]
    #[case(
        "Cher Paul à la ligne merci pour tout.",
        vec![typed("Cher Paul"), key(Key::Enter), typed("merci pour tout.")]
    )]
    #[case(
        "Cher Paul, à la ligne, merci pour tout.",
        vec![typed("Cher Paul"), key(Key::Enter), typed("merci pour tout.")]
    )]
    #[case(
        "Merci point à la ligne À bientôt",
        vec![typed("Merci."), key(Key::Enter), typed("À bientôt")]
    )]
    #[case(
        "Bonjour à la ligne",
        vec![typed("Bonjour"), key(Key::Enter)]
    )]
    fn text_mode_breaks_lines_inside_a_sentence(#[case] text: &str, #[case] actions: Vec<Action>) {
        assert_eq!(run(text, Text), actions);
    }

    #[rstest]
    #[case(&["Bonjour."], "Comment ça va ?", " Comment ça va ?")]
    #[case(&[], "Comment ça va ?", "Comment ça va ?")]
    #[case(&["Bonjour "], "Comment", "Comment")]
    #[case(&["Bonjour"], "virgule", ",")]
    #[case(&["Bonjour"], "point d'exclamation", "\u{a0}!")]
    fn a_new_dictation_is_spaced_from_the_previous_one(
        #[case] before: &[&str],
        #[case] text: &str,
        #[case] expected: &str,
    ) {
        assert_eq!(run_after(text, Text, before), vec![typed(expected)]);
    }

    #[test]
    fn the_space_before_a_dictation_is_erased_with_it() {
        let mut history = DictationHistory::new();
        history.apply(&[typed("Bonjour.")]);
        let grammar = CommandGrammar::french();
        let second = interpret(&Transcript::french("Merci."), Text, &grammar, &history);
        history.apply(&second);
        let erase = interpret(&Transcript::french("Efface ça."), Text, &grammar, &history);
        assert_eq!(erase, vec![Backspace(" Merci.".chars().count())]);
    }

    // --- Efface ça, relis ------------------------------------------------

    #[rstest]
    #[case(Text, &["Bonjour"], "Efface ça.", vec![Backspace(7)])]
    #[case(Text, &[], "Efface ça.", vec![])]
    #[case(Text, &["a", "bc"], "Efface ça.", vec![Backspace(2)])]
    #[case(Text, &["été"], "efface ça", vec![Backspace(3)])]
    #[case(Spreadsheet, &["12,5"], "efface ça", vec![Backspace(4)])]
    #[case(Spreadsheet, &["a", "bc"], "efface ça efface ça", vec![Backspace(2), Backspace(1)])]
    #[case(Spreadsheet, &["a"], "efface ça efface ça", vec![Backspace(1)])]
    #[case(Spreadsheet, &[], "douze efface ça quinze", vec![typed("15")])]
    #[case(Spreadsheet, &[], "douze cellule suivante efface ça", vec![typed("12"), key(Key::Tab)])]
    #[case(Spreadsheet, &["7"], "cellule suivante efface ça", vec![key(Key::Tab)])]
    #[case(
        Spreadsheet, &[], "douze cellule suivante treize efface ça",
        vec![typed("12"), key(Key::Tab)]
    )]
    fn efface_ca_erases_only_what_was_dictated(
        #[case] mode: DictationMode,
        #[case] before: &[&str],
        #[case] text: &str,
        #[case] actions: Vec<Action>,
    ) {
        assert_eq!(run_after(text, mode, before), actions);
    }

    #[rstest]
    #[case(Text, &["Bonjour."], "Relis.", vec![Speak("Bonjour.".into())])]
    #[case(Text, &[], "Relis.", vec![])]
    #[case(Spreadsheet, &[], "quarante relis", vec![typed("40"), Speak("40".into())])]
    fn relis_reads_the_last_dictation(
        #[case] mode: DictationMode,
        #[case] before: &[&str],
        #[case] text: &str,
        #[case] actions: Vec<Action>,
    ) {
        assert_eq!(run_after(text, mode, before), actions);
    }

    // --- Mode tableur ------------------------------------------------------

    #[rstest]
    #[case(
        "douze virgule cinq cellule suivante quarante",
        vec![typed("12,5"), key(Key::Tab), typed("40")]
    )]
    #[case(
        "Douze virgule cinq, cellule suivante, quarante.",
        vec![typed("12,5"), key(Key::Tab), typed("40")]
    )]
    #[case(
        "12,5 cellule suivante 40.",
        vec![typed("12,5"), key(Key::Tab), typed("40")]
    )]
    #[case("Mille deux cents, ligne suivante.", vec![typed("1200"), key(Key::Enter)])]
    #[case("1 200 suivant", vec![typed("1200"), key(Key::Tab)])]
    #[case("1\u{202f}200 suivant", vec![typed("1200"), key(Key::Tab)])]
    #[case("Trois mars, cellule suivante.", vec![typed("03/03"), key(Key::Tab)])]
    #[case(
        "Paris cellule suivante Lyon",
        vec![typed("Paris"), key(Key::Tab), typed("Lyon")]
    )]
    #[case(
        "douze suivant treize suivant",
        vec![typed("12"), key(Key::Tab), typed("13"), key(Key::Tab)]
    )]
    #[case("Cellule précédente.", vec![Combo(Modifier::Shift, Key::Tab)])]
    // Whisper hears the plural now and then.
    #[case("12,5, cellules suivantes", vec![typed("12,5"), key(Key::Tab)])]
    #[case("Cellules précédentes.", vec![Combo(Modifier::Shift, Key::Tab)])]
    #[case("Lignes suivantes.", vec![key(Key::Enter)])]
    #[case("remonter", vec![key(Key::Up)])]
    #[case("descendre", vec![key(Key::Down)])]
    #[case("valider", vec![key(Key::Enter)])]
    #[case("deux trois", vec![typed("2 3")])]
    #[case("J'ai marqué deux points.", vec![typed("J'ai marqué 2 points")])]
    #[case("Une pomme.", vec![typed("1 pomme")])]
    #[case("Mode texte.", vec![SetMode(Text)])]
    #[case("Le 12 €.", vec![typed("Le 12 €")])]
    fn spreadsheet_mode_understands_numbers_and_commands_anywhere(
        #[case] text: &str,
        #[case] actions: Vec<Action>,
    ) {
        assert_eq!(run(text, Spreadsheet), actions);
    }

    #[test]
    fn a_line_break_in_a_cell_uses_the_configured_keys() {
        let text = Transcript::french("rue des Lilas à la ligne Paris");
        let history = DictationHistory::new();
        let excel = interpret(&text, Spreadsheet, &CommandGrammar::french(), &history);
        assert_eq!(
            excel,
            vec![
                typed("rue des Lilas"),
                Combo(Modifier::Alt, Key::Enter),
                typed("Paris")
            ]
        );
        let calc = CommandGrammar::french().with_cell_line_break(CellLineBreak::PrimaryEnter);
        let calc = interpret(&text, Spreadsheet, &calc, &history);
        assert_eq!(calc[1], Combo(Modifier::Primary, Key::Enter));
    }

    #[test]
    fn decimals_use_the_grammar_separator() {
        let grammar = CommandGrammar::french()
            .with_decimal_separator('.')
            .expect("valid separator");
        let actions = interpret(
            &Transcript::french("douze virgule cinq"),
            Spreadsheet,
            &grammar,
            &DictationHistory::new(),
        );
        assert_eq!(actions, vec![typed("12.5")]);
    }

    // --- Aller à une cellule ----------------------------------------------

    fn go_to(reference: &str) -> Action {
        Action::GoToCell(SpreadsheetApp::default(), reference.into())
    }

    #[rstest]
    #[case("Cellule B12.", "B12")]
    #[case("cellule b12", "B12")]
    #[case("Va en D4.", "D4")]
    #[case("Va à la cellule A1.", "A1")]
    #[case("Aller en AB27", "AB27")]
    #[case("Allez en C3.", "C3")]
    #[case("Atteindre E5", "E5")]
    // Whisper sometimes writes the column apart, or the row in words.
    #[case("Cellule B 12.", "B12")]
    #[case("Va en C douze.", "C12")]
    #[case("Cellule B-12", "B12")]
    fn a_cell_is_reached_by_its_reference(#[case] said: &str, #[case] reference: &str) {
        assert_eq!(run(said, Spreadsheet), vec![go_to(reference)]);
    }

    #[test]
    fn a_value_can_follow_the_jump() {
        assert_eq!(
            run("cellule B12 quarante", Spreadsheet),
            vec![go_to("B12"), typed("40")]
        );
    }

    #[test]
    fn the_next_cell_is_still_the_next_cell() {
        assert_eq!(run("cellule suivante", Spreadsheet), vec![key(Key::Tab)]);
    }

    #[rstest]
    // Only in spreadsheet mode: in a text, these are words.
    #[case("Cellule B12.", Text)]
    #[case("Va en D4.", Text)]
    // Not a reference: a column has at most three letters.
    #[case("Va en vacances.", Spreadsheet)]
    #[case("Cellule ABCD4.", Spreadsheet)]
    fn other_words_are_not_a_jump(#[case] said: &str, #[case] mode: DictationMode) {
        assert!(!run(said, mode)
            .iter()
            .any(|a| matches!(a, Action::GoToCell(..))));
    }

    #[test]
    fn the_jump_uses_the_configured_spreadsheet() {
        let calc = CommandGrammar::french().with_spreadsheet(SpreadsheetApp::Calc);
        let actions = interpret(
            &Transcript::french("cellule B12"),
            Spreadsheet,
            &calc,
            &DictationHistory::new(),
        );
        assert_eq!(
            actions,
            vec![Action::GoToCell(SpreadsheetApp::Calc, "B12".into())]
        );
    }

    // --- Formules ---------------------------------------------------------

    #[rstest]
    // As Whisper writes them, « égal » already turned into « = ».
    #[case("= somme de A1 à A5.", "=SOMME(A1:A5)")]
    #[case("= B2 + C2.", "=B2+C2")]
    #[case("= moyenne de C3 à C10", "=MOYENNE(C3:C10)")]
    #[case("= B 4 x 2", "=B4*2")]
    #[case("=C5-D5.", "=C5-D5")]
    #[case("Égale maximum de A2 à A20.", "=MAX(A2:A20)")]
    #[case("=SOMME(A1:A5).", "=SOMME(A1:A5)")]
    // As said, word by word.
    #[case("égal somme de A1 à A5", "=SOMME(A1:A5)")]
    #[case("égal B2 plus C2", "=B2+C2")]
    #[case("égal C5 moins D5", "=C5-D5")]
    #[case("égal B4 fois deux", "=B4*2")]
    #[case("égal D2 divisé par E2", "=D2/E2")]
    #[case("égal D2 multiplié par 1,5", "=D2*1,5")]
    #[case("égal minimum de B1 à B9", "=MIN(B1:B9)")]
    #[case("égal nombre de A1 à A9", "=NB(A1:A9)")]
    #[case("égal somme de A1 à A5 divisé par 2", "=SOMME(A1:A5)/2")]
    #[case("égal somme de A1 et C1", "=SOMME(A1;C1)")]
    fn a_formula_is_typed_as_the_spreadsheet_reads_it(#[case] said: &str, #[case] formula: &str) {
        assert_eq!(run(said, Spreadsheet), vec![typed(formula)]);
    }

    #[test]
    fn a_command_ends_the_formula() {
        assert_eq!(
            run("égal B2 plus C2 cellule suivante quarante", Spreadsheet),
            vec![typed("=B2+C2"), key(Key::Tab), typed("40")]
        );
    }

    #[test]
    fn a_formula_can_start_in_the_next_cell() {
        assert_eq!(
            run("douze cellule suivante égal B2 fois deux", Spreadsheet),
            vec![typed("12"), key(Key::Tab), typed("=B2*2")]
        );
    }

    #[rstest]
    #[case("=")]
    #[case("égal")]
    #[case("égal somme")]
    #[case("= ) ) ( ,")]
    #[case("égal à à A")]
    #[case("égal 12,")]
    #[case("égal ÷ × 3,")]
    #[case("=SOMME((((")]
    fn odd_formulas_never_panic_nor_type_empty_text(#[case] said: &str) {
        for action in run(said, Spreadsheet) {
            assert_ne!(action, typed(""), "{said:?}");
        }
    }

    #[rstest]
    #[case("Égal à lui-même.", Text)]
    #[case("Le total égal quarante.", Spreadsheet)]
    fn egal_inside_a_value_is_a_word(#[case] said: &str, #[case] mode: DictationMode) {
        assert!(!run(said, mode)
            .iter()
            .any(|a| matches!(a, Type(t) if t.starts_with('='))));
    }

    // --- Entrées dégénérées ----------------------------------------------

    #[rstest]
    #[case("")]
    #[case("   ")]
    #[case("...")]
    #[case(" ? ! ")]
    #[case("\u{a0}")]
    fn nothing_said_types_nothing(#[case] text: &str) {
        assert_eq!(run(text, Text), vec![]);
        assert_eq!(run(text, Spreadsheet), vec![]);
    }

    #[rstest]
    #[case("virgule virgule point")]
    #[case("mille mille mille milliards de milliards de milliards")]
    #[case("efface ça relis annule efface le mot")]
    #[case("point")]
    #[case("deux points")]
    #[case("à la ligne à la ligne")]
    fn odd_utterances_never_panic_nor_type_empty_text(#[case] text: &str) {
        for mode in [Text, Spreadsheet] {
            for action in run(text, mode) {
                assert_ne!(action, typed(""), "{text:?} in {mode:?}");
            }
        }
    }

    /// Every sequence of one to three words of a small vocabulary, in both
    /// modes: no panic, no empty text.
    #[test]
    fn no_word_sequence_panics_nor_types_empty_text() {
        for text in crate::numbers::tests::word_sequences() {
            for mode in [Text, Spreadsheet] {
                for action in run_after(&text, mode, &["a"]) {
                    assert_ne!(action, typed(""), "{text:?} in {mode:?}");
                }
            }
        }
    }

    #[test]
    fn text_is_never_typed_with_a_non_breaking_space_first_unless_dictated() {
        let actions = run("Bonjour", Text);
        assert!(!matches!(&actions[0], Type(t) if t.starts_with(NBSP)));
    }
}
