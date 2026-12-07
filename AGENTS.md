# Vellum — Règles projet pour les agents

## Architecture en couches (Clean Architecture)
Le workspace Rust (`crates/`) est découpé en 5 crates avec sens de dépendance strict :
1. `vellum-domain` : entités, traits/ports, erreurs (`VellumError`), configurations. **Interdiction** d'y ajouter des dépendances d'infrastructure (`rusqlite`, `axum`, `dioxus`, `zip`, `reqwest`).
2. `vellum-storage` : dépôts SQLite WAL (`rusqlite` uniquement avec requêtes paramétrées `params!`).
3. `vellum-plugins` : formats, convertisseurs, enrichisseurs, liseuses (`KoboReader.sqlite` en `SQLITE_OPEN_READ_ONLY` uniquement), traduction, plugins externes.
4. `vellum-core` : cas d'usage métier, lecteur, serveur OPDS/Web Companion (`axum`), presse RSS/Atom.
5. `vellum-ui` : interface Dioxus. Toute nouvelle fonctionnalité métier doit vivre dans `vellum-core`, pas dans les composants UI. L'UI n'accède jamais aux dépôts (`book_repo()`, `param_repo()`…) : elle passe par les services.

Les services de `vellum-core` dépendent des ports `vellum_domain::{BookStore, ParamStore, TagStore, SyncStore}`, pas des types de `vellum-storage`. Lectures SQLite : `db.read()` (pool) ; écritures : `db.lock()`.

## Interface
- Styles : classes et jetons de `styles.css` (`--space-*`, `--radius-*`, `--fs-*`, couleurs sémantiques). Pas de `style:` en ligne sauf pour une valeur calculée à l'exécution, pas de couleur hexadécimale dans le code Rust.
- Textes visibles : toujours via `translate` / `translate_fmt` (clés présentes dans `fr.json` et `en.json`) ; erreurs via `localized_error`.
- Actions destructrices : toujours via `ConfirmDialog`.

## Règles de sécurité obligatoires
- **`unsafe_code = "forbid"`** : ne jamais introduire de bloc `unsafe`.
- **HTML non fiable** (EPUB, CBZ, flux RSS/Atom) : toujours sanitiser via `ammonia::Builder` (voir `reader_provider.rs` et `news_service.rs`), jamais via regex seule.
- **Web Companion** (`web_companion_assets.rs`) : toujours échapper les données dynamiques injectées dans le DOM via `escapeHtml(...)` et les segments d'URL via `urlPart(...)`. **Jamais** de gestionnaire inline (`onclick=...`) ni de JavaScript construit à partir de données : utiliser `data-action` / `data-arg` (délégation). La CSP à nonce bloque tout script inline non autorisé.
- **Archives et fichiers non fiables** : lire les entrées via `vellum_domain::io::ReadLimitExt` (`read_to_end_limited`), jamais `read_to_end` sans limite.
- **Chemins venant de l'extérieur** (sync cloud, base, liseuse) : passer par `vellum_domain::safe_join` / `is_safe_relative_path` avant tout accès disque.
- **Noms de fichiers** : toujours passer par `BookService::sanitize_filename` (anti path traversal).
- **Serveur OPDS / Web Companion** (`opds_server/mod.rs`) : préserver les en-têtes `X-Content-Type-Options: nosniff`, `X-Frame-Options: SAMEORIGIN`, `Referrer-Policy`, la CSP à nonce, le CORS explicite (aucune origine par défaut), le contrôle `Origin` anti-CSRF, l'écoute sur `127.0.0.1` par défaut et le jeton obligatoire (`resolve_opds_token`, `router_with_token`).
- **Secrets** (mots de passe, jetons, clés API) : toujours via `SecretStore`, jamais en clair dans SQLite ni dans les arguments d'une commande.

## Qualité & Validation avant commit
- Toujours exécuter :
  - `cargo fmt --all --check`
  - `cargo test`
  - `cargo clippy --workspace --all-targets`
- Surveiller la taille de `target/` (éviter l'accumulation inutile d'artefacts debug).
- Documentation technique : [README.md](README.md), [docs/architecture-c4.md](docs/architecture-c4.md), [docs/security.md](docs/security.md).

