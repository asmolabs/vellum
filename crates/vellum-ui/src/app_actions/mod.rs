//! Gestionnaires d'actions applicatives (import, métadonnées, conversion, synchro et envoi liseuse).

mod library_ops;
mod sync_ops;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::book_service::BookService;
use vellum_core::{DeviceService, Locale, MailService, SeriesSuggestion, SyncService};
use vellum_domain::{Book, DeviceKind, SmtpConfig};

use crate::app_modals::OverlayHandlers;
use crate::components::detail_drawer::SaveMetadataRequest;
use crate::components::{KanbanTargetStatus, PaletteAction};
use crate::state::{FilterStatus, ReaderSession, ViewMode};

#[derive(Clone)]
pub(crate) struct AppActionContext {
    pub book_service: Arc<BookService>,
    pub sync_service: Arc<SyncService>,
    pub device_service: Arc<DeviceService>,
    pub mail_service: Arc<MailService>,
    pub opds: vellum_core::OpdsAccess,
    pub books: Signal<Vec<Book>>,
    pub selected_book: Signal<Option<Book>>,
    pub active_reader: Signal<Option<ReaderSession>>,
    pub selected_ids: Signal<HashSet<String>>,
    pub connected_devices: Signal<Vec<vellum_core::ConnectedDevice>>,
    pub sync_config: Signal<vellum_domain::CloudSyncConfig>,
    pub is_syncing: Signal<bool>,
    pub sync_message: Signal<Option<String>>,
    pub sync_progress: Signal<Option<vellum_core::SyncProgress>>,
    pub is_translating: Signal<bool>,
    pub translating_book: Signal<Option<Book>>,
    pub smtp_config: Signal<SmtpConfig>,
    pub is_testing_smtp: Signal<bool>,
    pub smtp_test_message: Signal<Option<(bool, String)>>,
    pub is_sending_kindle: Signal<bool>,
    pub current_filter: Signal<FilterStatus>,
    pub selected_tag: Signal<Option<String>>,
    pub selected_series: Signal<Option<String>>,
    pub search_query: Signal<String>,
    pub view_mode: Signal<ViewMode>,
    pub settings_open: Signal<bool>,
    pub news_recipes_open: Signal<bool>,
    pub audit_open: Signal<bool>,
    pub stats_open: Signal<bool>,
    pub content_search_open: Signal<bool>,
    pub bulk_regex_open: Signal<bool>,
    pub bracket_series_open: Signal<bool>,
    pub bracket_titles_open: Signal<bool>,
    pub import_rules_open: Signal<bool>,
    pub pending_series_suggestion: Signal<Option<SeriesSuggestion>>,
    pub calibre_import_path: Signal<Option<PathBuf>>,
    pub ui_locale: Signal<Locale>,
    pub import_activity: Signal<Option<String>>,
    pub toast_msg: Signal<Option<(String, bool)>>,
    pub pending_duplicate_imports: Signal<Vec<crate::state::PendingDuplicateImport>>,
    pub pending_confirm: Signal<Option<crate::components::ConfirmRequest>>,
}

pub(crate) struct AppActions {
    pub on_import: EventHandler<()>,
    pub on_import_folder: EventHandler<()>,
    pub on_import_calibre: EventHandler<()>,
    pub on_attach_format: EventHandler<String>,
    pub on_read: EventHandler<Book>,
    pub on_delete: EventHandler<String>,
    pub on_toggle_select: EventHandler<String>,
    pub on_change_book_status: EventHandler<(String, KanbanTargetStatus)>,
    pub on_rate_book: EventHandler<(String, Option<i32>)>,
    pub on_convert: EventHandler<(String, String)>,
    pub on_save_metadata: EventHandler<SaveMetadataRequest>,
    pub on_enrich_metadata: EventHandler<String>,
    pub on_change_cover: EventHandler<(String, PathBuf)>,
    pub on_export_to_device: EventHandler<(String, DeviceKind)>,
    pub on_export_file: EventHandler<(String, Option<String>)>,
    pub on_sync_device: EventHandler<DeviceKind>,
    pub on_sync_cloud: EventHandler<()>,
    pub on_send_to_kindle: EventHandler<Book>,
    pub on_open_web_companion: EventHandler<()>,
    pub on_detect_languages: EventHandler<()>,
    pub overlay_handlers: OverlayHandlers,
}

/// Result of importing a batch of files: `(ok, errors, last_title, last_error, duplicates,
/// series_suggestion)`. The series suggestion is only offered for a single successful import.
pub(crate) type ImportOutcome = (
    usize,
    usize,
    String,
    String,
    Vec<crate::state::PendingDuplicateImport>,
    Option<SeriesSuggestion>,
);

/// Étape courante d'un import de livre(s) diffusée vers le sablier de progression.
#[derive(Debug, Clone)]
pub(crate) enum ImportProgressStep {
    ImportingFile {
        done: usize,
        total: usize,
        filename: String,
    },
    AnalyzingAi {
        title: String,
    },
}

pub(crate) fn format_import_step(locale: Locale, step: &ImportProgressStep) -> String {
    match step {
        ImportProgressStep::ImportingFile {
            done,
            total,
            filename,
        } => {
            if *total <= 1 {
                vellum_core::translate_fmt(locale, "import.busy_file_one", &[("name", filename)])
            } else {
                vellum_core::translate_fmt(
                    locale,
                    "import.busy_file_many",
                    &[
                        ("done", &done.to_string()),
                        ("total", &total.to_string()),
                        ("name", filename),
                    ],
                )
            }
        }
        ImportProgressStep::AnalyzingAi { title } => {
            vellum_core::translate_fmt(locale, "import.busy_ai_series", &[("title", title)])
        }
    }
}

/// Imports `paths`, setting aside files that look like duplicates of existing books so the user
/// can decide. `progress` receives live steps (file extraction + AI series detection).
pub(crate) fn import_paths_with_duplicate_check(
    bs: &BookService,
    paths: Vec<PathBuf>,
    progress: Option<&tokio::sync::mpsc::UnboundedSender<ImportProgressStep>>,
) -> ImportOutcome {
    let total = paths.len();
    let mut ok_count = 0usize;
    let mut err_count = 0usize;
    let mut last_title = String::new();
    let mut last_err = String::new();
    let mut last_book: Option<(PathBuf, Book)> = None;
    let mut duplicates = Vec::new();

    for (i, path) in paths.into_iter().enumerate() {
        if let Some(tx) = progress {
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("ebook")
                .to_string();
            let _ = tx.send(ImportProgressStep::ImportingFile {
                done: i + 1,
                total,
                filename,
            });
        }
        match bs.check_file_duplicate(&path) {
            Ok(Some((incoming_title, incoming_author, dup))) => {
                duplicates.push(crate::state::PendingDuplicateImport {
                    path,
                    incoming_title,
                    incoming_author,
                    existing_book: dup.existing_book,
                    matching_fields: dup.matching_fields,
                });
            }
            _ => match bs.import_book(&path) {
                Ok(book) => {
                    ok_count += 1;
                    last_title.clone_from(&book.title);
                    last_book = Some((path, book));
                }
                Err(e) => {
                    err_count += 1;
                    last_err = e.to_string();
                    tracing::error!("Import error for {:?}: {}", path, e);
                }
            },
        }
    }

    let mut suggestion = if ok_count == 1 && err_count == 0 && duplicates.is_empty() {
        let ai_cfg = bs.settings().load_ai_config();
        last_book.as_ref().and_then(|(_, b)| {
            if ai_cfg.auto_suggest_series_on_import
                && vellum_core::SettingsService::is_ai_backend_ready(&ai_cfg)
            {
                if let Some(tx) = progress {
                    let _ = tx.send(ImportProgressStep::AnalyzingAi {
                        title: b.title.clone(),
                    });
                }
            }
            bs.series()
                .suggest_series_on_import(b, &ai_cfg)
                .ok()
                .flatten()
        })
    } else {
        None
    };

    // Filet de sécurité post-IA : si un nom de fichier bruité n'a révélé son vrai titre/série
    // qu'après nettoyage IA et qu'il existe déjà dans Vellum, on annule l'insertion en double.
    if let (Some((src_path, imported_book)), Some(ref sugg)) = (&last_book, &suggestion) {
        let probe_title = sugg
            .suggested_clean_title
            .as_deref()
            .unwrap_or(&imported_book.title);
        if let Ok(Some(dup)) = bs.find_duplicate_match(
            probe_title,
            &imported_book.author,
            Some(&sugg.suggested_series),
            sugg.suggested_index,
            Some(&imported_book.id),
        ) {
            let _ = bs.delete_book(&imported_book.id, true);
            ok_count = ok_count.saturating_sub(1);
            duplicates.push(crate::state::PendingDuplicateImport {
                path: src_path.clone(),
                incoming_title: imported_book.title.clone(),
                incoming_author: imported_book.author.clone(),
                existing_book: dup.existing_book,
                matching_fields: dup.matching_fields,
            });
            suggestion = None;
        }
    }

    (
        ok_count, err_count, last_title, last_err, duplicates, suggestion,
    )
}
/// Shows a toast. Success messages fade after 4 s; errors stay until the user closes them,
/// so a failure is never missed.
pub(crate) fn show_toast(mut toast_msg: Signal<Option<(String, bool)>>, msg: String, ok: bool) {
    let expected = msg.clone();
    toast_msg.set(Some((msg, ok)));
    if !ok {
        return;
    }
    spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        if toast_msg
            .read()
            .as_ref()
            .is_some_and(|(cur, _)| cur == &expected)
        {
            toast_msg.set(None);
        }
    });
}

pub(crate) fn build_app_actions(mut ctx: AppActionContext) -> AppActions {
    let bs = ctx.book_service.clone();
    let mut books_sig = ctx.books;
    // Reloads the library off the UI thread; a generation counter drops results of refreshes
    // superseded by a newer one so an older, slower load never overwrites fresher data.
    let refresh_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let on_refresh = EventHandler::new(move |()| {
        let bs = bs.clone();
        let generation = refresh_generation.clone();
        let my_generation = generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || bs.all_books()).await;
            match loaded {
                Ok(Ok(all)) => {
                    if generation.load(std::sync::atomic::Ordering::SeqCst) == my_generation {
                        books_sig.set(all);
                    }
                }
                Ok(Err(e)) => tracing::warn!("Rechargement de la bibliothèque impossible : {e}"),
                Err(e) => tracing::warn!("Rechargement de la bibliothèque interrompu : {e}"),
            }
        });
    });

    let lib = library_ops::build_library_handlers(ctx.clone(), on_refresh);
    let sync = sync_ops::build_sync_handlers(ctx.clone(), on_refresh);
    let on_read = lib.on_read;
    let on_import = lib.on_import;
    let on_import_calibre = lib.on_import_calibre;
    let on_sync_now = sync.on_sync_now;
    let web_url = ctx.opds.local_web_url();
    let web_url_palette = web_url.clone();
    let bs_for_palette = ctx.book_service.clone();
    let on_palette_action = EventHandler::new(move |act: PaletteAction| match act {
        PaletteAction::SelectBook(b) => ctx.selected_book.set(Some(b)),
        PaletteAction::ReadBook(b) => on_read.call(b),
        PaletteAction::SetViewGrid => ctx.view_mode.set(ViewMode::Grid),
        PaletteAction::SetViewTable => ctx.view_mode.set(ViewMode::Table),
        PaletteAction::SetViewTableCarousel => ctx.view_mode.set(ViewMode::TableCarousel),
        PaletteAction::FilterAll => {
            ctx.current_filter.set(FilterStatus::All);
            ctx.selected_tag.set(None);
            ctx.selected_series.set(None);
        }
        PaletteAction::FilterAuthor(author) => {
            ctx.current_filter.set(FilterStatus::All);
            ctx.selected_tag.set(None);
            ctx.selected_series.set(None);
            ctx.search_query.set(format!("author:\"{author}\""));
            ctx.view_mode.set(ViewMode::Grid);
        }
        PaletteAction::FilterSeries(series) => {
            ctx.current_filter.set(FilterStatus::All);
            ctx.selected_tag.set(None);
            ctx.selected_series.set(Some(series));
            ctx.view_mode.set(ViewMode::Grid);
        }
        PaletteAction::FilterReading => {
            ctx.current_filter.set(FilterStatus::Reading);
            ctx.selected_tag.set(None);
            ctx.selected_series.set(None);
        }
        PaletteAction::FilterFinished => {
            ctx.current_filter.set(FilterStatus::Finished);
            ctx.selected_tag.set(None);
            ctx.selected_series.set(None);
        }
        PaletteAction::FilterToRead => {
            ctx.current_filter.set(FilterStatus::ToRead);
            ctx.selected_tag.set(None);
            ctx.selected_series.set(None);
        }
        PaletteAction::ImportBooks => on_import.call(()),
        PaletteAction::ImportCalibre => on_import_calibre.call(()),
        PaletteAction::OpenNewsRecipes => ctx.news_recipes_open.set(true),
        PaletteAction::OpenLibraryAudit => ctx.audit_open.set(true),
        PaletteAction::OpenReadingStats => ctx.stats_open.set(true),
        PaletteAction::OpenContentSearch => ctx.content_search_open.set(true),
        PaletteAction::OpenBulkRegex => ctx.bulk_regex_open.set(true),
        PaletteAction::OpenBracketSeries => ctx.bracket_series_open.set(true),
        PaletteAction::OpenBracketTitles => ctx.bracket_titles_open.set(true),
        PaletteAction::DetectLanguages => {
            let bs_task = bs_for_palette.clone();
            let mut books_sig = ctx.books;
            let toast = ctx.toast_msg;
            let loc = *ctx.ui_locale.read();
            spawn(async move {
                match tokio::task::spawn_blocking(move || {
                    let report = bs_task.detect_and_update_languages(true)?;
                    let refreshed = bs_task.get_books(None, None).unwrap_or_default();
                    Ok::<_, vellum_domain::VellumError>((report, refreshed))
                })
                .await
                {
                    Ok(Ok((report, refreshed))) => {
                        books_sig.set(refreshed);
                        show_toast(
                            toast,
                            vellum_core::translate_fmt(
                                loc,
                                "actions.languages_detected",
                                &[
                                    ("detected", &report.detected_count.to_string()),
                                    ("updated", &report.updated_count.to_string()),
                                ],
                            ),
                            true,
                        );
                    }
                    Ok(Err(e)) => {
                        show_toast(toast, vellum_core::localized_error(loc, &e), false);
                    }
                    Err(e) => {
                        show_toast(
                            toast,
                            vellum_core::translate_fmt(
                                loc,
                                "common.async_error",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        );
                    }
                }
            });
        }
        PaletteAction::OpenDeviceManager => ctx.view_mode.set(ViewMode::DeviceManager),
        PaletteAction::OpenImportRules => ctx.import_rules_open.set(true),
        PaletteAction::OpenWebCompanion => {
            crate::platform::open_url(&web_url_palette);
        }
        PaletteAction::SyncCloud => on_sync_now.call(()),
        PaletteAction::OpenSettings => ctx.settings_open.set(true),
    });

    let on_open_web_companion = EventHandler::new(move |_| {
        crate::platform::open_url(&web_url);
    });

    let on_detect_languages = EventHandler::new(move |_| {
        on_palette_action.call(PaletteAction::DetectLanguages);
    });

    let overlay_handlers = OverlayHandlers {
        on_refresh,
        on_read,
        on_progress: lib.on_progress,
        on_start_translate: lib.on_start_translate,
        on_palette_action,
        on_bulk_edit_save: lib.on_bulk_edit_save,
        on_bulk_delete: lib.on_bulk_delete,
        on_bulk_export: lib.on_bulk_export,
        on_bulk_merge: lib.on_bulk_merge,
        on_sync_now,
        on_sync_full_catalog: sync.on_sync_full_catalog,
        on_pick_sync_folder: sync.on_pick_sync_folder,
        on_auto_detect_folder: sync.on_auto_detect_folder,
        on_toggle_auto_download: sync.on_toggle_auto_download,
        on_toggle_sync_enabled: sync.on_toggle_sync_enabled,
        on_set_sync_mode: sync.on_set_sync_mode,
        on_save_gdrive_creds: sync.on_save_gdrive_creds,
        on_connect_gdrive: sync.on_connect_gdrive,
        on_disconnect_gdrive: sync.on_disconnect_gdrive,
        on_save_smtp: sync.on_save_smtp,
        on_test_smtp: sync.on_test_smtp,
    };

    AppActions {
        on_import,
        on_import_folder: lib.on_import_folder,
        on_import_calibre,
        on_attach_format: lib.on_attach_format,
        on_read,
        on_delete: lib.on_delete,
        on_toggle_select: lib.on_toggle_select,
        on_change_book_status: lib.on_change_book_status,
        on_rate_book: lib.on_rate_book,
        on_convert: lib.on_convert,
        on_save_metadata: lib.on_save_metadata,
        on_enrich_metadata: lib.on_enrich_metadata,
        on_change_cover: lib.on_change_cover,
        on_export_to_device: sync.on_export_to_device,
        on_export_file: lib.on_export_file,
        on_sync_device: sync.on_sync_device,
        on_sync_cloud: on_sync_now,
        on_send_to_kindle: sync.on_send_to_kindle,
        on_open_web_companion,
        on_detect_languages,
        overlay_handlers,
    }
}
