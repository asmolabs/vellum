# Architecture Sécurité & Conformité OWASP ASVS 5.0 — Vellum

Ce document recense la surface d'attaque de **Vellum**, la cartographie de conformité **OWASP ASVS 5.0**, les contrôles de sécurité implémentés dans le code et les recommandations opérationnelles.

---

## 1. Surface d'attaque & Modèle de menaces

| Vecteur | Actif exposé | Risque principal |
| :--- | :--- | :--- |
| Fichiers EPUB / CBZ / RSS non fiables | WebView Dioxus, Web Companion, EPUB générés | XSS stocké (`<script>`, `onerror`, `javascript:`, `<svg onload=...>`), Zip Bomb / OOM |
| Serveur HTTP `OpdsServer` (`127.0.0.1` par défaut, LAN `0.0.0.0` sur option) | Bibliothèque locale, fichiers livres, API progression | Accès non autorisé (LAN ou page web malveillante via `localhost`), CSRF, CORS trop permissif, sniffing MIME, clickjacking |
| Synchronisation Cloud & Serveur distant | Système de fichiers local (`library_path`, dossier Drive) | Path traversal via métadonnées distantes (`../`, chemins absolus) |
| Flux RSS/Atom & Redirections HTTP | Réseau interne / métadonnées Cloud | SSRF vers `localhost`, RFC1918, link-local (`169.254.169.254`), CGNAT ou IPv4-mapped IPv6 |
| Plugins externes (WASM & Scripts CLI) | Mémoire hôte, fichiers temporaires, secrets locaux | Boucle infinie, allocation mémoire abusive (OOM), sortie du dossier plugin |
| Exports catalogue (CSV / BibTeX / XML) | Tableurs utilisateurs (Excel / LibreOffice Calc) | Injection de formules CSV (`=`, `+`, `-`, `@` — CWE-1236) |
| Deltas de synchronisation cloud | Système de fichiers hôte | Écriture / suppression hors bibliothèque via chemins absolus ou `..` |
| Archives et fichiers malformés | Mémoire du processus | Bombes de décompression, paniques sur fichiers tronqués |
| Noms de fichiers / archives ZIP | Système de fichiers hôte | Path traversal (`../`, `.`, `..`, caractères de contrôle) |
| Base SQLite locale & bases tierces | `metadata.db`, `KoboReader.sqlite`, `Calibre` | Injection SQL, corruption ou écriture accidentelle sur base liseuse |
| Mémoire & FFI Rust | Processus desktop | Corruption mémoire (`unsafe`) |

---

## 2. Cartographie OWASP ASVS 5.0 & Contrôles implémentés

### V1 — Architecture, Conception et Modélisation des Menaces
- **Clean Architecture stricte** : `vellum-domain` ne dépend d'aucune brique d'infrastructure (`rusqlite`, `axum`, `dioxus`, `zip`, `reqwest`).
- **Sûreté mémoire garantie par le compilateur** : `unsafe_code = "forbid"` au niveau workspace (`Cargo.toml`) — 0 bloc `unsafe` dans l'ensemble des crates.

### V2 / V3 — Authentification, Jetons & Gestion de Session (`opds_server`, `gdrive_oauth`)
- **Comparaison en temps constant sans fuite de longueur** (`opds_server/mod.rs`) : `constant_time_eq` compare les condensats `SHA-256` (32 octets fixes) du jeton reçu et de `VELLUM_OPDS_TOKEN` avant de vérifier la longueur.
- **Restriction des jetons d'URL aux méthodes de lecture** : le paramètre `?token=...` (nécessaire aux lecteurs OPDS tiers et aux balises `<audio>`/`<img>`) n'est accepté que sur `GET` / `HEAD` / `OPTIONS` ; toute mutation (`POST`, `PUT`) exige l'en-tête `Authorization: Bearer <token>`.
- **OAuth 2.0 PKCE S256 (RFC 7636)** (`sync_service/gdrive_oauth.rs`) : `code_verifier` haute entropie (96 caractères hexadécimaux / 384 bits d'aléa CSPRNG v4), `code_challenge_method=S256`, validation stricte du paramètre anti-CSRF `state` sur le callback loopback `127.0.0.1`.

### V5 — Validation des Entrées, Sanitisation & Encodage de Sortie
- **Anti-XSS par liste blanche HTML5 (`ammonia` / `html5ever`)** :
  - `reader_provider/html.rs` (`sanitize_reader_html`) et `news_service/feed_parser.rs` (`sanitize_article_html`) nettoient systématiquement le HTML non fiable (blocage de `<script>`, `<iframe>`, `<svg>`, `<object>`, `on*`, `javascript:`).
- **Anti-XSS DOM dans le Web Companion** (`assets/web_companion/library.html` et `reader.html`) :
  - Échappement systématique via `escapeHtml(...)`, encodage d'URL `encodeURIComponent(...)`, validation par liste blanche des thèmes CSS (`dark`, `sepia`, `light`) et utilisation d'attributs `data-*` (`dataset`) au lieu d'interpoler des chaînes dans `onclick="..."`.
- **Requêtes SQL 100 % paramétrées** (`vellum-storage`) : usage exclusif de `rusqlite::params!` / requêtes préparées PostgreSQL et MySQL.
- **Protection contre l'injection de formules CSV (CWE-1236)** (`catalog_exporter.rs`) : préfixage automatique par apostrophe (`'`) des cellules textuelles débutant par `=`, `+`, `-` ou `@` (hors nombres signés valides).
- **Protection contre le ReDoS** (`bulk_regex.rs`, `import_rules.rs`) : compilation des expressions régulières fournies par l'utilisateur via `RegexBuilder` avec plafonds `size_limit(2 MiB)` et `dfa_size_limit(2 MiB)`.

### V6 / V8 — Protection des Données & Stockage des Secrets (`secret_store.rs`, `config.rs`)
- **Trousseau OS natif sans exposition en ligne de commande** :
  - **Linux** : `secret-tool` avec passage du secret sur `stdin` (`Stdio::piped()`).
  - **macOS** : `security -i` en mode interactif via `stdin` (encodage hexadécimal `-X`) afin que le mot de passe n'apparaisse jamais dans la table des processus (`ps aux`).
- **Fichiers sensibles en permissions `0600` et écriture atomique** : `secrets.json`, `gdrive_tokens.json`, `connection.json`, `litestream.yml` et les fichiers temporaires de configuration des plugins externes (`vellum_ext_cfg_*.json`).
- **Migration automatique hors SQLite** : les secrets historiques (`smtp_password`, `gdrive_client_secret`) éventuellement présents dans `ParamRepository` sont transférés vers `SecretStore` puis purgés de la base au démarrage (`app_services.rs`).

### V7 — Journalisation et Gestion d'Erreurs
- **Caviardage des jetons dans les journaux HTTP** (`opds_server/mod.rs`) : `redact_uri_for_log` masque toute query string (`?[REDACTED]`) avant journalisation des erreurs `401 Unauthorized`, empêchant la fuite d'un jeton `?token=...` dans les logs.

### V10 / V12 — Intégrité des Fichiers, Archives ZIP & Confinement des Chemins
- **Confinement strict dans le répertoire racine (`BookService::resolve_within_root`)** :
  - Rejette tout chemin vide, absolu (`RootDir`, `Prefix`) ou contenant `..` (`ParentDir`).
  - Appliqué à `BookService` (`ensure_format_file`, `get_file_for_format`, `get_cover_file`, `remove_format_from_book`, `index_book_content`), `MailService::send_to_kindle`, `SyncService` (filtrage des deltas distants), `FolderSyncBackend` (`read_delta`, `upload_file`, `download_file`, `file_exists`) et `ExternalPluginLoader` (`wasm_file`).
  - `BookUserData` (`reader_store.rs`) et `LitestreamService` (`litestream.yml` avec échappement JSON strict des chemins) sanitisent tous les identifiants avant accès disque.
- **Protection contre les bombes de décompression (Zip Bombs / OOM)** :
  - Lecture bornée via `std::io::Read::take` sur les entrées d'archives EPUB (`MAX_EPUB_IMAGE_BYTES = 16 Mio`, `MAX_EPUB_CHAPTER_BYTES = 8 Mio`, budget total images `96 Mio`), CBZ (`MAX_CBZ_PAGE_BYTES = 24 Mio`, budget total `256 Mio`), extraction de couvertures (`16 Mio`) et flux RSS/Atom (`MAX_FEED_XML_BYTES = 8 Mio`).
- **Protection des bases tierces** : `KoboReader.sqlite` (`ereader/kobo.rs` avec encodage URI RFC 3986 complet `%`, `#`, `?`) et `metadata.db` Calibre (`calibre_importer.rs`) sont ouverts exclusivement avec `SQLITE_OPEN_READ_ONLY`, et l'éjection matériel (`DeviceService::eject_device`) vérifie après canonicalisation que la cible appartient à `/Volumes/` (macOS) ou `/media/` / `/run/media/` (Linux) sans invoquer de shell.

### V13 / V14 — Sécurité API, SSRF, En-têtes HTTP & Sandbox Plugins
- **Anti-SSRF sur les flux RSS/Atom et leurs redirections** (`news_service/mod.rs`) :
  - `validate_public_http_url` (exécuté sur l'URL initiale **et** à chaque redirection HTTP avec plafond à 3 sauts) autorise uniquement `http`/`https` et bloque `localhost`, `.localhost`, `.local`, `.internal`, les plages privées RFC1918, loopback, link-local (`169.254.0.0/16`), CGNAT (`100.64.0.0/10`), benchmarking (`198.18.0.0/15`), ULA IPv6 et **les adresses IPv6 mappées IPv4** (`::ffff:127.0.0.1`, `::ffff:169.254.169.254`).
- **En-têtes de sécurité HTTP systématiques** (`opds_server/mod.rs`) :
  - `X-Content-Type-Options: nosniff`
  - `X-Frame-Options: SAMEORIGIN`
  - `Referrer-Policy: no-referrer` (empêche toute fuite d'URL/jeton via l'en-tête `Referer`)
  - `Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=()`
  - `Cross-Origin-Opener-Policy: same-origin`
  - `Content-Security-Policy` durcie (`default-src 'self'; base-uri 'self'; object-src 'none'; form-action 'self'; frame-ancestors 'self'; ...`)
  - CORS explicite : aucune origine par défaut, liste blanche via `VELLUM_OPDS_CORS_ORIGINS`.
- **Sandbox WebAssembly (`wasmi`)** (`vellum-plugins/src/wasm.rs`) :
  - Zéro accès WASI / réseau / fichiers, compteur d'instructions (`max_fuel`), plafond de mémoire linéaire (`StoreLimits`), et vérification préalable que la longueur de sortie `out_len` retournée par le module ne dépasse jamais `max_memory_bytes` avant toute allocation hôte.

## 3. Détails d'implémentation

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
- Conversion AZW3 native (`converter::kf8`) : entrées EPUB lues via `read_to_end_limited`, chemins internes normalisés sans jamais remonter au-dessus de la racine de l'archive, XHTML invalide repris via `ammonia` (`html5ever`), profondeur d'imbrication bornée (200 niveaux) ; la relecture MOBI/KF8 (`kf8::reader`) vérifie toutes les bornes et plafonne le texte décompressé à 256 Mio.
- Les flux RSS/Atom sont lus par morceaux avec un plafond de 16 Mio.
- Les analyseurs binaires (MOBI) bornent tous les index par la taille réelle des tables lues.

### F. Plugins
- **WASM (`wasmi`)** : carburant et mémoire bornés, aucune fonction hôte ; la sortie renvoyée par le plugin est vérifiée contre la taille de sa mémoire avant allocation.
- **Plugins script** : processus natifs de **confiance totale** (droits de l'utilisateur, sans bac à sable). Ils sont tués au-delà de 10 minutes. N'installer que des plugins de confiance.

### G. Persistance SQLite
- Toutes les requêtes dans `vellum-storage` utilisent des **paramètres liés** (`rusqlite::params!`).
- Les importateurs de bases externes (`calibre_importer.rs`, `ereader/kobo.rs`) ouvrent les fichiers tiers avec `OpenFlags::SQLITE_OPEN_READ_ONLY`.

---

## 4. Recommandations d'exploitation

1. **Sur réseau partagé / Wi-Fi public** : laisser l'option « Accessible depuis le réseau local » désactivée. Le jeton d'accès (affiché dans Réglages › Serveur) est toujours exigé ; le régénérer en le supprimant du trousseau (`opds_token`) ou fixer le vôtre via `VELLUM_OPDS_TOKEN`.
2. **Plugins scripts externes (`~/.vellum/plugins/*/plugin.json`)** : contrairement aux plugins `.wasm` qui sont isolés dans la sandbox `wasmi`, les plugins basés sur scripts CLI s'exécutent avec les privilèges de l'utilisateur courant ; n'installer que des scripts audités provenant de sources de confiance.
3. **Credentials SMTP & Google Drive** : `SecretStore` (`vellum-core/src/secret_store.rs`) stocke `smtp_password`, `gdrive_client_secret`, `opds_token` et les clés API des plugins (champs `password`, ex. ComicVine, Hardcover) dans le trousseau système (Linux Secret Service via `secret-tool`, macOS Keychain via `security -i`, le secret transitant par stdin et jamais par la ligne de commande) avec repli vers `secrets.json` créé directement en `0600` (environnements headless/Docker) ; les secrets éventuellement présents dans d'anciennes bases SQLite sont migrés et effacés automatiquement au démarrage. Les jetons OAuth Google Drive sont persistés séparément dans `gdrive_tokens.json` (`0600`).

