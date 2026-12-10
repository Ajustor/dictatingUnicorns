# Changelog

Les versions suivent [Semantic Versioning](https://semver.org/lang/fr/) ; ce
fichier suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/).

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
- Réglages dans `settings.toml` : touche maintenue ou bascule, touches,
  modèle, séparateur décimal.
- Le modèle de transcription se télécharge au premier lancement et son
  empreinte SHA-256 est vérifiée.
