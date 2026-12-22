//! Initialisation et assemblage des services applicatifs de Vellum.

use std::path::PathBuf;
use std::sync::Arc;

use tracing::info;
use vellum_domain::{AppConfig, Book, CloudSyncConfig, SmtpConfig};
use vellum_storage::{
    BookRepository, CustomColumnRepository, Database, ParamRepository, SyncRepository,
    TagRepository, VirtualLibraryRepository,
};

use crate::{
    BookService, ConversionService, CustomColumnService, DeviceService, LitestreamService,
    MailService, MetadataService, NewsService, OpdsServer, PluginService, SyncService,
    VirtualLibraryService,
};

/// Conteneur d'injection de dépendances regroupant les services métier de l'application.
#[derive(Clone)]
pub struct AppServices {
    pub book_service: Arc<BookService>,
    pub sync_service: Arc<SyncService>,
    pub device_service: Arc<DeviceService>,
    pub litestream_service: Arc<LitestreamService>,
    pub mail_service: Arc<MailService>,
    pub news_service: Arc<NewsService>,
    pub virtual_library_service: Arc<VirtualLibraryService>,
    pub custom_column_service: Arc<CustomColumnService>,
    pub smtp_config: SmtpConfig,
    pub opds_port: u16,
    pub opds_running: bool,
    /// Access token required by the OPDS / Web Companion server.
    pub opds_token: String,
    /// Whether the server listens on the LAN (`0.0.0.0`) instead of loopback only.
    pub opds_lan_enabled: bool,
}

impl AppServices {
    pub fn opds_access(&self) -> crate::opds_server::OpdsAccess {
        crate::opds_server::OpdsAccess {
            port: self.opds_port,
            token: self.opds_token.clone(),
            lan_enabled: self.opds_lan_enabled,
        }
    }
}

/// Returns the OPDS access token: `VELLUM_OPDS_TOKEN` when set, otherwise a random token
/// generated on first launch and persisted in the secret store.
pub fn resolve_opds_token(secret_store: &crate::SecretStore) -> String {
    if let Some(t) = std::env::var("VELLUM_OPDS_TOKEN")
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
    {
        return t;
    }
    if let Some(t) = secret_store
        .get_secret("opds_token")
        .filter(|t| !t.trim().is_empty())
    {
        return t;
    }
    let token = crate::opds_server::generate_access_token();
    if let Err(e) = secret_store.set_secret("opds_token", &token) {
        tracing::warn!("Impossible d'enregistrer le jeton OPDS : {e}");
    }
    token
}

/// Initialise la base SQLite WAL, les services métier et les tâches d'arrière-plan (sync, OPDS).
pub fn init_services() -> AppServices {
    init_services_with_options(AppConfig::from_env(), true)
}

/// Initialise les services sans démarrer le serveur OPDS en arrière-plan (mode CLI / `vellum serve`).
pub fn init_services_headless(app_cfg: AppConfig) -> AppServices {
    init_services_with_options(app_cfg, false)
}

/// Initialise les services applicatifs avec une configuration explicite.
pub fn init_services_with_options(app_cfg: AppConfig, spawn_opds: bool) -> AppServices {
    if let Some(parent) = app_cfg.database_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::create_dir_all(&app_cfg.library_path);
    let _ = std::fs::create_dir_all(&app_cfg.plugins_path);

    let db = if let Some(ref db_url) = app_cfg.database_url {
        Database::open_url(db_url).unwrap_or_else(|e| {
            panic!("Impossible de se connecter à la base ({db_url}): {e}");
        })
    } else {
        match Database::open(&app_cfg.database_path) {
            Ok(db) => db,
            Err(e) => {
                tracing::error!(
                    "Impossible d'ouvrir la base principale {:?}: {e}. Tentative avec base locale.",
                    app_cfg.database_path
                );
                let fallback_dir = std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join("target");
                let _ = std::fs::create_dir_all(&fallback_dir);
                let fallback_path = fallback_dir.join("metadata.db");
                Database::open(&fallback_path).unwrap_or_else(|err| {
                    panic!(
                        "Impossible d'ouvrir la base SQLite ({:?}: {e}, fallback {:?}: {err})",
                        app_cfg.database_path, fallback_path
                    );
                })
            }
        }
    };
    let book_repo = BookRepository::new(db.clone());
    let param_repo = ParamRepository::new(db.clone());
    let tag_repo = TagRepository::new(db.clone());
    let sync_repo = SyncRepository::new(db.clone());
    let vl_repo = VirtualLibraryRepository::new(db.clone());
    let custom_col_repo = CustomColumnRepository::new(db.clone());

    let secret_store = crate::SecretStore::default();

    let mut cloud_sync_cfg = app_cfg.cloud_sync.clone();
    if let Ok(Some(saved_json)) = param_repo.get_value("cloud_sync_config") {
        if let Ok(mut loaded) = serde_json::from_str::<CloudSyncConfig>(&saved_json) {
            if let Some(legacy_secret) = loaded.google_client_secret.take() {
                if !legacy_secret.trim().is_empty() {
                    let _ = secret_store.set_secret("gdrive_client_secret", &legacy_secret);
                }
                if let Ok(sanitized_json) = serde_json::to_string(&loaded) {
                    let _ = param_repo.set_value("cloud_sync_config", &sanitized_json);
                }
            }
            cloud_sync_cfg = loaded;
        }
    }
    if let Some(secret) = secret_store.get_secret("gdrive_client_secret") {
        cloud_sync_cfg.google_client_secret = Some(secret);
    }

    let sync_service = Arc::new(SyncService::new(
        cloud_sync_cfg,
        sync_repo.clone(),
        book_repo.clone(),
        tag_repo.clone(),
        app_cfg.library_path.clone(),
    ));

    let plugin_service = PluginService::new(param_repo.clone(), Some(app_cfg.plugins_path.clone()))
        .with_secret_store(crate::SecretStore::default());
    let metadata_service = MetadataService::new(plugin_service.clone());
    let conversion_service = ConversionService::new(plugin_service.clone());

    let mut book_service_val = BookService::new(
        book_repo,
        param_repo.clone(),
        tag_repo,
        metadata_service,
        plugin_service,
        conversion_service,
        app_cfg.library_path.clone(),
    )
    .with_sync_repo(sync_repo, sync_service.client_id());

    let remote_client_opt = app_cfg
        .server_url
        .as_deref()
        .and_then(|url| crate::RemoteServerClient::new(url, app_cfg.server_token.clone()).ok());
    if let Some(ref rc) = remote_client_opt {
        book_service_val = book_service_val.with_remote_client(rc.clone());
    }

    let book_service = Arc::new(book_service_val);

    if let Some(rc) = remote_client_opt {
        let bs_sync = book_service.clone();
        std::thread::spawn(move || match rc.sync_catalog_to_local(&bs_sync) {
            Ok(n) => info!(
                "Catalogue synchronisé depuis {}: {} livre(s)",
                rc.base_url(),
                n
            ),
            Err(e) => tracing::warn!("Échec synchro serveur distant {}: {e}", rc.base_url()),
        });
    }

    scan_and_index_library(&book_service);

    let litestream_service = Arc::new(LitestreamService::new(
        app_cfg.litestream.clone(),
        app_cfg.database_path.clone(),
    ));

    let periodic_sync = sync_service.clone();
    let periodic_watch_bs = book_service.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            if periodic_sync.is_backend_available() && periodic_sync.config().enabled {
                let s_clone = periodic_sync.clone();
                let res = tokio::task::spawn_blocking(move || s_clone.sync_now()).await;
                if let Ok(Ok(report)) = res {
                    if report.pulled_events > 0 || report.downloaded_books > 0 {
                        info!(
                            "Synchro périodique Google Drive : {} événements appliqués, {} livres reçus",
                            report.pulled_events, report.downloaded_books
                        );
                    }
                }
            }
            if let Ok(Some(watch_dir)) = periodic_watch_bs
                .param_repo()
                .get_value("watch_folder_path")
            {
                let trimmed = watch_dir.trim().to_string();
                if !trimmed.is_empty() && std::path::Path::new(&trimmed).exists() {
                    let bs_clone = periodic_watch_bs.clone();
                    let res = tokio::task::spawn_blocking(move || {
                        crate::WatchFolderService::scan_once(
                            &bs_clone,
                            std::path::Path::new(&trimmed),
                            true,
                        )
                    })
                    .await;
                    if let Ok(Ok(report)) = res {
                        if !report.imported_book_ids.is_empty() {
                            info!(
                                "Watch Folder périodique : {} nouveau(x) livre(s) importé(s)",
                                report.imported_book_ids.len()
                            );
                        }
                    }
                }
            }
        }
    });

    let opds_enabled_pref =
        param_repo
            .get_value("opds_enabled")
            .ok()
            .flatten()
            .map_or(app_cfg.opds_enabled, |v| {
                !matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                )
            });

    let opds_port = app_cfg.opds_port;
    let opds_running = spawn_opds && opds_enabled_pref;
    let opds_token = resolve_opds_token(&secret_store);
    let opds_lan_enabled = param_repo
        .get_value("opds_lan_enabled")
        .ok()
        .flatten()
        .is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        });
    if opds_running {
        let opds_bs = book_service.clone();
        let opds_sync = sync_service.clone();
        let token = opds_token.clone();
        let host = if opds_lan_enabled {
            crate::opds_server::LAN_BIND_HOST
        } else {
            crate::opds_server::DEFAULT_BIND_HOST
        };
        tokio::spawn(async move {
            info!("Starting OPDS server on {host}:{opds_port}");
            if let Err(e) = OpdsServer::run_server_with_services_on(
                (*opds_bs).clone(),
                Some(opds_sync),
                host,
                opds_port,
                Some(token),
            )
            .await
            {
                tracing::error!("Serveur OPDS arrêté : {e}");
            }
        });
    } else {
        info!("OPDS server disabled (standalone/headless mode)");
    }

    let device_service = Arc::new(DeviceService::new(
        book_service.clone(),
        book_service.plugin_service().clone(),
    ));

    let mut smtp_cfg = app_cfg.smtp.clone();
    if let Ok(Some(saved_json)) = param_repo.get_value("smtp_config") {
        if let Ok(mut loaded) = serde_json::from_str::<SmtpConfig>(&saved_json) {
            if !loaded.password.trim().is_empty() {
                let _ = secret_store.set_secret("smtp_password", &loaded.password);
                loaded.password.clear();
                if let Ok(sanitized_json) = serde_json::to_string(&loaded) {
                    let _ = param_repo.set_value("smtp_config", &sanitized_json);
                }
            }
            smtp_cfg = loaded;
        }
    }
    if let Some(pwd) = secret_store.get_secret("smtp_password") {
        smtp_cfg.password = pwd;
    }
    let mail_service = Arc::new(MailService::new(app_cfg.library_path.clone()));
    let news_service = Arc::new(NewsService::new(
        (*book_service).clone(),
        param_repo,
        Some(mail_service.clone()),
    ));
    let virtual_library_service = Arc::new(VirtualLibraryService::new(vl_repo));
    let custom_column_service = Arc::new(CustomColumnService::new(custom_col_repo));

    AppServices {
        book_service,
        sync_service,
        device_service,
        litestream_service,
        mail_service,
        news_service,
        virtual_library_service,
        custom_column_service,
        smtp_config: smtp_cfg,
        opds_port,
        opds_running,
        opds_token,
        opds_lan_enabled,
    }
}

/// Indexe automatiquement les livres présents sur disque si la base SQLite est vide.
pub fn scan_and_index_library(book_service: &BookService) {
    if let Ok(count) = book_service.book_repo().count() {
        if count == 0 {
            let library_path = book_service.library_path();
            if let Ok(authors) = std::fs::read_dir(library_path) {
                for author_res in authors.flatten() {
                    let author_path = author_res.path();
                    if author_path.is_dir() {
                        if let Ok(books_dir) = std::fs::read_dir(&author_path) {
                            for book_res in books_dir.flatten() {
                                let book_path = book_res.path();
                                if book_path.is_dir() {
                                    if let Ok(files) = std::fs::read_dir(&book_path) {
                                        for file_res in files.flatten() {
                                            let file_p = file_res.path();
                                            let ext = file_p
                                                .extension()
                                                .and_then(|e| e.to_str())
                                                .unwrap_or("")
                                                .to_lowercase();
                                            if matches!(
                                                ext.as_str(),
                                                "epub" | "pdf" | "cbz" | "cbr" | "mobi" | "azw3"
                                            ) {
                                                let meta = book_service
                                                    .metadata_service()
                                                    .extract_metadata(&file_p);
                                                let title = meta.title.unwrap_or_else(|| {
                                                    file_p
                                                        .file_stem()
                                                        .and_then(|s| s.to_str())
                                                        .unwrap_or("Sans titre")
                                                        .to_string()
                                                });
                                                let author = meta.author.unwrap_or_else(|| {
                                                    author_path
                                                        .file_name()
                                                        .and_then(|s| s.to_str())
                                                        .unwrap_or("Auteur inconnu")
                                                        .to_string()
                                                });

                                                let file_rel = file_p
                                                    .strip_prefix(library_path)
                                                    .unwrap_or(&file_p)
                                                    .to_string_lossy()
                                                    .to_string();

                                                let cover_path = if book_path
                                                    .join("cover.jpg")
                                                    .exists()
                                                {
                                                    Some(
                                                        book_path
                                                            .join("cover.jpg")
                                                            .strip_prefix(library_path)
                                                            .unwrap_or(&book_path.join("cover.jpg"))
                                                            .to_string_lossy()
                                                            .to_string(),
                                                    )
                                                } else if book_path.join("cover.jpeg").exists() {
                                                    Some(
                                                        book_path
                                                            .join("cover.jpeg")
                                                            .strip_prefix(library_path)
                                                            .unwrap_or(
                                                                &book_path.join("cover.jpeg"),
                                                            )
                                                            .to_string_lossy()
                                                            .to_string(),
                                                    )
                                                } else {
                                                    None
                                                };

                                                let file_size = std::fs::metadata(&file_p)
                                                    .map_or(0, |m| m.len());
                                                let mut book = Book::new(title, author);
                                                book.description = meta.description;
                                                book.publisher = meta.publisher;
                                                book.publish_date = meta.publish_date;
                                                book.isbn = meta.isbn;
                                                book.series = meta.series;
                                                book.series_index = meta.series_index;
                                                book.cover_path = cover_path;
                                                for t in meta.tags {
                                                    let tag = vellum_domain::Tag::new(t);
                                                    if let Err(e) =
                                                        book_service.tag_repo().save(&tag)
                                                    {
                                                        tracing::warn!(
                                                            "Indexation : tag non enregistré : {e}"
                                                        );
                                                    }
                                                    book.add_tag(tag);
                                                }
                                                let fmt = vellum_domain::BookFormat::new(
                                                    ext,
                                                    file_p
                                                        .file_name()
                                                        .and_then(|n| n.to_str())
                                                        .unwrap_or("book")
                                                        .to_string(),
                                                    file_rel,
                                                    file_size,
                                                );
                                                book.add_format(fmt);
                                                if let Err(e) = book_service.book_repo().save(&book)
                                                {
                                                    tracing::warn!(
                                                        "Indexation : {} non enregistré : {e}",
                                                        file_p.display()
                                                    );
                                                }
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Teste une connexion à une base de données (SQLite, PostgreSQL, MySQL) et retourne le nombre de livres.
pub fn test_database_connection(url: &str) -> Result<usize, String> {
    let db = Database::open_url(url).map_err(|e| e.to_string())?;
    let repo = BookRepository::new(db);
    repo.count().map_err(|e| e.to_string())
}

/// Fournit une définition ou traduction littéraire d'un passage via le moteur IA configuré
/// (`agy`, `claude`, `gemini`, CLI personnalisé ou serveur HTTP Ollama / `OpenAI`).
pub fn define_passage_with_ai_config(
    prompt_text: &str,
    ai_config: &vellum_domain::AiAssistantConfig,
) -> Result<String, String> {
    let client = vellum_plugins::translator::llm_client::LlmClient::from_ai_config(ai_config, 0.3);
    client
        .chat(
            "Tu es un dictionnaire et assistant littéraire concis en français. Fournis la définition claire, le sens littéraire ou la traduction élégante du terme ou passage sélectionné, avec un exemple si opportun. Reste concis.",
            prompt_text,
        )
        .map_err(|e| e.to_string())
}

/// Fournit une définition ou traduction littéraire d'un passage via le moteur IA détecté par défaut.
pub fn define_passage_with_ai(prompt_text: &str) -> Result<String, String> {
    let cfg = crate::SettingsService::detect_default_ai_config();
    define_passage_with_ai_config(prompt_text, &cfg)
}
