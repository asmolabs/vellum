//! Modale de paramètres et diagnostics de Vellum.

mod ai_section;
mod extras_section;
mod smtp_section;

use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::{
    test_database_connection, translate, translate_fmt, BookService, CatalogFormat, Locale,
    RemoteServerClient,
};
use vellum_domain::{
    default_data_dir, load_connection_profile, save_connection_profile, CloudSyncConfig,
    CloudSyncMode, ConnectionProfile, CustomColumnDefinition, CustomColumnType, PluginDescriptor,
    SmtpConfig,
};

use ai_section::AiSettingsSection;
use extras_section::LibraryToolsSection;
use smtp_section::SmtpSettingsSection;

#[component]
pub fn SettingsModal(
    locale: Locale,
    book_service: Arc<BookService>,
    on_change_locale: EventHandler<Locale>,
    ui_font_size: String,
    on_change_font_size: EventHandler<String>,
    opds: vellum_core::OpdsAccess,
    opds_running: bool,
    opds_enabled: bool,
    on_toggle_opds: EventHandler<bool>,
    on_toggle_opds_lan: EventHandler<bool>,
    litestream_status_text: String,
    plugins: Vec<PluginDescriptor>,
    sync_config: CloudSyncConfig,
    sync_available: bool,
    is_syncing: bool,
    sync_message: Option<String>,
    sync_progress: Option<vellum_core::SyncProgress>,
    smtp_config: SmtpConfig,
    is_testing_smtp: bool,
    smtp_test_message: Option<(bool, String)>,
    custom_columns: Vec<CustomColumnDefinition>,
    on_create_custom_column: EventHandler<(String, String, CustomColumnType)>,
    on_delete_custom_column: EventHandler<String>,
    watch_folder_path: String,
    on_scan_watch_folder: EventHandler<String>,
    on_export_catalog: EventHandler<CatalogFormat>,
    on_sync_now: EventHandler<()>,
    on_sync_full_catalog: EventHandler<()>,
    on_select_folder: EventHandler<()>,
    on_auto_detect_folder: EventHandler<()>,
    on_toggle_auto_download: EventHandler<bool>,
    on_toggle_enabled: EventHandler<bool>,
    on_set_sync_mode: EventHandler<CloudSyncMode>,
    on_save_gdrive_creds: EventHandler<(String, String, String)>,
    on_connect_gdrive: EventHandler<()>,
    on_disconnect_gdrive: EventHandler<()>,
    on_save_smtp: EventHandler<SmtpConfig>,
    on_test_smtp: EventHandler<SmtpConfig>,
    on_upload_to_server: EventHandler<(String, String)>,
    on_close: EventHandler<()>,
) -> Element {
    let opds_url = opds.opds_url();
    let opds_port = opds.port;
    let opds_token = opds.token.clone();
    let opds_lan_enabled = opds.lan_enabled;
    let folder_display = sync_config.sync_folder_path.as_ref().map_or_else(
        || translate(locale, "settings.no_folder").to_string(),
        |p| p.display().to_string(),
    );

    let (sync_badge_text, sync_badge_class) = if sync_available && sync_config.enabled {
        (
            translate(locale, "settings.status_active"),
            "bg-success-20 text-success-fg border-c-success-40",
        )
    } else if sync_available && !sync_config.enabled {
        (
            translate(locale, "settings.status_disabled"),
            "bg-slate-20 text-slate-fg border-c-slate-30",
        )
    } else if sync_config.sync_folder_path.is_some() && !sync_available {
        (
            translate(locale, "settings.status_folder_missing"),
            "bg-warning-20 text-warning-fg border-c-warning-40",
        )
    } else {
        (
            translate(locale, "settings.status_unconfigured"),
            "bg-danger-20 text-danger-fg border-c-danger-30",
        )
    };

    let last_sync_text = sync_config
        .last_synced_at
        .as_deref()
        .unwrap_or_else(|| translate(locale, "settings.never_synced"));

    let mut gdrive_client_id =
        use_signal(|| sync_config.google_client_id.clone().unwrap_or_default());
    let mut gdrive_client_secret =
        use_signal(|| sync_config.google_client_secret.clone().unwrap_or_default());
    let mut gdrive_folder_name = use_signal(|| sync_config.google_drive_folder_name.clone());
    let is_api_mode = sync_config.mode == CloudSyncMode::GoogleDriveApi;
    let connected_label = match sync_config.google_account_email.as_deref() {
        Some(email) => translate_fmt(locale, "settings.gdrive_connected_as", &[("email", email)]),
        None => translate(locale, "settings.gdrive_connected_anon").to_string(),
    };
    let mut active_tab = use_signal(|| "cloud");
    let data_dir = use_hook(default_data_dir);
    let initial_profile = use_hook(|| load_connection_profile(&data_dir));
    let mut db_mode = use_signal(|| {
        if initial_profile
            .server_url
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            "http".to_string()
        } else {
            match initial_profile
                .database_url
                .as_deref()
                .map(str::to_ascii_lowercase)
            {
                Some(ref u) if u.starts_with("postgres://") || u.starts_with("postgresql://") => {
                    "postgres".to_string()
                }
                Some(ref u) if u.starts_with("mysql://") || u.starts_with("mariadb://") => {
                    "mysql".to_string()
                }
                _ => "sqlite".to_string(),
            }
        }
    });
    let mut db_url_input = use_signal(|| initial_profile.database_url.unwrap_or_default());
    let mut db_lib_input = use_signal(|| initial_profile.library_path.unwrap_or_default());
    let mut server_url_input = use_signal(|| initial_profile.server_url.unwrap_or_default());
    let mut server_token_input = use_signal(|| initial_profile.server_token.unwrap_or_default());
    let mut db_status = use_signal(|| None::<(bool, String)>);
    let mut db_testing = use_signal(|| false);

    rsx! {
        div {
            class: "drawer-backdrop",
            onclick: move |_| on_close.call(()),

            div {
                class: "drawer-panel w-min-680-94vw max-h-90vh overflow-y-auto",
                onclick: move |evt| evt.stop_propagation(),

                div { class: "drawer-header",
                    h3 { class: "fs-lg font-bold", "{translate(locale, \"settings.title\")}" }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Barre d'onglets pour aérer les paramètres
                div { class: "flex gap-6 flex-wrap border-b-subtle pb-10",
                    for (tab_id, tab_key) in [
                        ("general", "settings.tab_general"),
                        ("ai", "settings.tab_ai"),
                        ("cloud", "settings.tab_cloud"),
                        ("server", "settings.tab_server"),
                        ("tools", "settings.tab_tools"),
                    ] {
                        button {
                            class: if *active_tab.read() == tab_id { "btn btn-primary" } else { "btn btn-secondary" },
                            class: "fs-sm py-6 px-12",
                            onclick: move |_| active_tab.set(tab_id),
                            "{translate(locale, tab_key)}"
                        }
                    }
                }

                // 0. Langue de l'interface (i18n)
                if *active_tab.read() == "general" {
                div { class: "row justify-between bg-white-3 border-subtle rounded-card py-12 px-16",
                    span { class: "fs-md font-semibold", "{translate(locale, \"settings.language\")}" }
                    div { class: "flex gap-8",
                        for loc in Locale::all().iter().copied() {
                            button {
                                class: if locale == loc { "btn btn-primary" } else { "btn btn-secondary" },
                                class: "fs-sm py-4 px-12",
                                onclick: move |_| on_change_locale.call(loc),
                                "{loc.display_name()}"
                            }
                        }
                    }
                }
                div { class: "row justify-between bg-white-3 border-subtle rounded-card py-12 px-16",
                    span { class: "fs-md font-semibold", "{translate(locale, \"settings.font_size\")}" }
                    div { class: "flex gap-8",
                        for (id, label_key) in [
                            ("small", "settings.font_small"),
                            ("normal", "settings.font_normal"),
                            ("large", "settings.font_large"),
                        ] {
                            {
                                let is_active = ui_font_size == id;
                                let label = translate(locale, label_key);
                                rsx! {
                                    button {
                                        class: if is_active { "btn btn-primary" } else { "btn btn-secondary" },
                                        class: "fs-sm py-4 px-12",
                                        onclick: move |_| on_change_font_size.call(id.to_string()),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
                }

                if *active_tab.read() == "ai" {
                    AiSettingsSection {
                        locale,
                        book_service: book_service.clone(),
                    }
                }

                // 1. Synchronisation Google Drive Multi-Postes
                if *active_tab.read() == "cloud" {
                div { class: "stack gap-12 bg-info-4 border-info-20 rounded-xl p-16",
                    div { class: "row justify-between",
                        div { class: "row gap-8",
                            span { class: "fs-lg", "☁️" }
                            span { class: "font-bold fs-base text-info-fg-soft", {translate(locale, "settings.sync_title")} }
                        }
                        span {
                            class: "format-pill {sync_badge_class}",
                            "{sync_badge_text}"
                        }
                    }

                    p { class: "fs-sm text-secondary leading-1-5",
                        {translate(locale, "settings.sync_desc")}
                    }

                    // Mode de connexion Google Drive (API directe vs Dossier local)
                    div { class: "stack gap-6",
                        span { class: "fs-sm font-semibold text-secondary", {translate(locale, "settings.sync_mode_label")} }
                        div { class: "flex gap-8",
                            button {
                                class: if is_api_mode { "btn btn-primary" } else { "btn btn-secondary" },
                                class: "flex-1 fs-xs py-6 px-10",
                                onclick: move |_| on_set_sync_mode.call(CloudSyncMode::GoogleDriveApi),
                                {translate(locale, "settings.sync_mode_api")}
                            }
                            button {
                                class: if !is_api_mode { "btn btn-primary" } else { "btn btn-secondary" },
                                class: "flex-1 fs-xs py-6 px-10",
                                onclick: move |_| on_set_sync_mode.call(CloudSyncMode::GoogleDriveFolder),
                                {translate(locale, "settings.sync_mode_folder")}
                            }
                        }
                    }

                    if is_api_mode {
                        div { class: "stack gap-8 bg-black-25 rounded-lg border-subtle py-10 px-12",
                            div { class: "stack gap-4",
                                span { class: "fs-xs font-semibold text-secondary", {translate(locale, "settings.gdrive_client_id")} }
                                input {
                                    class: "input fs-xs font-mono",
                                    placeholder: "123456789-xxxx.apps.googleusercontent.com",
                                    value: "{gdrive_client_id}",
                                    oninput: move |evt| gdrive_client_id.set(evt.value()),
                                }
                            }
                            div { class: "flex gap-8",
                                div { class: "stack flex-1 gap-4",
                                    span { class: "fs-xs font-semibold text-secondary", {translate(locale, "settings.gdrive_client_secret")} }
                                    input {
                                        class: "input fs-xs font-mono",
                                        r#type: "password",
                                        placeholder: "GOCSPX-...",
                                        value: "{gdrive_client_secret}",
                                        oninput: move |evt| gdrive_client_secret.set(evt.value()),
                                    }
                                }
                                div { class: "stack w-160 gap-4",
                                    span { class: "fs-xs font-semibold text-secondary", {translate(locale, "settings.gdrive_folder_name")} }
                                    input {
                                        class: "input fs-xs",
                                        placeholder: "Vellum",
                                        value: "{gdrive_folder_name}",
                                        oninput: move |evt| gdrive_folder_name.set(evt.value()),
                                    }
                                }
                            }
                            div { class: "row justify-between gap-8 mt-2",
                                div { class: "row gap-8",
                                    button {
                                        class: "btn btn-secondary fs-xs py-6 px-10",
                                        onclick: move |_| {
                                            on_save_gdrive_creds.call((
                                                gdrive_client_id.read().clone(),
                                                gdrive_client_secret.read().clone(),
                                                gdrive_folder_name.read().clone(),
                                            ));
                                        },
                                        {translate(locale, "settings.gdrive_save_creds")}
                                    }
                                    button {
                                        class: "btn btn-primary fs-xs py-6 px-12",
                                        disabled: gdrive_client_id.read().trim().is_empty(),
                                        onclick: move |_| {
                                            on_save_gdrive_creds.call((
                                                gdrive_client_id.read().clone(),
                                                gdrive_client_secret.read().clone(),
                                                gdrive_folder_name.read().clone(),
                                            ));
                                            on_connect_gdrive.call(());
                                        },
                                        {translate(locale, "settings.gdrive_connect")}
                                    }
                                    if sync_available {
                                        button {
                                            class: "btn btn-secondary fs-xs text-danger-fg py-6 px-10",
                                            onclick: move |_| on_disconnect_gdrive.call(()),
                                            {translate(locale, "settings.gdrive_disconnect")}
                                        }
                                    }
                                }
                                if sync_available {
                                    span { class: "fs-xs text-success-fg", "{connected_label}" }
                                }
                            }
                            p { class: "fs-xs muted leading-1-4 m-0",
                                {translate(locale, "settings.gdrive_help")}
                            }
                        }
                    } else {
                        // Emplacement du dossier Drive local
                        div { class: "stack gap-6",
                            span { class: "fs-sm font-semibold text-secondary", {translate(locale, "settings.sync_folder_label")} }
                            div { class: "row gap-8",
                                div {
                                    class: "flex-1 fs-xs bg-black-40 rounded-md font-mono overflow-hidden text-ellipsis nowrap border-subtle py-8 px-12",
                                    title: "{folder_display}",
                                    "{folder_display}"
                                }
                                button {
                                    class: "btn btn-secondary fs-xs nowrap py-6 px-10",
                                    onclick: move |_| on_select_folder.call(()),
                                    {translate(locale, "settings.choose_folder")}
                                }
                                button {
                                    class: "btn btn-secondary fs-xs nowrap py-6 px-10",
                                    title: translate(locale, "settings.auto_detect_tooltip"),
                                    onclick: move |_| on_auto_detect_folder.call(()),
                                    {translate(locale, "settings.auto_detect_btn")}
                                }
                            }
                        }
                    }

                    // Options de synchronisation
                    div { class: "stack gap-8 border-t-white-6 pt-8 mt-4",
                        label { class: "row gap-10 pointer fs-sm",
                            input {
                                r#type: "checkbox",
                                checked: sync_config.enabled,
                                onchange: move |evt| on_toggle_enabled.call(evt.value() == "true"),
                            }
                            span { class: "font-medium", {translate(locale, "settings.sync_enable")} }
                        }

                        label { class: "row gap-10 pointer fs-sm",
                            input {
                                r#type: "checkbox",
                                checked: sync_config.auto_download_books,
                                onchange: move |evt| on_toggle_auto_download.call(evt.value() == "true"),
                            }
                            div { class: "stack",
                                span { class: "font-medium", {translate(locale, "settings.sync_auto_download")} }
                                span { class: "fs-xs muted", {translate(locale, "settings.sync_auto_download_desc")} }
                            }
                        }
                    }

                    // Message d'état et barre de progression de synchronisation
                    if is_syncing || sync_message.is_some() {
                        div {
                            class: "stack gap-6 fs-sm rounded-md bg-indigo-15 border-indigo-30 text-indigo-fg-light py-8 px-12",
                            if let Some(msg) = sync_message.as_ref() {
                                span { "{msg}" }
                            }
                            if is_syncing {
                                {
                                    let (pct, is_det, item_opt, counts_opt) = match sync_progress.as_ref() {
                                        Some(p) if p.total > 0 => {
                                            let pct = ((p.done.min(p.total) as f64 / p.total as f64) * 100.0).round() as u32;
                                            let counts = translate_fmt(
                                                locale,
                                                "actions.sync_counts",
                                                &[
                                                    ("uploaded", &p.uploaded.to_string()),
                                                    ("downloaded", &p.downloaded.to_string()),
                                                ],
                                            );
                                            (pct, true, p.current_item.clone(), Some(counts))
                                        }
                                        Some(p) => (0, false, p.current_item.clone(), None),
                                        None => (0, false, None, None),
                                    };
                                    rsx! {
                                        div { class: "progress-track mt-2",
                                            if is_det {
                                                div { class: "progress-bar", style: "width: {pct}%;" }
                                            } else {
                                                div { class: "progress-bar sync-progress-indeterminate" }
                                            }
                                        }
                                        if item_opt.is_some() || counts_opt.is_some() {
                                            div { class: "row justify-between gap-8 fs-xs muted",
                                                span { class: "truncate",
                                                    {item_opt.unwrap_or_default()}
                                                }
                                                span { class: "nowrap",
                                                    if let Some(c) = counts_opt { "{c}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Actions & Pied du bloc Sync
                    div { class: "row justify-between fs-xs muted mt-4 gap-8",
                        div { class: "stack gap-2",
                            span { {translate_fmt(locale, "settings.sync_client", &[("name", &sync_config.client_name), ("id", &sync_config.client_id)])} }
                            span { {translate_fmt(locale, "settings.sync_last", &[("date", last_sync_text)])} }
                        }
                        div { class: "row gap-8",
                            button {
                                class: "btn btn-secondary fs-sm py-6 px-12 nowrap",
                                disabled: is_syncing || !sync_available,
                                title: translate(locale, "settings.sync_full_catalog_tooltip"),
                                onclick: move |_| on_sync_full_catalog.call(()),
                                {translate(locale, "settings.sync_full_catalog")}
                            }
                            button {
                                class: "btn btn-primary fs-sm gap-6 py-6 px-14 nowrap",
                                disabled: is_syncing || !sync_available,
                                onclick: move |_| on_sync_now.call(()),
                                span { if is_syncing { "⏳" } else { "🔄" } }
                                span { {if is_syncing { translate(locale, "settings.sync_in_progress") } else { translate(locale, "settings.sync_now") }} }
                            }
                        }
                    }
                }

                // 4. Litestream
                div { class: "stack gap-8 bg-white-3 border-subtle rounded-card p-14",
                    div { class: "row justify-between",
                        span { class: "font-semibold fs-md", {translate(locale, "settings.litestream_title")} }
                        span { class: "format-pill", "WAL STREAM" }
                    }
                    p { class: "fs-sm text-secondary",
                        {translate(locale, "settings.litestream_desc")}
                    }
                    div { class: "fs-sm muted",
                        {translate_fmt(locale, "settings.litestream_status", &[("status", &litestream_status_text)])}
                    }
                }
                }

                if *active_tab.read() == "server" {
                // 0. Base de données (Standalone SQLite ou Serveur PostgreSQL / MySQL)
                div { style: "display: flex; flex-direction: column; gap: 10px; padding: 14px; background: rgba(99, 102, 241, 0.05); border: 1px solid rgba(99, 102, 241, 0.25); border-radius: 10px;",
                    div { style: "display: flex; justify-content: space-between; align-items: center;",
                        span { style: "font-weight: 600; font-size: 13px;", "🗄️ Base de données (Standalone / Serveur)" }
                        span { class: "format-pill", "{db_mode.read().to_uppercase()}" }
                    }
                    p { style: "font-size: 12px; color: var(--text-secondary);",
                        "Utilisez SQLite en local (standalone) ou connectez l'application à un serveur PostgreSQL / MySQL."
                    }
                    div { style: "display: flex; gap: 6px; flex-wrap: wrap;",
                        for (id, label) in [
                            ("sqlite", "SQLite (Standalone)"),
                            ("http", "Serveur Vellum (API HTTP)"),
                            ("postgres", "PostgreSQL"),
                            ("mysql", "MySQL / MariaDB"),
                        ] {
                            {
                                let active = *db_mode.read() == id;
                                rsx! {
                                    button {
                                        class: if active { "btn btn-primary" } else { "btn btn-secondary" },
                                        style: "font-size: 12px; padding: 5px 10px;",
                                        onclick: move |_| {
                                            db_mode.set(id.to_string());
                                            db_status.set(None);
                                            if id == "postgres" && db_url_input.read().trim().is_empty() {
                                                db_url_input.set("postgres://vellum:vellum@127.0.0.1:5432/vellum".to_string());
                                            } else if id == "mysql" && db_url_input.read().trim().is_empty() {
                                                db_url_input.set("mysql://vellum:vellum@127.0.0.1:3306/vellum".to_string());
                                            } else if id == "http" && server_url_input.read().trim().is_empty() {
                                                server_url_input.set("http://127.0.0.1:8080".to_string());
                                            }
                                        },
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                    if *db_mode.read() == "http" {
                        div { style: "display: flex; flex-direction: column; gap: 6px;",
                            input {
                                r#type: "text",
                                class: "input",
                                value: "{server_url_input}",
                                placeholder: "http://mon-serveur:8080",
                                style: "font-family: monospace; font-size: 12px;",
                                oninput: move |e| server_url_input.set(e.value()),
                            }
                            input {
                                r#type: "password",
                                class: "input",
                                value: "{server_token_input}",
                                placeholder: "Token API (VELLUM_OPDS_TOKEN, optionnel)",
                                style: "font-size: 12px;",
                                oninput: move |e| server_token_input.set(e.value()),
                            }
                        }
                    } else if *db_mode.read() != "sqlite" {
                        div { style: "display: flex; flex-direction: column; gap: 6px;",
                            input {
                                r#type: "text",
                                class: "input",
                                value: "{db_url_input}",
                                placeholder: "postgres://user:pass@host:5432/vellum",
                                style: "font-family: monospace; font-size: 12px;",
                                oninput: move |e| db_url_input.set(e.value()),
                            }
                            input {
                                r#type: "text",
                                class: "input",
                                value: "{db_lib_input}",
                                placeholder: "Dossier bibliothèque partagé / NAS (optionnel)",
                                style: "font-size: 12px;",
                                oninput: move |e| db_lib_input.set(e.value()),
                            }
                        }
                    }
                    div { style: "display: flex; gap: 8px; align-items: center; flex-wrap: wrap;",
                        if *db_mode.read() == "http" {
                            button {
                                class: "btn btn-secondary",
                                style: "font-size: 12px; padding: 5px 12px;",
                                disabled: *db_testing.read(),
                                onclick: move |_| {
                                    let url = server_url_input.read().trim().to_string();
                                    let tok = server_token_input.read().trim().to_string();
                                    if url.is_empty() {
                                        db_status.set(Some((false, "URL serveur vide.".to_string())));
                                        return;
                                    }
                                    db_testing.set(true);
                                    db_status.set(None);
                                    spawn(async move {
                                        let res = tokio::task::spawn_blocking(move || {
                                            let client = RemoteServerClient::new(&url, Some(tok))?;
                                            client.test_health()?;
                                            let books = client.fetch_books()?;
                                            Ok::<_, vellum_domain::VellumError>(books.len())
                                        })
                                        .await;
                                        db_testing.set(false);
                                        match res {
                                            Ok(Ok(count)) => {
                                                db_status.set(Some((true, format!("Serveur Vellum joignable ({count} livre(s) dans le catalogue)."))));
                                            }
                                            Ok(Err(e)) => {
                                                db_status.set(Some((false, format!("Échec connexion : {e}"))));
                                            }
                                            Err(e) => {
                                                db_status.set(Some((false, format!("Erreur : {e}"))));
                                            }
                                        }
                                    });
                                },
                                if *db_testing.read() { "Test..." } else { "Tester la connexion" }
                            }
                            button {
                                class: "btn btn-secondary",
                                style: "font-size: 12px; padding: 5px 12px;",
                                onclick: move |_| {
                                    let url = server_url_input.read().trim().to_string();
                                    let tok = server_token_input.read().trim().to_string();
                                    if url.is_empty() {
                                        db_status.set(Some((false, "URL serveur vide.".to_string())));
                                        return;
                                    }
                                    db_status.set(Some((true, "Envoi de la bibliothèque locale en cours...".to_string())));
                                    on_upload_to_server.call((url, tok));
                                },
                                "📤 Envoyer ma bibliothèque locale"
                            }
                        } else if *db_mode.read() != "sqlite" {
                            button {
                                class: "btn btn-secondary",
                                style: "font-size: 12px; padding: 5px 12px;",
                                disabled: *db_testing.read(),
                                onclick: move |_| {
                                    let url = db_url_input.read().trim().to_string();
                                    if url.is_empty() {
                                        db_status.set(Some((false, "URL de connexion vide.".to_string())));
                                        return;
                                    }
                                    db_testing.set(true);
                                    db_status.set(None);
                                    spawn(async move {
                                        let res = tokio::task::spawn_blocking(move || test_database_connection(&url)).await;
                                        db_testing.set(false);
                                        match res {
                                            Ok(Ok(count)) => {
                                                db_status.set(Some((true, format!("Connexion réussie ({count} livre(s) en base)."))));
                                            }
                                            Ok(Err(e)) => {
                                                db_status.set(Some((false, format!("Échec connexion : {e}"))));
                                            }
                                            Err(e) => {
                                                db_status.set(Some((false, format!("Erreur : {e}"))));
                                            }
                                        }
                                    });
                                },
                                if *db_testing.read() { "Test..." } else { "Tester la connexion" }
                            }
                        }
                        button {
                            class: "btn btn-primary",
                            style: "font-size: 12px; padding: 5px 12px;",
                            onclick: {
                                let dir = data_dir.clone();
                                move |_| {
                                    let mode = db_mode.read().clone();
                                    let profile = if mode == "sqlite" {
                                        ConnectionProfile::default()
                                    } else if mode == "http" {
                                        let url = server_url_input.read().trim().to_string();
                                        let tok = server_token_input.read().trim().to_string();
                                        ConnectionProfile {
                                            database_url: None,
                                            library_path: None,
                                            server_url: if url.is_empty() { None } else { Some(url) },
                                            server_token: if tok.is_empty() { None } else { Some(tok) },
                                        }
                                    } else {
                                        let url = db_url_input.read().trim().to_string();
                                        let lib = db_lib_input.read().trim().to_string();
                                        ConnectionProfile {
                                            database_url: if url.is_empty() { None } else { Some(url) },
                                            library_path: if lib.is_empty() { None } else { Some(lib) },
                                            server_url: None,
                                            server_token: None,
                                        }
                                    };
                                    match save_connection_profile(&dir, &profile) {
                                        Ok(()) => {
                                            db_status.set(Some((true, "Enregistré — redémarrez Vellum pour appliquer.".to_string())));
                                        }
                                        Err(e) => {
                                            db_status.set(Some((false, format!("Erreur sauvegarde : {e}"))));
                                        }
                                    }
                                }
                            },
                            "Enregistrer"
                        }
                    }
                    if let Some((ok, ref msg)) = *db_status.read() {
                        div {
                            style: if ok {
                                "font-size: 12px; color: var(--success-fg);"
                            } else {
                                "font-size: 12px; color: var(--danger-fg);"
                            },
                            "{msg}"
                        }
                    }
                }

                // 2. Envoi sans-fil Kindle (Send-to-Kindle via SMTP)
                SmtpSettingsSection {
                    locale,
                    smtp_config,
                    is_testing_smtp,
                    smtp_test_message,
                    on_save_smtp,
                    on_test_smtp,
                }

                // 3. Serveur OPDS
                div { class: "stack gap-8 bg-white-3 border-subtle rounded-card p-14",
                    div { class: "row justify-between",
                        span { class: "font-semibold fs-md", {translate(locale, "settings.opds_title")} }
                        span {
                            class: "format-pill",
                            class: if opds_running { "bg-success-20 text-success-fg border-c-success-40" } else { "bg-danger-20 text-danger-fg" },
                            {if opds_running { translate(locale, "settings.status_active") } else { translate(locale, "settings.status_stopped") }}
                        }
                    }
                    p { class: "fs-sm text-secondary",
                        {translate(locale, "settings.opds_desc")}
                    }
                    div { class: "row justify-between fs-sm bg-black-30 rounded-md font-mono py-8 px-12",
                        span { "{opds_url}" }
                        span { class: "text-accent", "Port {opds_port}" }
                    }
                    div { class: "row justify-between gap-8 fs-sm bg-black-30 rounded-md font-mono py-8 px-12",
                        span { {translate(locale, "settings.opds_token")} }
                        span { class: "select-all text-accent", "{opds_token}" }
                    }
                    label { class: "row gap-10 pointer fs-sm mt-2",
                        input {
                            r#type: "checkbox",
                            checked: opds_lan_enabled,
                            onchange: move |evt| on_toggle_opds_lan.call(evt.value() == "true"),
                        }
                        span { class: "font-medium", {translate(locale, "settings.opds_lan")} }
                        span { class: "fs-xs muted", {translate(locale, "settings.opds_restart_hint")} }
                    }
                    label { class: "row gap-10 pointer fs-sm mt-2",
                        input {
                            r#type: "checkbox",
                            checked: opds_enabled,
                            onchange: move |evt| on_toggle_opds.call(evt.value() == "true"),
                        }
                        span { class: "font-medium", {translate(locale, "settings.opds_enable")} }
                        span { class: "fs-xs muted", {translate(locale, "settings.opds_restart_hint")} }
                    }
                }
                }

                if *active_tab.read() == "tools" {
                LibraryToolsSection {
                    locale,
                    custom_columns,
                    on_create_custom_column,
                    on_delete_custom_column,
                    watch_folder_path,
                    on_scan_watch_folder,
                    on_export_catalog,
                }

                // 5. Plugins
                div { class: "stack gap-8",
                    div {
                        class: "sidebar-section-title",
                        {
                            let p_count = plugins.len().to_string();
                            translate_fmt(locale, "settings.plugins_title", &[("count", &p_count)])
                        }
                    }
                    div { class: "stack gap-6 max-h-200 overflow-y-auto",
                        for p in plugins.iter() {
                            div {
                                class: "row justify-between bg-white-2 border-subtle rounded-lg fs-sm py-8 px-12",
                                div { class: "stack",
                                    span { class: "font-semibold", "{p.name}" }
                                    span { class: "fs-2xs muted", "{p.id} • v{p.version}" }
                                }
                                span { class: "format-pill", "{p.type_string()}" }
                            }
                        }
                    }
                }
                }
            }
        }
    }
}
