//! A corpus of utterances as Whisper writes them, and what they type: a
//! regression net over `interpret`, read by hand when it changes.

use domain::command::CommandGrammar;
use domain::history::DictationHistory;
use domain::interpret::interpret;
use domain::mode::DictationMode;
use domain::transcript::Transcript;

const TEXT: &[&str] = &[
    "Bonjour Madame, je vous écris au sujet de la facture du trois mars.",
    "Bonjour virgule je vous écris point à la ligne Cordialement",
    "Est-ce que tu viens demain point d'interrogation",
    "J'ai acheté 12 pommes et deux kilos de poires.",
    "Il faut faire le point sur le projet.",
    "Rendez-vous au point de rencontre.",
    "Cellule suivante.",
    "Efface ça.",
    "Mode tableur.",
    "Sous-titres réalisés par la communauté d'Amara.org",
];

const SPREADSHEET: &[&str] = &[
    "Dupont, cellule suivante, Marie, cellule suivante, douze virgule cinq, ligne suivante.",
    "Quatre-vingt-dix-neuf euros cinquante cellule suivante 1 200 cellule suivante trois mars",
    "soixante et onze virgule zéro huit suivant mille deux cent trente-quatre valider",
    "Remonter. Remonter.",
    "cellule précédente efface ça vingt",
    "12 rue des Lilas à la ligne 75001 Paris",
    "Mode texte.",
];

fn render(mode: DictationMode, corpus: &[&str]) -> String {
    let grammar = CommandGrammar::french();
    let history = DictationHistory::new();
    corpus
        .iter()
        .map(|text| {
            let actions = interpret(&Transcript::french(*text), mode, &grammar, &history);
            format!("{text}\n  => {actions:?}\n")
        })
        .collect()
}

#[test]
fn text_mode_corpus() {
    insta::assert_snapshot!(render(DictationMode::Text, TEXT));
}

#[test]
fn spreadsheet_mode_corpus() {
    insta::assert_snapshot!(render(DictationMode::Spreadsheet, SPREADSHEET));
}
