//! Gestionnaires d'actions liées au catalogue, aux métadonnées, à la lecture et aux exports fichiers.

use std::collections::HashSet;
use std::path::PathBuf;

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt};
use vellum_domain::Book;

use crate::components::bulk_edit_modal::BulkEditRequest;
use crate::components::detail_drawer::SaveMetadataRequest;
use crate::components::{ConfirmRequest, KanbanTargetStatus, TranslationRequest};
use crate::cover_cache;
use crate::state::ReaderSession;

use super::{show_toast, AppActionContext};

pub(super) struct LibraryHandlers {
    pub on_import: EventHandler<()>,
    pub on_import_folder: EventHandler<()>,
    pub on_import_calibre: EventHandler<()>,
    pub on_attach_format: EventHandler<String>,
    pub on_read: EventHandler<Book>,
    pub on_progress: EventHandler<(usize, usize, f64)>,
    pub on_delete: EventHandler<String>,
    pub on_toggle_select: EventHandler<String>,
    pub on_bulk_edit_save: EventHandler<BulkEditRequest>,
    pub on_bulk_delete: EventHandler<()>,
    pub on_bulk_export: EventHandler<()>,
    pub on_bulk_merge: EventHandler<()>,
    pub on_rate_book: EventHandler<(String, Option<i32>)>,
    pub on_change_book_status: EventHandler<(String, KanbanTargetStatus)>,
    pub on_convert: EventHandler<(String, String)>,
    pub on_save_metadata: EventHandler<SaveMetadataRequest>,
    pub on_enrich_metadata: EventHandler<String>,
    pub on_change_cover: EventHandler<(String, PathBuf)>,
    pub on_start_translate: EventHandler<TranslationRequest>,
    pub on_export_file: EventHandler<(String, Option<String>)>,
}

pub(super) fn build_library_handlers(
    mut ctx: AppActionContext,
    on_refresh: EventHandler<()>,
) -> LibraryHandlers {
    let on_import = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |()| {
            let locale = *ctx.ui_locale.read();
            let files = crate::platform::pick_files(
                translate(locale, "actions.import_title"),
                &[(
                    translate(locale, "actions.import_filter"),
                    &[
                        "epub", "pdf", "cbz", "cbr", "mobi", "azw3", "txt", "mp3", "m4b",
                    ],
                )],
            );

            if let Some(paths) = files {
                if paths.is_empty() {
                    return;
                }
                let bs_cloned = bs.clone();
                let mut pending_dups = ctx.pending_duplicate_imports;
                let mut activity = ctx.import_activity;
                let first_name = paths
                    .first()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("ebook")
                    .to_string();
                let total = paths.len();
                activity.set(Some(super::format_import_step(
                    locale,
                    &super::ImportProgressStep::ImportingFile {
                        done: 1,
                        total,
                        filename: first_name,
                    },
                )));

                spawn(async move {
                    let (progress_tx, mut progress_rx) =
                        tokio::sync::mpsc::unbounded_channel::<super::ImportProgressStep>();
                    let mut activity_rx = activity;
                    spawn(async move {
                        while let Some(step) = progress_rx.recv().await {
                            activity_rx.set(Some(super::format_import_step(locale, &step)));
                        }
                    });

                    let res = tokio::task::spawn_blocking(move || {
                        super::import_paths_with_duplicate_check(
                            &bs_cloned,
                            paths,
                            Some(&progress_tx),
                        )
                    })
                    .await;
                    activity.set(None);

                    match res {
                        Ok((ok_count, err_count, last_title, last_err, dups, suggestion)) => {
                            if ok_count > 0 {
                                on_refresh.call(());
                            }
                            if let Some(s) = suggestion {
                                let mut pending = ctx.pending_series_suggestion;
                                pending.set(Some(s));
                            }
                            if !dups.is_empty() {
                                let mut cur = pending_dups.read().clone();
                                cur.extend(dups);
                                pending_dups.set(cur);
                            }
                            if err_count == 0 && ok_count == 1 {
                                show_toast(
                                    ctx.toast_msg,
                                    translate_fmt(
                                        locale,
                                        "actions.import_one_ok",
                                        &[("title", &last_title)],
                                    ),
                                    true,
                                );
                            } else if err_count == 0 && ok_count > 1 {
                                show_toast(
                                    ctx.toast_msg,
                                    translate_fmt(
                                        locale,
                                        "toolbar.drop_ok",
                                        &[("count", &ok_count.to_string())],
                                    ),
                                    true,
                                );
                            } else if ok_count == 0 && err_count > 0 {
                                show_toast(
                                    ctx.toast_msg,
                                    translate_fmt(locale, "common.error", &[("error", &last_err)]),
                                    false,
                                );
                            } else if err_count > 0 {
                                show_toast(
                                    ctx.toast_msg,
                                    translate_fmt(
                                        locale,
                                        "toolbar.drop_partial",
                                        &[
                                            ("ok", &ok_count.to_string()),
                                            ("err", &err_count.to_string()),
                                        ],
                                    ),
                                    false,
                                );
                            }
                        }
                        Err(e) => {
                            tracing::error!("Import task interrupted: {e}");
                            show_toast(
                                ctx.toast_msg,
                                translate_fmt(
                                    locale,
                                    "common.task_interrupted",
                                    &[("error", &e.to_string())],
                                ),
                                false,
                            );
                        }
                    }
                });
            }
        }
    });

    let on_import_calibre = EventHandler::new({
        let locale_sig = ctx.ui_locale;
        let calibre_path_sig = ctx.calibre_import_path;
        move |()| {
            let locale = *locale_sig.read();
            let mut calibre_sig = calibre_path_sig;
            spawn(async move {
                let target_path = crate::platform::pick_calibre_path_async(
                    translate(locale, "actions.import_calibre_folder"),
                    translate(locale, "actions.import_calibre_filter"),
                )
                .await;

                if let Some(path) = target_path {
                    calibre_sig.set(Some(path));
                }
            });
        }
    });

    let on_read = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |book: Book| {
            if let Some(first_fmt) = book.formats.first().cloned() {
                let abs_path = bs.library_path().join(&first_fmt.filepath);
                if abs_path.exists() {
                    let session = ReaderSession::new(book, abs_path);
                    ctx.active_reader.set(Some(session));
                    ctx.selected_book.set(None);
                } else if bs.remote_client().is_some() {
                    let bs_dl = bs.clone();
                    let book_id = book.id.clone();
                    let mut active_reader = ctx.active_reader;
                    let mut selected_book = ctx.selected_book;
                    let toast = ctx.toast_msg;
                    spawn(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            bs_dl.ensure_format_file(&book_id, &first_fmt)
                        })
                        .await;
                        if let Ok(path) = res {
                            if path.exists() {
                                let session = ReaderSession::new(book, path);
                                active_reader.set(Some(session));
                                selected_book.set(None);
                                return;
                            }
                        }
                        super::show_toast(
                            toast,
                            "Impossible de télécharger le livre depuis le serveur.".to_string(),
                            false,
                        );
                    });
                }
            }
        }
    });

    let on_progress = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |(page, total, pct): (usize, usize, f64)| {
            if let Some(ref sess) = *ctx.active_reader.read() {
                let book_id = &sess.book.id;
                let finished = page + 1 >= total && total > 0;
                let _ =
                    bs.update_reading_progress(book_id, page as i32, total as i32, pct, finished);
            }
        }
    });

    // Destructive: ask for confirmation (and whether to delete the files) before deleting
    let delete_confirmed = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |(id, delete_files): (String, bool)| {
            let locale = *ctx.ui_locale.read();
            match bs.delete_book(&id, delete_files) {
                Ok(()) => {
                    cover_cache::invalidate_book_cover(&id);
                    ctx.selected_book.set(None);
                    on_refresh.call(());
                    show_toast(
                        ctx.toast_msg,
                        translate(locale, "actions.deleted_one").to_string(),
                        true,
                    );
                }
                Err(e) => show_toast(
                    ctx.toast_msg,
                    vellum_core::localized_error(locale, &e),
                    false,
                ),
            }
        }
    });
    let on_delete = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |id: String| {
            let locale = *ctx.ui_locale.read();
            let title = bs
                .get_book_by_id(&id)
                .ok()
                .flatten()
                .map(|b| b.title)
                .unwrap_or_default();
            ctx.pending_confirm.set(Some(ConfirmRequest {
                title: translate(locale, "confirm.delete_book_title").to_string(),
                message: translate_fmt(locale, "confirm.delete_book_message", &[("title", &title)]),
                confirm_label: translate(locale, "confirm.delete_action").to_string(),
                offer_delete_files: true,
                on_confirm: EventHandler::new(move |delete_files: bool| {
                    delete_confirmed.call((id.clone(), delete_files))
                }),
            }));
        }
    });

    let on_toggle_select = EventHandler::new({
        move |id: String| {
            let mut set = ctx.selected_ids.read().clone();
            if set.contains(&id) {
                set.remove(&id);
            } else {
                set.insert(id);
            }
            ctx.selected_ids.set(set);
        }
    });

    let on_bulk_edit_save = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |req: BulkEditRequest| {
            let locale = *ctx.ui_locale.read();
            let set = ctx.selected_ids.read().clone();
            let ordered_ids: Vec<String> = {
                let all = ctx.books.read();
                all.iter()
                    .filter(|b| set.contains(&b.id))
                    .map(|b| b.id.clone())
                    .collect()
            };

            if !ordered_ids.is_empty() {
                let count = ordered_ids.len().to_string();
                let _ = bs.bulk_update_books(
                    &ordered_ids,
                    req.author.as_deref(),
                    req.series.as_deref(),
                    req.auto_index,
                    &req.add_tags,
                    &req.remove_tags,
                );
                on_refresh.call(());
                ctx.selected_ids.set(HashSet::new());
                show_toast(
                    ctx.toast_msg,
                    translate_fmt(locale, "actions.bulk_updated", &[("count", &count)]),
                    true,
                );
            }
        }
    });

    let bulk_delete_confirmed = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |delete_files: bool| {
            let locale = *ctx.ui_locale.read();
            let set = ctx.selected_ids.read().clone();
            let ids: Vec<String> = set.into_iter().collect();
            if !ids.is_empty() {
                let report = match bs.bulk_delete_books(&ids, delete_files) {
                    Ok(r) => r,
                    Err(e) => {
                        show_toast(
                            ctx.toast_msg,
                            vellum_core::localized_error(locale, &e),
                            false,
                        );
                        return;
                    }
                };
                for id in &ids {
                    cover_cache::invalidate_book_cover(id);
                }
                ctx.selected_ids.set(HashSet::new());
                ctx.selected_book.set(None);
                on_refresh.call(());
                let count = report.deleted.to_string();
                if report.failed.is_empty() {
                    show_toast(
                        ctx.toast_msg,
                        translate_fmt(locale, "actions.bulk_deleted", &[("count", &count)]),
                        true,
                    );
                } else {
                    let failed = report.failed.len().to_string();
                    show_toast(
                        ctx.toast_msg,
                        translate_fmt(
                            locale,
                            "actions.bulk_deleted_partial",
                            &[("count", &count), ("failed", &failed)],
                        ),
                        false,
                    );
                }
            }
        }
    });
    let on_bulk_delete = EventHandler::new(move |()| {
        let locale = *ctx.ui_locale.read();
        let count = ctx.selected_ids.read().len();
        if count == 0 {
            return;
        }
        let count_str = count.to_string();
        ctx.pending_confirm.set(Some(ConfirmRequest {
            title: translate_fmt(
                locale,
                "confirm.bulk_delete_title",
                &[("count", &count_str)],
            ),
            message: translate(locale, "confirm.bulk_delete_message").to_string(),
            confirm_label: translate(locale, "confirm.delete_action").to_string(),
            offer_delete_files: true,
            on_confirm: bulk_delete_confirmed,
        }));
    });

    let on_change_book_status = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |(book_id, target_status): (String, KanbanTargetStatus)| {
            let locale = *ctx.ui_locale.read();
            let status = match target_status {
                KanbanTargetStatus::ToRead => vellum_core::ReadingStatus::ToRead,
                KanbanTargetStatus::Reading => vellum_core::ReadingStatus::Reading,
                KanbanTargetStatus::Finished => vellum_core::ReadingStatus::Finished,
                KanbanTargetStatus::Favorite => vellum_core::ReadingStatus::Favorite {
                    tag_name: translate(locale, "actions.favorite_tag").to_string(),
                },
            };
            match bs.set_reading_status(&book_id, status) {
                Ok(_) => on_refresh.call(()),
                Err(e) => show_toast(
                    ctx.toast_msg,
                    vellum_core::localized_error(locale, &e),
                    false,
                ),
            }
        }
    });

    let on_convert = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |(b_id, target_fmt): (String, String)| {
            let locale = *ctx.ui_locale.read();
            let bs_cloned = bs.clone();
            spawn(async move {
                let fmt_cloned = target_fmt.clone();
                let res = tokio::task::spawn_blocking(move || {
                    bs_cloned.convert_book_to_format(&b_id, &fmt_cloned)
                })
                .await;

                match res {
                    Ok(Ok(updated)) => {
                        show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "actions.convert_ok",
                                &[("format", &target_fmt), ("title", &updated.title)],
                            ),
                            true,
                        );
                        ctx.selected_book.set(Some(updated));
                        on_refresh.call(());
                    }
                    Ok(Err(e)) => {
                        tracing::error!("Conversion error to {target_fmt}: {e}");
                        show_toast(
                            ctx.toast_msg,
                            vellum_core::localized_error(locale, &e),
                            false,
                        );
                    }
                    Err(e) => {
                        tracing::error!("Conversion task interrupted: {e}");
                        show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "common.task_interrupted",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        );
                    }
                }
            });
        }
    });

    let on_save_metadata = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |req: SaveMetadataRequest| {
            let locale = *ctx.ui_locale.read();
            match bs.update_book_metadata_full(vellum_core::UpdateMetadataRequest {
                book_id: &req.book_id,
                title: &req.title,
                author: &req.author,
                publisher: req.publisher.as_deref(),
                description: req.description.as_deref(),
                isbn: req.isbn.as_deref(),
                publish_date: req.publish_date.as_deref(),
                series: req.series.as_deref(),
                series_index: req.series_index,
                tag_names: req.tags,
            }) {
                Ok(updated) => {
                    cover_cache::invalidate_book_cover(&updated.id);
                    show_toast(
                        ctx.toast_msg,
                        translate_fmt(
                            locale,
                            "actions.metadata_saved",
                            &[("title", &updated.title)],
                        ),
                        true,
                    );
                    ctx.selected_book.set(Some(updated));
                    on_refresh.call(());
                }
                Err(e) => {
                    tracing::error!("Metadata update error: {e}");
                    show_toast(
                        ctx.toast_msg,
                        vellum_core::localized_error(locale, &e),
                        false,
                    );
                }
            }
        }
    });

    let on_enrich_metadata = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |b_id: String| {
            let locale = *ctx.ui_locale.read();
            let bs_cloned = bs.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || bs_cloned.enrich_book(&b_id)).await;

                match res {
                    Ok(Ok(updated)) => {
                        cover_cache::invalidate_book_cover(&updated.id);
                        show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "actions.enriched_ok",
                                &[("title", &updated.title)],
                            ),
                            true,
                        );
                        ctx.selected_book.set(Some(updated));
                        on_refresh.call(());
                    }
                    Ok(Err(e)) => {
                        tracing::error!("Metadata enrich error: {e}");
                        show_toast(
                            ctx.toast_msg,
                            vellum_core::localized_error(locale, &e),
                            false,
                        );
                    }
                    Err(e) => {
                        tracing::error!("Enrich task interrupted: {e}");
                        show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "common.task_interrupted",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        );
                    }
                }
            });
        }
    });

    let on_change_cover = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |(b_id, path): (String, PathBuf)| {
            let locale = *ctx.ui_locale.read();
            match bs.update_book_cover(&b_id, &path) {
                Ok(updated) => {
                    cover_cache::invalidate_book_cover(&updated.id);
                    show_toast(
                        ctx.toast_msg,
                        translate_fmt(
                            locale,
                            "actions.cover_updated",
                            &[("title", &updated.title)],
                        ),
                        true,
                    );
                    ctx.selected_book.set(Some(updated));
                    on_refresh.call(());
                }
                Err(e) => {
                    tracing::error!("Cover update error: {e}");
                    show_toast(
                        ctx.toast_msg,
                        vellum_core::localized_error(locale, &e),
                        false,
                    );
                }
            }
        }
    });

    let on_start_translate = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |req: TranslationRequest| {
            let locale = *ctx.ui_locale.read();
            ctx.is_translating.set(true);
            let bs_cloned = bs.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    bs_cloned.translate_book(vellum_core::TranslateBookRequest {
                        book_id: &req.book_id,
                        target_lang: &req.target_lang,
                        provider: &req.provider,
                        model: &req.model,
                        base_url: req.base_url.as_deref(),
                        api_key: req.api_key.as_deref(),
                        bilingual_mode: req.bilingual_mode,
                    })
                })
                .await;

                ctx.is_translating.set(false);
                match res {
                    Ok(Ok(translated_book)) => {
                        show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "actions.translated_ok",
                                &[("title", &translated_book.title)],
                            ),
                            true,
                        );
                        ctx.translating_book.set(None);
                        ctx.selected_book.set(Some(translated_book));
                        on_refresh.call(());
                    }
                    Ok(Err(e)) => {
                        tracing::error!("Translation error: {e}");
                        show_toast(
                            ctx.toast_msg,
                            vellum_core::localized_error(locale, &e),
                            false,
                        );
                    }
                    Err(e) => {
                        tracing::error!("Background translation task error: {e}");
                        show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "common.async_error",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        );
                    }
                }
            });
        }
    });

    let on_export_file = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |(b_id, pref_fmt): (String, Option<String>)| {
            let locale = *ctx.ui_locale.read();
            let folder =
                crate::platform::pick_folder(translate(locale, "actions.export_folder_title"));

            if let Some(dest_dir) = folder {
                let bs_cloned = bs.clone();
                spawn(async move {
                    let res = tokio::task::spawn_blocking(move || {
                        let _ = bs_cloned.polish_book(&b_id, vellum_core::PolishOptions::default());
                        bs_cloned.export_book_to_directory(
                            &b_id,
                            &dest_dir,
                            pref_fmt.as_deref(),
                            None,
                        )
                    })
                    .await;

                    match res {
                        Ok(Ok(out_path)) => {
                            let name = out_path.file_name().map_or_else(
                                || out_path.display().to_string(),
                                |n| n.to_string_lossy().to_string(),
                            );
                            show_toast(
                                ctx.toast_msg,
                                translate_fmt(locale, "actions.file_exported", &[("name", &name)]),
                                true,
                            );
                        }
                        Ok(Err(e)) => {
                            tracing::error!("File export error: {e}");
                            show_toast(
                                ctx.toast_msg,
                                vellum_core::localized_error(locale, &e),
                                false,
                            );
                        }
                        Err(e) => {
                            tracing::error!("Export task interrupted: {e}");
                            show_toast(
                                ctx.toast_msg,
                                translate_fmt(
                                    locale,
                                    "common.task_interrupted",
                                    &[("error", &e.to_string())],
                                ),
                                false,
                            );
                        }
                    }
                });
            }
        }
    });

    LibraryHandlers {
        on_import,
        on_import_calibre,
        on_read,
        on_progress,
        on_delete,
        on_toggle_select,
        on_bulk_edit_save,
        on_bulk_delete,
        on_change_book_status,
        on_convert,
        on_save_metadata,
        on_enrich_metadata,
        on_change_cover,
        on_start_translate,
        on_export_file,
        on_import_folder: EventHandler::new({
            let bs = ctx.book_service.clone();
            move |()| {
                let locale = *ctx.ui_locale.read();
                if let Some(folder) =
                    crate::platform::pick_folder(translate(locale, "actions.import_folder_title"))
                {
                    let bs_c = bs.clone();
                    let mut activity = ctx.import_activity;
                    let folder_name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("dossier")
                        .to_string();
                    activity.set(Some(translate_fmt(
                        locale,
                        "import.busy_folder",
                        &[("name", &folder_name)],
                    )));
                    spawn(async move {
                        let res =
                            tokio::task::spawn_blocking(move || bs_c.import_folder(&folder)).await;
                        activity.set(None);
                        match res {
                            Ok(Ok(imported)) => {
                                on_refresh.call(());
                                show_toast(
                                    ctx.toast_msg,
                                    translate_fmt(
                                        locale,
                                        "actions.import_folder_ok",
                                        &[("count", &imported.len().to_string())],
                                    ),
                                    true,
                                );
                            }
                            Ok(Err(e)) => show_toast(
                                ctx.toast_msg,
                                vellum_core::localized_error(locale, &e),
                                false,
                            ),
                            Err(e) => show_toast(
                                ctx.toast_msg,
                                translate_fmt(
                                    locale,
                                    "common.task_interrupted",
                                    &[("error", &e.to_string())],
                                ),
                                false,
                            ),
                        }
                    });
                }
            }
        }),
        on_attach_format: EventHandler::new({
            let bs = ctx.book_service.clone();
            let mut sel_book = ctx.selected_book;
            move |b_id: String| {
                let locale = *ctx.ui_locale.read();
                let picked = crate::platform::pick_file(
                    translate(locale, "actions.attach_format_title"),
                    &[(
                        translate(locale, "actions.attach_format_filter"),
                        &[
                            "epub", "pdf", "cbz", "cbr", "cb7", "mobi", "azw3", "m4b", "mp3",
                            "m4a", "flac", "opus", "ogg",
                        ],
                    )],
                );
                if let Some(path) = picked {
                    let bs_c = bs.clone();
                    spawn(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            bs_c.attach_format_to_book(&b_id, &path)
                        })
                        .await;
                        match res {
                            Ok(Ok(updated)) => {
                                sel_book.set(Some(updated));
                                on_refresh.call(());
                                show_toast(
                                    ctx.toast_msg,
                                    translate(locale, "actions.attach_format_ok").to_string(),
                                    true,
                                );
                            }
                            Ok(Err(e)) => show_toast(
                                ctx.toast_msg,
                                vellum_core::localized_error(locale, &e),
                                false,
                            ),
                            Err(e) => show_toast(
                                ctx.toast_msg,
                                translate_fmt(
                                    locale,
                                    "common.task_interrupted",
                                    &[("error", &e.to_string())],
                                ),
                                false,
                            ),
                        }
                    });
                }
            }
        }),
        on_bulk_export: EventHandler::new({
            let bs = ctx.book_service.clone();
            let sel_ids = ctx.selected_ids;
            move |()| {
                let locale = *ctx.ui_locale.read();
                let ids: Vec<String> = sel_ids.read().iter().cloned().collect();
                if ids.is_empty() {
                    return;
                }
                if let Some(dest_dir) =
                    crate::platform::pick_folder(translate(locale, "actions.export_folder_title"))
                {
                    let bs_c = bs.clone();
                    spawn(async move {
                        let count = ids.len();
                        let res = tokio::task::spawn_blocking(move || {
                            let mut ok = 0usize;
                            for id in ids {
                                let _ =
                                    bs_c.polish_book(&id, vellum_core::PolishOptions::default());
                                if bs_c
                                    .export_book_to_directory(&id, &dest_dir, None, None)
                                    .is_ok()
                                {
                                    ok += 1;
                                }
                            }
                            ok
                        })
                        .await;
                        match res {
                            Ok(ok) => show_toast(
                                ctx.toast_msg,
                                translate_fmt(
                                    locale,
                                    "actions.bulk_export_ok",
                                    &[("ok", &ok.to_string()), ("count", &count.to_string())],
                                ),
                                ok > 0,
                            ),
                            Err(e) => show_toast(
                                ctx.toast_msg,
                                translate_fmt(
                                    locale,
                                    "common.task_interrupted",
                                    &[("error", &e.to_string())],
                                ),
                                false,
                            ),
                        }
                    });
                }
            }
        }),
        on_bulk_merge: EventHandler::new({
            let bs = ctx.book_service.clone();
            let mut sel_ids = ctx.selected_ids;
            move |()| {
                let locale = *ctx.ui_locale.read();
                let mut ids: Vec<String> = sel_ids.read().iter().cloned().collect();
                if ids.len() < 2 {
                    return;
                }
                ids.sort();
                let target_id = ids.remove(0);
                let bs_c = bs.clone();
                spawn(async move {
                    let res = tokio::task::spawn_blocking(move || {
                        for src_id in ids {
                            bs_c.merge_books(&target_id, &src_id)?;
                        }
                        Ok::<_, vellum_domain::VellumError>(())
                    })
                    .await;
                    match res {
                        Ok(Ok(())) => {
                            sel_ids.set(HashSet::new());
                            on_refresh.call(());
                            show_toast(
                                ctx.toast_msg,
                                translate(locale, "actions.bulk_merge_ok").to_string(),
                                true,
                            );
                        }
                        Ok(Err(e)) => show_toast(
                            ctx.toast_msg,
                            vellum_core::localized_error(locale, &e),
                            false,
                        ),
                        Err(e) => show_toast(
                            ctx.toast_msg,
                            translate_fmt(
                                locale,
                                "common.task_interrupted",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        ),
                    }
                });
            }
        }),
        on_rate_book: EventHandler::new({
            let bs = ctx.book_service.clone();
            let mut sel_book = ctx.selected_book;
            move |(b_id, rating): (String, Option<i32>)| match bs.set_rating(&b_id, rating) {
                Ok(saved) => {
                    sel_book.set(Some(saved));
                    on_refresh.call(());
                }
                Err(e) => show_toast(
                    ctx.toast_msg,
                    translate_fmt(
                        *ctx.ui_locale.read(),
                        "common.error",
                        &[("error", &e.to_string())],
                    ),
                    false,
                ),
            }
        }),
    }
}
