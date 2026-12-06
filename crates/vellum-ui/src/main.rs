//! # `vellum-ui`
//!
//! Interface desktop native de Vellum basée sur Dioxus.
//!
//! Initialise les services applicatifs (`vellum-core`), démarre le serveur OPDS/Web Companion
//! en tâche de fond et rend l'interface réactive (bibliothèque grille/liste/Kanban, lecteur intégré,
//! éditeur EPUB, palette de commandes, statistiques et modales de configuration).

#![cfg_attr(test, allow(clippy::unwrap_used))]

#[cfg(feature = "desktop")]
use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::*;
use vellum_core::{init_services, translate, ConnectedDevice, Locale};

mod app_actions;
mod app_effects;
mod app_modals;
mod components;
mod cover_cache;
mod library_logic;
mod platform;
mod state;
mod styles;

use components::{
    letter_bucket, AnnotationsView, AudioMiniPlayer, AuthorsView, BookCard, BookQuickView,
    BooksTable, DetailDrawer, HomeDashboard, IconKind, JumpRail, LibraryToolbar, LucideIcon,
    ReadingHistoryView, SeriesView, Sidebar, UploadModal,
};
use state::{FilterStatus, MediaType, ReaderSession, SortOption, ViewMode};
use styles::APP_CSS;

use vellum_domain::Book;

struct SafeStderrWriter;

impl std::io::Write for SafeStderrWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        Ok(())
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        let msg = format!(
            "💥 PANIC OCCURRED: {info}\n{:?}\n",
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::io::stderr().write_all(msg.as_bytes());
        if let Some(home) = dirs::home_dir() {
            let log_path = home.join(".vellum").join("vellum-panic.log");
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_path)
            {
                let _ = f.write_all(msg.as_bytes());
            }
        }
    }));
    let _ = tracing_subscriber::fmt()
        .with_writer(|| SafeStderrWriter)
        .try_init();

    #[cfg(feature = "desktop")]
    {
        #[cfg(target_os = "linux")]
        {
            std::env::set_var("GDK_BACKEND", "x11");
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        let window_title = translate(Locale::detect_system(), "app.title");
        let window = WindowBuilder::new()
            .with_title(window_title)
            .with_inner_size(dioxus::desktop::LogicalSize::new(1200.0, 800.0))
            .with_min_inner_size(dioxus::desktop::LogicalSize::new(960.0, 640.0));

        #[cfg(target_os = "linux")]
        let window = window.with_decorations(false);

        let cfg = Config::new().with_menu(None).with_window(window);

        dioxus::LaunchBuilder::desktop().with_cfg(cfg).launch(App);
    }

    #[cfg(not(feature = "desktop"))]
    {
        dioxus::LaunchBuilder::mobile().launch(App);
    }
}

#[component]
fn App() -> Element {
    let services = use_hook(init_services);
    let book_service = services.book_service.clone();
    let sync_service = services.sync_service.clone();
    let litestream = services.litestream_service.clone();
    let opds_access = services.opds_access();
    let opds_running = services.opds_running;
    let device_service = services.device_service.clone();
    let virtual_library_service = services.virtual_library_service.clone();
    let custom_column_service = services.custom_column_service.clone();

    let mut connected_devices = use_signal(Vec::<ConnectedDevice>::new);
    use_effect({
        let ds = device_service.clone();
        move || {
            let ds_cloned = ds.clone();
            spawn(async move {
                // A timed-out detection keeps running on the blocking pool: wait for it to finish
                // instead of piling up a new blocking thread on every tick.
                let mut pending: Option<tokio::task::JoinHandle<Vec<ConnectedDevice>>> = None;
                loop {
                    let mut handle = match pending.take() {
                        Some(h) => h,
                        None => {
                            let ds_tick = ds_cloned.clone();
                            tokio::task::spawn_blocking(move || ds_tick.detect_connected_devices())
                        }
                    };
                    match tokio::time::timeout(std::time::Duration::from_millis(2000), &mut handle)
                        .await
                    {
                        Ok(Ok(devs)) => {
                            if *connected_devices.peek() != devs {
                                connected_devices.set(devs);
                            }
                        }
                        Ok(Err(_)) => {}
                        Err(_) => pending = Some(handle),
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                }
            });
        }
    });

    let sync_config = use_signal(|| sync_service.config());
    let opds_enabled = use_signal(|| opds_running);
    let is_syncing = use_signal(|| false);
    let sync_message = use_signal(|| None::<String>);
    let ui_locale = use_signal(|| book_service.get_ui_locale());
    let mut ui_theme = use_signal(|| {
        book_service
            .param_repo()
            .get_value("ui_theme")
            .ok()
            .flatten()
            .unwrap_or_else(|| "midnight".to_string())
    });
    let mut ui_font_size = use_signal(|| {
        book_service
            .param_repo()
            .get_value("ui_font_size")
            .ok()
            .flatten()
            .unwrap_or_else(|| "normal".to_string())
    });

    let books = use_signal(|| book_service.book_repo().find_all().unwrap_or_default());
    let mut virtual_libraries = use_signal(|| virtual_library_service.list().unwrap_or_default());
    let mut active_virtual_library_id = use_signal(|| None::<String>);
    let custom_columns = use_signal(|| custom_column_service.list_columns().unwrap_or_default());
    let watch_folder_path = use_signal(|| {
        book_service
            .param_repo()
            .get_value("watch_folder_path")
            .ok()
            .flatten()
            .unwrap_or_default()
    });

    let current_filter = use_signal(|| FilterStatus::All);
    let media_type = use_signal(|| MediaType::All);
    let format_filter = use_signal(|| None::<String>);
    let min_rating = use_signal(|| None::<i32>);
    let collapse_series = use_signal(|| false);
    let letter_filter = use_signal(|| None::<char>);
    let grid_card_size = use_signal(|| 154_u32);
    let grid_show_labels = use_signal(|| false);
    let mut quick_view_book = use_signal(|| None::<Book>);
    let mut audio_player_book = use_signal(|| None::<Book>);
    let current_sort = use_signal(|| SortOption::RecentAdded);
    let mut view_mode = use_signal(|| ViewMode::Home);
    let sidebar_collapsed = use_signal(|| false);
    let selected_tag = use_signal(|| None::<String>);
    let mut selected_series = use_signal(|| None::<String>);
    let search_query = use_signal(String::new);
    let mut selected_book = use_signal(|| None::<Book>);
    let focused_book_id = use_signal(|| None::<String>);
    let mut visible_grid_count = use_signal(|| 120_usize);
    let active_reader = use_signal(|| None::<ReaderSession>);
    let mut settings_open = use_signal(|| false);
    let mut palette_open = use_signal(|| false);
    let bulk_edit_open = use_signal(|| false);
    let bulk_convert_open = use_signal(|| false);
    let mut upload_open = use_signal(|| false);
    let mut shortcuts_open = use_signal(|| false);
    let selected_ids = use_signal(std::collections::HashSet::<String>::new);
    let mut translating_book = use_signal(|| None::<Book>);
    let is_translating = use_signal(|| false);
    let mut epub_editing_book = use_signal(|| None::<Book>);
    let mut news_recipes_open = use_signal(|| false);
    let mut audit_open = use_signal(|| false);
    let mut stats_open = use_signal(|| false);
    let mut content_search_open = use_signal(|| false);
    let mut bulk_regex_open = use_signal(|| false);
    let mut bracket_series_open = use_signal(|| false);
    let device_manager_open = use_signal(|| false);
    let mut import_rules_open = use_signal(|| false);
    let pending_series_suggestion = use_signal(|| None::<vellum_core::SeriesSuggestion>);
    let calibre_import_path = use_signal(|| None::<std::path::PathBuf>);
    let mut is_dragging_files = use_signal(|| false);
    let toast_msg = use_signal(|| None::<(String, bool)>);
    let mut pending_confirm = use_signal(|| None::<components::ConfirmRequest>);

    let news_service = services.news_service.clone();
    let mail_service = services.mail_service.clone();
    let smtp_config = use_signal(|| services.smtp_config.clone());
    let is_testing_smtp = use_signal(|| false);
    let smtp_test_message = use_signal(|| None::<(bool, String)>);
    let is_sending_kindle = use_signal(|| false);

    // Calculate media counts (books, audiobooks, comics) — memoized for fast 10k+ libraries
    let media_counts = use_memo(move || library_logic::compute_media_counts(&books.read()));

    // Calculate tag counts — memoized
    let tags_counts = use_memo(move || library_logic::compute_tags_counts(&books.read()));

    // Calculate series counts — memoized
    let series_counts = use_memo(move || library_logic::compute_series_counts(&books.read()));
    let series_names = use_memo(move || {
        series_counts
            .read()
            .iter()
            .map(|(n, _)| n.clone())
            .collect::<Vec<String>>()
    });

    // Reading stats loaded asynchronously to never block startup
    let mut reading_stats = use_signal(|| None::<vellum_domain::ReadingStats>);
    use_effect({
        let bs = book_service.clone();
        move || {
            let bs_cloned = bs.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || bs_cloned.get_reading_stats()).await;
                if let Ok(Ok(stats)) = res {
                    if reading_stats.peek().is_none() {
                        reading_stats.set(Some(stats));
                    }
                }
            });
        }
    });

    // Fast memoized HomeDashboard slices so 10,000+ books are never cloned on dashboard render
    let home_kpis = use_memo(move || {
        let all = books.read();
        let total = all.len();
        let mut in_prog = 0;
        let mut fin = 0;
        for b in all.iter() {
            if b.is_finished {
                fin += 1;
            } else if b.progress_percent > 0.0 {
                in_prog += 1;
            }
        }
        (total, in_prog, fin)
    });

    let home_continue_reading = use_memo(move || {
        let all = books.read();
        let mut list: Vec<Book> = all
            .iter()
            .filter(|b| !b.is_finished && b.progress_percent > 0.0)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            b.progress_percent
                .partial_cmp(&a.progress_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        list.truncate(8);
        list
    });

    let home_recent_books = use_memo(move || {
        let all = books.read();
        all.iter().take(8).cloned().collect::<Vec<Book>>()
    });

    // Filter and sort books — memoized so scrolling/selection does not re-sort 10,000 items
    let filtered_books = use_memo(move || {
        let all = books.read();
        let active_vl_query = active_virtual_library_id.read().as_ref().and_then(|id| {
            virtual_libraries
                .read()
                .iter()
                .find(|vl| &vl.id == id)
                .map(|vl| vl.query.clone())
        });
        let mut list = library_logic::filter_and_sort_books_by_media(
            &all,
            *current_filter.read(),
            *media_type.read(),
            *current_sort.read(),
            selected_tag.read().as_deref(),
            selected_series.read().as_deref(),
            &search_query.read(),
            active_vl_query.as_deref(),
        );
        if let Some(ref fmt) = *format_filter.read() {
            list.retain(|b| {
                b.formats.iter().any(|f| match fmt.as_str() {
                    "cbz" => matches!(
                        f.format.to_ascii_lowercase().as_str(),
                        "cbz" | "cbr" | "cb7" | "cbt"
                    ),
                    "m4b" => matches!(
                        f.format.to_ascii_lowercase().as_str(),
                        "m4b" | "m4a" | "mp3" | "opus" | "ogg" | "flac"
                    ),
                    other => f.format.eq_ignore_ascii_case(other),
                })
            });
        }
        if let Some(min_r) = *min_rating.read() {
            list.retain(|b| b.rating.is_some_and(|r| r >= min_r));
        }
        if let Some(ch) = *letter_filter.read() {
            list.retain(|b| letter_bucket(&b.title) == ch);
        }
        list
    });

    use_effect(move || {
        let _ = (
            search_query.read().clone(),
            selected_tag.read().clone(),
            selected_series.read().clone(),
            *current_filter.read(),
            *media_type.read(),
            *letter_filter.read(),
            active_virtual_library_id.read().clone(),
        );
        visible_grid_count.set(120);
    });

    let available_letters = use_memo(move || {
        books
            .read()
            .iter()
            .map(|b| letter_bucket(&b.title))
            .collect::<std::collections::HashSet<char>>()
    });

    let actions = app_actions::build_app_actions(app_actions::AppActionContext {
        book_service: book_service.clone(),
        sync_service: sync_service.clone(),
        device_service: device_service.clone(),
        mail_service: mail_service.clone(),
        opds: opds_access.clone(),
        books,
        selected_book,
        active_reader,
        selected_ids,
        connected_devices,
        sync_config,
        is_syncing,
        sync_message,
        is_translating,
        translating_book,
        smtp_config,
        is_testing_smtp,
        smtp_test_message,
        is_sending_kindle,
        current_filter,
        selected_tag,
        selected_series,
        search_query,
        view_mode,
        settings_open,
        news_recipes_open,
        audit_open,
        stats_open,
        content_search_open,
        bulk_regex_open,
        bracket_series_open,
        import_rules_open,
        pending_series_suggestion,
        calibre_import_path,
        ui_locale,
        toast_msg,
        pending_confirm,
    });

    let kb_ctx = app_effects::KeyboardNavContext {
        books,
        virtual_libraries,
        active_virtual_library_id,
        current_filter,
        current_sort,
        selected_tag,
        selected_series,
        search_query,
        active_reader,
        focused_book_id,
        selected_book,
        quick_view_book,
        palette_open,
        upload_open,
        shortcuts_open,
        settings_open,
        bulk_edit_open,
        bulk_convert_open,
        bulk_regex_open,
        bracket_series_open,
        content_search_open,
        import_rules_open,
        news_recipes_open,
        audit_open,
        stats_open,
        translating_book,
        epub_editing_book,
        pending_series_suggestion,
        pending_confirm,
        calibre_import_path,
        on_read: actions.on_read,
    };

    let total_filtered_books = filtered_books.read().len();
    app_effects::use_infinite_scroll_observer(visible_grid_count, total_filtered_books);
    app_effects::use_keyboard_shortcuts(kb_ctx.clone());
    app_effects::use_accessibility_enhancements();

    let cur_locale = *ui_locale.read();
    let litestream_status_str =
        app_effects::litestream_status_label(cur_locale, litestream.status());
    let detail_extra = app_effects::build_detail_extra_handlers(
        book_service.clone(),
        custom_column_service.clone(),
        ui_locale,
        toast_msg,
    );
    let drop_handler = app_effects::build_drop_handler(
        book_service.clone(),
        is_dragging_files,
        ui_locale,
        toast_msg,
        pending_series_suggestion,
        actions.overlay_handlers.on_refresh,
    );

    let plugin_descriptors = book_service.plugin_service().list_descriptors();

    let overlay_services = app_modals::OverlayServices {
        book_service: book_service.clone(),
        news_service: news_service.clone(),
        custom_column_service: custom_column_service.clone(),
        sync_service: sync_service.clone(),
        opds: opds_access.clone(),
        opds_running,
        litestream_status_str,
        plugin_descriptors,
        reading_stats: reading_stats.read().clone(),
        series_names: series_names.read().clone(),
        device_service: device_service.clone(),
        connected_devices,
    };
    let overlay_state = app_modals::OverlayState {
        books,
        custom_columns,
        watch_folder_path,
        ui_locale,
        ui_font_size,
        sync_config,
        opds_enabled,
        is_syncing,
        sync_message,
        smtp_config,
        is_testing_smtp,
        smtp_test_message,
        selected_book,
        active_reader,
        settings_open,
        palette_open,
        bulk_edit_open,
        bulk_convert_open,
        selected_ids,
        translating_book,
        is_translating,
        epub_editing_book,
        news_recipes_open,
        audit_open,
        stats_open,
        content_search_open,
        bulk_regex_open,
        bracket_series_open,
        device_manager_open,
        import_rules_open,
        pending_series_suggestion,
        calibre_import_path,
        toast_msg,
    };
    let on_change_font_size = use_callback({
        let bs = book_service.clone();
        move |sz: String| {
            crate::platform::warn_on_err(
                bs.param_repo().set_value("ui_font_size", &sz),
                "Enregistrement de ui_font_size impossible",
            );
            ui_font_size.set(sz);
        }
    });
    rsx! {
        style { "{APP_CSS}" }

        div {
            class: "app-container",
            "data-theme": "{ui_theme.read()}",
            "data-font-size": "{ui_font_size.read()}",
            tabindex: "0",
            onkeydown: move |evt: KeyboardEvent| {
                app_effects::handle_container_keydown(evt, kb_ctx.clone());
            },
            ondragenter: move |evt: DragEvent| {
                evt.prevent_default();
                is_dragging_files.set(true);
            },
            ondragover: move |evt: DragEvent| {
                evt.prevent_default();
            },
            ondragleave: move |_| {
                is_dragging_files.set(false);
            },
            ondrop: move |evt| drop_handler.call(evt),
            if *is_dragging_files.read() {
                div { class: "drop-zone-overlay",
                    div { class: "drop-zone-box",
                        div { style: "font-size: 36px; margin-bottom: 10px;", "📥" }
                        h3 { style: "margin: 0 0 6px 0; font-size: 18px;", {translate(*ui_locale.read(), "toolbar.drop_title")} }
                        p { style: "margin: 0; font-size: 13px; color: var(--text-secondary);", "EPUB, PDF, CBZ, CBR, MOBI, AZW3, TXT, MP3, M4B" }
                    }
                }
            }
            // Sidebar flottante plein-hauteur (façon BookOrbit)
            Sidebar {
                locale: *ui_locale.read(),
                current_filter: current_filter,
                media_type,
                view_mode,
                sidebar_collapsed,
                search_query,
                on_open_palette: move |_| palette_open.set(true),
                on_open_content_search: move |_| content_search_open.set(true),
                selected_tag: selected_tag,
                selected_series: selected_series,
                media_counts: *media_counts.read(),
                tags_counts: tags_counts.read().clone(),
                series_counts: series_counts.read().clone(),
                virtual_libraries: virtual_libraries.read().clone(),
                active_virtual_library_id: active_virtual_library_id,
                on_create_virtual_library: {
                    let vls = virtual_library_service.clone();
                    move |(name, query): (String, String)| {
                        if vls.create(&name, &query, None).is_ok() {
                            virtual_libraries.set(vls.list().unwrap_or_default());
                        }
                    }
                },
                on_delete_virtual_library: {
                    let vls = virtual_library_service.clone();
                    move |id: String| {
                        if active_virtual_library_id.read().as_ref() == Some(&id) {
                            active_virtual_library_id.set(None);
                        }
                        if vls.delete(&id).is_ok() {
                            virtual_libraries.set(vls.list().unwrap_or_default());
                        }
                    }
                },
                stats: reading_stats.read().clone(),
                on_open_stats: move |_| stats_open.set(true),
                ui_theme: ui_theme.read().clone(),
                on_change_theme: {
                    let bs = book_service.clone();
                    move |t: String| {
                        crate::platform::warn_on_err(bs.param_repo().set_value("ui_theme", &t), "Enregistrement de ui_theme impossible");
                        ui_theme.set(t);
                    }
                },
                ui_font_size: ui_font_size.read().clone(),
                on_change_font_size,
                connected_devices: connected_devices.read().clone(),
                sync_available: sync_service.is_backend_available(),
                is_syncing: *is_syncing.read(),
                on_import: move |_| upload_open.set(true),
                on_import_calibre: actions.on_import_calibre,
                on_open_audit: move |_| audit_open.set(true),
                on_open_import_rules: move |_| import_rules_open.set(true),
                on_open_bulk_regex: move |_| bulk_regex_open.set(true),
                on_open_bracket_series: move |_| bracket_series_open.set(true),
                on_open_device_manager: move |_| view_mode.set(ViewMode::DeviceManager),
                on_open_news: move |_| news_recipes_open.set(true),
                on_open_web_companion: actions.on_open_web_companion,
                on_sync_device: actions.on_sync_device,
                on_sync_cloud: actions.on_sync_cloud,
                on_open_settings: move |_| settings_open.set(true),
            }

            // Main Right Column (contrôles de fenêtre style VS Code pour Linux + contenu)
            div { class: "main-column",
                if cfg!(feature = "desktop") && cfg!(target_os = "linux") {
                    div {
                        class: "win-ctrl-bar",
                        div {
                            style: "flex: 1; height: 100%;",
                            onmousedown: move |_| {
                                #[cfg(feature = "desktop")]
                                dioxus::desktop::window().drag();
                            },
                            ondoubleclick: move |_| {
                                #[cfg(feature = "desktop")]
                                dioxus::desktop::window().toggle_maximized();
                            },
                        }
                        div { style: "display: flex; align-items: center; gap: 2px;",
                            button {
                                class: "win-ctrl-btn",
                                title: translate(*ui_locale.read(), "window.minimize"),
                                onclick: move |_| {
                                    #[cfg(feature = "desktop")]
                                    dioxus::desktop::window().set_minimized(true);
                                },
                                LucideIcon { kind: IconKind::Minus, size: 14 }
                            }
                            button {
                                class: "win-ctrl-btn",
                                title: translate(*ui_locale.read(), "window.maximize"),
                                onclick: move |_| {
                                    #[cfg(feature = "desktop")]
                                    dioxus::desktop::window().toggle_maximized();
                                },
                                LucideIcon { kind: IconKind::Square, size: 12 }
                            }
                            button {
                                class: "win-ctrl-btn win-ctrl-btn-close",
                                title: translate(*ui_locale.read(), "action.close"),
                                onclick: move |_| {
                                    #[cfg(feature = "desktop")]
                                    dioxus::desktop::window().close();
                                },
                                LucideIcon { kind: IconKind::X, size: 14 }
                            }
                        }
                    }
                }
                // Books Library
                main {
                    id: "vellum-library-scroll",
                    class: "library-area",
                    if matches!(*view_mode.read(), ViewMode::Grid | ViewMode::Table | ViewMode::TableCarousel) {
                        LibraryToolbar {
                            locale: *ui_locale.read(),
                            current_filter,
                            media_type,
                            search_query,
                            selected_series,
                            selected_tag,
                            format_filter,
                            min_rating,
                            collapse_series,
                            on_shuffle: {
                                let pool = filtered_books.read().clone();
                                move |_| {
                                    if !pool.is_empty() {
                                        let seed = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.subsec_nanos() as usize)
                                            .unwrap_or(0);
                                        let pick = pool[seed % pool.len()].clone();
                                        quick_view_book.set(Some(pick));
                                    }
                                }
                            },
                            filtered_count: filtered_books.read().len(),
                            filtered_ids: filtered_books.read().iter().map(|b| b.id.clone()).collect(),
                            selected_ids,
                            view_mode,
                            current_sort,
                            grid_card_size,
                            grid_show_labels,
                            ui_font_size: ui_font_size.read().clone(),
                            on_change_font_size,
                        }
                    }

                    if books.read().is_empty() {
                        div {
                            style: "flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; padding: 40px 24px; max-width: 560px; margin: 0 auto; text-align: center;",
                            span { style: "font-size: 46px;", "📚" }
                            h2 { style: "font-size: 20px; font-weight: 700; margin: 0;", {translate(*ui_locale.read(), "onboarding.welcome")} }
                            p { style: "font-size: 13px; color: var(--text-secondary); line-height: 1.5; margin: 0;", {translate(*ui_locale.read(), "onboarding.subtitle")} }
                            div { style: "display: flex; flex-direction: column; gap: 8px; width: 100%; margin-top: 8px;",
                                button {
                                    class: "btn btn-primary",
                                    style: "justify-content: flex-start; padding: 10px 16px;",
                                    onclick: move |_| actions.on_import.call(()),
                                    {translate(*ui_locale.read(), "onboarding.step_import")}
                                }
                                button {
                                    class: "btn btn-secondary",
                                    style: "justify-content: flex-start; padding: 10px 16px;",
                                    onclick: move |_| actions.on_import_calibre.call(()),
                                    {translate(*ui_locale.read(), "onboarding.step_calibre")}
                                }
                                button {
                                    class: "btn btn-secondary",
                                    style: "justify-content: flex-start; padding: 10px 16px;",
                                    onclick: move |_| settings_open.set(true),
                                    {translate(*ui_locale.read(), "onboarding.step_gdrive")}
                                }
                            }
                        }
                    } else if *view_mode.read() == ViewMode::Home {
                        HomeDashboard {
                            locale: *ui_locale.read(),
                            total_books: home_kpis.read().0,
                            in_progress_count: home_kpis.read().1,
                            finished_count: home_kpis.read().2,
                            series_list: series_counts.read().clone(),
                            continue_reading: home_continue_reading.read().clone(),
                            recent_books: home_recent_books.read().clone(),
                            stats: reading_stats.read().clone(),
                            current_filter,
                            selected_series,
                            view_mode,
                            on_select: move |selected| selected_book.set(Some(selected)),
                            on_read: actions.on_read,
                        }
                    } else if *view_mode.read() == ViewMode::Authors {
                        AuthorsView {
                            locale: *ui_locale.read(),
                            books: books.read().clone(),
                            search_query,
                            view_mode,
                        }
                    } else if *view_mode.read() == ViewMode::Series {
                        SeriesView {
                            locale: *ui_locale.read(),
                            books: books.read().clone(),
                            selected_series,
                            view_mode,
                        }
                    } else if *view_mode.read() == ViewMode::History {
                        ReadingHistoryView {
                            locale: *ui_locale.read(),
                            books: books.read().clone(),
                            on_select: move |selected| selected_book.set(Some(selected)),
                            on_read: actions.on_read,
                        }
                    } else if *view_mode.read() == ViewMode::Annotations {
                        AnnotationsView {
                            books: books.read().clone(),
                            locale: *ui_locale.read(),
                            data_dir: book_service.library_path().join(".vellum"),
                            on_select: move |selected| selected_book.set(Some(selected)),
                            on_read: actions.on_read,
                        }
                    } else if *view_mode.read() == ViewMode::DeviceManager {
                        components::DeviceManagerModal {
                            locale: *ui_locale.read(),
                            device_service: device_service.clone(),
                            connected_devices,
                            embedded: true,
                            on_close: move |_| view_mode.set(ViewMode::Home),
                            on_updated: move |_| actions.overlay_handlers.on_refresh.call(()),
                        }
                    } else if filtered_books.read().is_empty() {
                        div {
                            style: "flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; color: var(--text-muted); padding: 60px 0;",
                            span { style: "font-size: 40px;", "📚" }
                            p { style: "font-size: 15px; font-weight: 500;", {translate(*ui_locale.read(), "toolbar.empty_title")} }
                            p { style: "font-size: 13px;", {translate(*ui_locale.read(), "toolbar.empty_subtitle")} }
                            button {
                                class: "btn btn-primary",
                                style: "margin-top: 8px;",
                                onclick: move |_| actions.on_import.call(()),
                                {translate(*ui_locale.read(), "toolbar.add_book")}
                            }
                        }
                    } else if matches!(*view_mode.read(), ViewMode::Table | ViewMode::TableCarousel) {
                        div { style: "display: flex; gap: 12px; flex: 1; min-height: 0; align-items: flex-start;",
                            div { style: "flex: 1; min-width: 0; display: flex; flex-direction: column; height: 100%;",
                                BooksTable {
                                    locale: *ui_locale.read(),
                                    books: filtered_books.read().clone(),
                                    show_carousel: *view_mode.read() == ViewMode::TableCarousel,
                                    selected_ids: selected_ids.read().clone(),
                                    focused_book_id,
                                    on_toggle_select: actions.on_toggle_select,
                                    on_select: move |selected| selected_book.set(Some(selected)),
                                    on_read: actions.on_read,
                                    on_download: move |b: Book| actions.on_export_file.call((b.id, None)),
                                }
                            }
                            if !available_letters.read().is_empty() {
                                JumpRail {
                                    available_letters: available_letters.read().clone(),
                                    locale: *ui_locale.read(),
                                    active_letter: letter_filter,
                                }
                            }
                        }
                    } else {
                        {
                            let card_sz = *grid_card_size.read();
                            let show_lbl = *grid_show_labels.read();
                            let all_filtered = filtered_books.read();
                            let total_filtered = all_filtered.len();
                            let cur_visible = (*visible_grid_count.read()).min(total_filtered);
                            rsx! {
                                div { style: "display: flex; gap: 14px; align-items: flex-start;",
                                    div { style: "flex: 1; min-width: 0; display: flex; flex-direction: column;",
                                        div {
                                            id: "vellum-books-grid",
                                            class: "books-grid",
                                            style: "grid-template-columns: repeat(auto-fill, minmax({card_sz}px, 1fr));",
                                            if *collapse_series.read() {
                                                for (b, stack) in library_logic::collapse_books_by_series(&all_filtered[..cur_visible]) {
                                                    {
                                                        let id = b.id.clone();
                                                        let is_selected = selected_ids.read().contains(&id);
                                                        let selection_mode = !selected_ids.read().is_empty();
                                                        let stack_series = stack.as_ref().map(|(s, _)| s.clone());
                                                        rsx! {
                                                            BookCard {
                                                                key: "col-{b.id}",
                                                                locale: *ui_locale.read(),
                                                                book: b.clone(),
                                                                is_selected: is_selected,
                                                                selection_mode: selection_mode,
                                                                series_stack: stack,
                                                                show_label: show_lbl,
                                                                on_toggle_select: actions.on_toggle_select,
                                                                on_select: move |selected| {
                                                                    if let Some(ref s_name) = stack_series {
                                                                        selected_series.set(Some(s_name.clone()));
                                                                    } else {
                                                                        selected_book.set(Some(selected));
                                                                    }
                                                                },
                                                                on_read: actions.on_read,
                                                                on_quick_view: move |qv| quick_view_book.set(Some(qv)),
                                                            }
                                                        }
                                                    }
                                                }
                                            } else {
                                                for b in all_filtered[..cur_visible].iter() {
                                                    {
                                                        let id = b.id.clone();
                                                        let is_selected = selected_ids.read().contains(&id);
                                                        let selection_mode = !selected_ids.read().is_empty();
                                                        rsx! {
                                                            BookCard {
                                                                key: "{b.id}",
                                                                locale: *ui_locale.read(),
                                                                book: b.clone(),
                                                                is_selected: is_selected,
                                                                selection_mode: selection_mode,
                                                                show_label: show_lbl,
                                                                on_toggle_select: actions.on_toggle_select,
                                                                on_select: move |selected| selected_book.set(Some(selected)),
                                                                on_read: actions.on_read,
                                                                on_quick_view: move |qv| quick_view_book.set(Some(qv)),
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if cur_visible < total_filtered {
                                            div {
                                                id: "vellum-grid-sentinel",
                                                style: "display: flex; justify-content: center; align-items: center; padding: 24px 0;",
                                                button {
                                                    class: "btn btn-secondary",
                                                    style: "font-size: 12px; padding: 6px 16px; border-radius: 8px;",
                                                    onclick: move |_| {
                                                        let cur = *visible_grid_count.peek();
                                                        visible_grid_count.set((cur + 120).min(total_filtered));
                                                    },
                                                    "{translate(*ui_locale.read(), \"common.load_more\")} ({cur_visible} / {total_filtered})"
                                                }
                                            }
                                        }
                                    }
                                    if !available_letters.read().is_empty() {
                                        JumpRail {
                                            available_letters: available_letters.read().clone(),
                                            locale: *ui_locale.read(),
                                            active_letter: letter_filter,
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Detail Drawer
            if let Some(book) = selected_book.read().as_ref() {
                {
                    let convertible = book_service.get_convertible_formats_for_book(book);
                    let custom_vals = custom_column_service
                        .get_book_values(&book.id)
                        .unwrap_or_default();
    rsx! {
                        DetailDrawer {
                            locale: *ui_locale.read(),
                            book: book.clone(),
                            convertible_formats: convertible,
                            connected_devices: connected_devices.read().clone(),
                            on_close: move |_| selected_book.set(None),
                            on_read: actions.on_read,
                            on_delete: actions.on_delete,
                            on_convert: actions.on_convert,
                            on_change_cover: actions.on_change_cover,
                            on_save_metadata: actions.on_save_metadata,
                            on_enrich_metadata: actions.on_enrich_metadata,
                            on_open_translate: move |b| translating_book.set(Some(b)),
                            on_export_to_device: actions.on_export_to_device,
                            can_send_kindle: smtp_config.read().enabled && !smtp_config.read().kindle_email.is_empty(),
                            is_sending_kindle: *is_sending_kindle.read(),
                            on_send_to_kindle: actions.on_send_to_kindle,
                            on_export_file: actions.on_export_file,
                            on_export_notes_md: detail_extra.on_export_notes_md,
                            on_open_epub_editor: move |b| epub_editing_book.set(Some(b)),
                            on_polish_epub: detail_extra.on_polish_epub,
                            custom_columns: custom_columns.read().clone(),
                            custom_values: custom_vals,
                            on_save_custom_value: detail_extra.on_save_custom_value,
                            on_change_status: actions.on_change_book_status,
                            on_attach_format: actions.on_attach_format,
                            on_rate_book: actions.on_rate_book,
                        }

                    }
                }
            }

            if let Some(qv_book) = quick_view_book.read().as_ref() {
                BookQuickView {
                    book: qv_book.clone(),
                    locale: *ui_locale.read(),
                    on_close: move |_| quick_view_book.set(None),
                    on_read: move |b: Book| {
                        if MediaType::Audiobooks.matches_book(&b) && !MediaType::Books.matches_book(&b) {
                            audio_player_book.set(Some(b));
                        } else {
                            actions.on_read.call(b);
                        }
                    },
                    on_open_details: move |b| selected_book.set(Some(b)),
                    on_download: move |b: Book| actions.on_export_file.call((b.id, None)),
                }
            }

            if let Some(request) = pending_confirm.read().clone() {
                components::ConfirmDialog {
                    locale: *ui_locale.read(),
                    request,
                    on_close: move |_| pending_confirm.set(None),
                }
            }

            if *upload_open.read() {
                UploadModal {
                    book_service: book_service.clone(),
                    locale: *ui_locale.read(),
                    opds: opds_access.clone(),
                    on_close: move |_| upload_open.set(false),
                    on_pick_files: actions.on_import,
                    on_pick_folder: actions.on_import_folder,
                    on_imported: move |_| actions.overlay_handlers.on_refresh.call(()),
                }
            }

            if *shortcuts_open.read() {
                div {
                    class: "modal-overlay",
                    onclick: move |_| shortcuts_open.set(false),
                    div {
                        style: "width: min(440px, 92vw); background: var(--bg-surface); border: 1px solid var(--border-active); border-radius: 14px; padding: 20px; box-shadow: 0 24px 64px rgba(0,0,0,0.6); display: flex; flex-direction: column; gap: 12px;",
                        onclick: move |e| e.stop_propagation(),
                        div { style: "display: flex; align-items: center; justify-content: space-between;",
                            h3 { style: "margin: 0; font-size: 16px; font-weight: 700; color: var(--text-primary);", {translate(*ui_locale.read(), "shortcuts.title")} }
                            button {
                                class: "btn btn-icon",
                                onclick: move |_| shortcuts_open.set(false),
                                LucideIcon { kind: IconKind::X, size: 15 }
                            }
                        }
                        for (key_label, desc) in [
                            ("shortcuts.key_palette", "shortcuts.palette"),
                            ("shortcuts.key_space", "shortcuts.quick_view"),
                            ("shortcuts.key_details", "shortcuts.details"),
                            ("shortcuts.key_import", "shortcuts.import"),
                            ("shortcuts.key_enter", "shortcuts.open_reader"),
                            ("shortcuts.key_arrows", "shortcuts.navigate"),
                            ("shortcuts.key_help", "shortcuts.toggle_help"),
                            ("shortcuts.key_escape", "shortcuts.close_window"),
                        ].map(|(k, d)| (translate(*ui_locale.read(), k), translate(*ui_locale.read(), d))) {
                            div {
                                style: "display: flex; align-items: center; justify-content: space-between; padding: 6px 10px; border-radius: 8px; background: var(--bg-primary); border: 1px solid var(--border-subtle); font-size: 12.5px;",
                                span { style: "color: var(--text-secondary);", "{desc}" }
                                kbd {
                                    style: "font-family: monospace; font-size: 11px; padding: 2px 7px; border-radius: 5px; background: var(--bg-surface); border: 1px solid var(--border-subtle); color: var(--accent-primary); font-weight: 700;",
                                    "{key_label}"
                                }
                            }
                        }
                    }
                }
            }

            if let Some(ab_book) = audio_player_book.read().as_ref() {
                AudioMiniPlayer {
                    book: ab_book.clone(),
                    locale: *ui_locale.read(),
                    on_close: move |_| audio_player_book.set(None),
                    on_open_reader: actions.on_read,
                }
            }

            {app_modals::render_app_overlays(overlay_services, overlay_state, actions.overlay_handlers)}
        }

    }
}
