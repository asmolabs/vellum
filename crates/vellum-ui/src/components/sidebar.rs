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
    mut language_filter: Signal<Option<String>>,
    media_counts: (usize, usize, usize),
    tags_counts: Vec<(String, usize)>,
    series_counts: Vec<(String, usize)>,
    languages_counts: Vec<(String, usize)>,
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
    let mut show_languages = use_signal(|| true);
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
                class: "sidebar w-58 min-w-58 items-center gap-8 py-12 px-6",
                button {
                    class: "row w-36 h-36 rounded-card border-subtle bg-card justify-center pointer p-0",
                    title: "Vellum",
                    onclick: move |_| sidebar_collapsed.set(false),
                    img {
                        src: "{*VELLUM_LOGO_DATA_URI}",
                        alt: "Vellum",
                        class: "w-24 h-24 rounded-md object-contain",
                    }
                }
                button {
                    class: "btn btn-icon icon-tile",
                    title: translate(locale, "header.command_palette"),
                    onclick: move |_| on_open_palette.call(()),
                    LucideIcon { kind: IconKind::Search, size: 18 }
                }
                button {
                    class: if cur_view == ViewMode::Home { "btn btn-primary" } else { "btn btn-icon" },
                    class: "icon-tile",
                    title: translate(locale, "toolbar.view_home"),
                    onclick: move |_| view_mode.set(ViewMode::Home),
                    LucideIcon { kind: IconKind::Home, size: 18 }
                }
                div { class: "w-28 h-1 bg-subtle my-4 mx-0" }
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
                                class: "icon-tile",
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
                div { class: "w-28 h-1 bg-subtle my-4 mx-0" }
                for (f, icon_kind) in filters.iter().copied() {
                    {
                        let is_active = cur_view != ViewMode::Home && *current_filter.read() == f && selected_series.read().is_none() && selected_tag.read().is_none();
                        let label = translate(locale, f.i18n_key());
                        rsx! {
                            button {
                                class: if is_active { "btn btn-primary" } else { "btn btn-icon" },
                                class: "icon-tile",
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
                div { class: "flex-1" }
                button {
                    class: "btn btn-primary icon-tile",
                    title: translate(locale, "action.import"),
                    onclick: move |_| on_import.call(()),
                    LucideIcon { kind: IconKind::Plus, size: 18 }
                }
                button {
                    class: "btn btn-icon icon-tile",
                    title: translate(locale, "sidebar.stats_tooltip"),
                    onclick: move |_| on_open_stats.call(()),
                    LucideIcon { kind: IconKind::BarChart, size: 18 }
                }
                button {
                    class: "btn btn-icon icon-tile",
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
                class: "row justify-between border-b-subtle px-4 pt-2 pb-10",
                div {
                    class: "row gap-10 pointer",
                    onclick: move |_| view_mode.set(ViewMode::Home),
                    img {
                        src: "{*VELLUM_LOGO_DATA_URI}",
                        alt: "Vellum",
                        class: "w-30 h-30 rounded-lg object-contain",
                    }
                    span { class: "logo-text",
                        "Vellum"
                    }
                }
                button {
                    class: "btn btn-icon w-28 h-28 border-0 bg-transparent",
                    title: translate(locale, "sidebar.collapse"),
                    onclick: move |_| sidebar_collapsed.set(true),
                    LucideIcon { kind: IconKind::PanelLeft, size: 15 }
                }
            }

            // Recherche globale dans la sidebar façon BookOrbit (⌘K + recherche plein texte)
            div { class: "row gap-6",
                button {
                    class: "nav-item flex-1 bg-card border-subtle rounded-lg pointer text-secondary py-6 px-10",
                    onclick: move |_| on_open_palette.call(()),
                    span { class: "row gap-8 fs-md",
                        LucideIcon { kind: IconKind::Search, size: 15 }
                        span { "{translate(locale, \"action.search\")}" }
                    }
                    span {
                        class: "font-mono fs-2xs rounded-sm bg-base border-subtle muted py-1 px-5",
                        "⌘K"
                    }
                }
                button {
                    class: "btn btn-icon row w-32 h-32 rounded-lg bg-card border-subtle justify-center",
                    title: translate(locale, "header.content_search_tooltip"),
                    onclick: move |_| on_open_content_search.call(()),
                    LucideIcon { kind: IconKind::BookOpen, size: 14 }
                }
            }
            if !search_query.read().is_empty() {
                div {
                    class: "row justify-between rounded-md bg-accent-glow border-active fs-xs text-accent py-4 px-8",
                    span { class: "overflow-hidden text-ellipsis nowrap", "\"{search_query}\"" }
                    button {
                        class: "bg-none border-0 text-inherit pointer py-0 px-4",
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
                    span { class: "row gap-8",
                        LucideIcon { kind: IconKind::LayoutDashboard, size: 15 }
                        span { "{translate(locale, \"toolbar.view_home\").trim_start_matches(\"🏠 \")}" }
                    }
                }
            }

            // Zone 2 : Bibliothèques (séparation Livres, Audio, Comics comme dans BookOrbit)
            div { class: "divider-top",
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
                                    span { class: "row gap-8",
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
            div { class: "divider-top",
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
                        span { class: "row gap-8",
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
                        span { class: "row gap-8",
                            LucideIcon { kind: IconKind::Layers, size: 15 }
                            span { "{translate(locale, \"nav.series\")}" }
                        }
                        span { class: "nav-badge", "{series_counts.len()}" }
                    }
                    div {
                        class: if cur_view == ViewMode::Authors { "nav-item active" } else { "nav-item" },
                        onclick: move |_| view_mode.set(ViewMode::Authors),
                        span { class: "row gap-8",
                            LucideIcon { kind: IconKind::Users, size: 15 }
                            span { "{translate(locale, \"nav.authors\")}" }
                        }
                    }
                }
            }

            // Zone 3 : Lecture (En cours, Terminés, À lire, Historique, Statistiques)
            div { class: "divider-top",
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
                                    span { class: "row gap-8",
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
                        span { class: "row gap-8",
                            LucideIcon { kind: IconKind::History, size: 15 }
                            span { "{translate(locale, \"nav.history\")}" }
                        }
                    }
                    div {
                        class: if cur_view == ViewMode::Annotations { "nav-item active" } else { "nav-item" },
                        onclick: move |_| view_mode.set(ViewMode::Annotations),
                        span { class: "row gap-8",
                            LucideIcon { kind: IconKind::Highlighter, size: 15 }
                            span { {translate(locale, "nav.annotations")} }
                        }
                    }
                    div {
                        class: "nav-item",
                        onclick: move |_| on_open_stats.call(()),
                        span { class: "row gap-8",
                            LucideIcon { kind: IconKind::BarChart, size: 15 }
                            span { "{translate(locale, \"nav.statistics\")}" }
                        }
                    }
                    if !connected_devices.is_empty() {
                        {
                            let dev_badge = connected_devices
                                .first()
                                .map_or("", |d| match d.kind {
                                    DeviceKind::Kobo => "Kobo",
                                    DeviceKind::Kindle => "Kindle",
                                    DeviceKind::Generic => "USB",
                                });
                            rsx! {
                                div {
                                    class: if cur_view == ViewMode::DeviceManager { "nav-item active" } else { "nav-item" },
                                    class: if cur_view == ViewMode::DeviceManager {
                                        "text-success-fg border-emerald-45 bg-emerald-16"
                                    } else {
                                        "text-success-fg border-emerald-28 bg-emerald-8"
                                    },
                                    title: translate(locale, "header.device_manager_tooltip"),
                                    onclick: move |_| on_open_device_manager.call(()),
                                    span { class: "row gap-8",
                                        LucideIcon { kind: IconKind::BookOpen, size: 15 }
                                        span { "{translate(locale, \"nav.ereader\")}" }
                                    }
                                    span { class: "nav-badge bg-emerald-20 text-success-fg", "{dev_badge}" }
                                    if let Some(eject_cb) = on_eject_device {
                                        {
                                            let first = connected_devices.first().map(|d| (d.kind, d.mount_point.clone()));
                                            rsx! {
                                                if let Some((dev_kind, dev_mount)) = first {
                                                    button {
                                                        class: "btn btn-icon w-22 h-22 shrink-0 fs-xs text-danger-fg bg-danger-15 border-c-danger-30",
                                                        title: translate(locale, "sidebar.eject_device"),
                                                        aria_label: translate(locale, "sidebar.eject_device"),
                                                        onclick: move |e| {
                                                            e.stop_propagation();
                                                            eject_cb.call((dev_kind, dev_mount.clone()));
                                                        },
                                                        "⏏"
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

            // Bibliothèques virtuelles
            div { class: "divider-top",
                div {
                    class: "sidebar-section-title row justify-between",
                    span { "{translate(locale, \"sidebar.virtual_libraries\")}" }
                    button {
                        class: "bg-none border-0 text-indigo-fg pointer fs-base font-bold py-0 px-4",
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
                        class: "stack gap-6 bg-white-4 rounded-md py-6 px-8 mb-8",
                        input {
                            r#type: "text",
                            placeholder: translate(locale, "sidebar.vl_name_placeholder"),
                            class: "fs-xs rounded-sm bg-black-30 text-slate-fg-light border-white-10 py-4 px-6",
                            value: "{new_vl_name}",
                            oninput: move |e| new_vl_name.set(e.value()),
                        }
                        input {
                            r#type: "text",
                            placeholder: translate(locale, "sidebar.vl_query_placeholder"),
                            class: "fs-xs rounded-sm bg-black-30 text-slate-fg-light border-white-10 py-4 px-6",
                            value: "{new_vl_query}",
                            oninput: move |e| new_vl_query.set(e.value()),
                        }
                        button {
                            class: "fs-xs rounded-sm bg-indigo-25 text-indigo-fg-soft border-indigo-40 pointer p-4",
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
                                        class: "inline-flex items-center gap-4 border-c-indigo-45 text-indigo-fg-soft",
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
                                            class: "bg-none border-0 text-inherit pointer fs-2xs opacity-70 py-0 px-2",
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

            // Langues (repliable)
            if !languages_counts.is_empty() {
                div { class: "divider-top",
                    div {
                        class: "row justify-between pointer",
                        onclick: move |_| {
                            let cur = *show_languages.read();
                            show_languages.set(!cur);
                        },
                        div { class: "sidebar-section-title row gap-6",
                            LucideIcon { kind: IconKind::Globe, size: 13 }
                            span { "{translate(locale, \"nav.languages\")}" }
                        }
                        if *show_languages.read() {
                            LucideIcon { kind: IconKind::ChevronDown, size: 13 }
                        } else {
                            LucideIcon { kind: IconKind::ChevronRight, size: 13 }
                        }
                    }
                    if *show_languages.read() {
                        div { class: "tags-cloud",
                            for (lang_code, count) in languages_counts.iter() {
                                {
                                    let is_selected = language_filter.read().as_ref() == Some(lang_code);
                                    let code_clone = lang_code.clone();
                                    let (flag, label) = if lang_code == "unknown" {
                                        ("🏳️", "?".to_string())
                                    } else if let Some((fl, _name)) = vellum_core::language_flag_and_name(lang_code) {
                                        (fl, lang_code.to_ascii_uppercase())
                                    } else {
                                        ("🌐", lang_code.to_ascii_uppercase())
                                    };
                                    let tooltip = if lang_code == "unknown" {
                                        translate(locale, "device_manager.filter_unknown_lang").to_string()
                                    } else if let Some((_, name)) = vellum_core::language_flag_and_name(lang_code) {
                                        name.to_string()
                                    } else {
                                        lang_code.to_ascii_uppercase()
                                    };
                                    rsx! {
                                        span {
                                            class: if is_selected { "tag-pill active" } else { "tag-pill" },
                                            title: "{tooltip}",
                                            onclick: move |_| {
                                                if language_filter.read().as_ref() == Some(&code_clone) {
                                                    language_filter.set(None);
                                                } else {
                                                    language_filter.set(Some(code_clone.clone()));
                                                    if *view_mode.read() == ViewMode::Home {
                                                        view_mode.set(ViewMode::Grid);
                                                    }
                                                }
                                            },
                                            "{flag} {label} ({count})"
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
                div { class: "divider-top",
                    div {
                        class: "row justify-between pointer",
                        onclick: move |_| {
                            let cur = *show_series.read();
                            show_series.set(!cur);
                        },
                        div { class: "sidebar-section-title row gap-6",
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
                                        class: "border-c-violet-40 text-violet-fg-soft",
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
                div { class: "divider-top",
                    div {
                        class: "row justify-between pointer",
                        onclick: move |_| {
                            let cur = *show_tags.read();
                            show_tags.set(!cur);
                        },
                        div { class: "sidebar-section-title row gap-6",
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
            div { class: "stack border-t-subtle gap-10 relative pt-10 mt-auto",
                // Ligne 1 : Pastilles de thème
                div { class: "row justify-between gap-6",
                    span { class: "inline-flex items-center gap-5 fs-xs font-bold muted",
                        LucideIcon { kind: IconKind::Palette, size: 13 }
                        span { {translate(locale, "sidebar.theme")} }
                    }
                    div { class: "row gap-5",
                        for (id, label_key) in [
                            ("midnight", "sidebar.theme_midnight"),
                            ("nordic", "sidebar.theme_nordic"),
                            ("emerald", "sidebar.theme_emerald"),
                            ("amber", "sidebar.theme_amber"),
                            ("sepia", "sidebar.theme_sepia"),
                            ("paper", "sidebar.theme_paper"),
                        ] {
                            {
                                let is_active = ui_theme == id;
                                let label = translate(locale, label_key);
                                rsx! {
                                    button {
                                        title: "{label}",
                                        class: "theme-swatch-{id}",
                                        class: if is_active {
                                            "w-20 h-20 rounded-pill border-2-text-primary ring-accent pointer transition-transform"
                                        } else {
                                            "w-18 h-18 rounded-pill border-subtle pointer opacity-75 transition-transform-opacity"
                                        },
                                        onclick: move |_| on_change_theme.call(id.to_string()),
                                    }
                                }
                            }
                        }
                    }
                }

                // Ligne 1b : Taille de la police globale
                div { class: "row justify-between gap-6",
                    span { class: "inline-flex items-center gap-5 fs-xs font-bold muted",
                        span { "Aa" }
                        span { {translate(locale, "sidebar.font")} }
                    }
                    div { class: "inline-flex items-center gap-3 bg-base border-subtle rounded-md p-2",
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
                                        class: if is_active {
                                            "rounded-md bg-accent text-on-accent border-0 fs-xs font-semibold pointer py-2 px-7"
                                        } else {
                                            "rounded-md bg-transparent text-secondary border-0 fs-xs font-medium pointer py-2 px-7"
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
                div { class: "row gap-6",
                    button {
                        class: "btn btn-primary flex-1 justify-center h-32 fs-sm py-0 px-10",
                        onclick: move |_| on_import.call(()),
                        LucideIcon { kind: IconKind::Plus, size: 14 }
                        span { "{translate(locale, \"action.import\")}" }
                    }
                    if sync_available {
                        button {
                            class: "btn btn-icon w-32 h-32 text-info-fg",
                            title: translate(locale, "header.sync_tooltip"),
                            disabled: is_syncing,
                            onclick: move |_| on_sync_cloud.call(()),
                            LucideIcon { kind: IconKind::Cloud, size: 15 }
                        }
                    }
                    for _dev in connected_devices.iter().take(1) {
                        button {
                            class: "btn btn-icon w-32 h-32 text-success-fg",
                            title: translate(locale, "header.device_manager_tooltip"),
                            onclick: move |_| on_open_device_manager.call(()),
                            LucideIcon { kind: IconKind::BookOpen, size: 15 }
                        }
                    }
                    button {
                        class: "btn btn-icon w-32 h-32",
                        title: translate(locale, "header.tools"),
                        onclick: move |_| {
                            let cur = *tools_open.read();
                            tools_open.set(!cur);
                        },
                        LucideIcon { kind: IconKind::Wrench, size: 15 }
                    }
                    button {
                        class: "btn btn-icon w-32 h-32",
                        title: translate(locale, "header.settings_tooltip"),
                        onclick: move |_| on_open_settings.call(()),
                        LucideIcon { kind: IconKind::Settings, size: 15 }
                    }
                }

                if *tools_open.read() {
                    div {
                        class: "fixed inset-0 z-1199",
                        onclick: move |_| tools_open.set(false),
                    }
                    div {
                        class: "tools-menu top-auto bottom-44 left-0 right-0 min-w-220",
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
