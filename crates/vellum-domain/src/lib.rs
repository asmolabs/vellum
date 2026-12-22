//! # `vellum-domain`
//!
//! Couche Domaine pure de Vellum (Clean Architecture).
//!
//! Ce crate ne contient aucune dépendance d'infrastructure (pas de SQLite, HTTP, UI ou ZIP).
//! Il définit :
//! - Les entités métier ([`Book`], [`BookFormat`], [`Tag`], [`Param`], [`ReadingStats`])
//! - Les types de diagnostic et d'édition EPUB ([`EpubDiagnostics`], [`EpubTocEntry`])
//! - Les modèles de santé de bibliothèque et de flux d'actualités ([`LibraryHealthReport`], [`NewsRecipe`])
//! - Les contrats de plugins ([`BookFormatPlugin`], [`BookConverterPlugin`], [`DeviceSyncPlugin`], [`MetadataEnricherPlugin`])
//! - Les configurations ([`AppConfig`], [`SmtpConfig`], [`LitestreamConfig`], [`CloudSyncConfig`]) et erreurs ([`VellumError`])

pub mod ai;
pub mod config;
pub mod entity;
pub mod epub;
pub mod error;
pub mod health;
pub mod io;
pub mod language;
pub mod news;
pub mod paths;
pub mod plugin;
pub mod ports;
pub mod sync;
pub mod template;
pub mod text;

pub use ai::{tokenize_cli_args_template, AiAssistantConfig, AiBackendKind};
pub use config::{
    default_data_dir, load_connection_profile, save_connection_profile, AppConfig,
    ConnectionProfile, LitestreamConfig, SmtpConfig,
};
pub use entity::{
    Book, BookFormat, ContentSearchHit, CustomColumnDefinition, CustomColumnType, Param,
    ReadingStats, Tag, VirtualLibrary,
};
pub use epub::{EpubDiagnostics, EpubIssue, EpubIssueSeverity, EpubTocEntry};
pub use error::{VellumError, VellumResult};
pub use health::{DuplicatePair, IncompleteBookIssue, LibraryHealthReport, MissingFileIssue};
pub use language::{
    detect_confident_prose_language, detect_language_from_text, has_non_latin_script,
    is_non_latin_language_code, normalize_language_code,
};
pub use news::{NewsArticle, NewsFeedConfig, NewsRecipe};
pub use paths::{is_safe_relative_path, safe_join};
pub use plugin::{
    BookConverterPlugin, BookFormatPlugin, BookTransformationPlugin, ConfigField, DeviceAnnotation,
    DeviceBookInfo, DeviceKind, DeviceReadingProgress, DeviceSyncPlugin, ExtractedMetadata,
    LibraryPlugin, LibraryPluginInfo, MetadataEnricherPlugin, PluginDescriptor, PluginType,
    TestResult, VellumPlugin,
};
pub use ports::{
    BookStore, CustomColumnStore, ParamStore, SyncStore, TagStore, VirtualLibraryStore,
};
pub use sync::{CloudSyncConfig, CloudSyncMode, SyncAction, SyncDelta, SyncEvent, SyncReport};
pub use template::{bracket_title, series_title_prefix, NamingTemplate, DEFAULT_NAMING_TEMPLATE};
