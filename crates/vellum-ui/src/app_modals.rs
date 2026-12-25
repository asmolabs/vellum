//! Modales applicatives, barre d'actions de sélection flottante et bannières toast de Vellum.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::book_service::BookService;
use vellum_core::{
    translate, translate_fmt, CatalogExporter, CatalogFormat, CustomColumnService, Locale,
    NewsService, SeriesSuggestion, SyncService,
};
use vellum_domain::{
    Book, CloudSyncConfig, CustomColumnDefinition, CustomColumnType, PluginDescriptor,
    ReadingStats, SmtpConfig,
};

use crate::components::bulk_edit_modal::BulkEditRequest;
use crate::components::{
    BracketSeriesModal, BracketTitleModal, BulkConvertModal, BulkEditModal, BulkRegexModal,
    CalibreImportModal, CommandPalette, ContentSearchModal, EpubEditorModal, ImportRulesModal,
    LibraryAuditModal, NewsRecipesModal, PaletteAction, ReaderModal, ReadingStatsModal,
    SeriesSuggestionModal, SettingsModal, TranslateModal, TranslationRequest,
};
use crate::state::ReaderSession;

/// Services et métadonnées dérivées nécessaires au rendu des modales.
pub(crate) struct OverlayServices {
    pub book_service: Arc<BookService>,
    pub news_service: Arc<NewsService>,
    pub custom_column_service: Arc<CustomColumnService>,
    pub sync_service: Arc<SyncService>,
    pub opds: vellum_core::OpdsAccess,
    pub opds_running: bool,
    pub litestream_status_str: String,
    pub plugin_descriptors: Vec<PluginDescriptor>,
    pub reading_stats: Option<ReadingStats>,
    pub series_names: Vec<String>,
    pub device_service: Arc<vellum_core::DeviceService>,
    pub connected_devices: Signal<Vec<vellum_core::ConnectedDevice>>,
}

/// Signaux réactifs de visibilité et d'état des modales.
#[derive(Clone, Copy)]
pub(crate) struct OverlayState {
    pub books: Signal<Vec<Book>>,
    pub custom_columns: Signal<Vec<CustomColumnDefinition>>,
    pub watch_folder_path: Signal<String>,
    pub ui_locale: Signal<Locale>,
    pub ui_font_size: Signal<String>,
    pub sync_config: Signal<CloudSyncConfig>,
    pub opds_enabled: Signal<bool>,
    pub is_syncing: Signal<bool>,
    pub sync_message: Signal<Option<String>>,
    pub sync_progress: Signal<Option<vellum_core::SyncProgress>>,
    pub smtp_config: Signal<SmtpConfig>,
    pub is_testing_smtp: Signal<bool>,
    pub smtp_test_message: Signal<Option<(bool, String)>>,
    pub selected_book: Signal<Option<Book>>,
    pub active_reader: Signal<Option<ReaderSession>>,
    pub settings_open: Signal<bool>,
    pub palette_open: Signal<bool>,
    pub bulk_edit_open: Signal<bool>,
    pub bulk_convert_open: Signal<bool>,
    pub selected_ids: Signal<HashSet<String>>,
    pub translating_book: Signal<Option<Book>>,
    pub is_translating: Signal<bool>,
    pub epub_editing_book: Signal<Option<Book>>,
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
    pub toast_msg: Signal<Option<(String, bool)>>,
    pub import_activity: Signal<Option<String>>,
    pub transfer_progress: Signal<Option<vellum_core::DeviceTransferProgress>>,
    pub pending_duplicate_imports: Signal<Vec<crate::state::PendingDuplicateImport>>,
    pub on_device_book_ids: Signal<HashSet<String>>,
}

/// Callbacks encapsulés pour les actions déclenchées depuis les modales.
#[derive(Clone, Copy)]
pub(crate) struct OverlayHandlers {
    pub on_refresh: EventHandler<()>,
    pub on_read: EventHandler<Book>,
    pub on_progress: EventHandler<(usize, usize, f64)>,
    pub on_start_translate: EventHandler<TranslationRequest>,
    pub on_palette_action: EventHandler<PaletteAction>,
    pub on_bulk_edit_save: EventHandler<BulkEditRequest>,
    pub on_bulk_delete: EventHandler<()>,
    pub on_bulk_export: EventHandler<()>,
    pub on_bulk_merge: EventHandler<()>,
    pub on_sync_now: EventHandler<()>,
    pub on_sync_full_catalog: EventHandler<()>,
    pub on_pick_sync_folder: EventHandler<()>,
    pub on_auto_detect_folder: EventHandler<()>,
    pub on_toggle_auto_download: EventHandler<bool>,
    pub on_toggle_sync_enabled: EventHandler<bool>,
    pub on_set_sync_mode: EventHandler<vellum_domain::CloudSyncMode>,
    pub on_save_gdrive_creds: EventHandler<(String, String, String)>,
    pub on_connect_gdrive: EventHandler<()>,
    pub on_disconnect_gdrive: EventHandler<()>,
    pub on_save_smtp: EventHandler<SmtpConfig>,
    pub on_test_smtp: EventHandler<SmtpConfig>,
}

/// Rend l'ensemble des modales, du lecteur plein écran, de la barre de sélection et des toasts.
pub(crate) fn render_app_overlays(
    svc: OverlayServices,
    mut st: OverlayState,
    hd: OverlayHandlers,
) -> Element {
    let book_service = svc.book_service;
    let news_service = svc.news_service;
    let custom_column_service = svc.custom_column_service;
    let sync_service = svc.sync_service;
    let mut series_popover_open = use_signal(|| false);
    let mut series_quick_input = use_signal(String::new);
    let mut series_quick_auto_idx = use_signal(|| true);

    rsx! {
        // EPUB Inspector & TOC Editor Modal
        if let Some(book) = st.epub_editing_book.read().as_ref() {
            EpubEditorModal {
                locale: *st.ui_locale.read(),
                book: book.clone(),
                book_service: book_service.clone(),
                on_close: move |_| st.epub_editing_book.set(None),
                on_updated: move |_| hd.on_refresh.call(()),
            }
        }

        // Translate Modal
        if let Some(book) = st.translating_book.read().as_ref() {
            TranslateModal {
                locale: *st.ui_locale.read(),
                book: book.clone(),
                book_service: Some(book_service.clone()),
                is_translating: *st.is_translating.read(),
                on_close: move |_| st.translating_book.set(None),
                on_start_translate: hd.on_start_translate,
            }
        }

        // News Recipes Modal (RSS to EPUB)
        if *st.news_recipes_open.read() {
            NewsRecipesModal {
                locale: *st.ui_locale.read(),
                news_service: news_service.clone(),
                on_close: move |_| st.news_recipes_open.set(false),
                on_imported: move |_| hd.on_refresh.call(()),
            }
        }

        // Library Health & Audit Modal
        if *st.audit_open.read() {
            LibraryAuditModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                on_close: move |_| st.audit_open.set(false),
                on_updated: move |_| hd.on_refresh.call(()),
            }
        }

        // Reading Stats & Annual Heatmap Modal
        if *st.stats_open.read() {
            if let Some(ref reading_stats) = svc.reading_stats {
                ReadingStatsModal {
                    locale: *st.ui_locale.read(),
                    stats: reading_stats.clone(),
                    on_close: move |_| st.stats_open.set(false),
                    on_read_book: hd.on_read,
                }
            }
        }

        // Fullscreen Reader
        if st.active_reader.read().is_some() {
            ReaderModal {
                session: st.active_reader,
                locale: *st.ui_locale.read(),
                book_service: Some(book_service.clone()),
                on_close: move |_| {
                    st.active_reader.set(None);
                    hd.on_refresh.call(());
                },
                on_progress_update: hd.on_progress,
            }
        }

        // Settings Modal
        if *st.settings_open.read() {
            SettingsModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                on_change_locale: {
                    let bs = book_service.clone();
                    move |new_loc| {
                        let _ = bs.settings().set_ui_locale(new_loc);
                        st.ui_locale.set(new_loc);
                    }
                },
                ui_font_size: st.ui_font_size.read().clone(),
                on_change_font_size: {
                    let bs = book_service.clone();
                    move |sz: String| {
                        crate::platform::warn_on_err(bs.settings().set_setting(vellum_core::AppSetting::UiFontSize, &sz), "Enregistrement de ui_font_size impossible");
                        st.ui_font_size.set(sz);
                    }
                },
                opds: svc.opds.clone(),
                on_toggle_opds_lan: {
                    let bs = book_service.clone();
                    move |enabled: bool| {
                        if let Err(e) =
                            bs.settings().set_setting_flag(vellum_core::AppSetting::OpdsLanEnabled, enabled)
                        {
                            tracing::warn!("Impossible d'enregistrer opds_lan_enabled : {e}");
                        }
                    }
                },
                opds_running: svc.opds_running,
                opds_enabled: *st.opds_enabled.read(),
                on_toggle_opds: {
                    let bs = book_service.clone();
                    move |enabled: bool| {
                        crate::platform::warn_on_err(
                            bs.settings().set_setting_flag(vellum_core::AppSetting::OpdsEnabled, enabled),
                            "Enregistrement de opds_enabled impossible",
                        );
                        st.opds_enabled.set(enabled);
                        let loc = *st.ui_locale.read();
                        let msg = if enabled {
                            translate(loc, "actions.opds_enabled_on")
                        } else {
                            translate(loc, "actions.opds_enabled_off")
                        };
                        st.toast_msg.set(Some((msg.to_string(), true)));
                    }
                },
                litestream_status_text: svc.litestream_status_str.clone(),
                plugins: svc.plugin_descriptors.clone(),
                sync_config: st.sync_config.read().clone(),
                sync_available: sync_service.is_backend_available(),
                is_syncing: *st.is_syncing.read(),
                sync_message: st.sync_message.read().clone(),
                sync_progress: st.sync_progress.read().clone(),
                smtp_config: st.smtp_config.read().clone(),
                is_testing_smtp: *st.is_testing_smtp.read(),
                smtp_test_message: st.smtp_test_message.read().clone(),
                custom_columns: st.custom_columns.read().clone(),
                on_create_custom_column: {
                    let ccs = custom_column_service.clone();
                    move |(key, label, col_type): (String, String, CustomColumnType)| {
                        match ccs.define_column(&key, &label, col_type) {
                            Ok(_) => {
                                st.custom_columns.set(ccs.list_columns().unwrap_or_default());
                            }
                            Err(e) => {
                                st.sync_message.set(Some(vellum_core::translate_fmt(
                                    *st.ui_locale.read(),
                                    "actions.custom_column_create_err",
                                    &[("error", &e.to_string())],
                                )));
                            }
                        }
                    }
                },
                on_delete_custom_column: {
                    let ccs = custom_column_service.clone();
                    move |id: String| {
                        if ccs.delete_column(&id).is_ok() {
                            st.custom_columns.set(ccs.list_columns().unwrap_or_default());
                        }
                    }
                },
                watch_folder_path: st.watch_folder_path.read().clone(),
                on_scan_watch_folder: {
                    let bs = book_service.clone();
                    move |dir: String| {
                        let locale = *st.ui_locale.read();
                        crate::platform::warn_on_err(bs.settings().set_setting(vellum_core::AppSetting::WatchFolderPath, &dir), "Enregistrement de watch_folder_path impossible");
                        st.watch_folder_path.set(dir.clone());
                        match vellum_core::WatchFolderService::scan_once(
                            &bs,
                            std::path::Path::new(&dir),
                            true,
                        ) {
                            Ok(report) => {
                                st.sync_message.set(Some(translate_fmt(
                                    locale,
                                    "actions.watch_folder_ok",
                                    &[
                                        ("imported", &report.imported_book_ids.len().to_string()),
                                        ("skipped", &report.skipped_duplicates.to_string()),
                                    ],
                                )));
                                hd.on_refresh.call(());
                            }
                            Err(e) => {
                                st.sync_message.set(Some(translate_fmt(
                                    locale,
                                    "actions.watch_folder_err",
                                    &[("error", &e.to_string())],
                                )));
                            }
                        }
                    }
                },
                on_export_catalog: move |fmt: CatalogFormat| {
                    let locale = *st.ui_locale.read();
                    let (default_name, ext) = match fmt {
                        CatalogFormat::Csv => ("vellum-catalogue.csv", "csv"),
                        CatalogFormat::Json => ("vellum-catalogue.json", "json"),
                        CatalogFormat::Bibtex => ("vellum-catalogue.bib", "bib"),
                    };
                    if let Some(dest) = crate::platform::save_file(
                        default_name,
                        default_name,
                        &[(translate(locale, "actions.catalog_filter"), &[ext])],
                    ) {
                        let all_books = st.books.read().clone();
                        match CatalogExporter::export_to_file(&all_books, fmt, &dest) {
                            Ok(()) => {
                                st.sync_message.set(Some(translate_fmt(
                                    locale,
                                    "actions.catalog_exported",
                                    &[
                                        ("count", &all_books.len().to_string()),
                                        ("path", &dest.display().to_string()),
                                    ],
                                )));
                            }
                            Err(e) => {
                                st.sync_message.set(Some(translate_fmt(
                                    locale,
                                    "actions.catalog_export_err",
                                    &[("error", &e.to_string())],
                                )));
                            }
                        }
                    }
                },
                on_sync_now: hd.on_sync_now,
                on_sync_full_catalog: hd.on_sync_full_catalog,
                on_select_folder: hd.on_pick_sync_folder,
                on_auto_detect_folder: hd.on_auto_detect_folder,
                on_toggle_auto_download: hd.on_toggle_auto_download,
                on_toggle_enabled: hd.on_toggle_sync_enabled,
                on_set_sync_mode: hd.on_set_sync_mode,
                on_save_gdrive_creds: hd.on_save_gdrive_creds,
                on_connect_gdrive: hd.on_connect_gdrive,
                on_disconnect_gdrive: hd.on_disconnect_gdrive,
                on_save_smtp: hd.on_save_smtp,
                on_test_smtp: hd.on_test_smtp,
                on_upload_to_server: {
                    let bs = book_service.clone();
                    move |(url, tok): (String, String)| {
                        let bs_task = bs.clone();
                        let mut toast = st.toast_msg;
                        spawn(async move {
                            let res = tokio::task::spawn_blocking(move || {
                                let client = vellum_core::RemoteServerClient::new(&url, Some(tok))?;
                                client.upload_local_library(&bs_task)
                            })
                            .await;
                            match res {
                                Ok(Ok((uploaded, skipped))) => {
                                    toast.set(Some((
                                        format!(
                                            "Envoi vers le serveur terminé : {uploaded} livre(s) envoyé(s), {skipped} ignoré(s)."
                                        ),
                                        true,
                                    )));
                                }
                                Ok(Err(e)) => {
                                    toast.set(Some((format!("Erreur upload serveur : {e}"), false)));
                                }
                                Err(e) => {
                                    toast.set(Some((format!("Erreur tâche : {e}"), false)));
                                }
                            }
                        });
                    }
                },
                on_close: move |_| st.settings_open.set(false),
            }
        }

        // Command Palette (Cmd + K)
        if *st.palette_open.read() {
            CommandPalette {
                locale: *st.ui_locale.read(),
                books: st.books.read().clone(),
                series_list: svc.series_names.clone(),
                on_close: move |_| st.palette_open.set(false),
                on_action: hd.on_palette_action,
            }
        }

        // Floating Selection Toolbar (BookOrbit SelectionActionBar style)
        if !st.selected_ids.read().is_empty() {
            {
                let count = st.selected_ids.read().len();
                let count_str = count.to_string();
                let loc = *st.ui_locale.read();
                let pop_open = *series_popover_open.read();
                rsx! {
                    if pop_open {
                        div {
                            style: "position: fixed; inset: 0; z-index: 999;",
                            onclick: move |_| series_popover_open.set(false),
                        }
                        div {
                            style: "position: fixed; bottom: 78px; left: 50%; transform: translateX(-50%); width: min(400px, 92vw); background: var(--bg-surface); border: 1px solid var(--border-active); box-shadow: 0 18px 48px rgba(0,0,0,0.7); padding: 14px 16px; border-radius: 14px; display: flex; flex-direction: column; gap: 10px; z-index: 1001;",
                            onclick: move |e| e.stop_propagation(),
                            div { style: "display: flex; align-items: center; justify-content: space-between;",
                                span { style: "font-size: 13px; font-weight: 700; color: var(--text-primary);",
                                    "📚 Assigner une série ({count} livre(s))"
                                }
                                button {
                                    class: "btn btn-icon",
                                    style: "padding: 2px 6px;",
                                    onclick: move |_| series_popover_open.set(false),
                                    "✕"
                                }
                            }
                            input {
                                class: "drawer-input",
                                list: "vellum-quick-series-list",
                                placeholder: translate(loc, "bulk.series_ph"),
                                value: "{series_quick_input}",
                                oninput: move |e| series_quick_input.set(e.value()),
                            }
                            datalist { id: "vellum-quick-series-list",
                                for s_name in svc.series_names.iter() {
                                    option { value: "{s_name}" }
                                }
                            }
                            label { style: "display: flex; align-items: center; gap: 8px; cursor: pointer; font-size: 12px; color: var(--text-secondary);",
                                input {
                                    r#type: "checkbox",
                                    checked: *series_quick_auto_idx.read(),
                                    onchange: move |e| series_quick_auto_idx.set(e.value() == "true"),
                                }
                                span { {translate(loc, "bulk.auto_index")} }
                            }
                            div { style: "display: flex; gap: 8px; justify-content: flex-end;",
                                button {
                                    class: "btn btn-secondary",
                                    style: "font-size: 12px; padding: 5px 12px;",
                                    onclick: move |_| series_popover_open.set(false),
                                    "Annuler"
                                }
                                button {
                                    class: "btn btn-primary",
                                    style: "font-size: 12px; padding: 5px 14px;",
                                    disabled: series_quick_input.read().trim().is_empty(),
                                    onclick: move |_| {
                                        let s = series_quick_input.read().trim().to_string();
                                        if !s.is_empty() {
                                            let auto_idx = *series_quick_auto_idx.read();
                                            series_popover_open.set(false);
                                            series_quick_input.set(String::new());
                                            hd.on_bulk_edit_save.call(BulkEditRequest {
                                                author: None,
                                                series: Some(s),
                                                auto_index: auto_idx,
                                                add_tags: Vec::new(),
                                                remove_tags: Vec::new(),
                                            });
                                        }
                                    },
                                    "Appliquer"
                                }
                            }
                        }
                    }
                    div {
                        class: "row fixed bottom-24 left-50pct translate-x-center bg-surface border-active shadow-18-48-65 rounded-pill gap-10 z-1000 py-8 px-16",
                        div {
                            class: "row gap-8 fs-sm-plus font-semibold text-primary pl-4",
                            span {
                                class: "bg-accent text-on-accent min-w-22 h-22 rounded-pill inline-flex items-center justify-center fs-xs font-bold tabular-nums py-0 px-6",
                                "{count}"
                            }
                            span { {vellum_core::translate(loc, "selection.count_suffix")} }
                        }
                        div { class: "vsep" }
                        button {
                            class: "btn btn-primary chip-toggle",
                            onclick: move |_| st.bulk_edit_open.set(true),
                            crate::components::LucideIcon { kind: crate::components::IconKind::Edit, size: 13 }
                            {vellum_core::translate(loc, "selection.bulk_edit")}
                        }
                        button {
                            class: if pop_open { "btn btn-primary chip-toggle" } else { "btn btn-secondary chip-toggle" },
                            onclick: move |_| series_popover_open.set(!pop_open),
                            crate::components::LucideIcon { kind: crate::components::IconKind::Layers, size: 13 }
                            {vellum_core::translate(loc, "selection.series")}
                        }
                        button {
                            class: "btn btn-secondary chip-toggle",
                            onclick: move |_| st.bulk_convert_open.set(true),
                            crate::components::LucideIcon { kind: crate::components::IconKind::RefreshCw, size: 13 }
                            {vellum_core::translate(loc, "selection.convert")}
                        }
                        button {
                            class: "btn btn-secondary chip-toggle",
                            onclick: move |_| st.bulk_regex_open.set(true),
                            crate::components::LucideIcon { kind: crate::components::IconKind::Wrench, size: 13 }
                            {vellum_core::translate(loc, "selection.regex")}
                        }
                        if count >= 2 {
                            button {
                                class: "btn btn-secondary chip-toggle",
                                onclick: move |_| hd.on_bulk_merge.call(()),
                                crate::components::LucideIcon { kind: crate::components::IconKind::Layers, size: 13 }
                                {vellum_core::translate(loc, "selection.merge")}
                            }
                        }
                        button {
                            class: "btn btn-secondary chip-toggle",
                            onclick: move |_| hd.on_bulk_export.call(()),
                            crate::components::LucideIcon { kind: crate::components::IconKind::Download, size: 13 }
                            {vellum_core::translate(loc, "selection.export")}
                        }
                        for dev in svc.connected_devices.read().iter() {
                            {
                                let dev_kind = dev.kind;
                                let dev_mount = dev.mount_point.clone();
                                let dev_name = dev.name.clone();
                                let ds = svc.device_service.clone();
                                let mut sel_sig = st.selected_ids;
                                let mut on_dev_sig = st.on_device_book_ids;
                                let mut transfer_sig = st.transfer_progress;
                                let mut toast = st.toast_msg;
                                rsx! {
                                    button {
                                        class: "btn btn-primary",
                                        style: "padding: 5px 12px; font-size: 12px; border-radius: 20px; display: flex; align-items: center; gap: 6px; cursor: pointer; background: var(--success); border-color: var(--success);",
                                        disabled: transfer_sig.read().is_some(),
                                        onclick: move |_| {
                                            let ids: Vec<String> = sel_sig.read().iter().cloned().collect();
                                            if ids.is_empty() {
                                                return;
                                            }
                                            let total = ids.len();
                                            let ds_task = ds.clone();
                                            let mount = dev_mount.clone();
                                            let name = dev_name.clone();
                                            let name_rx = dev_name.clone();
                                            transfer_sig.set(Some(vellum_core::DeviceTransferProgress {
                                                device_name: dev_name.clone(),
                                                done: 0,
                                                total,
                                                transferred: 0,
                                                current_item: None,
                                            }));
                                            let (prog_tx, mut prog_rx) =
                                                tokio::sync::mpsc::unbounded_channel::<vellum_core::DeviceTransferProgress>();
                                            spawn(async move {
                                                let mut prog_state = transfer_sig;
                                                while let Some(mut p) = prog_rx.recv().await {
                                                    p.device_name.clone_from(&name_rx);
                                                    prog_state.set(Some(p));
                                                }
                                            });
                                            spawn(async move {
                                                let res = tokio::task::spawn_blocking(move || {
                                                    let transferred = ds_task.export_books_batch_with_progress(
                                                        &ids,
                                                        dev_kind,
                                                        Some(&mount),
                                                        None,
                                                        |p| {
                                                            let _ = prog_tx.send(p);
                                                        },
                                                    )?;
                                                    let updated_ids = ds_task
                                                        .find_vellum_book_ids_on_device(dev_kind, Some(&mount))
                                                        .unwrap_or_default();
                                                    Ok::<_, vellum_domain::VellumError>((transferred, updated_ids))
                                                })
                                                .await;
                                                transfer_sig.set(None);
                                                match res {
                                                    Ok(Ok((transferred, updated_ids))) => {
                                                        let mut cur = on_dev_sig.read().clone();
                                                        cur.extend(updated_ids);
                                                        on_dev_sig.set(cur);
                                                        sel_sig.set(HashSet::new());
                                                        toast.set(Some((
                                                            translate_fmt(
                                                                loc,
                                                                "device_transfer.done_toast",
                                                                &[
                                                                    ("count", &transferred.to_string()),
                                                                    ("device", &name),
                                                                ],
                                                            ),
                                                            true,
                                                        )));
                                                    }
                                                    Ok(Err(e)) => {
                                                        toast.set(Some((format!("Erreur transfert : {e}"), false)));
                                                    }
                                                    Err(e) => {
                                                        toast.set(Some((format!("Erreur tâche : {e}"), false)));
                                                    }
                                                }
                                            });
                                        },
                                        "📱 Transférer ({dev.name})"
                                    }
                                }
                            }
                        }
                        button {
                            class: "btn btn-danger chip-toggle",
                            onclick: move |_| hd.on_bulk_delete.call(()),
                            crate::components::LucideIcon { kind: crate::components::IconKind::Trash, size: 13 }
                            {vellum_core::translate_fmt(loc, "selection.delete_count", &[("count", &count_str)])}
                        }
                        button {
                            class: "btn btn-secondary fs-sm rounded-chip muted pointer py-5 px-10",
                            onclick: move |_| st.selected_ids.set(HashSet::new()),
                            "✕"
                        }
                    }
                }
            }
        }

        // Bulk Edit Modal
        if *st.bulk_edit_open.read() {
            {
                let count = st.selected_ids.read().len();
                rsx! {
                    BulkEditModal {
                        locale: *st.ui_locale.read(),
                        selected_count: count,
                        on_save: move |data| {
                            st.bulk_edit_open.set(false);
                            hd.on_bulk_edit_save.call(data);
                        },
                        on_close: move |_| st.bulk_edit_open.set(false),
                    }
                }
            }
        }

        // Full-Text Content Search Modal (FTS5)
        if *st.content_search_open.read() {
            ContentSearchModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                books: st.books.read().clone(),
                on_close: move |_| st.content_search_open.set(false),
                on_select_book: move |b| st.selected_book.set(Some(b)),
            }
        }

        // Bulk Convert Modal
        if *st.bulk_convert_open.read() {
            {
                let ids: Vec<String> = st.selected_ids.read().iter().cloned().collect();
                rsx! {
                    BulkConvertModal {
                        locale: *st.ui_locale.read(),
                        book_service: book_service.clone(),
                        target_book_ids: ids,
                        on_close: move |_| st.bulk_convert_open.set(false),
                        on_converted: move |_| hd.on_refresh.call(()),
                    }
                }
            }
        }

        // Bulk Regex Search & Replace Modal
        if *st.bulk_regex_open.read() {
            {
                let ids: Vec<String> = if st.selected_ids.read().is_empty() {
                    st.books.read().iter().map(|b| b.id.clone()).collect()
                } else {
                    st.selected_ids.read().iter().cloned().collect()
                };
                rsx! {
                    BulkRegexModal {
                        locale: *st.ui_locale.read(),
                        book_service: book_service.clone(),
                        target_book_ids: ids,
                        on_close: move |_| st.bulk_regex_open.set(false),
                        on_updated: move |_| hd.on_refresh.call(()),
                    }
                }
            }
        }

        // Bracket Series Extraction Modal
        if *st.bracket_series_open.read() {
            BracketSeriesModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                on_close: move |_| st.bracket_series_open.set(false),
                on_updated: move |_| hd.on_refresh.call(()),
            }
        }

        // Bracket Title Generation Modal
        if *st.bracket_titles_open.read() {
            BracketTitleModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                on_close: move |_| st.bracket_titles_open.set(false),
                on_updated: move |_| hd.on_refresh.call(()),
            }
        }

        // Single-Book Import Series Suggestion Modal
        if let Some(ref suggestion) = *st.pending_series_suggestion.read() {
            SeriesSuggestionModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                suggestion: suggestion.clone(),
                on_close: move |_| st.pending_series_suggestion.set(None),
                on_apply: {
                    let bs = book_service.clone();
                    move |(book_id, series, series_index, new_title): (
                        String,
                        String,
                        Option<f64>,
                        Option<String>,
                    )| {
                        let loc = *st.ui_locale.read();
                        match bs.series().apply_series_suggestion(
                            &book_id,
                            &series,
                            series_index,
                            new_title.as_deref(),
                        ) {
                            Ok(updated) => {
                                st.pending_series_suggestion.set(None);
                                hd.on_refresh.call(());
                                crate::app_actions::show_toast(
                                    st.toast_msg,
                                    translate_fmt(
                                        loc,
                                        "series_suggest.applied",
                                        &[("series", &series), ("title", &updated.title)],
                                    ),
                                    true,
                                );
                            }
                            Err(e) => {
                                crate::app_actions::show_toast(
                                    st.toast_msg,
                                    vellum_core::localized_error(loc, &e),
                                    false,
                                );
                            }
                        }
                    }
                },
            }
        }

        // Automatic Import Rules Modal
        if *st.import_rules_open.read() {
            ImportRulesModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                on_close: move |_| st.import_rules_open.set(false),
            }
        }

        // Calibre Import Modal with Live Progress
        if let Some(ref path) = *st.calibre_import_path.read() {
            CalibreImportModal {
                locale: *st.ui_locale.read(),
                book_service: book_service.clone(),
                calibre_path: path.clone(),
                on_close: move |_| {
                    st.calibre_import_path.set(None);
                    hd.on_refresh.call(());
                },
            }
        }

        // Duplicate Import Confirmation Modal
        if let Some(dup) = st.pending_duplicate_imports.read().first().cloned() {
            {
                let remaining = st.pending_duplicate_imports.read().len();
                let file_name = dup
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("fichier")
                    .to_string();
                let match_label = dup.matching_fields.join(", ");
                let existing_formats: String = dup
                    .existing_book
                    .formats
                    .iter()
                    .map(|f| f.format.to_uppercase())
                    .collect::<Vec<_>>()
                    .join(", ");

                rsx! {
                    div {
                        class: "modal-overlay",
                        style: "z-index: 1200;",
                        div {
                            style: "width: min(520px, 92vw); background: var(--bg-surface); border: 1px solid rgba(245, 158, 11, 0.5); border-radius: 14px; padding: 20px; box-shadow: 0 24px 64px rgba(0,0,0,0.65); display: flex; flex-direction: column; gap: 14px;",
                            onclick: move |e| e.stop_propagation(),

                            div { style: "display: flex; align-items: center; justify-content: space-between;",
                                div { style: "display: flex; align-items: center; gap: 10px;",
                                    span { style: "font-size: 22px;", "⚠️" }
                                    div {
                                        h3 { style: "margin: 0; font-size: 16px; font-weight: 700; color: var(--text-primary);",
                                            "Doublon détecté à l'import"
                                        }
                                        if remaining > 1 {
                                            div { style: "font-size: 11px; color: var(--text-muted);",
                                                "{remaining} doublon(s) en attente"
                                            }
                                        }
                                    }
                                }
                            }

                            div { style: "display: flex; flex-direction: column; gap: 8px; padding: 12px; border-radius: 10px; background: var(--bg-primary); border: 1px solid var(--border-subtle); font-size: 12.5px;",
                                div {
                                    span { style: "color: var(--text-muted);", "Fichier à importer : " }
                                    strong { "{file_name}" }
                                }
                                div {
                                    span { style: "color: var(--text-muted);", "Titre / Auteur détecté : " }
                                    span { "{dup.incoming_title} — {dup.incoming_author}" }
                                }
                                div { style: "border-top: 1px solid var(--border-subtle); padding-top: 8px; margin-top: 2px;",
                                    span { style: "color: var(--warning-fg); font-weight: 600;", "Déjà présent en bibliothèque ({match_label}) : " }
                                    span { "{dup.existing_book.title} — {dup.existing_book.author}" }
                                    if !existing_formats.is_empty() {
                                        span { style: "color: var(--text-muted);", " [{existing_formats}]" }
                                    }
                                }
                            }

                            div { style: "display: flex; gap: 8px; justify-content: flex-end; flex-wrap: wrap;",
                                if remaining > 1 {
                                    button {
                                        class: "btn btn-secondary",
                                        style: "font-size: 12px; padding: 6px 12px;",
                                        onclick: move |_| st.pending_duplicate_imports.set(Vec::new()),
                                        "Tout ignorer"
                                    }
                                    button {
                                        class: "btn btn-secondary",
                                        style: "font-size: 12px; padding: 6px 12px;",
                                        onclick: {
                                            let bs = book_service.clone();
                                            let on_ref = hd.on_refresh;
                                            let mut pending = st.pending_duplicate_imports;
                                            let mut toast = st.toast_msg;
                                            move |_| {
                                                let items = pending.read().clone();
                                                pending.set(Vec::new());
                                                let bs_task = bs.clone();
                                                spawn(async move {
                                                    let imported = tokio::task::spawn_blocking(move || {
                                                        let mut count = 0usize;
                                                        for item in items {
                                                            if bs_task.import_book(&item.path).is_ok() {
                                                                count += 1;
                                                            }
                                                        }
                                                        count
                                                    })
                                                    .await
                                                    .unwrap_or(0);
                                                    on_ref.call(());
                                                    toast.set(Some((
                                                        format!("{imported} doublon(s) importé(s)."),
                                                        true,
                                                    )));
                                                });
                                            }
                                        },
                                        "Tout importer"
                                    }
                                }
                                button {
                                    class: "btn btn-secondary fs-xs py-6 px-14",
                                    onclick: move |_| {
                                        let mut cur = st.pending_duplicate_imports.read().clone();
                                        if !cur.is_empty() {
                                            cur.remove(0);
                                        }
                                        st.pending_duplicate_imports.set(cur);
                                    },
                                    "Ignorer"
                                }
                                button {
                                    class: "btn btn-primary fs-xs py-6 px-14",
                                    onclick: {
                                        let bs = book_service.clone();
                                        let on_ref = hd.on_refresh;
                                        let path = dup.path.clone();
                                        let existing_id = dup.existing_book.id.clone();
                                        let mut pending = st.pending_duplicate_imports;
                                        let mut toast = st.toast_msg;
                                        let mut activity = st.import_activity;
                                        let loc = *st.ui_locale.read();
                                        move |_| {
                                            let mut cur = pending.read().clone();
                                            if !cur.is_empty() {
                                                cur.remove(0);
                                            }
                                            pending.set(cur);
                                            let bs_task = bs.clone();
                                            let p = path.clone();
                                            let eid = existing_id.clone();
                                            let fname = p
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("ebook")
                                                .to_string();
                                            activity.set(Some(translate_fmt(
                                                loc,
                                                "import.busy_file_one",
                                                &[("name", &fname)],
                                            )));
                                            spawn(async move {
                                                let res = tokio::task::spawn_blocking(move || {
                                                    bs_task.add_format_to_book(&eid, &p)
                                                })
                                                .await;
                                                activity.set(None);
                                                match res {
                                                    Ok(Ok(book)) => {
                                                        on_ref.call(());
                                                        toast.set(Some((
                                                            translate_fmt(
                                                                loc,
                                                                "dup.replaced_ok",
                                                                &[("title", &book.title)],
                                                            ),
                                                            true,
                                                        )));
                                                    }
                                                    Ok(Err(e)) => {
                                                        toast.set(Some((
                                                            format!("Erreur remplacement : {e}"),
                                                            false,
                                                        )));
                                                    }
                                                    Err(e) => {
                                                        toast.set(Some((
                                                            format!("Erreur tâche : {e}"),
                                                            false,
                                                        )));
                                                    }
                                                }
                                            });
                                        }
                                    },
                                    {translate(*st.ui_locale.read(), "dup.replace_existing")}
                                }
                                button {
                                    class: "btn btn-secondary fs-xs py-6 px-14",
                                    onclick: {
                                        let bs = book_service.clone();
                                        let on_ref = hd.on_refresh;
                                        let path = dup.path.clone();
                                        let mut pending = st.pending_duplicate_imports;
                                        let mut toast = st.toast_msg;
                                        let mut activity = st.import_activity;
                                        let mut series_sugg = st.pending_series_suggestion;
                                        let loc = *st.ui_locale.read();
                                        move |_| {
                                            let mut cur = pending.read().clone();
                                            if !cur.is_empty() {
                                                cur.remove(0);
                                            }
                                            pending.set(cur);
                                            let bs_task = bs.clone();
                                            let p = path.clone();
                                            let fname = p
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("ebook")
                                                .to_string();
                                            activity.set(Some(translate_fmt(
                                                loc,
                                                "import.busy_file_one",
                                                &[("name", &fname)],
                                            )));
                                            spawn(async move {
                                                let res = tokio::task::spawn_blocking(move || {
                                                    let book = bs_task.import_book(&p)?;
                                                    let ai_cfg =
                                                        bs_task.settings().load_ai_config();
                                                    let sugg = bs_task
                                                        .series()
                                                        .suggest_series_on_import(&book, &ai_cfg)
                                                        .ok()
                                                        .flatten();
                                                    Ok::<_, vellum_domain::VellumError>((
                                                        book, sugg,
                                                    ))
                                                })
                                                .await;
                                                activity.set(None);
                                                match res {
                                                    Ok(Ok((book, sugg))) => {
                                                        on_ref.call(());
                                                        if let Some(s) = sugg {
                                                            series_sugg.set(Some(s));
                                                        }
                                                        toast.set(Some((
                                                            format!("Importé : {}", book.title),
                                                            true,
                                                        )));
                                                    }
                                                    Ok(Err(e)) => {
                                                        toast.set(Some((
                                                            format!("Erreur import : {e}"),
                                                            false,
                                                        )));
                                                    }
                                                    Err(e) => {
                                                        toast.set(Some((
                                                            format!("Erreur tâche : {e}"),
                                                            false,
                                                        )));
                                                    }
                                                }
                                            });
                                        }
                                    },
                                    {translate(*st.ui_locale.read(), "dup.import_copy")}
                                }
                            }
                        }
                    }
                }
            }
        }

        // Import Activity Overlay (Sablier animé + étape en direct)
        if let Some(ref step_msg) = *st.import_activity.read() {
            div {
                class: "modal-backdrop cursor-wait",
                role: "status",
                "aria-live": "polite",
                div {
                    class: "modal-content row items-center gap-14 w-min-440-92vw p-20",
                    span { class: "fs-3xl anim-spin inline-flex", "⏳" }
                    div { class: "stack gap-4 min-w-0 flex-1",
                        div { class: "fs-base font-bold text-primary",
                            {translate(*st.ui_locale.read(), "import.busy_title")}
                        }
                        div { class: "fs-sm text-secondary anim-pulse",
                            "{step_msg}"
                        }
                    }
                }
            }
        }

        // Floating Device Transfer Progress Card (visible sur Livres, Séries, Auteurs, etc.)
        if let Some(p) = st.transfer_progress.read().clone() {
            {
                let loc = *st.ui_locale.read();
                let has_toast = st.toast_msg.read().is_some();
                let pct = if p.total > 0 {
                    ((p.done.min(p.total) as f64 / p.total as f64) * 100.0).round() as u32
                } else {
                    0
                };
                let title = translate_fmt(
                    loc,
                    "device_transfer.card_title",
                    &[("device", &p.device_name)],
                );
                let detail_right = if p.total > 0 {
                    format!("{}/{} ({}%)", p.done, p.total, pct)
                } else {
                    String::new()
                };
                let detail_left = p.current_item.unwrap_or_else(|| {
                    translate_fmt(
                        loc,
                        "device_transfer.counts",
                        &[("transferred", &p.transferred.to_string())],
                    )
                });
                rsx! {
                    div {
                        class: if has_toast { "sync-status-card with-toast" } else { "sync-status-card" },
                        role: "status",
                        "aria-live": "polite",
                        div { class: "row justify-between gap-8",
                            div { class: "row gap-8 min-w-0",
                                span { class: "fs-sm anim-spin inline-flex", "📱" }
                                span { class: "fs-sm font-semibold text-primary truncate", "{title}" }
                            }
                            if !detail_right.is_empty() {
                                span { class: "fs-xs font-mono text-secondary nowrap", "{detail_right}" }
                            }
                        }
                        div { class: "progress-track mt-0",
                            if p.total > 0 {
                                div { class: "progress-bar", style: "width: {pct}%;" }
                            } else {
                                div { class: "progress-bar sync-progress-indeterminate" }
                            }
                        }
                        if !detail_left.is_empty() {
                            span { class: "fs-xs muted truncate", "{detail_left}" }
                        }
                    }
                }
            }
        }

        // Floating Sync Progress Card (visible sur toute l'app pendant une synchro)
        if *st.is_syncing.read() {
            {
                let loc = *st.ui_locale.read();
                let prog = st.sync_progress.read().clone();
                let msg = st.sync_message.read().clone().unwrap_or_else(|| {
                    translate(loc, "actions.sync_running").to_string()
                });
                let has_toast = st.toast_msg.read().is_some();
                let (title, pct, is_det, detail_left, detail_right) = match prog {
                    Some(p) => {
                        let phase_key = match p.phase {
                            vellum_core::SyncPhase::Push => "actions.sync_phase_push",
                            vellum_core::SyncPhase::Pull => "actions.sync_phase_pull",
                        };
                        let pct = if p.total > 0 {
                            ((p.done.min(p.total) as f64 / p.total as f64) * 100.0).round() as u32
                        } else {
                            0
                        };
                        let right = if p.total > 0 {
                            format!("{}/{} ({}%)", p.done, p.total, pct)
                        } else {
                            String::new()
                        };
                        let left = p.current_item.unwrap_or_else(|| {
                            translate_fmt(
                                loc,
                                "actions.sync_counts",
                                &[
                                    ("uploaded", &p.uploaded.to_string()),
                                    ("downloaded", &p.downloaded.to_string()),
                                ],
                            )
                        });
                        (translate(loc, phase_key), pct, p.total > 0, left, right)
                    }
                    None => (translate(loc, "actions.sync_running"), 0, false, msg, String::new()),
                };
                rsx! {
                    div {
                        class: if has_toast { "sync-status-card with-toast" } else { "sync-status-card" },
                        role: "status",
                        "aria-live": "polite",
                        div { class: "row justify-between gap-8",
                            div { class: "row gap-8 min-w-0",
                                span { class: "fs-sm anim-spin inline-flex", "🔄" }
                                span { class: "fs-sm font-semibold text-primary truncate", "{title}" }
                            }
                            if !detail_right.is_empty() {
                                span { class: "fs-xs font-mono text-secondary nowrap", "{detail_right}" }
                            }
                        }
                        div { class: "progress-track mt-0",
                            if is_det {
                                div { class: "progress-bar", style: "width: {pct}%;" }
                            } else {
                                div { class: "progress-bar sync-progress-indeterminate" }
                            }
                        }
                        if !detail_left.is_empty() {
                            span { class: "fs-xs muted truncate", "{detail_left}" }
                        }
                    }
                }
            }
        }

        // Toast Banner
        if let Some((msg, ok)) = st.toast_msg.read().as_ref() {
            div {
                class: "toast-banner",
                class: if *ok {
                    "bg-success-deep-92 text-success-fg-pale border-green-45"
                } else {
                    "bg-danger-deep-92 text-danger-fg-pale border-danger-45"
                },
                role: if *ok { "status" } else { "alert" },
                "aria-live": if *ok { "polite" } else { "assertive" },
                span { "{msg}" }
                button {
                    class: "bg-transparent border-0 text-inherit pointer fs-md py-0 px-2",
                    "aria-label": translate(*st.ui_locale.read(), "common.close"),
                    onclick: move |_| st.toast_msg.set(None),
                    "✕"
                }
            }
        }
    }
}
