# Changelog

Les versions suivent [Semantic Versioning](https://semver.org/lang/fr/) ; ce
fichier suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/).

## [Unreleased]

## [0.3.1] - 2026-12-21

### Corrigé

- Sur un processeur sans les instructions AVX2, FMA ou F16C (certains
  Celeron, Pentium ou Atom), l'app se fermait d'un coup à la première
  transcription. Elle le signale désormais dans la fenêtre, avant même de
  télécharger le modèle.

### Ajouté

- Journal dans un fichier, pour comprendre un plantage :
  `%APPDATA%\dictatingUnicorns\logs\dictating-unicorns.log` sous Windows
  (`~/.local/share` sous Linux, `~/Library/Application Support` sous macOS).
  Il garde les sessions précédentes et ne contient jamais le texte dicté.

## [0.3.0] - 2026-12-11

### Ajouté

- Raccourcis personnalisables dans les réglages : cliquer sur la touche de
  « Dicter », « Changer de mode » ou « Lire la sélection », puis appuyer sur
  la combinaison voulue (Échap pour annuler, « Aucun » pour couper les deux
  derniers). Une touche qui tape du texte seule, ou déjà prise par une autre
  action, est refusée avec la raison ; une touche prise par une autre app
  est signalée à l'enregistrement.

## [0.2.0] - 2026-12-11

### Corrigé

- Transcription huit fois plus rapide sous Windows : whisper.cpp était
  compilé sans optimisation dans les versions publiées (24 s pour une
  phrase de 4 s, 3 s désormais). Il vise aussi les processeurs AVX2 au lieu
  de celui de la machine de compilation, qui pouvait faire planter l'app
  sur un PC plus ancien.

### Ajouté

- Aller à une cellule en la nommant, en mode tableur : « cellule B12 »,
  « va en D4 ». Le tableur se choisit dans les réglages (Excel,
  LibreOffice Calc ou Google Sheets), chacun ayant ses touches.
- Formules dictées en mode tableur : « égal somme de A1 à A5 » donne
  `=SOMME(A1:A5)`, « égal B2 plus C2 » donne `=B2+C2` ; aussi moins, fois,
  divisé par, moyenne, minimum, maximum, nombre.
- Icône dans la barre système : ouvrir l'app, passer en mode texte ou
  tableur, réglages, quitter. Fermer la fenêtre la range dans la barre
  système : la dictée reste disponible ; « Quitter » arrête l'app.
- Relancer l'app quand elle tourne déjà rouvre sa fenêtre au lieu d'en
  démarrer une seconde.
- Bulle de dictée : elle remplace la pastille d'écoute et affiche, au fil
  des pauses, les phrases tapées (« efface ça » les retire aussi de la
  bulle), le niveau du micro et le mode. Elle reste trois secondes après
  la dictée pour relire la dernière phrase.
- Dernières dictées dans la fenêtre principale, avec Relire (à voix haute)
  et Copier. Gardées en mémoire seulement : effacées à la fermeture.

### Modifié

- La fenêtre principale devient un tableau de bord : l'état et le mode à
  gauche, le micro avec son niveau pendant la dictée, les raccourcis, et
  les dernières dictées à droite.

## [0.1.1] - 2026-12-10

### Ajouté

- Mise à jour automatique : l'app vérifie au lancement puis chaque jour,
  télécharge la nouvelle version, vérifie sa signature et son empreinte,
  et l'installe hors dictée (l'installateur `.msi` passe à la fermeture).
  Carte « Mises à jour » dans les réglages : automatiques, me prévenir, ou
  jamais (poste géré par un service informatique).

## [0.1.0] - 2026-12-10

Première préversion : la dictée fonctionne de bout en bout, sous Windows.

### Ajouté

- Dictée en français, entièrement sur la machine (Whisper) : maintenez **F9**
  et parlez, le texte s'écrit dans l'application active.
- Frappe phrase par phrase : chaque phrase s'écrit dès que vous marquez une
  pause, sans attendre de relâcher la touche.
- Mode tableur : dictez une valeur, dites « cellule suivante » ou « ligne
  suivante » ; les décimaux prennent la virgule.
- **F8** passe du mode texte au mode tableur ; « mode tableur » et « mode
  texte » aussi, à la voix.
- Commandes vocales : ponctuation (« virgule », « point d'interrogation »…),
  « à la ligne », « nouveau paragraphe », « efface ça », « efface le mot »,
  « annule ».
- Détection de la parole Silero : les silences et les bruits ne sont pas
  transcrits, ni les phrases que Whisper invente sur un silence.
- **F10** lit à voix haute le texte sélectionné, avec une voix française
  si le système en a une ; le presse-papiers est rendu tel quel.
- Fenêtre **Réglages** : choix du micro, touche maintenue ou bascule, mode
  au démarrage, modèle, taille du texte. Les touches et le séparateur
  décimal se règlent dans `settings.toml`.
- Indicateur d'écoute : une pastille en bas de l'écran montre que l'app
  écoute, avec le niveau du micro, sans prendre le focus.
- Installateur Windows (`.msi`), avec le runtime Visual C++ inclus.
- Le modèle de transcription se télécharge au premier lancement et son
  empreinte SHA-256 est vérifiée.
