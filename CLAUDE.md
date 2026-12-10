# dictatingUnicorns

Logiciel de dictée vocale gratuit, hors ligne et multiplateforme de la suite
Unicorns. La spécification de référence est `docs/BRIEF.md` : la lire en entier
avant de travailler.

## Contraintes non négociables

- Rust, workspace Cargo en clean architecture : crates `domain`, `application`,
  `infrastructure`, `presentation`, `app` (composition root).
- `domain` ne dépend que de std et `thiserror`. `application` ne dépend que de
  `domain` (+ `crossbeam-channel`, et `thiserror` pour les erreurs des ports). Aucune crate externe métier hors
  `infrastructure`. Vérifié par `bash scripts/check-architecture.sh`.
- Interface avec `unicorns-ui` (git https://github.com/Ajustor/unicorns-ui, tag
  v0.2.2) et eframe/egui 0.31, comme Coding Unicorns.
- Transcription locale whisper-rs, langue fr. Rien ne sort de la machine.

## Façon de travailler

- TDD sur le domaine : les tests avant le code, avec `rstest`.
- Pas de `unwrap()` hors tests. `cargo fmt`, `cargo clippy --workspace
  --all-targets -- -D warnings` et `cargo test --workspace` verts à chaque fin
  de jalon.
- Un jalon à la fois (section « Plan de mise en œuvre » du brief), puis
  s'arrêter pour validation. Demander en cas d'ambiguïté ou si une version de
  crate a changé.
- Commandes shell préfixées par `rtk` (voir le CLAUDE.md global).
