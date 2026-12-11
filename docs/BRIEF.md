# dictatingUnicorns — Brief de conception

Dec 10, 2026 · @Alexandre Gambier

## Contexte et objectifs

dictatingUnicorns est un logiciel de saisie vocale gratuit, hors ligne et multiplateforme (Windows, macOS, Linux). Il rejoint la suite Unicorns aux côtés de browsingUnicorns, sendingUnicorns et Coding Unicorns, en Rust avec le kit `unicorns-ui`.

On parle, le logiciel transcrit localement, puis tape le texte dans l'application qui a le focus : Word, LibreOffice, un navigateur, un tableur. Aucune donnée vocale ne quitte l'ordinateur et il n'y a pas d'abonnement.

**Utilisatrices visées**

| Profil | Difficulté | Ce que le logiciel doit apporter |
| --- | --- | --- |
| Personne dyslexique | Écrire et relire un texte long sur ordinateur | Dictée fiable avec ponctuation, aperçu avant envoi, relecture à voix haute |
| Personne privée de sa main dominante | Taper au clavier, naviguer dans un tableur au travail | Déclenchement par une seule touche, commandes vocales de navigation entre cellules, saisie des nombres |

**Objectifs mesurables de la v1**

- Dicter une phrase et la voir apparaître dans n'importe quelle application en moins de 2 s après la fin de la parole (modèle `small`, CPU récent).
- Remplir une ligne de tableur entièrement à la voix : valeurs, passage de cellule, passage de ligne.
- Fonctionner sans connexion réseau après le premier téléchargement du modèle.
- Rester sous 150 Mo de RAM hors modèle, pour rester dans l'esprit léger de la suite.

## Besoins fonctionnels et non fonctionnels

La v1 couvre la dictée, deux modes de déclenchement, les commandes vocales du tableur, l'aperçu, la ponctuation et la relecture à voix haute.

**Fonctionnels**

| ID | Besoin | Priorité |
| --- | --- | --- |
| F1 | Dicter du texte en français et le taper dans l'application active | v1 |
| F2 | Touche à maintenir (push-to-talk) : on parle tant qu'elle est enfoncée | v1 |
| F3 | Touche bascule : un appui démarre, un appui arrête | v1 |
| F4 | Touches configurables, utilisables d'une seule main (ex. F9, Pause, Insert, touche du pavé numérique) | v1 |
| F5 | Navigation tableur à la voix : « cellule suivante », « cellule précédente », « ligne suivante », « remonter », « descendre » | v1 |
| F6 | Nombres et montants : « douze virgule cinq » → `12,5`, « mille deux cents » → `1200`, dates « trois mars » → `03/03` | v1 |
| F7 | Correction : « efface ça » (dernier segment tapé), « annule » (Ctrl/Cmd+Z), « efface le mot » | v1 |
| F8 | Ponctuation automatique, plus la ponctuation dictée : « virgule », « point », « à la ligne », « nouveau paragraphe » | v1 |
| F9 | Aperçu avant envoi : bulle flottante éditable, Entrée pour envoyer, Échap pour jeter | v1 |
| F10 | Relecture à voix haute du texte dicté ou de la sélection courante | v1 |
| F11 | Mode « tableur » qui interprète les nombres et les commandes, et mode « texte » qui tape tout tel quel | v1 |
| F12 | Vocabulaire personnel (noms propres, termes métier) injecté comme amorce du moteur | v2 |
| F13 | Démarrage à la voix (mot-clé) | v2 |

**Non fonctionnels**

- **Hors ligne et privé** : transcription 100 % locale, aucune télémétrie.
- **Latence** : moins de 2 s entre la fin de la parole et la frappe (CPU 4 cœurs, modèle `small`).
- **Multiplateforme** : Windows 10+, macOS 12+, Linux X11 (Wayland en v2, voir les risques).
- **Accessibilité** : grandes cibles, police lisible, contraste fort, tout le paramétrage faisable au clavier d'une main.
- **Maintenabilité** : clean architecture, domaine sans dépendance externe, couverture de tests du domaine au-dessus de 90 %.

## Choix techniques

Le moteur de transcription est whisper.cpp via `whisper-rs`, exécuté en local. Il gère bien le français et produit déjà la ponctuation et les majuscules. Chaque crate ci-dessous n'est utilisé que dans la couche infrastructure, derrière un trait du domaine.

| Fonction | Crate (version au 10/12/2026) | Remarques |
| --- | --- | --- |
| Interface | `eframe` / `egui` **0.31** + `unicorns-ui` (tag v0.2.2) | Rester sur egui 0.31 tant que `unicorns-ui` n'est pas monté en version, comme Coding Unicorns. egui 0.38 existe mais casserait le kit. |
| Transcription | `whisper-rs` 0.16 | Features `metal` (macOS), `vulkan` ou `cuda` en option. Langue forcée à `fr`. |
| Modèle | ggml `small` (\~470 Mo) par défaut, `large-v3-turbo` quantifié q5 en option | Téléchargé au premier lancement avec `ureq` + vérification SHA-256, comme l'updater de Coding Unicorns. |
| Capture audio | `cpal` 0.18 | Micro par défaut ou choisi. Conversion en mono 16 kHz f32. |
| Rééchantillonnage | `rubato` 5 | Du taux natif du micro (44,1 / 48 kHz) vers 16 kHz. |
| Détection de parole | `voice_activity_detector` 0.2 (Silero) | Coupe les silences de début et de fin, et découpe en segments en mode bascule. |
| Raccourcis globaux | `global-hotkey` 0.11 | Donne les événements *Pressed* et *Released*, nécessaires au push-to-talk. |
| Frappe simulée | `enigo` 0.6 | `text()` pour le texte, `key()` pour Tab, Entrée, flèches, Ctrl+Z. Sous Linux, feature `x11rb` (évite libxdo). |
| Presse-papiers | `arboard` 3.7 | Stratégie de secours : coller les longs textes (Ctrl/Cmd+V), puis restaurer le presse-papiers. |
| Synthèse vocale | `tts` 0.26 | SAPI/WinRT sous Windows, AVFoundation sous macOS, speech-dispatcher sous Linux. |
| Icône de barre système | `tray-icon` 0.28 | Menu : démarrer, mode texte/tableur, paramètres, quitter. |
| Config | `serde` + `toml` + `dirs-next` | Même format que Coding Unicorns. |
| Erreurs et logs | `thiserror` 2 (domaine), `anyhow` (app), `log` + `env_logger` |  |
| Tests | `mockall` 0.15, `rstest`, `insta` (snapshots du parseur) |  |

Whisper n'est pas un modèle temps réel : on transcrit un segment complet, au relâchement de la touche ou à la fin d'une phrase détectée par la VAD. C'est ce qui donne la latence d'environ 1 à 2 s.

## Architecture clean

Le code est découpé en cinq crates, et une seule règle s'applique : les dépendances pointent vers le domaine, jamais dans l'autre sens. Whisper, cpal ou enigo peuvent être remplacés sans toucher une ligne du domaine ni des cas d'usage.

&#91;embedded content: architecture en couches · 5 crates\]

L'infrastructure dépend de l'application pour implémenter ses ports : c'est l'inversion de dépendance. Seule `app` connaît toutes les crates, et c'est le seul endroit où l'on choisit les implémentations concrètes.

| Couche | Contient | Ne doit jamais contenir |
| --- | --- | --- |
| domain | Types métier, règles pures, `interpret`, machine à états | I/O, threads, crates externes, egui |
| application | Cas d'usage, ports (traits), `DictationService`, erreurs applicatives | Détails d'une technologie (whisper, cpal, enigo) |
| infrastructure | Un adapter par port et par technologie | Règles métier, décisions sur le sens d'une phrase |
| presentation | Vues egui, `ViewModel`, `UiIntent`, i18n | Appels directs à whisper ou enigo, logique de commande |
| app | `main.rs`, câblage, choix des adapters selon l'OS | Logique métier |

## Domaine : entités et règles

Le cœur du domaine est une fonction pure : `interpret(transcript, mode, grammar, history) -> Vec<Action>`. Elle transforme ce que Whisper a entendu en une liste d'actions clavier, sans rien savoir du micro, du modèle ni de l'OS. C'est la partie la plus testée du projet.

**Entités et objets valeur**

| Type | Rôle |
| --- | --- |
| `Transcript` | Texte brut renvoyé par le moteur, avec langue et durée |
| `DictationMode` | `Text` (tout est tapé, sauf la ponctuation dictée et quelques commandes) ou `Spreadsheet` (nombres et commandes de navigation interprétés partout) |
| `TriggerMode` | `Hold` (push-to-talk) ou `Toggle` |
| `Hotkey` | Touche + modificateurs, validés (pas de touche alphanumérique seule) |
| `VoiceCommand` | `NextCell`, `PreviousCell`, `NextRow`, `Up`, `Down`, `NewLine`, `NewParagraph`, `DeleteLast`, `DeleteWord`, `Undo`, `ReadBack`, `SwitchMode(DictationMode)` |
| `Action` | Ce qu'il faut exécuter : `Type(String)`, `Key(Key)`, `Combo(Modifier, Key)`, `Backspace(usize)`, `Speak(String)` |
| `Key` | Énumération du domaine (Tab, Enter, Up, Down, Left, Right, Backspace, Z…), traduite en touches enigo par l'infrastructure |
| `CommandGrammar` | Table phrase → commande, chargée depuis la config, avec synonymes |
| `DictationHistory` | Segments tapés de la session, pour savoir combien effacer sur « efface ça » |

**Grammaire par défaut**

| Phrase dite | Commande | Action produite |
| --- | --- | --- |
| « cellule suivante », « suivant » | `NextCell` | Tab |
| « cellule précédente » | `PreviousCell` | Maj+Tab |
| « ligne suivante », « valider » | `NextRow` | Entrée |
| « remonter », « descendre » | `Up` / `Down` | Flèche haut / bas |
| « à la ligne » | `NewLine` | Entrée (texte) ou Alt+Entrée dans une cellule, configurable |
| « nouveau paragraphe » | `NewParagraph` | Entrée ×2 |
| « efface ça » | `DeleteLast` | Backspace × longueur du dernier segment |
| « efface le mot » | `DeleteWord` | Ctrl+Backspace (Option+Backspace sur macOS) |
| « annule » | `Undo` | Ctrl+Z / Cmd+Z |
| « relis » | `ReadBack` | Lecture vocale du dernier segment |
| « mode tableur », « mode texte » | `SwitchMode` | Changement de mode, annoncé à voix haute |
| « cellule B12 », « va en B12 », « va à la cellule B12 », « atteindre B12 » | `GoToCell` (mode tableur) | Ouvre la zone « atteindre » du tableur choisi dans les réglages, y tape la référence, puis Entrée : F5 pour Excel (Ctrl+G y met en gras en français), Ctrl+Maj+F5 pour LibreOffice Calc, Ctrl+G (Cmd+G) pour Google Sheets |

**Règles**

1. Normalisation avant analyse : minuscules, suppression de la ponctuation que Whisper ajoute autour d'une commande (« Cellule suivante. » est une commande).
2. En mode `Text`, une commande n'est reconnue que si elle forme tout l'énoncé. Seules la ponctuation dictée et « à la ligne » sont reconnues au milieu d'une phrase. Cela évite de transformer « passe à la cellule suivante du rapport » en Tab.
3. En mode `Spreadsheet`, les commandes sont reconnues partout, et l'énoncé est découpé autour d'elles : « douze virgule cinq cellule suivante quarante » → `Type("12,5")`, `Key(Tab)`, `Type("40")`.
4. Nombres : Whisper écrit souvent déjà des chiffres. Le normaliseur ne convertit que les nombres restés en lettres, gère « virgule » décimale, « mille », « million », les formes « soixante-dix », « quatre-vingt-dix », et supprime les espaces de milliers (« 1 200 » → `1200`) en mode tableur pour que la cellule reste numérique.
5. Le séparateur décimal suit la locale configurée (`,` par défaut en français).
6. « efface ça » n'efface que ce que dictatingUnicorns a tapé dans la session, jamais au-delà.
7. Le domaine ne connaît ni Ctrl ni Cmd : il émet `Modifier::Primary`, que l'adapter traduit selon l'OS.
8. Une référence de cellule a une à trois lettres puis un numéro de ligne : Whisper l'écrit d'un bloc (« B12 »), séparée (« B 12 », « B-12 ») ou avec la ligne en lettres (« C douze ») ; toutes donnent `B12`. Elle n'est lue qu'en mode tableur, après une des phrases ci-dessus.
9. Formules, en mode tableur : un énoncé (ou ce qui suit une commande de déplacement) qui commence par « égal » ou par « = » est une formule, jusqu'à la commande suivante. Whisper en écrit souvent déjà une partie (« = B2 + C2 », « =C5-D5 ») : les symboles sont gardés, les mots lus — « plus », « moins », « fois », « multiplié par », « divisé par », « sur » ; « à » entre deux cellules donne une plage, « et » sépare les arguments ; « somme », « moyenne », « minimum », « maximum », « nombre », « produit », « arrondi » donnent les fonctions françaises (`SOMME`, `MOYENNE`, `MIN`, `MAX`, `NB`, `PRODUIT`, `ARRONDI`) — et les espaces retirés : « égal somme de A1 à A5 divisé par 2 » → `=SOMME(A1:A5)/2`. Les parenthèses ouvertes sont toujours refermées.

## Ports et adapters

Chaque dépendance au monde extérieur passe par un trait défini dans la couche application. L'infrastructure fournit une implémentation par technologie, et les tests utilisent des fakes en mémoire.

```rust
// crates/application/src/ports.rs
pub trait AudioRecorder: Send {
    fn start(&mut self) -> Result<(), AudioError>;
    /// Arrête et renvoie l'audio mono 16 kHz f32.
    fn stop(&mut self) -> Result<AudioClip, AudioError>;
    fn level(&self) -> f32; // niveau pour le vu-mètre
}

pub trait SpeechToText: Send + Sync {
    fn transcribe(&self, clip: &AudioClip, opts: &SttOptions) -> Result<Transcript, SttError>;
}

pub trait VoiceDetector: Send {
    /// Découpe un flux en segments de parole, sans les silences.
    fn segments(&mut self, clip: &AudioClip) -> Vec<AudioClip>;
}

pub trait KeyboardOutput: Send {
    fn execute(&mut self, actions: &[Action]) -> Result<(), OutputError>;
}

pub trait SpeechSynthesizer: Send {
    fn speak(&mut self, text: &str) -> Result<(), TtsError>;
    fn stop(&mut self);
}

pub trait SelectionReader: Send {
    /// Texte sélectionné dans l'app active (copie + lecture du presse-papiers).
    fn selected_text(&mut self) -> Result<Option<String>, OutputError>;
}

pub trait HotkeySource: Send {
    fn register(&mut self, binding: &HotkeyBinding) -> Result<(), HotkeyError>;
    fn events(&self) -> crossbeam_channel::Receiver<HotkeyEvent>; // Pressed / Released
}

pub trait ModelStore: Send + Sync {
    fn ensure(&self, model: ModelId, progress: &dyn Fn(f32)) -> Result<PathBuf, ModelError>;
}

pub trait SettingsRepository: Send + Sync {
    fn load(&self) -> Result<Settings, SettingsError>;
    fn save(&self, settings: &Settings) -> Result<(), SettingsError>;
}
```

| Port | Adapter de production | Fake de test |
| --- | --- | --- |
| `AudioRecorder` | `CpalRecorder` (cpal + rubato) | `FakeRecorder` qui renvoie un WAV de fixture |
| `SpeechToText` | `WhisperStt` (whisper-rs, contexte chargé une seule fois) | `ScriptedStt` qui renvoie un texte prévu |
| `VoiceDetector` | `SileroVad` | `PassThroughVad` |
| `KeyboardOutput` | `EnigoKeyboard`, plus `ClipboardPaste` (arboard) pour les textes longs | `RecordingKeyboard` qui mémorise les actions |
| `SpeechSynthesizer` | `SystemTts` (crate `tts`) | `SilentTts` |
| `SelectionReader` | `ClipboardSelection` (Ctrl/Cmd+C puis restauration) | `FixedSelection` |
| `HotkeySource` | `GlobalHotkeys` (global-hotkey) | `ManualHotkeys` piloté par le test |
| `ModelStore` | `HttpModelStore` (ureq + SHA-256, dossier `dirs-next::data_dir()`) | `LocalModelStore` |
| `SettingsRepository` | `TomlSettings` (`config_dir()/dictatingUnicorns/settings.toml`) | `InMemorySettings` |

Les erreurs de chaque port sont des `enum` `thiserror` propres à la couche application. Les erreurs des crates (cpal, whisper) sont converties dans l'adapter et ne remontent jamais telles quelles.

## Cas d'usage et flux de dictée

Chaque cas d'usage est une struct de la couche application, qui reçoit ses ports par injection (génériques ou `Box<dyn Port>`) et expose une seule méthode `execute`.

| Cas d'usage | Déclencheur | Ce qu'il fait |
| --- | --- | --- |
| `StartDictation` | Touche pressée (Hold) ou premier appui (Toggle) | Démarre l'enregistrement, passe l'état à `Listening`, affiche l'indicateur |
| `StopDictation` | Touche relâchée (Hold) ou second appui (Toggle) | Arrête l'enregistrement, VAD, transcription, `interpret`, puis aperçu ou exécution directe |
| `ConfirmPreview` | Entrée dans la bulle d'aperçu | Exécute les actions (éventuellement corrigées), les ajoute à l'historique |
| `DiscardPreview` | Échap | Jette le segment |
| `ReadBack` | Commande « relis » ou bouton | Lit le dernier segment à voix haute |
| `ReadSelection` | Raccourci dédié | Lit la sélection de l'app active |
| `SwitchMode` | Commande vocale, menu ou raccourci | Bascule `Text` / `Spreadsheet` et l'annonce |
| `PrepareModel` | Premier lancement ou changement de modèle | Télécharge, vérifie, charge le modèle avec progression |
| `UpdateSettings` | Fenêtre de paramètres | Valide puis enregistre les réglages, réenregistre les raccourcis |

&#91;embedded content: flux d'une dictée · push-to-talk\]

Si l'aperçu est désactivé, les actions issues de `interpret()` sont tapées dès la fin de la transcription.

**Machine à états de la session** : `Idle` → `Listening` → `Transcribing` → `Previewing` (si l'aperçu est actif) → `Idle`. Un appui pendant `Transcribing` est ignoré et signalé par un son court. Cette machine vit dans le domaine (`SessionState::on(event) -> (SessionState, Vec<Effect>)`), donc testable sans thread.

**Threads**

- Thread UI (egui) : affichage seulement, ne bloque jamais.
- Thread audio (callback cpal) : pousse les échantillons dans un tampon circulaire.
- Thread worker : VAD, Whisper et frappe, reçoit des commandes via `crossbeam-channel` et renvoie des événements à l'UI, qui appelle `ctx.request_repaint()`.
- Le contexte Whisper est chargé une fois au démarrage et réutilisé (chargement de plusieurs secondes).

**Avant la frappe** : l'aperçu ne doit pas voler le focus. La bulle est une fenêtre egui sans décoration, toujours au premier plan. À la confirmation, l'app la cache, attend environ 80 ms que le focus revienne à l'application cible, puis tape.

## Interface unicorns-ui et accessibilité

L'app vit surtout dans la barre système. Elle affiche trois surfaces, toutes dessinées avec `unicorns-ui` : la fenêtre de réglages, l'indicateur d'écoute et la bulle d'aperçu.

**Installation du thème** (une fois, au démarrage) :

```rust
let palettes = unicorns_ui::Palettes::family();
unicorns_ui::install(&cc.egui_ctx, &palettes, egui::ThemePreference::System);
```

| Surface | Composants du kit | Contenu |
| --- | --- | --- |
| Fenêtre de réglages | `TitleBar`, `kit::card`, `kit::switch_row`, `kit::segmented`, `kit::primary_button` | Cartes « Raccourcis », « Micro », « Modèle », « Mode par défaut », « Commandes vocales » (table éditable de la grammaire), « Lecture vocale » (voix, vitesse) |
| Indicateur d'écoute | `kit::pill`, couleurs de la `Palette` | Petite pastille flottante : « Écoute… » (cyan), « Transcription… » (violet), avec vu-mètre |
| Bulle d'aperçu | `kit::card_frame`, `kit::field` multiligne, `kit::primary_button` | Texte éditable, actions détectées affichées en `kit::chip` (« → Tab », « ↵ Entrée »), boutons Envoyer, Relire, Jeter |
| Barre système | `tray-icon` | Démarrer/arrêter, mode Texte/Tableur, Réglages, Quitter |

**Accessibilité**

- Taille de texte réglable (100 à 175 %) via `ctx.set_zoom_factor`, et police avec bon espacement. Option d'une police adaptée à la dyslexie (OpenDyslexic, licence OFL) via `unicorns_ui::install_with_fonts`.
- Tout se règle au clavier, d'une main : ordre de tabulation logique, anneau de focus cyan du kit.
- Cibles d'au moins 32 px de haut.
- Retour sonore discret au début et à la fin de l'écoute, désactivable.
- Toutes les chaînes dans un module `i18n` (français d'abord), comme les autres apps de la suite.

La vue ne contient aucune logique : elle lit un `ViewModel` produit par la couche présentation et renvoie des `UiIntent` (ex. `UiIntent::ConfirmPreview(text)`).

## Mise à jour automatique

L'app se met à jour seule, sans action de ta mère ou de ta sœur : elle vérifie au démarrage puis toutes les 24 h, télécharge en arrière-plan et installe quand aucune dictée n'est en cours. Le mécanisme reprend celui de Coding Unicorns (`src/updater`) : un manifeste `latest.json` et les binaires publiés sur GitHub Pages par le workflow de release, avec vérification SHA-256.

**Mutualiser avec la suite** : extraire l'updater de Coding Unicorns dans une crate partagée `unicorns-updater`, sur le modèle de `unicorns-ui`. dictatingUnicorns l'utilise derrière ses ports, et les autres apps de la suite en profitent.

**Répartition dans les couches**

| Couche | Éléments |
| --- | --- |
| domain | `UpdatePolicy` (`Automatic`, `NotifyOnly`, `Off`), `ReleaseInfo`, `select_update(manifest, current, platform)`, règle « jamais pendant une session active » |
| application | Ports `ReleaseFeed` (lit le manifeste), `AssetDownloader`, `UpdateInstaller` ; cas d'usage `CheckForUpdate`, `DownloadUpdate`, `ApplyUpdate` ; planification toutes les 24 h |
| infrastructure | `PagesReleaseFeed` (ureq), `VerifiedDownloader` (SHA-256 + signature), installeurs `SelfReplace` (binaire portable, bundle macOS), `AppImageReplace`, `MsiStager` (Windows) |
| presentation | Pastille discrète « Mise à jour installée, redémarrage au prochain lancement », carte « Mises à jour » dans les réglages (politique, version actuelle, notes de version) |

**Déroulé**

1. Au démarrage puis toutes les 24 h, `CheckForUpdate` lit `https://ajustor.github.io/dictatingUnicorns/latest.json` sur le thread worker.
2. Si la version est plus récente (`semver`) et la politique `Automatic`, `DownloadUpdate` récupère l'asset de la plateforme, plafonné en taille, et vérifie le SHA-256 et la signature.
3. `ApplyUpdate` attend l'état `Idle` de la session : on ne remplace jamais le binaire pendant une écoute, une transcription ou un aperçu.
4. Le binaire est remplacé (`self-replace`), l'ancien est gardé en `.old`, et la nouvelle version prend effet au prochain lancement. Sous Windows MSI, le `.msi` est préparé et lancé avec `msiexec /quiet` à la fermeture.
5. Au lancement suivant, si l'app plante avant d'avoir atteint l'état prêt, elle restaure le `.old` et passe la politique à `NotifyOnly` (retour arrière automatique).

**Sécurité**

- Le SHA-256 du manifeste protège d'un téléchargement corrompu, pas d'un site compromis, puisque le manifeste et le binaire viennent du même endroit. Ajouter une signature ed25519 (minisign) du binaire, vérifiée avec une clé publique intégrée à l'app (crate `minisign-verify`).
- HTTPS avec les certificats du système (`ureq` feature `platform-verifier`), comme Coding Unicorns, pour fonctionner derrière le proxy d'une entreprise.
- Une option `Off` pour un poste de travail géré par un service informatique.

**Les modèles Whisper** suivent un circuit séparé : `ModelStore` ne retélécharge un modèle que si le manifeste annonce un nouveau SHA-256, avec l'accord de l'utilisatrice, à cause de leur taille (environ 500 Mo).

**Tests** : `select_update` et la règle « pas pendant une session » en unitaire ; cas d'usage avec un `FakeReleaseFeed` et un `RecordingInstaller` ; refus d'un asset sans signature ou au SHA-256 faux, comme les tests existants de Coding Unicorns.

## Arborescence du workspace Cargo

Une crate par couche : le compilateur fait alors respecter la règle de dépendance. Une crate `domain` qui importerait `cpal` ne compilerait pas, puisque `cpal` n'est pas dans son `Cargo.toml`.

```
dictatingUnicorns/
├── Cargo.toml                 # workspace, versions partagées
├── crates/
│   ├── domain/                # aucune dépendance hors std (+ thiserror)
│   │   └── src/
│   │       ├── action.rs      # Action, Key, Modifier
│   │       ├── command.rs     # VoiceCommand, CommandGrammar
│   │       ├── numbers.rs     # nombres FR en lettres -> chiffres
│   │       ├── interpret.rs   # interpret(transcript, mode, grammar, history)
│   │       ├── session.rs     # machine à états
│   │       ├── history.rs     # DictationHistory
│   │       └── settings.rs    # Settings, Hotkey, modes (validés)
│   ├── application/           # dépend de domain
│   │   └── src/
│   │       ├── ports.rs       # traits AudioRecorder, SpeechToText…
│   │       ├── use_cases/     # start_dictation.rs, stop_dictation.rs…
│   │       └── dictation_service.rs  # orchestre la session
│   ├── infrastructure/        # dépend de application + crates externes
│   │   └── src/
│   │       ├── audio/cpal_recorder.rs
│   │       ├── stt/whisper_stt.rs
│   │       ├── vad/silero_vad.rs
│   │       ├── output/enigo_keyboard.rs, clipboard_paste.rs
│   │       ├── tts/system_tts.rs
│   │       ├── hotkeys/global_hotkeys.rs
│   │       ├── models/http_model_store.rs
│   │       └── settings/toml_settings.rs
│   ├── presentation/          # dépend de application + egui + unicorns-ui
│   │   └── src/
│   │       ├── view_model.rs  # ViewModel, UiIntent
│   │       ├── settings_window.rs
│   │       ├── listening_pill.rs
│   │       ├── preview_bubble.rs
│   │       └── i18n.rs
│   └── app/                   # binaire dictating-unicorns : composition root
│       └── src/main.rs        # instancie les adapters, les injecte, lance eframe + tray
├── assets/                    # icône, sons de début/fin
├── packaging/                 # comme Coding Unicorns : AppImage, .app/.pkg, MSI (wix)
└── tests/fixtures/            # WAV en français pour les tests d'intégration
```

**Cargo.toml du workspace (extrait)**

```toml
[workspace]
members = ["crates/*"]
resolver = "2"

[workspace.package]
edition = "2021"
rust-version = "1.89"

[workspace.dependencies]
eframe = "0.31"
egui = "0.31"
unicorns-ui = { git = "https://github.com/Ajustor/unicorns-ui", tag = "v0.2.2" }
whisper-rs = "0.16"
cpal = "0.18"
rubato = "5"
enigo = { version = "0.6", default-features = false, features = ["x11rb"] }
global-hotkey = "0.11"
tts = "0.26"
arboard = "3"
tray-icon = "0.28"
thiserror = "2"
crossbeam-channel = "0.5"

[workspace.lints.rust]
unsafe_code = "forbid"   # levé seulement dans infrastructure si besoin

[workspace.lints.clippy]
all = { level = "warn", priority = -1 }
```

Vérifier la feature Linux exacte d'enigo 0.6 (`x11rb` ou `xdo`) au moment de l'ajout, car elle a changé entre les versions.

## Stratégie de tests et qualité

La pyramide suit les couches. Le domaine porte l'essentiel des tests, car c'est là que se trouvent les règles qui comptent pour les utilisatrices.

| Niveau | Cible | Outils | Exemples |
| --- | --- | --- | --- |
| Unitaire domaine | `interpret`, `numbers`, `session`, `history` | `rstest` (tableaux de cas), `insta` (snapshots) | « douze virgule cinq » → `12,5` ; « Cellule suivante. » → `[Key(Tab)]` ; en mode texte, « passe à la cellule suivante du rapport » reste du texte |
| Unitaire application | Cas d'usage avec fakes | Fakes maison, `mockall` si besoin | `StopDictation` avec `ScriptedStt` et `RecordingKeyboard` : vérifier la liste exacte d'actions |
| Intégration | `WhisperStt` sur de vrais WAV | `#[ignore]` par défaut, lancés avec `cargo test -- --ignored` | Fixtures enregistrées par ta mère et ta sœur (avec leur accord) : phrase, ligne de tableur, nombres |
| Manuel | Frappe réelle dans Excel, LibreOffice Calc, Word, navigateur | Check-list par OS | Ligne complète de tableur à la voix sur Windows, macOS, Linux |

**Règles de qualité**

- `cargo fmt`, `cargo clippy -- -D warnings` et `cargo test` en CI (GitHub Actions, matrice Windows / macOS / Ubuntu), comme pour Coding Unicorns.
- Couverture du domaine au-dessus de 90 % (`cargo llvm-cov`).
- Aucun `unwrap()` hors tests ; erreurs typées dans domaine et application.
- Un test d'architecture simple : un script CI vérifie que `crates/domain/Cargo.toml` ne liste que `thiserror`.
- Chaque nouvelle commande vocale arrive avec ses cas de test positifs et négatifs.

## Plan de mise en œuvre

Sept jalons, du cœur vers l'extérieur. Chacun se termine par quelque chose de testable, et ta mère peut essayer dès le jalon 4.

1. **Squelette du workspace** : les cinq crates, lints, CI sur trois OS, `main.rs` qui ouvre une fenêtre `unicorns-ui` vide.
   - Fini quand : la CI est verte sur Windows, macOS et Ubuntu.
2. **Domaine** : `Action`, `VoiceCommand`, `CommandGrammar`, `numbers`, `interpret`, machine à états, `DictationHistory`.
   - Fini quand : au moins 60 cas de test passent, dont tous les exemples de la section Domaine.
3. **Application** : ports, cas d'usage, `DictationService`, fakes.
   - Fini quand : un test de bout en bout en mémoire passe (touche → faux audio → faux STT → actions enregistrées).
4. **Première dictée réelle** : `CpalRecorder`, `WhisperStt`, `HttpModelStore`, `EnigoKeyboard`, `GlobalHotkeys` en push-to-talk.
   - Fini quand : maintenir F9, dicter une phrase, la voir tapée dans un éditeur de texte.
5. **Mode tableur** : grammaire complète, mode bascule, « efface ça », « annule », VAD.
   - Fini quand : une ligne de 5 cellules avec nombres décimaux se remplit à la voix dans Excel et LibreOffice Calc.
6. **Confort et dyslexie** : bulle d'aperçu, indicateur d'écoute, `SystemTts`, lecture de la sélection, réglages, barre système.
   - Fini quand : ta sœur rédige un e-mail d'un paragraphe en dictée avec relecture, sans toucher au clavier hors raccourci.
7. **Packaging** : installeurs Windows (MSI via wix), macOS (.app signée + demande des autorisations Micro et Accessibilité), Linux (AppImage), page sur le site de la suite, workflow de release qui publie \`latest.json\` signé, et mise à jour automatique.
   - Fini quand : installation sur l'ordi de ta mère sans outil de développement.

Tu peux reprendre ces jalons comme tickets dans la base « Coding Unicorns — Tickets », ou dans une base dédiée, pour les faire traiter par la boucle `/notion-tickets`.

## Risques, spécificités OS et points ouverts

Le plus gros risque n'est pas la transcription, mais l'envoi de touches dans d'autres applications. Chaque OS le protège différemment.

| Risque | Impact | Parade |
| --- | --- | --- |
| macOS : autorisations Micro, Accessibilité et Surveillance de l'entrée | Sans elles, ni raccourci global ni frappe | `NSMicrophoneUsageDescription` dans l'Info.plist, écran d'accueil qui guide l'activation, bundle signé (même procédure de resignature que Coding Unicorns) |
| Linux Wayland | `global-hotkey` et la frappe X11 ne marchent pas sous Wayland | v1 : session X11 (ou XWayland pour les apps cibles). v2 : portails `GlobalShortcuts` et `RemoteDesktop`, ou libei |
| Windows : applications lancées en administrateur | Windows bloque la frappe simulée vers une app plus privilégiée | Le documenter ; ne pas lancer l'app en admin par défaut |
| Antivirus d'entreprise | La frappe simulée peut être signalée | Binaire signé, et validation avec le service informatique de l'employeur de ta mère |
| Hallucinations de Whisper sur du silence (ex. « Sous-titres réalisés par la communauté d'Amara.org ») | Texte parasite tapé | VAD avant transcription, rejet des segments trop courts, liste noire de phrases connues |
| Caractères accentués sous Linux | Certains caractères absents du clavier actif échouent | Bascule auto sur `ClipboardPaste` si `text()` échoue |
| PC ancien | `small` trop lent sur CPU | Choix du modèle dans les réglages (`base`), GPU via `metal` / `vulkan` |
| Excel en mode édition de cellule | Les flèches déplacent le curseur dans le texte au lieu de changer de cellule | Utiliser Tab et Entrée pour valider ; flèches seulement après validation, documenté dans l'aide |

**Points ouverts**

- Quel tableur ta mère utilise-t-elle au travail (Excel, Google Sheets dans le navigateur, LibreOffice) ? Cela décide des tests du jalon 5.
- Peut-elle installer un logiciel sur son poste de travail, ou faut-il l'accord du service informatique ?
- Quelle est la configuration des ordinateurs (processeur, RAM, carte graphique) ? Cela décide du modèle par défaut.
- Quelle touche lui est la plus facile à atteindre de la main non dominante ? Une pédale USB qui envoie une touche (ex. F9) reste possible sans changer le code.
- Licence de dictatingUnicorns : MIT, comme `unicorns-ui` ? (whisper.cpp est sous MIT, les modèles Whisper aussi.)

## Prompt de démarrage pour Claude Code

Crée un dossier vide `dictatingUnicorns`, exporte ce brief en Markdown dans `docs/BRIEF.md`, puis lance Claude Code dans ce dossier avec le prompt ci-dessous. Il traite un jalon à la fois et s'arrête pour validation.

```markdown
Tu démarres dictatingUnicorns, un logiciel de dictée vocale de la suite Unicorns.
Lis d'abord docs/BRIEF.md en entier : c'est la spécification de référence.

Contraintes non négociables :
- Rust, workspace Cargo en clean architecture : crates domain, application,
  infrastructure, presentation, app (composition root).
- domain ne dépend que de std et thiserror. application ne dépend que de domain
  (+ crossbeam-channel). Aucune crate externe métier hors infrastructure.
- Interface avec unicorns-ui (git https://github.com/Ajustor/unicorns-ui, tag v0.2.2)
  et eframe/egui 0.31, comme Coding Unicorns.
- Transcription locale whisper-rs, langue fr. Rien ne sort de la machine.
- TDD sur le domaine : écris les tests avant le code, avec rstest.
- Pas de unwrap() hors tests. cargo fmt, clippy -D warnings et tests verts
  à chaque fin de jalon.

Travaille jalon par jalon, dans l'ordre de la section « Plan de mise en œuvre ».
Commence par le jalon 1 seulement. À la fin du jalon : résume ce qui est fait,
montre le résultat des tests, et attends ma validation avant le jalon suivant.
Si un point du brief est ambigu ou une version de crate a changé, demande-moi.
```

Crée aussi un `CLAUDE.md` à la racine avec les quatre premières contraintes, pour que chaque session les garde en tête.
