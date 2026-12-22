//! Service principal de gestion de la bibliothèque (import, métadonnées, conversion, audit).

mod bulk_regex;
mod conversion;
mod epub_and_audit;
mod formats_progress;
mod language;
mod lifecycle;
mod metadata;
pub mod thumbnails;

pub use crate::series_service::{
    apply_series_title_prefix, format_bracket_title, parse_bracket_series, parse_series_inside,
    retitle_for_series_change, strip_series_title_prefix, BracketSeriesCandidate,
    BracketSeriesScanReport, BracketTitleCandidate, BracketTitleScanReport,
};
pub use crate::series_service::{
    extract_series_from_title, parse_ai_series_analysis, validate_title_series_pattern,
    AiSeriesAnalysis, SeriesChoice, SeriesSuggestion, SeriesSuggestionSource, TitleSeriesRule,
};
pub use crate::settings_service::AppSetting;
pub use bulk_regex::{BulkRegexChange, BulkRegexReport, BulkRegexRequest, RegexTargetField};
pub use conversion::BulkConvertReport;
pub use formats_progress::ReadingStatus;
pub use language::{
    detect_book_language, detect_language_from_text, detect_series_language,
    effective_book_language, language_flag, language_flag_and_name, normalize_language_code,
    LanguageScanReport,
};
pub use thumbnails::{
    ensure_thumbnail_for_cover, generate_webp_thumbnail, thumbnail_path_for_book,
};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use std::sync::Arc;
use vellum_domain::{Book, VellumResult};
use vellum_domain::{BookStore, ParamStore, SyncStore, TagStore};

use crate::conversion_service::ConversionService;
use crate::metadata_service::MetadataService;
use crate::plugin_service::PluginService;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuplicateBookInfo {
    pub existing_book: Book,
    pub matching_fields: Vec<String>,
}

/// Requête DTO pour la mise à jour complète des métadonnées d'un livre.
#[derive(Debug, Clone, Default)]
pub struct UpdateMetadataRequest<'a> {
    pub book_id: &'a str,
    pub title: &'a str,
    pub author: &'a str,
    pub publisher: Option<&'a str>,
    pub description: Option<&'a str>,
    pub isbn: Option<&'a str>,
    pub publish_date: Option<&'a str>,
    pub series: Option<&'a str>,
    pub series_index: Option<f64>,
    pub tag_names: Vec<String>,
}

/// Résultat d'une suppression groupée : nombre de livres supprimés et échecs `(id, erreur)`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BulkDeleteReport {
    pub deleted: usize,
    pub failed: Vec<(String, String)>,
}

/// Requête DTO pour la traduction d'un livre vers une langue cible.
#[derive(Debug, Clone)]
pub struct TranslateBookRequest<'a> {
    pub book_id: &'a str,
    pub target_lang: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub base_url: Option<&'a str>,
    pub api_key: Option<&'a str>,
    pub bilingual_mode: bool,
}

#[derive(Clone)]
pub struct BookService {
    pub(super) book_repo: Arc<dyn BookStore>,
    pub(super) param_repo: Arc<dyn ParamStore>,
    pub(super) tag_repo: Arc<dyn TagStore>,
    pub(super) sync: SyncRecorder,
    pub(super) remote_client: Option<crate::RemoteServerClient>,
    pub(super) metadata_service: MetadataService,
    pub(super) plugin_service: PluginService,
    pub(super) conversion_service: ConversionService,
    pub(super) library_path: PathBuf,
}

impl PartialEq for BookService {
    fn eq(&self, other: &Self) -> bool {
        self.sync.client_id == other.sync.client_id && self.library_path == other.library_path
    }
}

/// Records sync events for other clients; a failure is logged, never silently dropped
/// (a missing event means the other devices would never see the change).
#[derive(Clone)]
pub(crate) struct SyncRecorder {
    pub(crate) repo: Option<Arc<dyn SyncStore>>,
    pub(crate) client_id: String,
}

impl Default for SyncRecorder {
    fn default() -> Self {
        Self {
            repo: None,
            client_id: "default-client".to_string(),
        }
    }
}

impl SyncRecorder {
    pub(crate) fn record(&self, action: vellum_domain::SyncAction) {
        if let Some(ref repo) = self.repo {
            let event = vellum_domain::SyncEvent::new(&self.client_id, action);
            if let Err(e) = repo.record_event(&event) {
                tracing::warn!("Événement de synchronisation non enregistré : {e}");
            }
        }
    }

    pub(crate) fn record_books_created_batch(&self, books: &[Book]) {
        if let Some(ref repo) = self.repo {
            let events: Vec<vellum_domain::SyncEvent> = books
                .iter()
                .map(|book| {
                    vellum_domain::SyncEvent::new(
                        &self.client_id,
                        vellum_domain::SyncAction::BookCreated {
                            book: book.clone(),
                            formats: book.formats.clone(),
                            tags: book.tags.clone(),
                        },
                    )
                })
                .collect();
            if let Err(e) = repo.record_events_batch(&events) {
                tracing::warn!("Lot d'événements de synchronisation non enregistré : {e}");
            }
        }
    }
}

impl BookService {
    /// Records a sync event for other clients (see [`SyncRecorder`]).
    pub(crate) fn record_sync_action(&self, action: vellum_domain::SyncAction) {
        self.sync.record(action);
    }

    /// Records a batch of `BookCreated` sync events (used by bulk imports).
    pub(crate) fn record_books_created_sync_batch(&self, books: &[Book]) {
        self.sync.record_books_created_batch(books);
    }

    /// Series detection, suggestions and `[Series-NN]` title prefixes.
    pub fn series(&self) -> crate::series_service::SeriesService {
        crate::series_service::SeriesService::new(
            self.book_repo.clone(),
            self.param_repo.clone(),
            self.sync.clone(),
        )
    }

    /// Application settings (UI preferences, server flags, sync / SMTP configuration).
    pub fn settings(&self) -> crate::settings_service::SettingsService {
        crate::settings_service::SettingsService::new(self.param_repo.clone())
    }

    /// Applique les titres générés avec crochets sur les livres sélectionnés (met à jour DB et fichiers sur disque).
    pub fn apply_generate_bracket_titles(
        &self,
        candidates: &[BracketTitleCandidate],
    ) -> VellumResult<usize> {
        let mut count = 0;
        for c in candidates {
            if let Some(mut book) = self.book_repo.find_by_id(&c.book_id)? {
                if book.title != c.proposed_title {
                    book.title.clone_from(&c.proposed_title);
                    self.update_book(&book)?;
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    /// Every book of the library (used to fill the library view).
    pub fn all_books(&self) -> VellumResult<Vec<Book>> {
        self.book_repo.find_all()
    }

    /// Récupère un livre par son identifiant.
    pub fn get_book(&self, id: &str) -> VellumResult<Option<Book>> {
        self.book_repo.find_by_id(id)
    }

    /// Persiste directement un livre (et ses éventuels tags associés).
    pub fn save_book(&self, book: &Book) -> VellumResult<Book> {
        for tag in &book.tags {
            let _ = self.tag_repo.save(tag);
        }
        self.book_repo.save(book)
    }

    /// Persiste un lot de livres en une seule transaction.
    pub fn save_books_batch(&self, books: &[Book]) -> VellumResult<()> {
        self.book_repo.save_batch(books)
    }

    /// Builds the service on any persistence implementing the domain ports
    /// (`vellum_storage` repositories in the app, in-memory fakes in tests).
    pub fn new(
        book_repo: impl BookStore + 'static,
        param_repo: impl ParamStore + 'static,
        tag_repo: impl TagStore + 'static,
        metadata_service: MetadataService,
        plugin_service: PluginService,
        conversion_service: ConversionService,
        library_path: PathBuf,
    ) -> Self {
        let service = Self {
            book_repo: Arc::new(book_repo),
            param_repo: Arc::new(param_repo),
            tag_repo: Arc::new(tag_repo),
            sync: SyncRecorder::default(),
            remote_client: None,
            metadata_service,
            plugin_service,
            conversion_service,
            library_path,
        };
        let _ = service.ensure_library_directory();
        service
    }

    pub fn with_sync_repo(
        mut self,
        sync_repo: impl SyncStore + 'static,
        client_id: impl Into<String>,
    ) -> Self {
        self.sync = SyncRecorder {
            repo: Some(Arc::new(sync_repo)),
            client_id: client_id.into(),
        };
        self
    }

    pub fn with_remote_client(mut self, client: crate::RemoteServerClient) -> Self {
        self.remote_client = Some(client);
        self
    }

    pub fn remote_client(&self) -> Option<&crate::RemoteServerClient> {
        self.remote_client.as_ref()
    }

    /// Vérifie qu'un chemin relatif ne sort pas d'un répertoire racine (`..`, chemin absolu, préfixe disque).
    pub fn resolve_within_root(root: &Path, rel_path: &str) -> Option<PathBuf> {
        vellum_domain::safe_join(root, Path::new(rel_path.trim()))
    }

    /// Résout le chemin local d'un format, et le télécharge depuis le serveur distant si configuré et absent localement.
    pub fn ensure_format_file(&self, book_id: &str, fmt: &vellum_domain::BookFormat) -> PathBuf {
        let Some(abs_path) = Self::resolve_within_root(&self.library_path, &fmt.filepath) else {
            return self
                .library_path
                .join(Self::sanitize_filename(&fmt.filename));
        };
        if !abs_path.exists() {
            if let Some(ref client) = self.remote_client {
                let _ = client.download_book_format(book_id, &fmt.format, &abs_path);
            }
        }
        abs_path
    }

    pub fn library_path(&self) -> &Path {
        &self.library_path
    }

    pub(crate) fn book_repo(&self) -> &dyn BookStore {
        self.book_repo.as_ref()
    }

    pub(crate) fn param_repo(&self) -> &dyn ParamStore {
        self.param_repo.as_ref()
    }

    pub(crate) fn tag_repo(&self) -> &dyn TagStore {
        self.tag_repo.as_ref()
    }

    pub fn conversion_service(&self) -> &ConversionService {
        &self.conversion_service
    }

    pub fn plugin_service(&self) -> &PluginService {
        &self.plugin_service
    }

    pub fn metadata_service(&self) -> &MetadataService {
        &self.metadata_service
    }

    pub fn ensure_library_directory(&self) -> VellumResult<()> {
        if !self.library_path.exists() {
            fs::create_dir_all(&self.library_path)?;
        }
        Ok(())
    }

    /// Nettoie un nom de fichier ou dossier pour éviter les caractères interdits et le path traversal.
    ///
    /// # Exemples
    ///
    /// ```
    /// use vellum_core::book_service::BookService;
    ///
    /// assert_eq!(BookService::sanitize_filename("Dune: Messiah?"), "Dune_ Messiah_");
    /// assert_eq!(BookService::sanitize_filename("../../etc/passwd"), "_.._etc_passwd");
    /// assert_eq!(BookService::sanitize_filename("..."), "Sans nom");
    /// ```
    pub fn sanitize_filename(name: &str) -> String {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return "Sans nom".to_string();
        }
        let sanitized: String = trimmed
            .chars()
            .map(|c| {
                if c.is_control() {
                    '_'
                } else {
                    match c {
                        '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                        _ => c,
                    }
                }
            })
            .collect();
        let cleaned = sanitized.trim().trim_matches('.').trim();
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            "Sans nom".to_string()
        } else {
            cleaned.to_string()
        }
    }

    pub fn get_books(&self, search: Option<&str>, tag: Option<&str>) -> VellumResult<Vec<Book>> {
        self.book_repo.search_books(search, tag)
    }

    /// Recherche plein texte rapide via SQLite FTS5 (insensible aux accents, triée par pertinence BM25).
    pub fn search_books_fts(&self, query: &str, tag: Option<&str>) -> VellumResult<Vec<Book>> {
        self.book_repo.search_fts(query, tag)
    }

    pub fn get_book_by_id(&self, id: &str) -> VellumResult<Option<Book>> {
        self.book_repo.find_by_id(id)
    }

    pub fn get_total_books_count(&self) -> VellumResult<usize> {
        self.book_repo.count()
    }

    pub fn get_tags_with_counts(&self) -> VellumResult<BTreeMap<String, usize>> {
        self.tag_repo.find_tags_with_book_counts()
    }

    pub fn check_duplicate(
        &self,
        title: &str,
        author: &str,
    ) -> VellumResult<Option<DuplicateBookInfo>> {
        self.find_duplicate_match(title, author, None, None, None)
    }

    /// Recherche un doublon en bibliothèque en tenant compte :
    /// - des titres déjà renommés avec préfixe `[Série-Tome]` ou `[Série-Langue-Tome]` ;
    /// - des sous-titres de série (`Titre : Une saga...`, `Série - Tome X - Titre`, `Titre (Série #X)`) ;
    /// - des accents, apostrophes typographiques et noms d'auteurs inversés (`Nom, Prénom`) ;
    /// - de la non-confusion entre deux tomes distincts d'une même série.
    pub fn find_duplicate_match(
        &self,
        title: &str,
        author: &str,
        incoming_series: Option<&str>,
        incoming_index: Option<f64>,
        exclude_book_id: Option<&str>,
    ) -> VellumResult<Option<DuplicateBookInfo>> {
        let books = self.book_repo.find_all()?;
        let inc_vol = incoming_index.or_else(|| extract_title_volume_hint(title));

        for b in books {
            if exclude_book_id.is_some_and(|ex| ex == b.id) {
                continue;
            }
            if !duplicate_authors_match(author, &b.author) {
                continue;
            }

            let b_vol = b
                .series_index
                .or_else(|| extract_title_volume_hint(&b.title));
            if let (Some(v1), Some(v2)) = (inc_vol, b_vol) {
                if (v1 - v2).abs() > 0.01 {
                    continue;
                }
            }

            let series_ctx = incoming_series.or(b.series.as_deref());
            let inc_keys = duplicate_title_keys(title, author, series_ctx);
            if inc_keys.is_empty() {
                continue;
            }
            let b_keys = duplicate_title_keys(&b.title, &b.author, b.series.as_deref());

            if inc_keys.iter().any(|k| b_keys.contains(k)) {
                return Ok(Some(DuplicateBookInfo {
                    existing_book: b,
                    matching_fields: vec!["title".to_string(), "author".to_string()],
                }));
            }
        }
        Ok(None)
    }

    /// Extrait les métadonnées d'un fichier avant import et vérifie s'il existe déjà en base (ISBN ou titre+auteur).
    pub fn check_file_duplicate(
        &self,
        source_file: &Path,
    ) -> VellumResult<Option<(String, String, DuplicateBookInfo)>> {
        if !source_file.exists() {
            return Ok(None);
        }
        let meta = self.metadata_service.extract_metadata(source_file);
        let title = meta
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || {
                    source_file
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Sans titre")
                        .to_string()
                },
                String::from,
            );
        let author = meta
            .author
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| "Auteur inconnu".to_string(), String::from);

        if let Some(ref raw_isbn) = meta.isbn {
            let clean_isbn: String = raw_isbn
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect();
            if clean_isbn.len() >= 10 {
                for b in self.book_repo.find_all()? {
                    if let Some(ref b_isbn) = b.isbn {
                        let b_clean: String =
                            b_isbn.chars().filter(char::is_ascii_alphanumeric).collect();
                        if b_clean == clean_isbn {
                            return Ok(Some((
                                title,
                                author,
                                DuplicateBookInfo {
                                    existing_book: b,
                                    matching_fields: vec!["isbn".to_string()],
                                },
                            )));
                        }
                    }
                }
            }
        }

        if let Some(dup) = self.find_duplicate_match(
            &title,
            &author,
            meta.series.as_deref(),
            meta.series_index,
            None,
        )? {
            return Ok(Some((title, author, dup)));
        }
        Ok(None)
    }

    /// Charge les règles automatiques d'import persistées dans SQLite.
    pub fn get_import_rules(&self) -> Vec<crate::import_rules::ImportRule> {
        self.param_repo
            .get_value("import_rules")
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    /// Enregistre les règles automatiques d'import dans SQLite.
    pub fn save_import_rules(&self, rules: &[crate::import_rules::ImportRule]) -> VellumResult<()> {
        let json = serde_json::to_string(rules)?;
        self.param_repo.set_value("import_rules", &json)
    }

    /// Exporte les notes, surlignages et signets d'un livre au format Markdown.
    pub fn export_book_notes_markdown(
        &self,
        book_id: &str,
        dest: Option<&Path>,
    ) -> VellumResult<String> {
        let book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| vellum_domain::VellumError::BookNotFound(book_id.to_string()))?;
        let vellum_dir = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".vellum");
        let user_data = crate::BookUserData::load_from_dir(&vellum_dir, book_id);
        let md = crate::NotesExporter::to_markdown(&book, &user_data);
        if let Some(path) = dest {
            crate::NotesExporter::export_to_file(&book, &user_data, path)?;
        }
        Ok(md)
    }

    /// Indexe le texte brut de tous les chapitres d'un livre dans `book_content_fts`.
    pub fn index_book_content(&self, book_id: &str) -> VellumResult<usize> {
        let book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| vellum_domain::VellumError::BookNotFound(book_id.to_string()))?;
        let fmt = book
            .formats
            .iter()
            .find(|f| {
                matches!(
                    f.format.to_lowercase().as_str(),
                    "epub" | "kepub" | "txt" | "md"
                )
            })
            .or_else(|| book.formats.first())
            .ok_or_else(|| {
                vellum_domain::VellumError::NotFound("Aucun format lisible pour ce livre".into())
            })?;

        let abs_path =
            Self::resolve_within_root(&self.library_path, &fmt.filepath).ok_or_else(|| {
                vellum_domain::VellumError::InvalidArgument(
                    "Chemin de fichier hors bibliothèque refusé".into(),
                )
            })?;

        let provider = crate::reader_provider::create_content_provider(&abs_path);
        let total = provider.total_pages();
        let mut chapters = Vec::with_capacity(total);
        for idx in 0..total {
            let title = provider
                .get_section_title(idx)
                .unwrap_or_else(|| format!("Chapitre {}", idx + 1));
            let plain = provider.chapter_text(idx);
            if !plain.trim().is_empty() {
                chapters.push((idx, title, plain));
            }
        }
        let count = chapters.len();
        self.book_repo.replace_book_content(book_id, &chapters)?;
        Ok(count)
    }

    /// Recherche plein texte à l'intérieur du contenu indexé des livres.
    pub fn search_inside_books(
        &self,
        query: &str,
        limit: usize,
    ) -> VellumResult<Vec<vellum_domain::ContentSearchHit>> {
        self.book_repo.search_book_content(query, limit)
    }
}

fn fold_duplicate_key(raw: &str) -> String {
    let folded = vellum_domain::text::fold_diacritics(&raw.to_lowercase());
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_unknown_dup_author(author: &str) -> bool {
    matches!(
        fold_duplicate_key(author).as_str(),
        "" | "auteur inconnu" | "unknown" | "unknown author" | "inconnu"
    )
}

fn duplicate_authors_match(a1: &str, a2: &str) -> bool {
    if is_unknown_dup_author(a1) || is_unknown_dup_author(a2) {
        return false;
    }
    let k1 = fold_duplicate_key(a1);
    let k2 = fold_duplicate_key(a2);
    if k1 == k2 {
        return true;
    }
    let mut t1: Vec<&str> = k1
        .split_whitespace()
        .filter(|w| w.len() >= 2 && !matches!(*w, "et" | "and"))
        .collect();
    let mut t2: Vec<&str> = k2
        .split_whitespace()
        .filter(|w| w.len() >= 2 && !matches!(*w, "et" | "and"))
        .collect();
    if t1.is_empty() || t2.is_empty() {
        return false;
    }
    t1.sort_unstable();
    t2.sort_unstable();
    t1 == t2
}

fn extract_title_volume_hint(raw_title: &str) -> Option<f64> {
    static VOL_HINT_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:\b(?:tome|vol(?:ume)?\.?|book|livre|part(?:ie)?|t\.?)\s*|#\s*)(\d+(?:\.\d+)?)\b",
        )
        .expect("valid volume hint regex")
    });

    if let Some((_, Some(idx), _, _)) = crate::extract_series_from_title(raw_title) {
        return Some(idx);
    }
    VOL_HINT_RE
        .captures(raw_title)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f64>().ok())
}

fn push_dup_key(out: &mut Vec<String>, candidate: &str) {
    let k = fold_duplicate_key(candidate);
    if !k.is_empty() && !out.contains(&k) {
        out.push(k);
    }
}

fn duplicate_title_keys(
    raw_title: &str,
    raw_author: &str,
    series_opt: Option<&str>,
) -> Vec<String> {
    static LEADING_BRACKET_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^\[[^\]]+\]\s*[-–—:_]*\s*").expect("valid leading bracket regex")
    });
    static TRAILING_BRACKET_RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| {
            regex::Regex::new(r"\s*\[[^\]]+\]\s*$").expect("valid trailing bracket regex")
        });
    static TRAILING_PAREN_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\s*\([^()]+\)\s*$").expect("valid trailing paren regex")
    });

    let trimmed = raw_title.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let series_folded = series_opt.map(fold_duplicate_key).filter(|s| !s.is_empty());
    let author_folded = fold_duplicate_key(raw_author);

    let mut base_candidates: Vec<String> = Vec::new();
    base_candidates.push(trimmed.to_string());

    if let Some(s) = series_opt {
        let stripped_series = crate::series_service::strip_series_title_prefix(trimmed, s);
        if stripped_series != trimmed && !stripped_series.trim().is_empty() {
            base_candidates.push(stripped_series);
        }
    }

    let no_brackets = TRAILING_BRACKET_RE
        .replace(&LEADING_BRACKET_RE.replace(trimmed, ""), "")
        .trim()
        .to_string();
    if !no_brackets.is_empty() && !base_candidates.contains(&no_brackets) {
        base_candidates.push(no_brackets);
    }

    if let Some((_, _, Some(extracted_clean), _)) = crate::extract_series_from_title(trimmed) {
        if !base_candidates.contains(&extracted_clean) {
            base_candidates.push(extracted_clean);
        }
    }

    let mut keys = Vec::new();
    for cand in &base_candidates {
        push_dup_key(&mut keys, cand);

        // Retirer un éventuel préfixe "Auteur - Titre"
        for sep in [" - ", " – ", " — ", ": "] {
            if let Some((head, tail)) = cand.split_once(sep) {
                let head_f = fold_duplicate_key(head);
                if !author_folded.is_empty()
                    && (head_f == author_folded || duplicate_authors_match(head, raw_author))
                    && !tail.trim().is_empty()
                {
                    push_dup_key(&mut keys, tail);
                }
            }
        }

        // Retirer un sous-titre après `:` / ` — ` / ` - ` (ex: "Sea of Severed Souls: A Fire & Coal Saga")
        // uniquement si la tête n'est pas simplement le nom de la série elle-même.
        for sep in [":", " — ", " – ", " - "] {
            if let Some((head, _tail)) = cand.split_once(sep) {
                let head_f = fold_duplicate_key(head);
                let is_just_series = series_folded.as_deref() == Some(head_f.as_str());
                if head_f.chars().count() >= 4 && !is_just_series {
                    push_dup_key(&mut keys, head);
                }
            }
        }

        // Retirer une mention finale entre parenthèses (ex: "Sea of Severed Souls (A Fire & Coal Saga)")
        let no_paren = TRAILING_PAREN_RE.replace(cand, "").trim().to_string();
        if no_paren != *cand {
            let head_f = fold_duplicate_key(&no_paren);
            let is_just_series = series_folded.as_deref() == Some(head_f.as_str());
            if head_f.chars().count() >= 4 && !is_just_series {
                push_dup_key(&mut keys, &no_paren);
            }
        }
    }

    keys
}

#[cfg(test)]
mod tests {
    use super::{
        duplicate_authors_match, duplicate_title_keys, extract_title_volume_hint, BookService,
    };

    #[test]
    fn test_duplicate_keys_match_bracketed_series_and_subtitles() {
        let existing_keys = duplicate_title_keys(
            "[A Fire & Coal Saga-01] Sea of Severed Souls",
            "Daniel Parra",
            Some("A Fire & Coal Saga"),
        );
        let incoming_keys = duplicate_title_keys(
            "Sea of Severed Souls: A Fire & Coal Saga",
            "Daniel Parra",
            Some("A Fire & Coal Saga"),
        );
        assert!(
            incoming_keys.iter().any(|k| existing_keys.contains(k)),
            "existing={existing_keys:?}, incoming={incoming_keys:?}"
        );

        let k_clancy_existing = duplicate_title_keys(
            "[Jack Ryan-EN-13] Command Authority",
            "Tom Clancy",
            Some("Jack Ryan"),
        );
        let k_clancy_incoming = duplicate_title_keys(
            "Tom Clancy - Command Authority",
            "Clancy, Tom",
            Some("Jack Ryan"),
        );
        assert!(duplicate_authors_match("Tom Clancy", "Clancy, Tom"));
        assert!(k_clancy_incoming
            .iter()
            .any(|k| k_clancy_existing.contains(k)));

        // Série en tête avant `:` ne doit PAS produire une fausse clé générique égale à la série
        let series_head_1 = duplicate_title_keys(
            "A Fire & Coal Saga: Book 1",
            "Daniel Parra",
            Some("A Fire & Coal Saga"),
        );
        let series_head_2 = duplicate_title_keys(
            "A Fire & Coal Saga: Book 2",
            "Daniel Parra",
            Some("A Fire & Coal Saga"),
        );
        assert!(!series_head_1.iter().any(|k| series_head_2.contains(k)));
        assert_eq!(
            extract_title_volume_hint("A Fire & Coal Saga: Book 2"),
            Some(2.0)
        );
    }

    #[test]
    fn test_sanitize_filename_blocks_traversal_and_control_chars() {
        assert_eq!(BookService::sanitize_filename(".."), "Sans nom");
        assert_eq!(BookService::sanitize_filename("."), "Sans nom");
        assert_eq!(BookService::sanitize_filename("..."), "Sans nom");
        assert_eq!(BookService::sanitize_filename("  .hidden.  "), "hidden");
        assert_eq!(
            BookService::sanitize_filename("../../etc/passwd"),
            "_.._etc_passwd"
        );
        assert_eq!(
            BookService::sanitize_filename("Dune\x00: Tome 1"),
            "Dune__ Tome 1"
        );
    }

    #[test]
    fn test_resolve_within_root_rejects_traversal_and_absolute_paths() {
        let root = std::path::Path::new("/tmp/vellum_lib");
        assert!(BookService::resolve_within_root(root, "Herbert/Dune/dune.epub").is_some());
        assert!(BookService::resolve_within_root(root, "").is_none());
        assert!(BookService::resolve_within_root(root, "../etc/passwd").is_none());
        assert!(BookService::resolve_within_root(root, "Herbert/../../etc/passwd").is_none());
        assert!(BookService::resolve_within_root(root, "/etc/passwd").is_none());
    }
}
