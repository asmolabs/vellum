use crate::components::header::VELLUM_LOGO_DATA_URI;
use crate::components::{IconKind, LucideIcon};
use crate::state::{FilterStatus, MediaType, ViewMode};
use dioxus::prelude::*;
use vellum_core::{translate, ConnectedDevice, Locale};
use vellum_domain::{DeviceKind, ReadingStats, VirtualLibrary};

#[component]
pub fn Sidebar(
    locale: Locale,
    mut current_filter: Signal<FilterStatus>,
    mut media_type: Signal<MediaType>,
    mut view_mode: Signal<ViewMode>,
    mut sidebar_collapsed: Signal<bool>,
    mut search_query: Signal<String>,
    on_open_palette: EventHandler<()>,
    on_open_content_search: EventHandler<()>,
    mut selected_tag: Signal<Option<String>>,
    mut selected_series: Signal<Option<String>>,
    media_counts: (usize, usize, usize),
    tags_counts: Vec<(String, usize)>,
    series_counts: Vec<(String, usize)>,
    virtual_libraries: Vec<VirtualLibrary>,
    active_virtual_library_id: Signal<Option<String>>,
    on_create_virtual_library: EventHandler<(String, String)>,
    on_delete_virtual_library: EventHandler<String>,
    stats: Option<ReadingStats>,
    on_open_stats: EventHandler<()>,
    ui_theme: String,
    on_change_theme: EventHandler<String>,
    ui_font_size: String,
    on_change_font_size: EventHandler<String>,
    connected_devices: Vec<ConnectedDevice>,
    sync_available: bool,
    is_syncing: bool,
    on_import: EventHandler<()>,
    on_import_calibre: EventHandler<()>,
    on_open_audit: EventHandler<()>,
    on_open_import_rules: EventHandler<()>,
    on_open_bulk_regex: EventHandler<()>,
    on_open_bracket_series: EventHandler<()>,
    on_open_bracket_titles: EventHandler<()>,
    on_detect_languages: EventHandler<()>,
    on_open_device_manager: EventHandler<()>,
    on_open_news: EventHandler<()>,
    on_open_web_companion: EventHandler<()>,
    on_sync_device: EventHandler<DeviceKind>,
    #[props(default)] on_eject_device: Option<EventHandler<(DeviceKind, std::path::PathBuf)>>,
    on_sync_cloud: EventHandler<()>,
    on_open_settings: EventHandler<()>,
) -> Element {
    let mut show_new_vl = use_signal(|| false);
    let mut new_vl_name = use_signal(String::new);
    let mut new_vl_query = use_signal(String::new);
    let mut show_series = use_signal(|| false);
    let mut show_tags = use_signal(|| false);
    let mut tools_open = use_signal(|| false);
    let collapsed = *sidebar_collapsed.read();
    let cur_view = *view_mode.read();

    let filters = [
        (FilterStatus::All, IconKind::Library),
        (FilterStatus::Reading, IconKind::BookOpen),
        (FilterStatus::Finished, IconKind::CheckCircle),
        (FilterStatus::ToRead, IconKind::Bookmark),
    ];

    if collapsed {
        return rsx! {
            aside {
                class: "sidebar",
                style: "width: 58px; min-width: 58px; padding: 12px 6px; align-items: center; gap: 8px;",
                button {
                    style: "width: 36px; height: 36px; border-radius: 9px; border: 1px solid var(--border-subtle); background: var(--bg-card); padding: 0; display: flex; align-items: center; justify-content: center; cursor: pointer;",
                    title: "Vellum",
                    onclick: move |_| sidebar_collapsed.set(false),
                    img {
                        src: "{*VELLUM_LOGO_DATA_URI}",
                        alt: "Vellum",
                        style: "width: 24px; height: 24px; border-radius: 6px; object-fit: contain;",
                    }
                }
                button {
                    class: "btn btn-icon",
                    style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                    title: translate(locale, "header.command_palette"),
                    onclick: move |_| on_open_palette.call(()),
                    LucideIcon { kind: IconKind::Search, size: 18 }
                }
                button {
                    class: if cur_view == ViewMode::Home { "btn btn-primary" } else { "btn btn-icon" },
                    style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                    title: translate(locale, "toolbar.view_home"),
                    onclick: move |_| view_mode.set(ViewMode::Home),
                    LucideIcon { kind: IconKind::Home, size: 18 }
                }
                div { style: "width: 28px; height: 1px; background: var(--border-subtle); margin: 4px 0;" }
                for (mt, icon_kind) in [
                    (MediaType::Books, IconKind::BookOpen),
                    (MediaType::Audiobooks, IconKind::Headphones),
                    (MediaType::Comics, IconKind::Image),
                ] {
                    {
                        let is_active = cur_view != ViewMode::Home && *media_type.read() == mt;
                        let label = translate(locale, mt.i18n_key());
                        rsx! {
                            button {
                                class: if is_active { "btn btn-primary" } else { "btn btn-icon" },
                                style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                                title: "{label}",
                                onclick: move |_| {
                                    media_type.set(mt);
                                    current_filter.set(FilterStatus::All);
                                    selected_tag.set(None);
                                    selected_series.set(None);
                                    if matches!(*view_mode.read(), ViewMode::Home | ViewMode::Authors | ViewMode::Series | ViewMode::History) {
                                        view_mode.set(ViewMode::Grid);
                                    }
                                },
                                LucideIcon { kind: icon_kind, size: 18 }
                            }
                        }
                    }
                }
                div { style: "width: 28px; height: 1px; background: var(--border-subtle); margin: 4px 0;" }
                for (f, icon_kind) in filters.iter().copied() {
                    {
                        let is_active = cur_view != ViewMode::Home && *current_filter.read() == f && selected_series.read().is_none() && selected_tag.read().is_none();
                        let label = translate(locale, f.i18n_key());
                        rsx! {
                            button {
                                class: if is_active { "btn btn-primary" } else { "btn btn-icon" },
                                style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                                title: "{label}",
                                onclick: move |_| {
                                    current_filter.set(f);
                                    selected_tag.set(None);
                                    selected_series.set(None);
                                    if *view_mode.read() == ViewMode::Home {
                                        view_mode.set(ViewMode::Grid);
                                    }
                                },
                                LucideIcon { kind: icon_kind, size: 18 }
                            }
                        }
                    }
                }
                div { style: "flex: 1;" }
                button {
                    class: "btn btn-primary",
                    style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                    title: translate(locale, "action.import"),
                    onclick: move |_| on_import.call(()),
                    LucideIcon { kind: IconKind::Plus, size: 18 }
                }
                button {
                    class: "btn btn-icon",
                    style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                    title: translate(locale, "sidebar.stats_tooltip"),
                    onclick: move |_| on_open_stats.call(()),
                    LucideIcon { kind: IconKind::BarChart, size: 18 }
                }
                button {
                    class: "btn btn-icon",
                    style: "width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; justify-content: center;",
                    title: translate(locale, "header.settings_tooltip"),
                    onclick: move |_| on_open_settings.call(()),
                    LucideIcon { kind: IconKind::Settings, size: 18 }
                }
            }
        };
    }

    rsx! {
        aside { class: "sidebar",
            // Brand Header (BookOrbit AppSidebar header)
            div {
                style: "display: flex; align-items: center; justify-content: space-between; padding: 2px 4px 10px; border-bottom: 1px solid var(--border-subtle);",
                div {
                    style: "display: flex; align-items: center; gap: 10px; cursor: pointer;",
                    onclick: move |_| view_mode.set(ViewMode::Home),
                    img {
                        src: "{*VELLUM_LOGO_DATA_URI}",
                        alt: "Vellum",
                        style: "width: 30px; height: 30px; border-radius: 8px; object-fit: contain;",
                    }
                    span { class: "logo-text",
                        "Vellum"
                    }
                }
                button {
                    class: "btn btn-icon",
                    style: "width: 28px; height: 28px; border: none; background: transparent;",
                    title: "Replier",
                    onclick: move |_| sidebar_collapsed.set(true),
                    LucideIcon { kind: IconKind::PanelLeft, size: 15 }
                }
            }

            // Recherche globale dans la sidebar façon BookOrbit (⌘K + recherche plein texte)
            div { style: "display: flex; align-items: center; gap: 6px;",
                button {
                    class: "nav-item",
                    style: "flex: 1; background: var(--bg-card); border: 1px solid var(--border-subtle); border-radius: 8px; padding: 6px 10px; cursor: pointer; color: var(--text-secondary);",
                    onclick: move |_| on_open_palette.call(()),
                    span { style: "display: flex; align-items: center; gap: 8px; font-size: 13px;",
                        LucideIcon { kind: IconKind::Search, size: 15 }
                        span { "{translate(locale, \"action.search\")}" }
                    }
                    span {
                        style: "font-family: monospace; font-size: 10px; padding: 1px 5px; border-radius: 4px; background: var(--bg-primary); border: 1px solid var(--border-subtle); color: var(--text-muted);",
                        "⌘K"
                    }
                }
                button {
                    class: "btn btn-icon",
                    style: "width: 32px; height: 32px; border-radius: 8px; background: var(--bg-card); border: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: center;",
                    title: translate(locale, "header.content_search_tooltip"),
                    onclick: move |_| on_open_content_search.call(()),
                    LucideIcon { kind: IconKind::BookOpen, size: 14 }
                }
            }
            if !search_query.read().is_empty() {
                div {
                    style: "display: flex; align-items: center; justify-content: space-between; padding: 4px 8px; border-radius: 6px; background: var(--accent-glow); border: 1px solid var(--border-active); font-size: 11px; color: var(--accent-primary);",
                    span { style: "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;", "\"{search_query}\"" }
                    button {
                        style: "background: none; border: none; color: inherit; cursor: pointer; padding: 0 4px;",
                        onclick: move |_| search_query.set(String::new()),
                        "✕"
                    }
                }
            }

            // Zone 1 : Primary (épinglé en haut comme dans BookOrbit)
            div {
                div {
                    class: if cur_view == ViewMode::Home { "nav-item active" } else { "nav-item" },
                    onclick: move |_| view_mode.set(ViewMode::Home),
                    span { style: "display: flex; align-items: center; gap: 8px;",
                        LucideIcon { kind: IconKind::LayoutDashboard, size: 15 }
                        span { "{translate(locale, \"toolbar.view_home\").trim_start_matches(\"🏠 \")}" }
                    }
                }
            }

            // Zone 2 : Bibliothèques (séparation Livres, Audio, Comics comme dans BookOrbit)
            div { style: "border-top: 1px solid var(--border-subtle); padding-top: 10px;",
                div { class: "sidebar-section-title", "{translate(locale, \"nav.libraries\")}" }
                nav { class: "nav-list",
                    for (mt, icon_kind, count) in [
                        (MediaType::Books, IconKind::BookOpen, media_counts.0),
                        (MediaType::Audiobooks, IconKind::Headphones, media_counts.1),
                        (MediaType::Comics, IconKind::Image, media_counts.2),
                    ] {
                        {
                            let is_active = matches!(cur_view, ViewMode::Grid | ViewMode::Table | ViewMode::TableCarousel)
                                && *media_type.read() == mt
                                && *current_filter.read() == FilterStatus::All
                                && selected_series.read().is_none()
                                && selected_tag.read().is_none();
                            rsx! {
                                div {
                                    class: if is_active { "nav-item active" } else { "nav-item" },
                                    onclick: move |_| {
                                        media_type.set(mt);
                                        current_filter.set(FilterStatus::All);
                                        selected_tag.set(None);
                                        selected_series.set(None);
                                        view_mode.set(ViewMode::Grid);
                                    },
                                    span { style: "display: flex; align-items: center; gap: 8px;",
                                        LucideIcon { kind: icon_kind, size: 15 }
                                        span { "{translate(locale, mt.i18n_key())}" }
                                    }
                                    span { class: "nav-badge", "{count}" }
                                }
                            }
                        }
                    }
                }
            }

            // Zone 3 : Parcourir (Tout, Séries, Auteurs)
            div { style: "border-top: 1px solid var(--border-subtle); padding-top: 10px;",
                div { class: "sidebar-section-title", "{translate(locale, \"nav.browse\")}" }
                nav { class: "nav-list",
                    div {
                        class: if matches!(cur_view, ViewMode::Grid | ViewMode::Table | ViewMode::TableCarousel) && *media_type.read() == MediaType::All && *current_filter.read() == FilterStatus::All && selected_series.read().is_none() && selected_tag.read().is_none() { "nav-item active" } else { "nav-item" },
                        onclick: move |_| {
                            media_type.set(MediaType::All);
                            current_filter.set(FilterStatus::All);
                            selected_tag.set(None);
                            selected_series.set(None);
                            view_mode.set(ViewMode::Grid);
                        },
                        span { style: "display: flex; align-items: center; gap: 8px;",
                            LucideIcon { kind: IconKind::Library, size: 15 }
                            span { "{translate(locale, \"nav.all_books\")}" }
                        }
                        if let Some(ref s) = stats {
                            span { class: "nav-badge", "{s.total_books}" }
                        }
                    }
                    div {
                        class: if cur_view == ViewMode::Series { "nav-item active" } else { "nav-item" },
                        onclick: move |_| view_mode.set(ViewMode::Series),
                        span { style: "display: flex; align-items: center; gap: 8px;",
                            LucideIcon { kind: IconKind::Layers, size: 15 }
                            span { "{translate(locale, \"nav.series\")}" }
                        }
                        span { class: "nav-badge", "{series_counts.len()}" }
                    }
                    div {
                        class: if cur_view == ViewMode::Authors { "nav-item active" } else { "nav-item" },
                        onclick: move |_| view_mode.set(ViewMode::Authors),
                        span { style: "display: flex; align-items: center; gap: 8px;",
                            LucideIcon { kind: IconKind::Users, size: 15 }
                            span { "{translate(locale, \"nav.authors\")}" }
                        }
                    }
                }
            }

            // Zone 3 : Lecture (En cours, Terminés, À lire, Historique, Statistiques)
            div { style: "border-top: 1px solid var(--border-subtle); padding-top: 10px;",
                div { class: "sidebar-section-title", "{translate(locale, \"nav.reading_zone\")}" }
                nav { class: "nav-list",
                    for (f, icon_kind) in filters.iter().copied().skip(1) {
                        {
                            let is_active = matches!(cur_view, ViewMode::Grid | ViewMode::Table | ViewMode::TableCarousel) && *current_filter.read() == f && selected_series.read().is_none() && selected_tag.read().is_none();
                            let filter_label = translate(locale, f.i18n_key());
                            let count_label = match (f, &stats) {
                                (FilterStatus::Reading, Some(s)) => format!("{}", s.in_progress_books),
                                (FilterStatus::Finished, Some(s)) => format!("{}", s.finished_books),
                                (FilterStatus::ToRead, Some(s)) => format!("{}", s.total_books.saturating_sub(s.in_progress_books + s.finished_books)),
                                _ => "-".to_string(),
                            };

                            rsx! {
                                div {
                                    class: if is_active { "nav-item active" } else { "nav-item" },
                                    onclick: move |_| {
                                        current_filter.set(f);
                                        selected_tag.set(None);
                                        selected_series.set(None);
                                        view_mode.set(ViewMode::Grid);
                                    },
                                    span { style: "display: flex; align-items: center; gap: 8px;",
                                        LucideIcon { kind: icon_kind, size: 15 }
                                        span { "{filter_label}" }
                                    }
                                    span { class: "nav-badge", "{count_label}" }
                                }
                            }
                        }
                    }
                    div {
                        class: if cur_view == ViewMode::History { "nav-item active" } else { "nav-item" },
                        onclick: move |_| view_mode.set(ViewMode::History),
                        span { style: "display: flex; align-items: center; gap: 8px;",
                            LucideIcon { kind: IconKind::History, size: 15 }
                            span { "{translate(locale, \"nav.history\")}" }
                        }
                    }
                    div {
                        class: if cur_view == ViewMode::Annotations { "nav-item active" } else { "nav-item" },
                        onclick: move |_| view_mode.set(ViewMode::Annotations),
                        span { style: "display: flex; align-items: center; gap: 8px;",
                            LucideIcon { kind: IconKind::Highlighter, size: 15 }
                            span { "Annotations" }
                        }
                    }
                    div {
                        class: "nav-item",
                        onclick: move |_| on_open_stats.call(()),
                        span { style: "display: flex; align-items: center; gap: 8px;",
                            LucideIcon { kind: IconKind::BarChart, size: 15 }
                            span { "{translate(locale, \"nav.statistics\")}" }
                        }
                    }
                    for dev in connected_devices.iter() {
                        {
                            let icon = match dev.kind {
                                DeviceKind::Kobo => "📖",
                                DeviceKind::Kindle => "📱",
                                DeviceKind::Generic => "📲",
                            };
                            let dev_name = dev.name.clone();
                            let dev_kind = dev.kind;
                            let dev_mount = dev.mount_point.clone();
                            rsx! {
                                div {
                                    class: "nav-item",
                                    style: "color: #34d399; border: 1px solid rgba(16, 185, 129, 0.35); background: rgba(16, 185, 129, 0.08);",
                                    title: translate(locale, "header.device_manager_tooltip"),
                                    onclick: move |_| on_open_device_manager.call(()),
                                    span { style: "display: flex; align-items: center; gap: 8px; overflow: hidden; flex: 1; min-width: 0;",
                                        span { "{icon}" }
                                        span { style: "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;", "{dev_name}" }
                                    }
                                    if let Some(eject_cb) = on_eject_device {
                                        button {
                                            class: "btn btn-icon",
                                            style: "width: 22px; height: 22px; font-size: 11px; color: #f87171; background: rgba(239, 68, 68, 0.14); border: 1px solid rgba(239, 68, 68, 0.3); flex-shrink: 0;",
                                            title: "Démonter / éjecter la liseuse",
                                            onclick: move |e| {
                                                e.stop_propagation();
                                                eject_cb.call((dev_kind, dev_mount.clone()));
                                            },
                                            "⏏"
                                        }
                                    } else {
                                        span { style: "width: 7px; height: 7px; border-radius: 999px; background: #10b981; flex-shrink: 0;" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Bibliothèques virtuelles
            div { style: "border-top: 1px solid var(--border-subtle); padding-top: 10px;",
                div {
                    class: "sidebar-section-title",
                    style: "display: flex; justify-content: space-between; align-items: center;",
                    span { "{translate(locale, \"sidebar.virtual_libraries\")}" }
                    button {
                        style: "background: none; border: none; color: #818cf8; cursor: pointer; font-size: 14px; font-weight: 700; padding: 0 4px;",
                        title: translate(locale, "sidebar.create_vl"),
                        onclick: move |_| {
                            let next = !*show_new_vl.read();
                            show_new_vl.set(next);
                        },
                        "+"
                    }
                }
                if *show_new_vl.read() {
                    div {
                        style: "display: flex; flex-direction: column; gap: 6px; padding: 6px 8px; margin-bottom: 8px; background: rgba(255,255,255,0.04); border-radius: 6px;",
                        input {
                            r#type: "text",
                            placeholder: translate(locale, "sidebar.vl_name_placeholder"),
                            style: "font-size: 11px; padding: 4px 6px; border-radius: 4px; background: rgba(0,0,0,0.3); color: #e2e8f0; border: 1px solid rgba(255,255,255,0.1);",
                            value: "{new_vl_name}",
                            oninput: move |e| new_vl_name.set(e.value()),
                        }
                        input {
                            r#type: "text",
                            placeholder: translate(locale, "sidebar.vl_query_placeholder"),
                            style: "font-size: 11px; padding: 4px 6px; border-radius: 4px; background: rgba(0,0,0,0.3); color: #e2e8f0; border: 1px solid rgba(255,255,255,0.1);",
                            value: "{new_vl_query}",
                            oninput: move |e| new_vl_query.set(e.value()),
                        }
                        button {
                            style: "font-size: 11px; padding: 4px; border-radius: 4px; background: rgba(99, 102, 241, 0.25); color: #a5b4fc; border: 1px solid rgba(99, 102, 241, 0.4); cursor: pointer;",
                            onclick: move |_| {
                                let name = new_vl_name.read().trim().to_string();
                                let query = new_vl_query.read().trim().to_string();
                                if !name.is_empty() && !query.is_empty() {
                                    on_create_virtual_library.call((name, query));
                                    new_vl_name.set(String::new());
                                    new_vl_query.set(String::new());
                                    show_new_vl.set(false);
                                }
                            },
                            "{translate(locale, \"action.save\")}"
                        }
                    }
                }
                if !virtual_libraries.is_empty() {
                    div { class: "tags-cloud",
                        for vl in virtual_libraries.iter() {
                            {
                                let is_selected = active_virtual_library_id.read().as_ref() == Some(&vl.id);
                                let vl_id = vl.id.clone();
                                let vl_id_del = vl.id.clone();
                                let vl_query = vl.query.clone();
                                rsx! {
                                    span {
                                        class: if is_selected { "tag-pill active" } else { "tag-pill" },
                                        style: "display: inline-flex; align-items: center; gap: 4px; border-color: rgba(99, 102, 241, 0.45); color: #a5b4fc;",
                                        title: "{vl_query}",
                                        onclick: move |_| {
                                            if active_virtual_library_id.read().as_ref() == Some(&vl_id) {
                                                active_virtual_library_id.set(None);
                                            } else {
                                                active_virtual_library_id.set(Some(vl_id.clone()));
                                            }
                                        },
                                        "🗂️ {vl.name}"
                                        button {
                                            style: "background: none; border: none; color: inherit; cursor: pointer; font-size: 10px; opacity: 0.7; padding: 0 2px;",
                                            onclick: move |evt| {
                                                evt.stop_propagation();
                                                on_delete_virtual_library.call(vl_id_del.clone());
                                            },
                                            "×"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Séries & Sagas (repliable)
            if !series_counts.is_empty() {
                div { style: "border-top: 1px solid var(--border-subtle); padding-top: 10px;",
                    div {
                        style: "display: flex; justify-content: space-between; align-items: center; cursor: pointer;",
                        onclick: move |_| {
                            let cur = *show_series.read();
                            show_series.set(!cur);
                        },
                        div { class: "sidebar-section-title", style: "display: flex; align-items: center; gap: 6px;",
                            LucideIcon { kind: IconKind::Layers, size: 13 }
                            span { "{translate(locale, \"nav.series\")}" }
                        }
                        if *show_series.read() {
                            LucideIcon { kind: IconKind::ChevronDown, size: 13 }
                        } else {
                            LucideIcon { kind: IconKind::ChevronRight, size: 13 }
                        }
                    }
                    if *show_series.read() {
                    div { class: "tags-cloud",
                        for (s_name, count) in series_counts.iter() {
                            {
                                let is_selected = selected_series.read().as_ref() == Some(s_name);
                                let s_clone = s_name.clone();
                                rsx! {
                                    span {
                                        class: if is_selected { "tag-pill active" } else { "tag-pill" },
                                        style: "border-color: rgba(167, 139, 250, 0.4); color: #c4b5fd;",
                                        onclick: move |_| {
                                            if selected_series.read().as_ref() == Some(&s_clone) {
                                                selected_series.set(None);
                                            } else {
                                                selected_series.set(Some(s_clone.clone()));
                                                if *view_mode.read() == ViewMode::Home {
                                                    view_mode.set(ViewMode::Grid);
                                                }
                                            }
                                        },
                                        "📚 {s_name} ({count})"
                                    }
                                }
                            }
                        }
                    }
                    }
                }
            }

            // Étiquettes / Tags (repliable)
            if !tags_counts.is_empty() {
                div { style: "border-top: 1px solid var(--border-subtle); padding-top: 10px;",
                    div {
                        style: "display: flex; justify-content: space-between; align-items: center; cursor: pointer;",
                        onclick: move |_| {
                            let cur = *show_tags.read();
                            show_tags.set(!cur);
                        },
                        div { class: "sidebar-section-title", style: "display: flex; align-items: center; gap: 6px;",
                            LucideIcon { kind: IconKind::Tag, size: 13 }
                            span { "{translate(locale, \"nav.tags\")}" }
                        }
                        if *show_tags.read() {
                            LucideIcon { kind: IconKind::ChevronDown, size: 13 }
                        } else {
                            LucideIcon { kind: IconKind::ChevronRight, size: 13 }
                        }
                    }
                    if *show_tags.read() {
                    div { class: "tags-cloud",
                        for (tag_name, count) in tags_counts.iter() {
                            {
                                let is_selected = selected_tag.read().as_ref() == Some(tag_name);
                                let tag_clone = tag_name.clone();
                                rsx! {
                                    span {
                                        class: if is_selected { "tag-pill active" } else { "tag-pill" },
                                        onclick: move |_| {
                                            if selected_tag.read().as_ref() == Some(&tag_clone) {
                                                selected_tag.set(None);
                                            } else {
                                                selected_tag.set(Some(tag_clone.clone()));
                                                if *view_mode.read() == ViewMode::Home {
                                                    view_mode.set(ViewMode::Grid);
                                                }
                                            }
                                        },
                                        "{tag_name} ({count})"
                                    }
                                }
                            }
                        }
                    }
                    }
                }
            }

            // Dock Thème & Actions (inspiré de SidebarDock dans BookOrbit — remplace la barre du haut)
            div { style: "margin-top: auto; border-top: 1px solid var(--border-subtle); padding-top: 10px; display: flex; flex-direction: column; gap: 10px; position: relative;",
                if !connected_devices.is_empty() {
                    div { style: "display: flex; flex-direction: column; gap: 6px;",
                        for dev in connected_devices.iter() {
                            {
                                let icon = match dev.kind {
                                    DeviceKind::Kobo => "📖",
                                    DeviceKind::Kindle => "📱",
                                    DeviceKind::Generic => "📲",
                                };
                                let dev_name = dev.name.clone();
                                rsx! {
                                    button {
                                        class: "btn btn-secondary",
                                        style: "width: 100%; justify-content: flex-start; gap: 8px; padding: 7px 10px; font-size: 12px; font-weight: 600; border-color: rgba(16, 185, 129, 0.45); background: rgba(16, 185, 129, 0.12); color: #34d399;",
                                        title: translate(locale, "header.device_manager_tooltip"),
                                        onclick: move |_| on_open_device_manager.call(()),
                                        span { "{icon}" }
                                        span { style: "flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;", "{dev_name}" }
                                        span { style: "width: 7px; height: 7px; border-radius: 999px; background: #10b981; flex-shrink: 0;" }
                                    }
                                }
                            }
                        }
                    }
                }
                // Ligne 1 : Pastilles de thème
                div { style: "display: flex; align-items: center; justify-content: space-between; gap: 6px;",
                    span { style: "display: inline-flex; align-items: center; gap: 5px; font-size: 11px; font-weight: 700; color: var(--text-muted);",
                        LucideIcon { kind: IconKind::Palette, size: 13 }
                        span { "Thème" }
                    }
                    div { style: "display: flex; align-items: center; gap: 5px;",
                        for (id, label, bg, accent) in [
                            ("midnight", "Nuit", "#0a0c14", "#6366f1"),
                            ("nordic", "Nord", "#0b1120", "#0ea5e9"),
                            ("emerald", "Forêt", "#06130f", "#10b981"),
                            ("amber", "Ambre", "#130e09", "#f59e0b"),
                            ("sepia", "Sépia", "#f4ede2", "#b45309"),
                            ("paper", "Clair", "#f1f5f9", "#4f46e5"),
                        ] {
                            {
                                let is_active = ui_theme == id;
                                rsx! {
                                    button {
                                        title: "{label}",
                                        style: if is_active {
                                            "width: 20px; height: 20px; border-radius: 999px; border: 2px solid var(--text-primary); box-shadow: 0 0 0 2px var(--accent-primary); background: linear-gradient(135deg, {bg} 45%, {accent} 55%); cursor: pointer; transition: transform 0.15s;"
                                        } else {
                                            "width: 18px; height: 18px; border-radius: 999px; border: 1px solid var(--border-subtle); background: linear-gradient(135deg, {bg} 45%, {accent} 55%); cursor: pointer; opacity: 0.75; transition: transform 0.15s, opacity 0.15s;"
                                        },
                                        onclick: move |_| on_change_theme.call(id.to_string()),
                                    }
                                }
                            }
                        }
                    }
                }

                // Ligne 1b : Taille de la police globale
                div { style: "display: flex; align-items: center; justify-content: space-between; gap: 6px;",
                    span { style: "display: inline-flex; align-items: center; gap: 5px; font-size: 11px; font-weight: 700; color: var(--text-muted);",
                        span { "Aa" }
                        span { "Police" }
                    }
                    div { style: "display: inline-flex; align-items: center; gap: 3px; background: var(--bg-primary); border: 1px solid var(--border-subtle); border-radius: 7px; padding: 2px;",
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
                                        title: "{label}",
                                        style: if is_active {
                                            "padding: 2px 7px; border-radius: 5px; background: var(--accent-primary); color: #fff; border: none; font-size: 11px; font-weight: 600; cursor: pointer;"
                                        } else {
                                            "padding: 2px 7px; border-radius: 5px; background: transparent; color: var(--text-secondary); border: none; font-size: 11px; font-weight: 500; cursor: pointer;"
                                        },
                                        onclick: move |_| on_change_font_size.call(id.to_string()),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }

                // Ligne 2 : Dock d'actions (Importer, Sync, Liseuses, Outils, Paramètres)
                div { style: "display: flex; align-items: center; gap: 6px;",
                    button {
                        class: "btn btn-primary",
                        style: "flex: 1; justify-content: center; height: 32px; padding: 0 10px; font-size: 12px;",
                        onclick: move |_| on_import.call(()),
                        LucideIcon { kind: IconKind::Plus, size: 14 }
                        span { "{translate(locale, \"action.import\")}" }
                    }
                    if sync_available {
                        button {
                            class: "btn btn-icon",
                            style: "width: 32px; height: 32px; color: #60a5fa;",
                            title: translate(locale, "header.sync_tooltip"),
                            disabled: is_syncing,
                            onclick: move |_| on_sync_cloud.call(()),
                            LucideIcon { kind: IconKind::Cloud, size: 15 }
                        }
                    }
                    for _dev in connected_devices.iter().take(1) {
                        button {
                            class: "btn btn-icon",
                            style: "width: 32px; height: 32px; color: #34d399;",
                            title: translate(locale, "header.device_manager_tooltip"),
                            onclick: move |_| on_open_device_manager.call(()),
                            LucideIcon { kind: IconKind::BookOpen, size: 15 }
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        style: "width: 32px; height: 32px;",
                        title: translate(locale, "header.tools"),
                        onclick: move |_| {
                            let cur = *tools_open.read();
                            tools_open.set(!cur);
                        },
                        LucideIcon { kind: IconKind::Wrench, size: 15 }
                    }
                    button {
                        class: "btn btn-icon",
                        style: "width: 32px; height: 32px;",
                        title: translate(locale, "header.settings_tooltip"),
                        onclick: move |_| on_open_settings.call(()),
                        LucideIcon { kind: IconKind::Settings, size: 15 }
                    }
                }

                if *tools_open.read() {
                    div {
                        style: "position: fixed; inset: 0; z-index: 1199;",
                        onclick: move |_| tools_open.set(false),
                    }
                    div {
                        class: "tools-menu",
                        style: "top: auto; bottom: 44px; left: 0; right: 0; min-width: 220px;",
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_audit.call(());
                            },
                            span { "🛡️" }
                            span { "{translate(locale, \"header.tools_audit\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_import_rules.call(());
                            },
                            span { "⚡" }
                            span { "{translate(locale, \"header.tools_import_rules\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_bulk_regex.call(());
                            },
                            span { "🔤" }
                            span { "{translate(locale, \"header.tools_bulk_regex\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_bracket_series.call(());
                            },
                            span { "📚" }
                            span { "{translate(locale, \"tools.bracket_series\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_bracket_titles.call(());
                            },
                            span { "🏷️" }
                            span { "{translate(locale, \"tools.bracket_titles\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_detect_languages.call(());
                            },
                            span { "🏳️" }
                            span { "{translate(locale, \"tools.detect_languages\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_news.call(());
                            },
                            span { "📰" }
                            span { "{translate(locale, \"header.tools_news\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_web_companion.call(());
                            },
                            span { "🌐" }
                            span { "{translate(locale, \"header.tools_web_companion\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_open_device_manager.call(());
                            },
                            span { "📱" }
                            span { "{translate(locale, \"device_manager.title\")}" }
                        }
                        button {
                            class: "tools-menu-item",
                            onclick: move |_| {
                                tools_open.set(false);
                                on_import_calibre.call(());
                            },
                            span { "📦" }
                            span { "{translate(locale, \"header.tools_import_calibre\")}" }
                        }
                    }
                }
            }
        }
    }
}
