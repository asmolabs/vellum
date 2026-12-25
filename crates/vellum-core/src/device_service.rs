use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{info, warn};

use vellum_domain::{
    Book, DeviceAnnotation, DeviceBookInfo, DeviceKind, DeviceReadingProgress, DeviceSyncPlugin,
    VellumError, VellumResult,
};

use crate::book_service::BookService;
use crate::plugin_service::PluginService;

#[derive(Debug, Clone, PartialEq)]
pub struct ConnectedDevice {
    pub kind: DeviceKind,
    pub name: String,
    pub mount_point: PathBuf,
    pub book_count: usize,
}

/// Instantané de progression d'un transfert par lot vers une liseuse.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceTransferProgress {
    pub device_name: String,
    pub done: usize,
    pub total: usize,
    pub transferred: usize,
    pub current_item: Option<String>,
}

#[derive(Clone)]
pub struct DeviceService {
    book_service: Arc<BookService>,
    plugin_service: PluginService,
}

impl PartialEq for DeviceService {
    fn eq(&self, other: &Self) -> bool {
        self.book_service == other.book_service
    }
}

impl DeviceService {
    pub fn new(book_service: Arc<BookService>, plugin_service: PluginService) -> Self {
        Self {
            book_service,
            plugin_service,
        }
    }

    pub(crate) fn book_repo(&self) -> &dyn vellum_domain::BookStore {
        self.book_service.book_repo()
    }

    /// Detects all currently mounted eReaders (Kobo, Kindle)
    pub fn detect_connected_devices(&self) -> Vec<ConnectedDevice> {
        let mut list = Vec::new();
        let plugins = self.plugin_service.get_device_plugins();

        for p in plugins {
            let custom_mount = self
                .plugin_service
                .get_plugin_config(p.id())
                .ok()
                .and_then(|cfg| {
                    cfg.get("customMountPath")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(PathBuf::from)
                });

            if let Some(mount) = p.detect_device(custom_mount.as_deref()) {
                list.push(ConnectedDevice {
                    kind: p.device_kind(),
                    name: p.name().to_string(),
                    mount_point: mount,
                    book_count: 0,
                });
            }
        }

        list
    }

    /// Finds the plugin responsible for a specific device kind
    pub fn get_plugin_for_kind(&self, kind: DeviceKind) -> Option<Arc<dyn DeviceSyncPlugin>> {
        self.plugin_service
            .get_device_plugins()
            .into_iter()
            .find(|p| p.device_kind() == kind)
    }

    /// Returns the configured `namingTemplate` for a device kind.
    pub fn get_device_naming_template(&self, kind: DeviceKind) -> VellumResult<String> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;
        let cfg = self.plugin_service.get_plugin_config(plugin.id())?;
        Ok(cfg
            .get("namingTemplate")
            .and_then(|v| v.as_str())
            .unwrap_or(vellum_domain::DEFAULT_NAMING_TEMPLATE)
            .to_string())
    }

    /// Saves a custom `namingTemplate` for a device kind.
    pub fn set_device_naming_template(&self, kind: DeviceKind, template: &str) -> VellumResult<()> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;
        let mut cfg = self.plugin_service.get_plugin_config(plugin.id())?;
        cfg.insert(
            "namingTemplate".to_string(),
            serde_json::Value::String(template.trim().to_string()),
        );
        self.plugin_service.save_plugin_config(plugin.id(), &cfg)
    }

    /// Lists all books present on a given connected device
    pub fn list_device_books(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<Vec<DeviceBookInfo>> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        plugin.list_books(&mount)
    }

    /// Exports a book from Vellum to an eReader (with auto-conversion to preferred format if needed)
    pub fn export_book_to_device(
        &self,
        book_id: &str,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<PathBuf> {
        self.export_book_to_device_with_format(book_id, kind, custom_mount, None)
    }

    /// Exports a book from Vellum to an eReader using an optional explicit target format,
    /// converting the book on-the-fly if that format is not yet present in the library.
    pub fn export_book_to_device_with_format(
        &self,
        book_id: &str,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
        target_format: Option<&str>,
    ) -> VellumResult<PathBuf> {
        self.export_book_to_device_options(book_id, kind, custom_mount, target_format, false)
    }

    fn export_book_to_device_options(
        &self,
        book_id: &str,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
        target_format: Option<&str>,
        force_overwrite: bool,
    ) -> VellumResult<PathBuf> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let book = self
            .book_repo()
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;

        let mut config = self
            .plugin_service
            .get_plugin_config(plugin.id())
            .unwrap_or_default();

        let explicit_fmt = target_format
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
            .map(str::to_lowercase);

        let chosen_format = explicit_fmt.clone().unwrap_or_else(|| {
            config
                .get("exportFormat")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(
                    || match kind {
                        DeviceKind::Kobo => "kepub".to_string(),
                        DeviceKind::Kindle => "azw3".to_string(),
                        DeviceKind::Generic => "epub".to_string(),
                    },
                    str::to_lowercase,
                )
        });

        config.insert(
            "exportFormat".to_string(),
            serde_json::Value::String(chosen_format.clone()),
        );
        if force_overwrite {
            config.insert(
                "overwriteExisting".to_string(),
                serde_json::Value::Bool(true),
            );
        }
        if let Some(ref cov_rel) = book.cover_path {
            let cov_p = Path::new(cov_rel);
            let abs_cov = if cov_p.is_absolute() {
                cov_p.to_path_buf()
            } else {
                self.book_service.library_path().join(cov_p)
            };
            if abs_cov.exists() {
                config.insert(
                    "resolvedCoverPath".to_string(),
                    serde_json::Value::String(abs_cov.to_string_lossy().to_string()),
                );
            }
        }

        // For KEPUB export, KoboSyncPlugin converts an EPUB via kepubify (or copies an existing KEPUB)
        let needed_source_format = if chosen_format == "kepub" {
            if book
                .formats
                .iter()
                .any(|f| f.format.eq_ignore_ascii_case("kepub"))
            {
                "kepub".to_string()
            } else {
                "epub".to_string()
            }
        } else {
            chosen_format.clone()
        };

        // Check if we already have the needed source format or need conversion
        let mut source_file = None;

        // 1. Exact match
        if let Some(fmt) = book
            .formats
            .iter()
            .find(|f| f.format.eq_ignore_ascii_case(&needed_source_format))
        {
            source_file = Some(self.book_service.ensure_format_file(&book.id, fmt));
        }

        // 2. If still none, convert on-the-fly using Vellum's pivot conversion pipeline
        let final_source_path = if let Some(path) = source_file {
            path
        } else {
            info!(
                "Conversion automatique du livre '{}' vers le format {} pour {:?}",
                book.title, needed_source_format, kind
            );
            match self
                .book_service
                .convert_book_to_format(book_id, &needed_source_format)
            {
                Ok(updated_book) => {
                    let fmt = updated_book
                        .formats
                        .iter()
                        .find(|f| f.format.eq_ignore_ascii_case(&needed_source_format))
                        .ok_or_else(|| {
                            VellumError::Unsupported(format!(
                                "Échec de la conversion vers le format {needed_source_format}"
                            ))
                        })?;
                    self.book_service.ensure_format_file(&updated_book.id, fmt)
                }
                Err(conv_err) => {
                    // Fallback when no explicit format was forced and conversion failed:
                    // copy native formats supported by the target device (e.g. PDF/CBZ on Kobo, MOBI/PDF on Kindle).
                    let fallback_exts: &[&str] = if explicit_fmt.is_none() {
                        match kind {
                            DeviceKind::Kindle => &["mobi", "pdf", "txt"],
                            DeviceKind::Kobo => &["pdf", "cbz", "cbr", "txt"],
                            DeviceKind::Generic => &["pdf", "cbz", "cbr", "txt", "mobi", "azw3"],
                        }
                    } else {
                        &[]
                    };
                    if let Some(fmt) = book.formats.iter().find(|f| {
                        fallback_exts
                            .iter()
                            .any(|e| f.format.eq_ignore_ascii_case(e))
                    }) {
                        self.book_service.ensure_format_file(&book.id, fmt)
                    } else {
                        return Err(conv_err);
                    }
                }
            }
        };

        plugin.export_book(&book, &final_source_path, &mount, &config)
    }

    /// Remplace explicitement un livre sur la liseuse connectée : supprime toute ancienne copie
    /// appariée (même si l'extension ou le gabarit de nom a changé) puis exporte la version actuelle.
    pub fn replace_book_on_device(
        &self,
        book_id: &str,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
        target_format: Option<&str>,
    ) -> VellumResult<PathBuf> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;
        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;
        let book = self
            .book_repo()
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;

        if let Ok(device_books) = plugin.list_books(&mount) {
            for d_book in device_books {
                if book_matches_device_entry(&book, &d_book) {
                    if let Err(e) = plugin.delete_book(&mount, &d_book.relative_path) {
                        warn!(
                            "Impossible de supprimer l'ancienne copie {:?} avant remplacement: {e}",
                            d_book.relative_path
                        );
                    }
                }
            }
        }

        self.export_book_to_device_options(book_id, kind, Some(&mount), target_format, true)
    }

    /// Imports all new books found on the device into the Vellum library
    pub fn import_books_from_device(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<Vec<Book>> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let device_books = plugin.list_books(&mount)?;
        let mut imported = Vec::new();
        // Load the library once (not once per device book) and index titles
        let mut known_titles: std::collections::HashSet<String> = self
            .book_repo()
            .find_all()?
            .into_iter()
            .map(|b| b.title.to_lowercase())
            .collect();

        for d_book in device_books {
            let full_device_file = if d_book.relative_path.is_absolute() {
                d_book.relative_path.clone()
            } else {
                mount.join(&d_book.relative_path)
            };

            if !full_device_file.exists() {
                continue;
            }

            if !known_titles.contains(&d_book.title.to_lowercase()) {
                info!("Importation du livre depuis {:?}: {}", kind, d_book.title);
                match self.book_service.import_book(&full_device_file) {
                    Ok(b) => {
                        known_titles.insert(d_book.title.to_lowercase());
                        known_titles.insert(b.title.to_lowercase());
                        imported.push(b);
                    }
                    Err(e) => {
                        warn!(
                            "Impossible d'importer {:?} depuis l'appareil: {e}",
                            full_device_file
                        );
                    }
                }
            }
        }

        Ok(imported)
    }

    /// Syncs reading progress between device and Vellum database
    pub fn sync_reading_progress(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<Vec<DeviceReadingProgress>> {
        let (states, _) = self.sync_reading_progress_with_count(kind, custom_mount)?;
        Ok(states)
    }

    /// Syncs reading progress from a connected device into Vellum and returns `(device_states, updated_count)`.
    pub fn sync_reading_progress_with_count(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<(Vec<DeviceReadingProgress>, usize)> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let states = plugin.get_reading_progress(&mount)?;
        let all_books = self.book_repo().find_all()?;

        let mut title_index: std::collections::HashMap<String, Vec<usize>> =
            std::collections::HashMap::with_capacity(all_books.len() * 2);
        for (idx, b) in all_books.iter().enumerate() {
            for key in [
                normalize_for_match(&b.title),
                normalize_for_match(&strip_brackets_and_parens(&b.title)),
            ] {
                if !key.is_empty() {
                    title_index.entry(key).or_default().push(idx);
                }
            }
        }

        let mut updated = 0usize;
        let mut updated_book_ids = std::collections::HashSet::new();

        for state in &states {
            let norm_state_title = normalize_for_match(&state.book_title);
            let norm_state_stripped =
                normalize_for_match(&strip_brackets_and_parens(&state.book_title));
            let state_author = state.book_author.as_deref().unwrap_or_default();

            let mut matched_indices = Vec::new();
            for key in [&norm_state_title, &norm_state_stripped] {
                if !key.is_empty() {
                    if let Some(idxs) = title_index.get(key) {
                        matched_indices.extend(idxs.iter().copied());
                    }
                }
            }

            // Fallback: tolerant substring match for titles >= 8 chars
            if matched_indices.is_empty() {
                let s_key = if norm_state_stripped.is_empty() {
                    &norm_state_title
                } else {
                    &norm_state_stripped
                };
                if s_key.chars().count() >= 8 {
                    for (idx, b) in all_books.iter().enumerate() {
                        let b_key = normalize_for_match(&strip_brackets_and_parens(&b.title));
                        if b_key.chars().count() >= 8
                            && (b_key.contains(s_key) || s_key.contains(&b_key))
                        {
                            matched_indices.push(idx);
                        }
                    }
                }
            }

            for idx in matched_indices {
                let b = &all_books[idx];
                if updated_book_ids.contains(&b.id) {
                    continue;
                }
                if !authors_match(state_author, &b.author) {
                    continue;
                }

                let target_pct = if state.is_finished {
                    100.0_f64.max(state.progress_percent)
                } else {
                    state.progress_percent.clamp(0.0, 100.0)
                };

                if (target_pct > b.progress_percent || (state.is_finished && !b.is_finished))
                    && self
                        .book_service
                        .update_reading_progress(
                            &b.id,
                            (target_pct * 10.0) as i32,
                            1000,
                            target_pct,
                            state.is_finished,
                        )
                        .is_ok()
                {
                    updated_book_ids.insert(b.id.clone());
                    updated += 1;
                }
            }
        }

        Ok((states, updated))
    }

    /// Fetches all highlights, bookmarks and notes from the device
    pub fn get_annotations(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<Vec<DeviceAnnotation>> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        plugin.get_annotations(&mount)
    }

    /// Retourne l'ensemble des `book.id` Vellum déjà présents sur la liseuse connectée.
    pub fn find_vellum_book_ids_on_device(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<std::collections::HashSet<String>> {
        // Same pairing rules as the device manager comparison
        let comparison = self.compare_device(kind, custom_mount)?;
        let missing: std::collections::HashSet<String> = comparison
            .in_vellum_not_on_device
            .into_iter()
            .map(|b| b.id)
            .collect();
        Ok(self
            .book_repo()
            .find_all()?
            .into_iter()
            .map(|b| b.id)
            .filter(|id| !missing.contains(id))
            .collect())
    }

    /// Compares books on a connected device with the Vellum library.
    /// Categorizes books into:
    /// - present on device (matched)
    /// - in Vellum but not yet on device (candidates to transfer)
    /// - on device but not in Vellum (candidates to import)
    pub fn compare_device(
        &self,
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<DeviceComparison> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let device_books = plugin.list_books(&mount)?;
        let all_books = self.book_repo().find_all()?;

        let mut matched_device_books = Vec::new();
        let mut outdated_on_device = Vec::new();
        let mut in_vellum_not_on_device = Vec::new();
        let mut matched_device_indices = std::collections::HashSet::new();
        let mut matched_added_epochs: std::collections::HashMap<usize, i64> =
            std::collections::HashMap::new();
        let mut matched_books_by_idx: std::collections::HashMap<usize, Book> =
            std::collections::HashMap::new();

        let normalized_device: Vec<(String, String, String, String, String)> = device_books
            .iter()
            .map(|d_book| {
                let norm_d_title = normalize_title_for_match(&d_book.title);
                let norm_d_stripped =
                    normalize_title_for_match(&strip_brackets_and_parens(&d_book.title));
                let raw_stem = Path::new(&d_book.filename)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let clean_stem = raw_stem.strip_suffix(".kepub").unwrap_or(raw_stem);
                let norm_d_stem = normalize_title_for_match(&strip_brackets_and_parens(clean_stem));
                let norm_d_author = normalize_for_match(&d_book.author);
                let d_volume = volume_digits(&strip_brackets_and_parens(&d_book.title));
                (
                    norm_d_title,
                    norm_d_stripped,
                    norm_d_stem,
                    norm_d_author,
                    d_volume,
                )
            })
            .collect();

        // Build O(1) lookup index from normalized title / stripped title / filename stem -> device indices
        let mut device_index: std::collections::HashMap<String, Vec<usize>> =
            std::collections::HashMap::with_capacity(normalized_device.len() * 2);
        for (idx, (t, ts, stem, _, _)) in normalized_device.iter().enumerate() {
            for key in [t, ts, stem] {
                if !key.is_empty() {
                    device_index.entry(key.clone()).or_default().push(idx);
                }
            }
        }

        // Exclut les migrations massives (ex. import initial Calibre : >= 50 livres dans la même tranche de 10 min)
        // afin de ne signaler comme « À remplacer » que les livres réellement réimportés après coup.
        let mut import_bucket_counts: std::collections::HashMap<i64, usize> =
            std::collections::HashMap::new();
        for b in &all_books {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&b.added_at) {
                *import_bucket_counts
                    .entry(dt.timestamp() / 600)
                    .or_insert(0) += 1;
            }
        }

        let mut unmatched_books = Vec::new();
        for book in all_books {
            let norm_title = normalize_title_for_match(&book.title);
            let norm_stripped = normalize_title_for_match(&strip_brackets_and_parens(&book.title));
            let norm_author = normalize_for_match(&book.author);
            let volume = volume_digits(&strip_brackets_and_parens(&book.title));
            let book_added_epoch = chrono::DateTime::parse_from_rfc3339(&book.added_at)
                .ok()
                .map(|dt| dt.timestamp())
                .filter(|ts| import_bucket_counts.get(&(ts / 600)).copied().unwrap_or(0) < 50);
            let mut matched_any = false;

            // A full title carrying a `[Series-NN]` prefix is specific enough to pair even when
            // the device credits someone else (e.g. the translator)
            let has_series_prefix = book.title.trim_start().starts_with('[');
            for key in [&norm_title, &norm_stripped] {
                if key.is_empty() {
                    continue;
                }
                if let Some(indices) = device_index.get(key) {
                    for &idx in indices {
                        let d_author = &normalized_device[idx].3;
                        if volumes_conflict(&volume, &normalized_device[idx].4) {
                            continue;
                        }
                        let same_full_title = has_series_prefix
                            && key == &norm_title
                            && normalized_device[idx].0 == *key;
                        if same_full_title
                            || authors_compatible(&norm_author, d_author)
                            || authors_match(&book.author, &device_books[idx].author)
                        {
                            matched_device_indices.insert(idx);
                            matched_books_by_idx
                                .entry(idx)
                                .or_insert_with(|| book.clone());
                            if let Some(ts) = book_added_epoch {
                                matched_added_epochs
                                    .entry(idx)
                                    .and_modify(|cur| *cur = (*cur).max(ts))
                                    .or_insert(ts);
                            }
                            matched_any = true;
                        }
                    }
                }
            }

            if !matched_any {
                unmatched_books.push((book, norm_title, norm_stripped, volume));
            }
        }

        // Pass 2: tolerant substring fallback for remaining unmatched books (min 12 chars & >= 75% length overlap to avoid collisions like "Atlantis" vs "Les Dieux d'Atlantis")
        for (book, norm_title, norm_stripped, volume) in unmatched_books {
            let key = if norm_stripped.is_empty() {
                &norm_title
            } else {
                &norm_stripped
            };
            let norm_author = normalize_for_match(&book.author);
            let mut found = false;
            let key_len = key.chars().count();

            if key_len >= 12 {
                for (idx, (d_t, d_ts, d_stem, d_author, d_volume)) in
                    normalized_device.iter().enumerate()
                {
                    if matched_device_indices.contains(&idx) {
                        continue;
                    }
                    let d_key = if d_ts.is_empty() { d_t } else { d_ts };
                    let d_len = d_key.chars().count();
                    let stem_len = d_stem.chars().count();
                    let title_matches = (d_len >= 12
                        && key_len.min(d_len) * 100 >= key_len.max(d_len) * 75
                        && (d_key.contains(key) || key.contains(d_key)))
                        || (stem_len >= 12
                            && key_len.min(stem_len) * 100 >= key_len.max(stem_len) * 75
                            && (d_stem.contains(key) || key.contains(d_stem)));

                    if title_matches
                        && !volumes_conflict(&volume, d_volume)
                        && (authors_compatible(&norm_author, d_author)
                            || authors_match(&book.author, &device_books[idx].author))
                    {
                        matched_device_indices.insert(idx);
                        matched_books_by_idx
                            .entry(idx)
                            .or_insert_with(|| book.clone());
                        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&book.added_at) {
                            let ts = dt.timestamp();
                            if import_bucket_counts.get(&(ts / 600)).copied().unwrap_or(0) < 50 {
                                matched_added_epochs
                                    .entry(idx)
                                    .and_modify(|cur| *cur = (*cur).max(ts))
                                    .or_insert(ts);
                            }
                        }
                        found = true;
                    }
                }
            }

            if !found {
                in_vellum_not_on_device.push(book);
            }
        }

        let mut on_device_not_in_vellum = Vec::new();
        let mut matched_books_by_path: std::collections::HashMap<PathBuf, Book> =
            std::collections::HashMap::with_capacity(matched_books_by_idx.len());
        for (idx, d_book) in device_books.into_iter().enumerate() {
            if matched_device_indices.contains(&idx) {
                if let Some(mb) = matched_books_by_idx.remove(&idx) {
                    matched_books_by_path.insert(d_book.relative_path.clone(), mb);
                }
                if let (Some(added_ts), Some(dev_ts)) = (
                    matched_added_epochs.get(&idx).copied(),
                    d_book.modified_at_epoch,
                ) {
                    // Livre réimporté dans Vellum au moins 2 minutes après l'écriture du fichier sur la liseuse.
                    if dev_ts > 0 && added_ts > dev_ts + 120 {
                        outdated_on_device.push(d_book.clone());
                    }
                }
                matched_device_books.push(d_book);
            } else {
                on_device_not_in_vellum.push(d_book);
            }
        }

        let connected_device = ConnectedDevice {
            kind,
            name: plugin.name().to_string(),
            mount_point: mount,
            book_count: matched_device_books.len() + on_device_not_in_vellum.len(),
        };

        tracing::info!(
            "compare_device({:?}): {} on device, {} in library -> {} to transfer, {} only on device (sample unmatched: {:?})",
            kind,
            connected_device.book_count,
            matched_device_books.len() + in_vellum_not_on_device.len(),
            in_vellum_not_on_device.len(),
            on_device_not_in_vellum.len(),
            in_vellum_not_on_device
                .iter()
                .take(5)
                .map(|b| b.title.as_str())
                .collect::<Vec<_>>()
        );

        Ok(DeviceComparison {
            device: connected_device,
            present_on_device: matched_device_books,
            outdated_on_device,
            in_vellum_not_on_device,
            on_device_not_in_vellum,
            matched_books_by_path,
        })
    }

    /// Progression courante d'un transfert par lot vers une liseuse.
    pub fn export_books_batch(
        &self,
        book_ids: &[String],
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<usize> {
        self.export_books_batch_with_format(book_ids, kind, custom_mount, None)
    }

    /// Batch exports books from Vellum to a connected device using an optional explicit target format.
    pub fn export_books_batch_with_format(
        &self,
        book_ids: &[String],
        kind: DeviceKind,
        custom_mount: Option<&Path>,
        target_format: Option<&str>,
    ) -> VellumResult<usize> {
        self.export_books_batch_with_progress(book_ids, kind, custom_mount, target_format, |_| {})
    }

    /// Batch exports books from Vellum to a connected device while reporting live progress.
    pub fn export_books_batch_with_progress<F>(
        &self,
        book_ids: &[String],
        kind: DeviceKind,
        custom_mount: Option<&Path>,
        target_format: Option<&str>,
        mut on_progress: F,
    ) -> VellumResult<usize>
    where
        F: FnMut(DeviceTransferProgress),
    {
        let total = book_ids.len();
        let mut transferred = 0usize;
        for (idx, id) in book_ids.iter().enumerate() {
            let current_item = self
                .book_service
                .get_book_by_id(id)
                .ok()
                .flatten()
                .map(|b| b.title);
            on_progress(DeviceTransferProgress {
                device_name: String::new(),
                done: idx,
                total,
                transferred,
                current_item: current_item.clone(),
            });
            match self.export_book_to_device_with_format(id, kind, custom_mount, target_format) {
                Ok(_) => transferred += 1,
                Err(e) => {
                    warn!("Échec de l'export du livre {id} vers {:?}: {e}", kind);
                }
            }
            on_progress(DeviceTransferProgress {
                device_name: String::new(),
                done: idx + 1,
                total,
                transferred,
                current_item,
            });
        }
        Ok(transferred)
    }

    /// Batch imports selected books from the device into Vellum.
    pub fn import_device_books_batch(
        &self,
        relative_paths: &[PathBuf],
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<Vec<Book>> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let mut imported = Vec::new();
        for rel in relative_paths {
            let full_device_file = if rel.is_absolute() {
                rel.clone()
            } else {
                mount.join(rel)
            };

            if full_device_file.exists() {
                match self.book_service.import_book(&full_device_file) {
                    Ok(b) => imported.push(b),
                    Err(e) => {
                        warn!("Erreur lors de l'import de {:?}: {e}", full_device_file);
                    }
                }
            }
        }

        Ok(imported)
    }

    /// Remplace sur la liseuse les fichiers sélectionnés (dans « Déjà sur la liseuse ») par la
    /// version actuelle présente dans la bibliothèque Vellum.
    pub fn replace_device_books_batch(
        &self,
        relative_paths: &[PathBuf],
        kind: DeviceKind,
        custom_mount: Option<&Path>,
        target_format: Option<&str>,
    ) -> VellumResult<usize> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let device_books = plugin.list_books(&mount)?;
        let all_books = self.book_repo().find_all()?;
        let target_set: std::collections::HashSet<&Path> =
            relative_paths.iter().map(PathBuf::as_path).collect();

        let mut replaced = 0usize;
        let mut exported_book_ids = std::collections::HashSet::new();

        for d_book in &device_books {
            if !target_set.contains(d_book.relative_path.as_path()) {
                continue;
            }
            let Some(matched_book) = all_books
                .iter()
                .find(|b| book_matches_device_entry(b, d_book))
            else {
                warn!(
                    "Aucun livre Vellum correspondant trouvé pour remplacer {:?}",
                    d_book.relative_path
                );
                continue;
            };

            if let Err(e) = plugin.delete_book(&mount, &d_book.relative_path) {
                warn!(
                    "Erreur suppression ancienne copie {:?} sur {:?}: {e}",
                    d_book.relative_path, kind
                );
            }

            if exported_book_ids.insert(matched_book.id.clone()) {
                match self.export_book_to_device_options(
                    &matched_book.id,
                    kind,
                    Some(&mount),
                    target_format,
                    true,
                ) {
                    Ok(_) => replaced += 1,
                    Err(e) => {
                        warn!(
                            "Échec du remplacement du livre {} vers {:?}: {e}",
                            matched_book.id, kind
                        );
                    }
                }
            }
        }

        Ok(replaced)
    }

    /// Deletes selected books from the connected device.
    pub fn delete_device_books_batch(
        &self,
        relative_paths: &[PathBuf],
        kind: DeviceKind,
        custom_mount: Option<&Path>,
    ) -> VellumResult<usize> {
        let plugin = self
            .get_plugin_for_kind(kind)
            .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;

        let mount = plugin
            .detect_device(custom_mount)
            .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?;

        let mut deleted = 0usize;
        for rel in relative_paths {
            match plugin.delete_book(&mount, rel) {
                Ok(()) => deleted += 1,
                Err(e) => {
                    warn!(
                        "Erreur lors de la suppression de {:?} sur {:?}: {e}",
                        rel, kind
                    );
                }
            }
        }
        Ok(deleted)
    }

    /// Safely unmounts / ejects a connected eReader volume from the OS.
    pub fn eject_device(&self, kind: DeviceKind, custom_mount: Option<&Path>) -> VellumResult<()> {
        let mount = if let Some(custom) = custom_mount.filter(|p| p.exists()) {
            custom.to_path_buf()
        } else {
            let plugin = self
                .get_plugin_for_kind(kind)
                .ok_or_else(|| VellumError::DevicePluginNotFound(format!("{kind:?}")))?;
            plugin
                .detect_device(None)
                .ok_or_else(|| VellumError::DeviceNotConnected(format!("{kind:?}")))?
        };

        if mount == Path::new("mtp://kindle") {
            return vellum_plugins::ereader::kindle_mtp::eject_mtp_session();
        }

        // Only removable volumes may be handed to diskutil / umount
        let canonical = std::fs::canonicalize(&mount).map_err(|e| {
            VellumError::Io(std::io::Error::new(
                e.kind(),
                format!("Point de montage invalide ({mount:?}): {e}"),
            ))
        })?;
        if !canonical.is_dir() || !is_removable_volume_path(&canonical) {
            return Err(VellumError::Plugin(format!(
                "Refus d'éjection : {} n'est pas un volume externe",
                canonical.display()
            )));
        }

        eject_mount_point(&canonical)
    }
}

/// External volumes live under `/Volumes/<name>` (macOS) or `/media/…`, `/run/media/…` (Linux).
fn is_removable_volume_path(path: &Path) -> bool {
    if cfg!(target_os = "macos") {
        path.starts_with("/Volumes/") && path != Path::new("/Volumes")
    } else if cfg!(target_os = "linux") {
        path.starts_with("/media/") || path.starts_with("/run/media/")
    } else {
        true
    }
}

#[cfg(target_os = "macos")]
fn eject_mount_point(mount: &Path) -> VellumResult<()> {
    let out = std::process::Command::new("diskutil")
        .arg("eject")
        .arg(mount)
        .output()
        .map_err(|e| VellumError::Plugin(format!("Erreur lancement diskutil: {e}")))?;

    if out.status.success() {
        return Ok(());
    }

    // Fallback to `diskutil unmount` if `eject` isn't supported for this volume
    let out2 = std::process::Command::new("diskutil")
        .arg("unmount")
        .arg(mount)
        .output()
        .map_err(|e| VellumError::Plugin(format!("Erreur lancement diskutil unmount: {e}")))?;

    if out2.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out2.stderr);
        Err(VellumError::Plugin(format!(
            "Impossible de démonter {}: {}",
            mount.display(),
            stderr.trim()
        )))
    }
}

#[cfg(target_os = "linux")]
fn eject_mount_point(mount: &Path) -> VellumResult<()> {
    let out = std::process::Command::new("umount")
        .arg(mount)
        .output()
        .map_err(|e| VellumError::Plugin(format!("Erreur lancement umount: {e}")))?;

    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(VellumError::Plugin(format!(
            "Impossible de démonter {}: {}",
            mount.display(),
            stderr.trim()
        )))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn eject_mount_point(mount: &Path) -> VellumResult<()> {
    Err(VellumError::Unsupported(format!(
        "Démontage automatique non supporté sur cet OS pour {}",
        mount.display()
    )))
}

fn is_unknown_author(norm: &str) -> bool {
    norm.is_empty() || norm == "auteurinconnu" || norm == "inconnu"
}

fn authors_compatible(norm_author: &str, d_author: &str) -> bool {
    is_unknown_author(norm_author)
        || is_unknown_author(d_author)
        || d_author.contains(norm_author)
        || norm_author.contains(d_author)
}

fn book_matches_device_entry(book: &Book, d_book: &DeviceBookInfo) -> bool {
    let norm_title = normalize_title_for_match(&book.title);
    let norm_stripped = normalize_title_for_match(&strip_brackets_and_parens(&book.title));
    let norm_author = normalize_for_match(&book.author);
    let volume = volume_digits(&strip_brackets_and_parens(&book.title));

    let norm_d_title = normalize_title_for_match(&d_book.title);
    let norm_d_stripped = normalize_title_for_match(&strip_brackets_and_parens(&d_book.title));
    let raw_stem = Path::new(&d_book.filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let clean_stem = raw_stem.strip_suffix(".kepub").unwrap_or(raw_stem);
    let norm_d_stem = normalize_title_for_match(&strip_brackets_and_parens(clean_stem));
    let norm_d_author = normalize_for_match(&d_book.author);
    let d_volume = volume_digits(&strip_brackets_and_parens(&d_book.title));

    if volumes_conflict(&volume, &d_volume) {
        return false;
    }

    let author_ok = authors_compatible(&norm_author, &norm_d_author)
        || authors_match(&book.author, &d_book.author);
    let has_series_prefix = book.title.trim_start().starts_with('[');

    for key in [&norm_title, &norm_stripped] {
        if key.is_empty() {
            continue;
        }
        if key == &norm_d_title || key == &norm_d_stripped || key == &norm_d_stem {
            let same_full_title = has_series_prefix && key == &norm_title && norm_d_title == *key;
            if same_full_title || author_ok {
                return true;
            }
        }
    }

    if !author_ok {
        return false;
    }

    let key = if norm_stripped.is_empty() {
        &norm_title
    } else {
        &norm_stripped
    };
    let key_len = key.chars().count();
    if key_len < 12 {
        return false;
    }

    let d_key = if norm_d_stripped.is_empty() {
        &norm_d_title
    } else {
        &norm_d_stripped
    };
    let d_len = d_key.chars().count();
    let stem_len = norm_d_stem.chars().count();

    (d_len >= 12
        && key_len.min(d_len) * 100 >= key_len.max(d_len) * 75
        && (d_key.contains(key) || key.contains(d_key)))
        || (stem_len >= 12
            && key_len.min(stem_len) * 100 >= key_len.max(stem_len) * 75
            && (norm_d_stem.contains(key) || key.contains(&norm_d_stem)))
}

fn strip_brackets_and_parens(s: &str) -> String {
    let mut out = s.trim().to_string();
    while out.starts_with('[') {
        if let Some(end) = out.find(']') {
            out = out[end + 1..]
                .trim_start_matches(&[' ', '-', '–', '—', ':', '_'][..])
                .to_string();
        } else {
            break;
        }
    }
    while out.ends_with(')') {
        if let Some(start) = out.rfind('(') {
            let candidate = out[..start].trim();
            if candidate.is_empty() {
                break;
            } else {
                out = candidate.to_string();
            }
        } else {
            break;
        }
    }
    out
}

/// Title key used to pair library books with device books. A title made only of noise words
/// or single letters (`Intégrale`, `D.`, `X`) falls back to its plain alphanumeric form instead
/// of an empty key that would never match.
fn normalize_title_for_match(s: &str) -> String {
    let key = normalize_for_match(s);
    if key.is_empty() {
        vellum_domain::text::fold_diacritics(&s.to_lowercase())
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    } else {
        key
    }
}

/// Single-digit volume numbers of a title (`Tome 1`), which the title key drops.
fn volume_digits(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() == 1 && w.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// Two titles clash when both carry a volume number and the numbers differ (`Tome 1` vs `Tome 2`).
fn volumes_conflict(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && a != b
}

fn normalize_for_match(s: &str) -> String {
    crate::library_audit::normalize_string(s)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Lenient author comparison: an empty side always matches; otherwise the names match when one
/// contains the other, or when the words of one are all present in the other, so that
/// `Herbert, Frank` matches `Frank Herbert`.
fn authors_match(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize_for_match(a), normalize_for_match(b));
    if na.is_empty() || nb.is_empty() || na.contains(&nb) || nb.contains(&na) {
        return true;
    }
    let words = |s: &str| -> std::collections::HashSet<String> {
        crate::library_audit::normalize_string(s)
            .split_whitespace()
            .map(str::to_string)
            .collect()
    };
    let (wa, wb) = (words(a), words(b));
    !wa.is_empty() && !wb.is_empty() && (wa.is_subset(&wb) || wb.is_subset(&wa))
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceComparison {
    pub device: ConnectedDevice,
    pub present_on_device: Vec<DeviceBookInfo>,
    /// Livres présents sur la liseuse mais dont l'exemplaire Vellum a été réimporté plus récemment.
    pub outdated_on_device: Vec<DeviceBookInfo>,
    pub in_vellum_not_on_device: Vec<Book>,
    pub on_device_not_in_vellum: Vec<DeviceBookInfo>,
    /// Index `relative_path -> Book` pour enrichir les filtres et tris sur les livres présents sur la liseuse.
    pub matched_books_by_path: std::collections::HashMap<PathBuf, Book>,
}

/// Options de tri dans le gestionnaire de liseuse (alignées sur la vue bibliothèque).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceSortOption {
    #[default]
    RecentAdded,
    TitleAsc,
    TitleDesc,
    AuthorAsc,
    AuthorDesc,
    ProgressDesc,
}

/// Compteurs par série, auteur, étiquette, format et langue pour la barre de filtres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MissingBooksStats {
    pub series: std::collections::BTreeMap<String, usize>,
    pub authors: std::collections::BTreeMap<String, usize>,
    pub tags: std::collections::BTreeMap<String, usize>,
    pub formats: std::collections::BTreeMap<String, usize>,
    pub languages: std::collections::BTreeMap<String, usize>,
}

/// Filtre unifié appliqué aux onglets du gestionnaire de liseuse (identique aux filtres de la bibliothèque).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransferFilter {
    pub query: String,
    pub series: String,
    pub author: String,
    pub tag: String,
    pub format: String,
    pub language: String,
    pub status: String,
    pub min_rating: Option<i32>,
}

fn format_matches_filter(actual_fmt: &str, filter_fmt: &str) -> bool {
    if filter_fmt.is_empty() {
        return true;
    }
    let lower = actual_fmt.to_ascii_lowercase();
    match filter_fmt.to_ascii_lowercase().as_str() {
        "cbz" => matches!(lower.as_str(), "cbz" | "cbr" | "cb7" | "cbt"),
        "m4b" => matches!(
            lower.as_str(),
            "m4b" | "m4a" | "mp3" | "opus" | "ogg" | "flac"
        ),
        other => lower == other,
    }
}

impl TransferFilter {
    pub const NO_SERIES: &'static str = "__none__";
    pub const UNKNOWN_LANG: &'static str = "unknown";

    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty()
            || !self.series.is_empty()
            || !self.author.is_empty()
            || !self.tag.is_empty()
            || !self.format.is_empty()
            || !self.language.is_empty()
            || !matches!(self.status.as_str(), "" | "all")
            || self.min_rating.is_some()
    }

    pub fn active_filter_count(&self) -> usize {
        usize::from(!self.series.is_empty())
            + usize::from(!self.author.is_empty())
            + usize::from(!self.tag.is_empty())
            + usize::from(!self.format.is_empty())
            + usize::from(!self.language.is_empty())
            + usize::from(!matches!(self.status.as_str(), "" | "all"))
            + usize::from(self.min_rating.is_some())
    }

    pub fn matches(&self, b: &Book) -> bool {
        let parsed_q = crate::SearchQuery::parse(&self.query);
        if !parsed_q.is_empty() && !parsed_q.matches(b) {
            return false;
        }

        let series = b.series.as_deref().map_or("", str::trim);
        let series_ok = self.series.is_empty()
            || (self.series == Self::NO_SERIES && series.is_empty())
            || series == self.series;
        if !series_ok {
            return false;
        }

        if !self.author.is_empty() && b.author.trim() != self.author {
            return false;
        }

        if !self.tag.is_empty() && !b.tags.iter().any(|t| t.name == self.tag) {
            return false;
        }

        if !self.format.is_empty()
            && !b
                .formats
                .iter()
                .any(|f| format_matches_filter(&f.format, &self.format))
        {
            return false;
        }

        if !self.language.is_empty() {
            let eff_lang = crate::book_service::effective_book_language(b);
            if self.language == Self::UNKNOWN_LANG {
                if eff_lang.is_some() {
                    return false;
                }
            } else if eff_lang.as_deref() != Some(self.language.as_str()) {
                return false;
            }
        }

        let status_ok = match self.status.as_str() {
            "reading" => b.progress_percent > 0.0 && !b.is_finished,
            "to_read" => b.progress_percent == 0.0 && !b.is_finished,
            "finished" => b.is_finished,
            _ => true,
        };
        if !status_ok {
            return false;
        }

        if let Some(min_r) = self.min_rating {
            if !b.rating.is_some_and(|r| r >= min_r) {
                return false;
            }
        }

        true
    }

    pub fn matches_device_entry(&self, d: &DeviceBookInfo, matched: Option<&Book>) -> bool {
        let raw_q = self.query.trim();
        if !raw_q.is_empty() {
            let q_low = raw_q.to_lowercase();
            let device_text_hit = d.title.to_lowercase().contains(&q_low)
                || d.author.to_lowercase().contains(&q_low)
                || d.filename.to_lowercase().contains(&q_low);
            let book_hit = matched.is_some_and(|b| {
                let pq = crate::SearchQuery::parse(raw_q);
                pq.is_empty() || pq.matches(b)
            });
            if !device_text_hit && !book_hit {
                return false;
            }
        }

        let inferred_series = matched
            .and_then(|b| b.series.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            .map(String::from)
            .or_else(|| crate::book_service::parse_bracket_series(&d.title).map(|(s, _, _)| s));
        if !self.series.is_empty() {
            let s = inferred_series.as_deref().unwrap_or("");
            let ok = (self.series == Self::NO_SERIES && s.is_empty()) || s == self.series;
            if !ok {
                return false;
            }
        }

        if !self.author.is_empty() {
            let d_auth = d.author.trim();
            let b_auth = matched.map_or("", |b| b.author.trim());
            if d_auth != self.author && b_auth != self.author {
                return false;
            }
        }

        if !self.tag.is_empty()
            && !matched.is_some_and(|b| b.tags.iter().any(|t| t.name == self.tag))
        {
            return false;
        }

        if !self.format.is_empty() {
            let dev_fmt_ok = format_matches_filter(&d.format, &self.format);
            let book_fmt_ok = matched.is_some_and(|b| {
                b.formats
                    .iter()
                    .any(|f| format_matches_filter(&f.format, &self.format))
            });
            if !dev_fmt_ok && !book_fmt_ok {
                return false;
            }
        }

        if !self.language.is_empty() {
            let eff_lang = matched
                .and_then(crate::book_service::effective_book_language)
                .or_else(|| {
                    crate::book_service::parse_bracket_series(&d.title)
                        .and_then(|(_, _, l)| l)
                        .and_then(|l| vellum_domain::normalize_language_code(&l))
                })
                .or_else(|| vellum_domain::detect_language_from_text(&d.title));
            if self.language == Self::UNKNOWN_LANG {
                if eff_lang.is_some() {
                    return false;
                }
            } else if eff_lang.as_deref() != Some(self.language.as_str()) {
                return false;
            }
        }

        let dev_pct = d.progress_percent.unwrap_or(0.0);
        let eff_pct = matched.map_or(dev_pct, |b| dev_pct.max(b.progress_percent));
        let eff_fin = matched.is_some_and(|b| b.is_finished) || eff_pct >= 99.0;
        let status_ok = match self.status.as_str() {
            "reading" => eff_pct > 0.0 && !eff_fin,
            "to_read" => eff_pct <= 0.0 && !eff_fin,
            "finished" => eff_fin,
            _ => true,
        };
        if !status_ok {
            return false;
        }

        if let Some(min_r) = self.min_rating {
            if !matched.and_then(|b| b.rating).is_some_and(|r| r >= min_r) {
                return false;
            }
        }

        true
    }
}

impl DeviceComparison {
    pub fn missing_stats(&self) -> MissingBooksStats {
        Self::stats_for_books(&self.in_vellum_not_on_device)
    }

    pub fn stats_for_books(books: &[Book]) -> MissingBooksStats {
        let mut stats = MissingBooksStats::default();
        for b in books {
            if let Some(s) = b.series.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                *stats.series.entry(s.to_string()).or_insert(0) += 1;
            }
            let a = b.author.trim();
            if !a.is_empty() {
                *stats.authors.entry(a.to_string()).or_insert(0) += 1;
            }
            for t in &b.tags {
                let tn = t.name.trim();
                if !tn.is_empty() {
                    *stats.tags.entry(tn.to_string()).or_insert(0) += 1;
                }
            }
            for fmt in &b.formats {
                *stats.formats.entry(fmt.format.to_uppercase()).or_insert(0) += 1;
            }
            if let Some(lang) = crate::book_service::effective_book_language(b) {
                *stats.languages.entry(lang).or_insert(0) += 1;
            }
        }
        stats
    }

    pub fn stats_for_device_entries(&self, entries: &[DeviceBookInfo]) -> MissingBooksStats {
        let mut stats = MissingBooksStats::default();
        for d in entries {
            let matched = self.matched_books_by_path.get(&d.relative_path);
            let series_opt = matched
                .and_then(|b| b.series.as_deref().map(str::trim).filter(|s| !s.is_empty()))
                .map(String::from)
                .or_else(|| crate::book_service::parse_bracket_series(&d.title).map(|(s, _, _)| s));
            if let Some(s) = series_opt {
                *stats.series.entry(s).or_insert(0) += 1;
            }

            let auth = matched
                .map(|b| b.author.trim())
                .filter(|a| !a.is_empty())
                .unwrap_or_else(|| d.author.trim());
            if !auth.is_empty() {
                *stats.authors.entry(auth.to_string()).or_insert(0) += 1;
            }

            if let Some(b) = matched {
                for t in &b.tags {
                    let tn = t.name.trim();
                    if !tn.is_empty() {
                        *stats.tags.entry(tn.to_string()).or_insert(0) += 1;
                    }
                }
            }

            if !d.format.trim().is_empty() {
                *stats.formats.entry(d.format.to_uppercase()).or_insert(0) += 1;
            }

            let lang_opt = matched
                .and_then(crate::book_service::effective_book_language)
                .or_else(|| {
                    crate::book_service::parse_bracket_series(&d.title)
                        .and_then(|(_, _, l)| l)
                        .and_then(|l| vellum_domain::normalize_language_code(&l))
                })
                .or_else(|| vellum_domain::detect_language_from_text(&d.title));
            if let Some(lang) = lang_opt {
                *stats.languages.entry(lang).or_insert(0) += 1;
            }
        }
        stats
    }

    /// Library books missing from the device that match `filter`, sorted by `sort`.
    pub fn books_to_transfer_sorted(
        &self,
        filter: &TransferFilter,
        sort: DeviceSortOption,
    ) -> Vec<Book> {
        let mut list: Vec<Book> = self
            .in_vellum_not_on_device
            .iter()
            .filter(|b| filter.matches(b))
            .cloned()
            .collect();

        match sort {
            DeviceSortOption::TitleAsc => list.sort_by_key(|a| a.title.to_lowercase()),
            DeviceSortOption::TitleDesc => {
                list.sort_by_key(|a| std::cmp::Reverse(a.title.to_lowercase()));
            }
            DeviceSortOption::AuthorAsc => list.sort_by(|a, b| {
                a.author
                    .to_lowercase()
                    .cmp(&b.author.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            DeviceSortOption::AuthorDesc => list.sort_by(|a, b| {
                b.author
                    .to_lowercase()
                    .cmp(&a.author.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            DeviceSortOption::RecentAdded => list.sort_by(|a, b| b.added_at.cmp(&a.added_at)),
            DeviceSortOption::ProgressDesc => list.sort_by(|a, b| {
                b.progress_percent
                    .partial_cmp(&a.progress_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }
        list
    }

    /// Library books missing from the device that match `filter`.
    pub fn books_to_transfer(&self, filter: &TransferFilter) -> Vec<Book> {
        self.books_to_transfer_sorted(filter, DeviceSortOption::RecentAdded)
    }

    /// Filtre et trie une liste de fichiers liseuse (`present_on_device`, `outdated_on_device`, `on_device_not_in_vellum`).
    pub fn filter_and_sort_device_entries(
        &self,
        entries: &[DeviceBookInfo],
        filter: &TransferFilter,
        sort: DeviceSortOption,
    ) -> Vec<DeviceBookInfo> {
        let mut list: Vec<DeviceBookInfo> = entries
            .iter()
            .filter(|d| {
                let matched = self.matched_books_by_path.get(&d.relative_path);
                filter.matches_device_entry(d, matched)
            })
            .cloned()
            .collect();

        match sort {
            DeviceSortOption::TitleAsc => list.sort_by_key(|a| a.title.to_lowercase()),
            DeviceSortOption::TitleDesc => {
                list.sort_by_key(|a| std::cmp::Reverse(a.title.to_lowercase()));
            }
            DeviceSortOption::AuthorAsc => list.sort_by(|a, b| {
                a.author
                    .to_lowercase()
                    .cmp(&b.author.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            DeviceSortOption::AuthorDesc => list.sort_by(|a, b| {
                b.author
                    .to_lowercase()
                    .cmp(&a.author.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            DeviceSortOption::RecentAdded => list.sort_by(|a, b| {
                let ta = a
                    .modified_at_epoch
                    .or_else(|| {
                        self.matched_books_by_path
                            .get(&a.relative_path)
                            .and_then(|mb| chrono::DateTime::parse_from_rfc3339(&mb.added_at).ok())
                            .map(|dt| dt.timestamp())
                    })
                    .unwrap_or(0);
                let tb = b
                    .modified_at_epoch
                    .or_else(|| {
                        self.matched_books_by_path
                            .get(&b.relative_path)
                            .and_then(|mb| chrono::DateTime::parse_from_rfc3339(&mb.added_at).ok())
                            .map(|dt| dt.timestamp())
                    })
                    .unwrap_or(0);
                tb.cmp(&ta)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            DeviceSortOption::ProgressDesc => list.sort_by(|a, b| {
                let pa = a.progress_percent.unwrap_or_else(|| {
                    self.matched_books_by_path
                        .get(&a.relative_path)
                        .map_or(0.0, |mb| mb.progress_percent)
                });
                let pb = b.progress_percent.unwrap_or_else(|| {
                    self.matched_books_by_path
                        .get(&b.relative_path)
                        .map_or(0.0, |mb| mb.progress_percent)
                });
                pb.partial_cmp(&pa).unwrap_or(std::cmp::Ordering::Equal)
            }),
        }

        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_key_falls_back_when_only_noise_words() {
        assert_eq!(normalize_title_for_match("Intégrale"), "integrale");
        assert_eq!(normalize_title_for_match("D."), "d");
        assert_eq!(normalize_title_for_match("I.G.H."), "igh");
        assert_eq!(normalize_title_for_match("Le Nom du Vent"), "nomvent");
    }

    #[test]
    fn volume_numbers_only_clash_when_both_present() {
        let t1 = volume_digits("Sur tous les fronts - Tome 1");
        let t2 = volume_digits("Sur tous les fronts - Tome 2");
        assert!(volumes_conflict(&t1, &t2));
        assert!(!volumes_conflict(
            &t1,
            &volume_digits("Sur tous les fronts")
        ));
        assert!(!volumes_conflict(
            &volume_digits("Ithaque - tome 1"),
            &volume_digits("Ithaque")
        ));
    }

    #[test]
    fn inverted_author_names_match() {
        assert!(authors_match("Da Luz, Jean", "Jean Da Luz"));
        assert!(!authors_match("Carole Delporte", "James Patterson"));
    }

    #[test]
    fn test_strip_and_normalize_matches_kobo_titles() {
        assert_eq!(
            normalize_for_match(&strip_brackets_and_parens(
                "[Star Wars Cycle 02-26] En territoire inconnu (An -22)"
            )),
            normalize_for_match("En territoire inconnu")
        );
        assert_eq!(
            normalize_for_match("Absolument dé-bor-dée !"),
            normalize_for_match("Absolument de-bor-dee")
        );
        assert_eq!(
            normalize_for_match(&strip_brackets_and_parens(
                "Série thriller Rachel Hatch, tomes 10-12 (French Edition)"
            )),
            normalize_for_match("Serie thriller Rachel Hatch, tomes 10-12")
        );
        // macOS NFD filenames (e + combining acute/grave/circumflex) must match NFC titles
        assert_eq!(
            normalize_for_match("La Veille\u{0301}e Borgia - a\u{0302}mes secre\u{0300}tes"),
            normalize_for_match("La Veillée Borgia - âmes secrètes")
        );
    }

    #[test]
    fn test_authors_match_handles_inverted_names() {
        assert!(authors_match("Herbert, Frank", "Frank Herbert"));
        assert!(authors_match("Frank Herbert", "Frank Herbert"));
        assert!(authors_match("", "Frank Herbert"));
        assert!(authors_match(
            "Gabriel García Márquez",
            "Garcia Marquez, Gabriel"
        ));
        assert!(!authors_match("Isaac Asimov", "Frank Herbert"));
    }

    #[test]
    fn test_transfer_filter_and_device_sort_options() {
        let mut b1 = Book::new("Fondation", "Isaac Asimov");
        b1.series = Some("Cycle de Fondation".to_string());
        b1.language = Some("fr".to_string());
        b1.rating = Some(5);
        b1.progress_percent = 45.0;
        b1.add_tag(vellum_domain::Tag::new("SF"));
        b1.add_format(vellum_domain::BookFormat::new(
            "epub", "f.epub", "f.epub", 10,
        ));

        let mut b2 = Book::new("Dune", "Frank Herbert");
        b2.language = Some("en".to_string());
        b2.rating = Some(3);
        b2.add_format(vellum_domain::BookFormat::new("pdf", "d.pdf", "d.pdf", 10));

        let d1 = DeviceBookInfo {
            title: "Fondation".to_string(),
            author: "Isaac Asimov".to_string(),
            filename: "Fondation.kepub.epub".to_string(),
            relative_path: PathBuf::from("Books/Fondation.kepub.epub"),
            file_size: 100,
            format: "kepub".to_string(),
            progress_percent: Some(60.0),
            modified_at_epoch: Some(1000),
        };
        let d2 = DeviceBookInfo {
            title: "Dune".to_string(),
            author: "Frank Herbert".to_string(),
            filename: "Dune.pdf".to_string(),
            relative_path: PathBuf::from("Books/Dune.pdf"),
            file_size: 100,
            format: "pdf".to_string(),
            progress_percent: Some(0.0),
            modified_at_epoch: Some(2000),
        };

        let mut matched_books_by_path = std::collections::HashMap::new();
        matched_books_by_path.insert(d1.relative_path.clone(), b1.clone());
        matched_books_by_path.insert(d2.relative_path.clone(), b2.clone());

        let comp = DeviceComparison {
            device: ConnectedDevice {
                kind: DeviceKind::Kobo,
                name: "Kobo".to_string(),
                mount_point: PathBuf::from("/Volumes/KOBOeReader"),
                book_count: 2,
            },
            present_on_device: vec![d1.clone(), d2.clone()],
            outdated_on_device: Vec::new(),
            in_vellum_not_on_device: vec![b1.clone(), b2.clone()],
            on_device_not_in_vellum: Vec::new(),
            matched_books_by_path,
        };

        let f_fr_sf = TransferFilter {
            language: "fr".to_string(),
            tag: "SF".to_string(),
            min_rating: Some(4),
            status: "reading".to_string(),
            ..Default::default()
        };
        assert_eq!(comp.books_to_transfer(&f_fr_sf).len(), 1);
        assert_eq!(
            comp.filter_and_sort_device_entries(
                &comp.present_on_device,
                &f_fr_sf,
                DeviceSortOption::TitleAsc
            )
            .len(),
            1
        );

        let sorted_title = comp.filter_and_sort_device_entries(
            &comp.present_on_device,
            &TransferFilter::default(),
            DeviceSortOption::TitleAsc,
        );
        assert_eq!(sorted_title[0].title, "Dune");
        assert_eq!(sorted_title[1].title, "Fondation");

        let sorted_prog = comp.filter_and_sort_device_entries(
            &comp.present_on_device,
            &TransferFilter::default(),
            DeviceSortOption::ProgressDesc,
        );
        assert_eq!(sorted_prog[0].title, "Fondation");
    }
}
