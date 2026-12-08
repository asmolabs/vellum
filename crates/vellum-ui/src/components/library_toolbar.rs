//! Barre d'en-tête de la vue bibliothèque (inspirée de `BrowseHeader` dans `BookOrbit`).

use std::collections::HashSet;

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};

use crate::components::{IconKind, LucideIcon};
use crate::state::{FilterStatus, MediaType, SortOption, ViewMode};

#[component]
pub fn LibraryToolbar(
    locale: Locale,
    mut current_filter: Signal<FilterStatus>,
    media_type: Signal<MediaType>,
    mut search_query: Signal<String>,
    mut selected_series: Signal<Option<String>>,
    mut selected_tag: Signal<Option<String>>,
    mut format_filter: Signal<Option<String>>,
    mut language_filter: Signal<Option<String>>,
    available_languages: Vec<String>,
    mut min_rating: Signal<Option<i32>>,
    mut collapse_series: Signal<bool>,
    on_shuffle: EventHandler<()>,
    filtered_count: usize,
    filtered_ids: Vec<String>,
    mut selected_ids: Signal<HashSet<String>>,
    mut view_mode: Signal<ViewMode>,
    mut current_sort: Signal<SortOption>,
    mut grid_card_size: Signal<u32>,
    mut grid_show_labels: Signal<bool>,
    ui_font_size: String,
    on_change_font_size: EventHandler<String>,
) -> Element {
    let mut filter_open = use_signal(|| false);
    let mut display_open = use_signal(|| false);
    let cur_view = *view_mode.read();
    let cur_media = *media_type.read();
    let cur_filter = *current_filter.read();
    let cur_query = search_query.read().clone();
    let cur_fmt = format_filter.read().clone();
    let cur_lang = language_filter.read().clone();
    let cur_rating = *min_rating.read();
    let is_collapsed = *collapse_series.read();
    let count_str = filtered_count.to_string();

    let heading = if cur_media != MediaType::All && cur_filter == FilterStatus::All {
        translate(locale, cur_media.i18n_key())
    } else {
        translate(locale, cur_filter.i18n_key())
    };
    let title_icon = match cur_media {
        MediaType::All => IconKind::Library,
        MediaType::Books => IconKind::BookOpen,
        MediaType::Audiobooks => IconKind::Headphones,
        MediaType::Comics => IconKind::Image,
    };

    let active_filter_count = usize::from(cur_filter != FilterStatus::All)
        + usize::from(selected_series.read().is_some())
        + usize::from(selected_tag.read().is_some())
        + usize::from(cur_fmt.is_some())
        + usize::from(cur_lang.is_some())
        + usize::from(cur_rating.is_some());

    rsx! {
        div { class: "library-header",
            // Row 1 : Title Row (BookOrbit BrowseHeader style)
            div { class: "browse-title-row",
                div { class: "library-title-group",
                    div { class: "browse-eyebrow", {translate(locale, "nav.libraries")} }
                    div { class: "row gap-10 flex-wrap",
                        span {
                            class: "w-30 h-30 rounded-lg bg-indigo-16 text-indigo-fg inline-flex items-center justify-center",
                            LucideIcon { kind: title_icon, size: 16 }
                        }
                        h2 { "{heading}" }
                        span { class: "library-count mt-0 ml-2",
                            {translate_fmt(locale, "toolbar.books_displayed", &[("count", &count_str)])}
                        }
                        if let Some(ref s) = *selected_series.read() {
                            div {
                                class: "row gap-6 rounded-md bg-violet-20 border-violet-40 fs-sm text-violet-fg-soft py-2 px-8",
                                span { "📚 {s}" }
                                button {
                                    class: "bg-none border-0 text-inherit pointer py-0 px-2",
                                    onclick: move |_| selected_series.set(None),
                                    "✕"
                                }
                            }
                        }
                        if let Some(ref t) = *selected_tag.read() {
                            div {
                                class: "row gap-6 rounded-md bg-indigo-20 border-indigo-40 fs-sm text-indigo-fg-soft py-2 px-8",
                                span { "🏷️ {t}" }
                                button {
                                    class: "bg-none border-0 text-inherit pointer py-0 px-2",
                                    onclick: move |_| selected_tag.set(None),
                                    "✕"
                                }
                            }
                        }
                        if let Some(ref lang_code) = cur_lang {
                            {
                                let label = if lang_code == "unknown" {
                                    "🏳️ Inconnue".to_string()
                                } else if let Some((flag, name)) = vellum_core::language_flag_and_name(lang_code) {
                                    format!("{flag} {name}")
                                } else {
                                    format!("🌐 {}", lang_code.to_uppercase())
                                };
                                rsx! {
                                    div {
                                        style: "display: flex; align-items: center; gap: 6px; padding: 2px 8px; border-radius: 6px; background: rgba(16, 185, 129, 0.18); border: 1px solid rgba(16, 185, 129, 0.4); font-size: 12px; color: var(--success-fg-soft);",
                                        span { "{label}" }
                                        button {
                                            style: "background: none; border: none; color: inherit; cursor: pointer; padding: 0 2px;",
                                            onclick: move |_| language_filter.set(None),
                                            "✕"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Row 2 : Command Bar (BookOrbit BrowseSearchField + BrowseSortControl + BrowseFilterControl + Shuffle + BrowseViewControls)
            div { class: "browse-command-bar relative",
                // Search field (flex-1, BookOrbit BrowseSearchField style)
                div {
                    class: "row flex-1 min-w-180 gap-8 h-32 rounded-md bg-white-3 py-0 px-8",
                    span { class: "row muted",
                        LucideIcon { kind: IconKind::Search, size: 14 }
                    }
                    input {
                        r#type: "text",
                        value: "{cur_query}",
                        placeholder: translate(locale, "action.search"),
                        class: "flex-1 bg-transparent border-0 outline-none text-primary fs-md min-w-0",
                        oninput: move |evt| search_query.set(evt.value()),
                    }
                    if !cur_query.is_empty() {
                        button {
                            title: translate(locale, "header.clear_search"),
                            class: "bg-none border-0 muted pointer fs-sm py-2 px-4",
                            onclick: move |_| search_query.set(String::new()),
                            "✕"
                        }
                    }
                }

                span { class: "vsep" }

                // Sort control
                select {
                    class: "h-30 fs-sm rounded-md bg-surface text-primary border-subtle outline-none pointer py-0 px-10",
                    value: match *current_sort.read() {
                        SortOption::RecentAdded => "recent",
                        SortOption::TitleAsc => "title_asc",
                        SortOption::TitleDesc => "title_desc",
                        SortOption::AuthorAsc => "author_asc",
                        SortOption::ProgressDesc => "progress",
                    },
                    onchange: move |evt| {
                        let val = evt.value();
                        let sort = match val.as_str() {
                            "title_asc" => SortOption::TitleAsc,
                            "title_desc" => SortOption::TitleDesc,
                            "author_asc" => SortOption::AuthorAsc,
                            "progress" => SortOption::ProgressDesc,
                            _ => SortOption::RecentAdded,
                        };
                        current_sort.set(sort);
                    },
                    option { value: "recent", {translate(locale, "toolbar.sort_recent")} }
                    option { value: "title_asc", {translate(locale, "toolbar.sort_title_asc")} }
                    option { value: "title_desc", {translate(locale, "toolbar.sort_title_desc")} }
                    option { value: "author_asc", {translate(locale, "toolbar.sort_author_asc")} }
                    option { value: "progress", {translate(locale, "toolbar.sort_progress")} }
                }

                // Filter control (BookOrbit BrowseFilterControl + BookFilterBuilder)
                div { class: "relative",
                    button {
                        class: if active_filter_count > 0 || *filter_open.read() {
                            "h-30 fs-sm rounded-md bg-indigo-20 text-indigo-fg-light border-indigo-45 inline-flex items-center gap-6 pointer font-semibold py-0 px-10"
                        } else {
                            "h-30 fs-sm rounded-md bg-white-4 text-secondary border-subtle inline-flex items-center gap-6 pointer py-0 px-10"
                        },
                        onclick: move |_| {
                            let next = !*filter_open.read();
                            filter_open.set(next);
                        },
                        LucideIcon { kind: IconKind::Filter, size: 13 }
                        span { {translate(locale, "toolbar.filters")} }
                        if active_filter_count > 0 {
                            span {
                                class: "min-w-17 h-17 rounded-pill bg-indigo text-white fs-2xs font-bold inline-flex items-center justify-center py-0 px-4",
                                "{active_filter_count}"
                            }
                        }
                    }

                    if *filter_open.read() {
                        div {
                            class: "backdrop-110",
                            onclick: move |_| filter_open.set(false),
                        }
                        div {
                            class: "stack absolute top-38 right-0 w-280 bg-surface border-active rounded-xl shadow-18-48-65 z-120 gap-12 p-14",
                            // Statut
                            div {
                                div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                    {translate(locale, "nav.reading_zone")}
                                }
                                div { class: "grid cols-2 gap-5",
                                    for f in [
                                        FilterStatus::All,
                                        FilterStatus::Reading,
                                        FilterStatus::Finished,
                                        FilterStatus::ToRead,
                                    ] {
                                        button {
                                            class: if cur_filter == f {
                                                "text-left rounded-md bg-accent text-on-accent border-accent fs-sm font-semibold pointer py-6 px-8"
                                            } else {
                                                "text-left rounded-md bg-base text-secondary border-subtle fs-sm pointer py-6 px-8"
                                            },
                                            onclick: move |_| current_filter.set(f),
                                            {translate(locale, f.i18n_key())}
                                        }
                                    }
                                }
                            }

                            // Format
                            div {
                                div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                    {translate(locale, "toolbar.filter_format")}
                                }
                                div { class: "flex flex-wrap gap-5",
                                    for (label, val) in [
                                        (translate(locale, "toolbar.filter_all_formats"), None),
                                        ("EPUB", Some("epub")),
                                        ("PDF", Some("pdf")),
                                        ("CBZ/CBR", Some("cbz")),
                                        ("M4B/MP3", Some("m4b")),
                                    ] {
                                        {
                                            let is_on = cur_fmt.as_deref() == val;
                                            rsx! {
                                                button {
                                                    class: if is_on {
                                                        "rounded-md bg-accent text-on-accent border-accent fs-xs-plus font-semibold pointer py-5 px-8"
                                                    } else {
                                                        "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-8"
                                                    },
                                                    onclick: move |_| format_filter.set(val.map(str::to_string)),
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Langue
                            div {
                                div { style: "font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; color: var(--text-muted); margin-bottom: 4px;",
                                    "Langue"
                                }
                                div { style: "display: flex; flex-wrap: wrap; gap: 5px;",
                                    button {
                                        style: if cur_lang.is_none() {
                                            "padding: 5px 8px; border-radius: 6px; background: var(--accent-primary); color: #fff; border: 1px solid var(--accent-primary); font-size: 11.5px; font-weight: 600; cursor: pointer;"
                                        } else {
                                            "padding: 5px 8px; border-radius: 6px; background: var(--bg-primary); color: var(--text-secondary); border: 1px solid var(--border-subtle); font-size: 11.5px; cursor: pointer;"
                                        },
                                        onclick: move |_| language_filter.set(None),
                                        "Toutes"
                                    }
                                    for code in available_languages.iter() {
                                        {
                                            let is_on = cur_lang.as_deref() == Some(code.as_str());
                                            let code_click = code.clone();
                                            let (flag, lang_name) = vellum_core::language_flag_and_name(code)
                                                .unwrap_or(("🌐", code.as_str()));
                                            let short_code = code.to_uppercase();
                                            rsx! {
                                                button {
                                                    title: "{lang_name}",
                                                    style: if is_on {
                                                        "padding: 5px 8px; border-radius: 6px; background: var(--accent-primary); color: #fff; border: 1px solid var(--accent-primary); font-size: 11.5px; font-weight: 600; cursor: pointer;"
                                                    } else {
                                                        "padding: 5px 8px; border-radius: 6px; background: var(--bg-primary); color: var(--text-secondary); border: 1px solid var(--border-subtle); font-size: 11.5px; cursor: pointer;"
                                                    },
                                                    onclick: move |_| language_filter.set(Some(code_click.clone())),
                                                    "{flag} {short_code}"
                                                }
                                            }
                                        }
                                    }
                                    button {
                                        style: if cur_lang.as_deref() == Some("unknown") {
                                            "padding: 5px 8px; border-radius: 6px; background: var(--accent-primary); color: #fff; border: 1px solid var(--accent-primary); font-size: 11.5px; font-weight: 600; cursor: pointer;"
                                        } else {
                                            "padding: 5px 8px; border-radius: 6px; background: var(--bg-primary); color: var(--text-secondary); border: 1px solid var(--border-subtle); font-size: 11.5px; cursor: pointer;"
                                        },
                                        onclick: move |_| language_filter.set(Some("unknown".to_string())),
                                        "Inconnue"
                                    }
                                }
                            }

                            // Note minimale
                            div {
                                div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                    {translate(locale, "toolbar.filter_min_rating")}
                                }
                                div { class: "flex gap-5",
                                    for (label, val) in [
                                        (translate(locale, "toolbar.filter_all_ratings"), None),
                                        ("3+ ★", Some(3_i32)),
                                        ("4+ ★", Some(4_i32)),
                                        ("5 ★", Some(5_i32)),
                                    ] {
                                        {
                                            let is_on = cur_rating == val;
                                            rsx! {
                                                button {
                                                    class: if is_on {
                                                        "rounded-md bg-warning text-on-warning border-warning fs-xs-plus font-bold pointer py-5 px-8"
                                                    } else {
                                                        "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-8"
                                                    },
                                                    onclick: move |_| min_rating.set(val),
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            if active_filter_count > 0 {
                                div { class: "border-t-subtle pt-8",
                                    button {
                                        class: "w-full rounded-md bg-base text-primary border-subtle fs-sm font-semibold pointer py-6 px-8",
                                        onclick: move |_| {
                                            current_filter.set(FilterStatus::All);
                                            selected_series.set(None);
                                            selected_tag.set(None);
                                            format_filter.set(None);
                                            language_filter.set(None);
                                            min_rating.set(None);
                                            filter_open.set(false);
                                        },
                                        {translate(locale, "header.clear_search")}
                                    }
                                }
                            }
                        }
                    }
                }

                // Shuffle (BookShuffleButton) & Series Collapse toggle
                button {
                    title: translate(locale, "toolbar.shuffle"),
                    class: "w-30 h-30 inline-flex items-center justify-center rounded-md bg-white-4 text-secondary border-subtle pointer",
                    onclick: move |_| on_shuffle.call(()),
                    LucideIcon { kind: IconKind::Shuffle, size: 14 }
                }

                if cur_view == ViewMode::Grid {
                    button {
                        title: translate(locale, "toolbar.collapse_series"),
                        class: if is_collapsed {
                            "w-30 h-30 inline-flex items-center justify-center rounded-md bg-indigo-25 text-indigo-fg-light border-indigo-45 pointer"
                        } else {
                            "w-30 h-30 inline-flex items-center justify-center rounded-md bg-white-4 text-secondary border-subtle pointer"
                        },
                        onclick: move |_| collapse_series.set(!is_collapsed),
                        LucideIcon { kind: IconKind::Layers, size: 14 }
                    }
                }

                span { class: "vsep" }

                // Right controls: Selection + View Mode icons (BookOrbit BrowseViewControls)
                div { class: "row gap-8",
                    if !filtered_ids.is_empty() {
                        {
                            let all_selected = filtered_ids.iter().all(|id| selected_ids.read().contains(id));
                            let current_ids = filtered_ids.clone();
                            rsx! {
                                button {
                                    class: "btn btn-secondary row h-30 fs-sm rounded-md gap-6 pointer py-0 px-10",
                                    onclick: move |_| {
                                        let mut set = selected_ids.read().clone();
                                        if all_selected {
                                            for id in &current_ids {
                                                set.remove(id);
                                            }
                                        } else {
                                            for id in &current_ids {
                                                set.insert(id.clone());
                                            }
                                        }
                                        selected_ids.set(set);
                                    },
                                    {if all_selected { translate(locale, "toolbar.deselect_all") } else { translate(locale, "toolbar.select_all") }}
                                }
                            }
                        }
                    }

                    div { class: "row bg-white-4 rounded-lg border-subtle p-2",
                        for (mode, icon_kind, label_key) in [
                            (ViewMode::Grid, IconKind::Grid, "toolbar.view_grid"),
                            (ViewMode::Table, IconKind::List, "toolbar.view_table"),
                            (ViewMode::TableCarousel, IconKind::Columns, "toolbar.view_carousel"),
                        ] {
                            button {
                                title: translate(locale, label_key),
                                class: if cur_view == mode {
                                    "w-28 h-26 inline-flex items-center justify-center rounded-md bg-accent text-on-accent border-0 pointer"
                                } else {
                                    "w-28 h-26 inline-flex items-center justify-center rounded-md bg-transparent muted border-0 pointer"
                                },
                                onclick: move |_| view_mode.set(mode),
                                LucideIcon { kind: icon_kind, size: 14 }
                            }
                        }
                    }

                    // Display controls popover (BookOrbit ViewHeaderDisplayControls)
                    div { class: "relative",
                        button {
                            title: translate(locale, "toolbar.display_options"),
                            class: if *display_open.read() {
                                "w-30 h-30 inline-flex items-center justify-center rounded-md bg-accent text-on-accent border-0 pointer"
                            } else {
                                "w-30 h-30 inline-flex items-center justify-center rounded-md bg-base text-secondary border-subtle pointer"
                            },
                            onclick: move |_| {
                                let next = !*display_open.read();
                                display_open.set(next);
                            },
                            LucideIcon { kind: IconKind::Sliders, size: 14 }
                        }

                        if *display_open.read() {
                            div {
                                class: "backdrop-110",
                                onclick: move |_| display_open.set(false),
                            }
                            div {
                                class: "stack absolute top-38 right-0 w-230 bg-surface border-active rounded-xl shadow-18-48-65 z-120 gap-10 p-12",
                                if cur_view == ViewMode::Grid {
                                    div {
                                        div { class: "fs-xs font-bold uppercase tracking-wider muted mb-5",
                                            {translate(locale, "toolbar.cover_size")}
                                        }
                                        div { class: "grid cols-3 gap-5",
                                            for (label, sz) in [
                                                (translate(locale, "toolbar.cover_compact"), 120_u32),
                                                (translate(locale, "toolbar.cover_normal"), 154_u32),
                                                (translate(locale, "toolbar.cover_large"), 195_u32),
                                            ] {
                                                button {
                                                    class: if *grid_card_size.read() == sz {
                                                        "rounded-md bg-accent text-on-accent border-accent fs-xs-plus font-semibold pointer py-5 px-6"
                                                    } else {
                                                        "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-6"
                                                    },
                                                    onclick: move |_| grid_card_size.set(sz),
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }

                                    div { class: "row border-t-subtle justify-between pt-8",
                                        span { class: "fs-sm text-primary font-medium", {translate(locale, "toolbar.show_labels")} }
                                        input {
                                            r#type: "checkbox",
                                            checked: *grid_show_labels.read(),
                                            onchange: move |e| grid_show_labels.set(e.checked()),
                                        }
                                    }
                                }

                                div {
                                    class: if cur_view == ViewMode::Grid {
                                        "border-t-subtle pt-8"
                                    } else {
                                        ""
                                    },
                                    div { class: "fs-xs font-bold uppercase tracking-wider muted mb-5",
                                        {translate(locale, "toolbar.font_size")}
                                    }
                                    div { class: "grid cols-3 gap-5",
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
                                                        class: if is_active {
                                                            "rounded-md bg-accent text-on-accent border-accent fs-xs-plus font-semibold pointer py-5 px-6"
                                                        } else {
                                                            "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-6"
                                                        },
                                                        onclick: move |_| on_change_font_size.call(id.to_string()),
                                                        "{label}"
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
        }
    }
}
