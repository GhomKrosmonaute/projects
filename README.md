# Ghom Projects

Application de bureau pour ouvrir ses projets Git en onglets, avec leurs worktrees, leur graph, un éditeur de code et des agents (Claude Code, agy, Codex) qui prennent le relais quand un quota est atteint.

**Attention : les agents sont toujours lancés sans demande de permission.** Ils peuvent modifier des fichiers et exécuter des commandes sans confirmation. L'application demande une fois si vous faites confiance à chaque projet.

Le comportement attendu est décrit dans [docs/SPEC.md](docs/SPEC.md).

## Développer

Il faut Git, Rust, Node 24, pnpm et les [prérequis de Tauri](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev
pnpm check && cargo test --workspace
```

## Ajouter un agent

Dans Paramètres > Ajouter un agent, ou avec un fichier TOML dans `agents/` du dossier de configuration (`~/.config/ghom-projects` sous Linux). Les définitions fournies dans [crates/core/agents](crates/core/agents) servent d'exemple.

## Site

Le site [projects.ghom.fr](https://projects.ghom.fr) est dans [site](site) (Astro, anglais et français). Vercel le publie à chaque push sur `main`.

```sh
pnpm --filter site dev
```

## Publier une version

1. Une seule fois : ajouter le secret GitHub Actions `TAURI_SIGNING_PRIVATE_KEY`, avec la clé privée qui correspond à `pubkey` dans `crates/app/tauri.conf.json`. Sans cette clé, les applications installées ne peuvent plus être mises à jour.
2. Changer `version` dans `Cargo.toml`, puis pousser le tag correspondant, par exemple `v0.2.0`.
3. Vérifier la release créée en brouillon, puis la publier : les applications installées la proposent alors.

Les paquets ne sont pas signés par Microsoft ni Apple : Windows et macOS affichent un avertissement à l'installation.
