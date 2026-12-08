# Architecture & Modèle C4 — Vellum

Ce document décrit l'architecture logicielle de **Vellum** selon le modèle **C4** (Contexte, Conteneurs, Composants, Code) et les règles d'isolation entre couches.

---

## 1. Niveau C1 — Contexte Système

Vellum s'exécute sur le poste de l'utilisateur et interagit avec des liseuses USB, des clients OPDS/navigateurs sur le réseau local, des APIs externes de métadonnées et des backends de synchronisation.

```mermaid
flowchart LR
    User["Utilisateur Desktop"] --> Vellum["Vellum Desktop App"]
    Mobile["Navigateur Mobile / Liseuse OPDS"] <-->|"HTTP / OPDS 1.2 (LAN)"| Vellum
    Vellum <-->|"USB / Fichiers locaux"| EReader["Liseuses Kobo / Kindle"]
    Vellum -->|"HTTPS REST"| MetadataAPIs["Google Books / OpenLibrary"]
    Vellum -->|"HTTPS (RSS / Atom)"| Feeds["Flux d'actualités"]
    Vellum <-->|"Dossier partagé"| CloudFolder["Google Drive / iCloud / Dropbox"]
    Vellum -->|"SMTP"| MailServer["Serveur SMTP"]
    Vellum -->|"Réplication WAL (Litestream)"| S3["Stockage S3 / Backup"]
```

---

## 2. Niveau C2 — Conteneurs

Le workspace Rust (`Cargo.toml` / `crates/`) est découpé suivant le principe d'inversion de dépendances (Clean Architecture) :

```mermaid
flowchart TD
    UI["vellum-ui (Dioxus Desktop)"] --> Core["vellum-core (Services & Axum HTTP)"]
    UI --> Domain["vellum-domain (Entités & Ports)"]
    CLI["vellum-cli (CLI)"] --> Core
    CLI --> Domain
    Core --> Domain
    Core --> Storage["vellum-storage (SQLite WAL)"]
    Core --> Plugins["vellum-plugins (Adaptateurs)"]
    Storage --> Domain
    Plugins --> Domain

    Storage --> DB[("SQLite WAL\nvellum.db")]
    Core --> Files[("Bibliothèque locale\nEPUB / PDF / CBZ / Covers")]
```

| Crate | Rôle principal | Dépendances externes majeures |
| :--- | :--- | :--- |
| `vellum-domain` | Entités, ports de persistance (`BookStore`, `ParamStore`, `TagStore`, `SyncStore`), configurations, `VellumError` (codes stables), utilitaires sûrs (`safe_join`, `ReadLimitExt`, `fold_diacritics`) | `serde`, `chrono`, `uuid`, `thiserror`, `dirs`, `unicode-normalization` |
| `vellum-storage` | Implémentations SQLite WAL des ports (`BookRepository`, `TagRepository`, `ParamRepository`, `SyncRepository`) ; un écrivain + un pool de 4 connexions en lecture seule (`Database::lock` / `Database::read`) | `rusqlite` |
| `vellum-plugins` | Formats, convertisseurs (dont l'écrivain AZW3/KF8 natif `converter::kf8`), enrichissement, Kobo/Kindle, traduction, plugins CLI externes | `reqwest`, `zip`, `roxmltree`, `image`, `ammonia`, `flate2`, `rusqlite` (RO Kobo) |
| `vellum-core` | Cas d'usage métier, lecteur, sanitisation `ammonia`, i18n FR/EN, serveur OPDS/Web Companion | `axum`, `tower-http`, `ammonia`, `zip`, `lettre`, `rusqlite` (RO Calibre) |
| `vellum-cli` | Automatisation CLI (`import`, `list`, `audit`, `index`, `search-content`, `convert`, `export`) | `vellum-core`, `vellum-domain` |
| `vellum-ui` | Interface desktop réactive Dioxus, composants modaux, CSS | `dioxus` |

---

## 3. Niveau C3 — Composants (`vellum-core`)

À l'intérieur de `vellum-core`, les responsabilités sont séparées par service métier :

```mermaid
flowchart LR
    subgraph UI["vellum-ui"]
        Main["main.rs / État Dioxus"]
        ReaderModal["reader_modal.rs"]
    end

    subgraph Core["vellum-core"]
        BookSvc["BookService"]
        SeriesSvc["SeriesService"]
        SettingsSvc["SettingsService"]
        ConvSvc["ConversionService"]
        MetaSvc["MetadataService"]
        PluginSvc["PluginService"]
        Reader["reader_provider\n(ammonia)"]
        Opds["OpdsServer\n(Axum, jeton obligatoire, CSP)"]
        News["NewsService\n(ammonia)"]
        EpubEd["EpubEditor"]
        SyncSvc["SyncService"]
        DeviceSvc["DeviceService"]
        MailSvc["MailService"]
    end

    Main --> BookSvc
    Main --> Opds
    Main --> News
    Main --> EpubEd
    Main --> SyncSvc
    Main --> DeviceSvc
    Main --> MailSvc
    ReaderModal --> Reader

    BookSvc -->|"series()"| SeriesSvc
    BookSvc -->|"settings()"| SettingsSvc
    BookSvc --> ConvSvc
    BookSvc --> MetaSvc
    BookSvc --> PluginSvc
```

### Flux clés

1. **Import et organisation** : `BookService::import_book` détecte le format via `PluginService`, extrait les métadonnées, génère un nom de fichier sûr via `BookService::sanitize_filename` et un chemin via `NamingTemplate`, puis persiste dans `BookRepository`.
2. **Lecture sécurisée** : `reader_provider` extrait le chapitre EPUB/CBZ/TXT, réécrit les images embarquées en `data:image/...` et passe le HTML dans `sanitize_reader_html` (`ammonia`).
3. **Web Companion & OPDS** : `OpdsServer` expose `/opds` (XML Atom), `/api/*` (JSON) et `/read/{id}` (HTML), sur `127.0.0.1` par défaut, derrière un jeton obligatoire (Bearer, Basic, cookie de session, `x-auth-key` KOReader), un contrôle anti-CSRF, une CSP à nonce et des en-têtes HTTP de sécurité (voir [security.md](security.md)).
4. **Liseuses** : `DeviceService` délègue aux plugins Kobo / Kindle / générique. Pour une Kindle, le livre est converti en AZW3 par `EpubToAzw3ConverterPlugin` (réglage `engine` : `auto` = Calibre s'il est installé sinon moteur natif, `native`, `calibre`) ; le moteur natif `converter::kf8` (100 % Rust) lit l'EPUB, produit le balisage KF8 (squelettes/fragments, `aid`, liens `kindle:pos`/`kindle:embed`/`kindle:flow`) et écrit le conteneur PalmDB (texte compressé PalmDOC, index SKEL/fragments/NCX/guide, images, FDST/FLIS/FCIS). La session MTP Kindle appartient à un thread dédié (`vellum-mtp`) qui exécute les opérations en file ; la détection lit un indicateur atomique et n'attend jamais un transfert.
5. **Réglages et secrets** : `SettingsService` (via `BookService::settings()`) persiste les préférences ; mots de passe, jetons et clés API passent toujours par `SecretStore` (trousseau système).

---

## 4. Niveau C4 — Règles de découpe et points d'attention

- **Ports & adaptateurs** : les services de `vellum-core` (`BookService`, `SyncService`, `PluginService`, `NewsService`, `SeriesService`, `SettingsService`) dépendent des traits `vellum_domain::ports` (`Arc<dyn …>`), jamais des types SQLite ; ils se testent avec des dépôts en mémoire. `app_services.rs` est la racine de composition qui branche `vellum-storage`.
- **Pas d'accès direct à la base depuis l'UI** : `vellum-ui` passe par les services (`settings()`, `all_books()`, `set_rating`, `set_reading_status`…), jamais par `book_repo()` / `param_repo()`.
- **Erreurs** : `VellumError::code()` donne un code stable ; l'UI affiche `localized_error(locale, &err)` (`error.<code>` dans les tables FR/EN).
- **Pureté du domaine** : `vellum-domain` ne doit jamais importer `rusqlite`, `axum`, `zip` ou `dioxus`. Les erreurs techniques (`zip::result::ZipError`, erreurs SQLite) sont converties en `VellumError` dans les couches adaptateur/application.
- **Accès SQLite externes en lecture seule** : `vellum-core` (`calibre_importer.rs`) et `vellum-plugins` (`ereader/kobo.rs`) utilisent `rusqlite` exclusivement avec `OpenFlags::SQLITE_OPEN_READ_ONLY` pour lire des bases tierces (`metadata.db`, `KoboReader.sqlite`). Toute écriture applicative passe par `vellum-storage`.
- **Découpage et modularité** :
  - `vellum-ui/Cargo.toml` dépend exclusivement de `vellum-core` et `vellum-domain` (aucune dépendance directe vers `vellum-storage` ou `vellum-plugins`).
  - Les services et composants majeurs sont découpés en sous-modules thématiques (`book_service/`, `epub_editor/`, `reader_provider/`, `opds_server/`, `sync_service/`, `reader_modal/`, `detail_drawer/`, `settings_modal/`, `epub_editor_modal/`).

