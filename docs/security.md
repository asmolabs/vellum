# Architecture Sécurité — Vellum

Ce document recense la surface d'attaque de **Vellum**, les contrôles de sécurité implémentés dans le code et les recommandations opérationnelles.

---

## 1. Surface d'attaque & Modèle de menaces

| Vecteur | Actif exposé | Risque principal |
| :--- | :--- | :--- |
| Fichiers EPUB / CBZ / RSS non fiables | WebView Dioxus, Web Companion, EPUB générés | XSS stocké (`<script>`, `onerror`, `javascript:`, `<svg onload=...>`) |
| Serveur HTTP `OpdsServer` (`127.0.0.1` par défaut, LAN `0.0.0.0` sur option) | Bibliothèque locale, fichiers livres, API progression | Accès non autorisé (LAN ou page web malveillante via `localhost`), CSRF, CORS trop permissif, sniffing MIME, clickjacking |
| Deltas de synchronisation cloud | Système de fichiers hôte | Écriture / suppression hors bibliothèque via chemins absolus ou `..` |
| Archives et fichiers malformés | Mémoire du processus | Bombes de décompression, paniques sur fichiers tronqués |
| Noms de fichiers / archives ZIP | Système de fichiers hôte | Path traversal (`../`, `.`, `..`, caractères de contrôle) |
| Base SQLite locale & bases tierces | Données bibliothèque, `metadata.db`, `KoboReader.sqlite` | Injection SQL, corruption de base tierce |
| Mémoire & FFI Rust | Processus desktop | Corruption mémoire (`unsafe`) |

---

## 2. Contrôles de sécurité implémentés

### A. Sûreté mémoire (`unsafe_code = "forbid"`)
- `Cargo.toml` (à la racine du workspace) interdit strictement tout bloc `unsafe` dans l'ensemble des crates du workspace via `[workspace.lints.rust] unsafe_code = "forbid"`.

### B. Protection anti-XSS par liste blanche (`ammonia`)
- **Lecteur interne (`vellum-core/src/reader_provider/html.rs`)** :
  - `sanitize_reader_html` s'appuie sur `ammonia::Builder` (analyseur HTML5 `html5ever`, liste blanche stricte de balises/attributs).
  - Bloque `<script>`, `<iframe>`, `<svg>`, `onerror`/`onload`, `javascript:` tout en autorisant les schémas `data:` pour les images embarquées et les attributs `class`, `id`, `alt`, `title`, `src`, `width`, `height`, `loading`.
- **Générateur de presse RSS/Atom (`vellum-core/src/news_service/feed_parser.rs`)** :
  - `sanitize_article_html` supprime les pixels de suivi `1×1` puis passe le contenu dans `ammonia::Builder` avant l'écriture dans l'EPUB généré.
  - Les URL `data:` ne sont acceptées que sur `img[src]` pour des images matricielles (`attribute_filter`) : pas de `data:text/html` dans les liens.
- **Web Companion (`vellum-core/src/opds_server/web_companion_assets.rs` et `assets/web_companion/{library,reader}.html`)** :
  - Les données dynamiques et messages d'erreur injectés dans le DOM passent par `escapeHtml(...)` ; les segments d'URL par `urlPart(...)` (`encodeURIComponent`).
  - **Aucun gestionnaire inline** (`onclick=...`) : les actions passent par `data-action` / `data-arg` et une délégation d'événements. Ne jamais construire de JavaScript à partir de données (l'échappement HTML est décodé par le navigateur avant l'exécution d'un attribut `on*`).
  - Chaque page est servie avec une **Content-Security-Policy** à nonce aléatoire (`script-src 'nonce-…'`) : seul le `<script nonce="__CSP_NONCE__">` de la page s'exécute.

### C. Durcissement du serveur OPDS & Web Companion (`vellum-core/src/opds_server/mod.rs`)
- **Écoute locale par défaut** : `DEFAULT_BIND_HOST = 127.0.0.1`. L'exposition au réseau local (`0.0.0.0`) est une option explicite (réglage « Accessible depuis le réseau local », paramètre `opds_lan_enabled`).
- **Jeton obligatoire** : `resolve_opds_token` utilise `VELLUM_OPDS_TOKEN` ou génère un jeton aléatoire au premier lancement (stocké dans `SecretStore`). Le middleware `auth_and_security_headers` accepte, en comparaison à temps constant :
  - `Authorization: Bearer <jeton>` ;
  - `Authorization: Basic` avec le jeton comme mot de passe (liseuses OPDS comme KOReader) ;
  - `x-auth-key` (KOReader Progress Sync : jeton ou MD5 du jeton) ;
  - le cookie de session `vellum_token` (`HttpOnly; SameSite=Strict`), posé quand une page est ouverte avec `?token=` ;
  - `?token=` dans l'URL. Seul `/api/v1/health` est public.
- **Anti-CSRF** : toute requête `POST`/`PUT` dont l'en-tête `Origin` ne correspond pas à `Host` est refusée (`403`).
- **En-têtes de sécurité HTTP** appliqués à toutes les réponses :
  - `X-Content-Type-Options: nosniff`
  - `X-Frame-Options: SAMEORIGIN`
  - `Referrer-Policy: no-referrer` (le jeton ne fuit pas dans le `Referer`)
- **CORS explicite** : aucune origine tierce autorisée par défaut ; liste blanche optionnelle via `VELLUM_OPDS_CORS_ORIGINS` (séparée par des virgules), méthodes et en-têtes explicites.
- **Téléchargements sûrs** :
  - L'en-tête `Content-Disposition` sanitise le nom de fichier via `BookService::sanitize_filename`.
  - Les fichiers sont servis en streaming avec prise en charge de `Range` (`serve_file`, `tower_http::services::ServeFile`) : pas de chargement complet en mémoire.

### D. Protection contre le Path Traversal
- `BookService::sanitize_filename` (`vellum-core/src/book_service/mod.rs`) :
  - Remplace les séparateurs et caractères interdits (`/`, `\`, `:`, `*`, `?`, `"`, `<`, `>`, `|`) ainsi que les caractères de contrôle (`c.is_control()`).
  - Supprime les points en début/fin (`.trim_matches('.')`) et rejette explicitement `.` et `..` en retournant un nom de repli sûr (`book`).

- **Chemins issus de la synchronisation cloud** : `vellum_domain::is_safe_relative_path` / `safe_join` refusent les chemins absolus et les composants `..` ; un livre reçu avec un tel chemin est ignoré. `BookService::delete_book` ne supprime un dossier entier que s'il a la forme `Auteur/Livre/fichier`.
- **Suppression sur liseuse** : `resolve_device_book_path` refuse `..` et les chemins absolus hors du point de montage.

### E. Fichiers non fiables
- Toute lecture d'une entrée d'archive passe par `vellum_domain::io::ReadLimitExt` (`read_to_end_limited` / `read_to_string_limited`, plafond `MAX_ARCHIVE_ENTRY_BYTES` = 128 Mio) : protection contre les bombes de décompression.
- Les flux RSS/Atom sont lus par morceaux avec un plafond de 16 Mio.
- Les analyseurs binaires (MOBI) bornent tous les index par la taille réelle des tables lues.

### F. Plugins
- **WASM (`wasmi`)** : carburant et mémoire bornés, aucune fonction hôte ; la sortie renvoyée par le plugin est vérifiée contre la taille de sa mémoire avant allocation.
- **Plugins script** : processus natifs de **confiance totale** (droits de l'utilisateur, sans bac à sable). Ils sont tués au-delà de 10 minutes. N'installer que des plugins de confiance.

### G. Persistance SQLite
- Toutes les requêtes dans `vellum-storage` utilisent des **paramètres liés** (`rusqlite::params!`).
- Les importateurs de bases externes (`calibre_importer.rs`, `ereader/kobo.rs`) ouvrent les fichiers tiers avec `OpenFlags::SQLITE_OPEN_READ_ONLY`.

---

## 3. Recommandations d'exploitation

1. **Sur réseau partagé / Wi-Fi public** : laisser l'option « Accessible depuis le réseau local » désactivée. Le jeton d'accès (affiché dans Réglages › Serveur) est toujours exigé ; le régénérer en le supprimant du trousseau (`opds_token`) ou fixer le vôtre via `VELLUM_OPDS_TOKEN`.
2. **Credentials SMTP & Google Drive** : `SecretStore` (`vellum-core/src/secret_store.rs`) stocke `smtp_password`, `gdrive_client_secret`, `opds_token` et les clés API des plugins (champs `password`, ex. ComicVine, Hardcover) dans le trousseau système (Linux Secret Service via `secret-tool`, macOS Keychain via `security -i`, le secret transitant par stdin et jamais par la ligne de commande) avec repli vers `secrets.json` créé directement en `0600` (environnements headless/Docker) ; les secrets éventuellement présents dans d'anciennes bases SQLite sont migrés et effacés automatiquement au démarrage. Les jetons OAuth Google Drive sont persistés séparément dans `gdrive_tokens.json` (`0600`).

