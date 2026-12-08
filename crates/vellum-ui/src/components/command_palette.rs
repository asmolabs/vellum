use std::collections::BTreeSet;

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::Book;

#[derive(Clone, PartialEq)]
pub enum PaletteAction {
    SelectBook(Book),
    ReadBook(Book),
    FilterAuthor(String),
    FilterSeries(String),
    FilterAll,
    FilterReading,
    FilterFinished,
    FilterToRead,
    SetViewGrid,
    SetViewTable,
    SetViewTableCarousel,
    ImportBooks,
    ImportCalibre,
    OpenNewsRecipes,
    OpenLibraryAudit,
    OpenReadingStats,
    OpenContentSearch,
    OpenBulkRegex,
    OpenBracketSeries,
    OpenBracketTitles,
    DetectLanguages,
    OpenImportRules,
    OpenDeviceManager,
    OpenWebCompanion,
    SyncCloud,
    OpenSettings,
}

#[component]
pub fn CommandPalette(
    locale: Locale,
    books: Vec<Book>,
    series_list: Vec<String>,
    on_close: EventHandler<()>,
    on_action: EventHandler<PaletteAction>,
) -> Element {
    let mut query = use_signal(String::new);
    let mut active_tab = use_signal(|| "all");

    let q = query.read().trim().to_lowercase();
    let tab = *active_tab.read();
    let book_limit = if tab == "books" { 20 } else { 5 };
    let entity_limit = if tab == "all" { 3 } else { 20 };

    // Continue reading (when query is empty, BookOrbit-style)
    let continue_reading: Vec<Book> = books
        .iter()
        .filter(|b| !b.is_finished && b.progress_percent > 0.0)
        .take(4)
        .cloned()
        .collect();

    // Matching books
    let matched_books: Vec<Book> = if q.is_empty() {
        Vec::new()
    } else {
        books
            .iter()
            .filter(|b| {
                b.title.to_lowercase().contains(&q)
                    || b.author.to_lowercase().contains(&q)
                    || b.series
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(&q)
                    || b.tags.iter().any(|t| t.name.to_lowercase().contains(&q))
            })
            .take(book_limit)
            .cloned()
            .collect()
    };

    // Matching authors
    let matched_authors: Vec<String> = if q.is_empty() && tab != "authors" {
        Vec::new()
    } else {
        let mut set = BTreeSet::new();
        for b in &books {
            let a = b.author.trim();
            if !a.is_empty() && (q.is_empty() || a.to_lowercase().contains(&q)) {
                set.insert(a.to_string());
            }
        }
        set.into_iter().take(entity_limit).collect()
    };

    // Matching series
    let matched_series: Vec<String> = if q.is_empty() && tab != "series" {
        Vec::new()
    } else {
        series_list
            .iter()
            .filter(|s| q.is_empty() || s.to_lowercase().contains(&q))
            .take(entity_limit)
            .cloned()
            .collect()
    };

    // Quick built-in actions
    let all_actions = [
        (
            translate(locale, "palette.act_grid"),
            PaletteAction::SetViewGrid,
            "vue grille grid affichage",
        ),
        (
            translate(locale, "palette.act_table"),
            PaletteAction::SetViewTable,
            "vue tableau liste table calibre",
        ),
        (
            translate(locale, "palette.act_carousel"),
            PaletteAction::SetViewTableCarousel,
            "vue tableau 3d carrousel cover flow browser calibre",
        ),
        (
            translate(locale, "palette.act_import"),
            PaletteAction::ImportBooks,
            "import ajouter",
        ),
        (
            translate(locale, "palette.act_calibre"),
            PaletteAction::ImportCalibre,
            "calibre import migration db metadata",
        ),
        (
            translate(locale, "palette.act_audit"),
            PaletteAction::OpenLibraryAudit,
            "sante audit doublons merge fusion proprete health duplicates",
        ),
        (
            translate(locale, "palette.act_fts"),
            PaletteAction::OpenContentSearch,
            "fts5 recherche texte chapitre contenu full-text search",
        ),
        (
            translate(locale, "palette.act_regex"),
            PaletteAction::OpenBulkRegex,
            "regex masse bulk nettoyer titre auteur",
        ),
        (
            translate(locale, "tools.bracket_series"),
            PaletteAction::OpenBracketSeries,
            "série saga crochets extraire déduire tomes brackets",
        ),
        (
            translate(locale, "tools.bracket_titles"),
            PaletteAction::OpenBracketTitles,
            "générer titre titres série crochets préfixer tomes brackets",
        ),
        (
            translate(locale, "tools.detect_languages"),
            PaletteAction::DetectLanguages,
            "langue langues drapeau flag detect language fr en",
        ),
        (
            translate(locale, "device_manager.title"),
            PaletteAction::OpenDeviceManager,
            "liseuse ereader kobo kindle xteink usb transfert synchronisation comparer",
        ),
        (
            translate(locale, "palette.act_rules"),
            PaletteAction::OpenImportRules,
            "regles import automatisation watch folder rules",
        ),
        (
            translate(locale, "palette.act_stats"),
            PaletteAction::OpenReadingStats,
            "stats statistiques heatmap calendrier lecture rythme wpm",
        ),
        (
            translate(locale, "palette.act_news"),
            PaletteAction::OpenNewsRecipes,
            "news rss actualites journal presse",
        ),
        (
            translate(locale, "palette.act_web"),
            PaletteAction::OpenWebCompanion,
            "web companion mobile lecteur opds phone navigateur",
        ),
        (
            translate(locale, "palette.act_sync"),
            PaletteAction::SyncCloud,
            "synchro drive cloud gdrive sync",
        ),
        (
            translate(locale, "palette.act_settings"),
            PaletteAction::OpenSettings,
            "paramètres settings config",
        ),
        (
            translate(locale, "palette.act_reading"),
            PaletteAction::FilterReading,
            "en cours lecture reading",
        ),
        (
            translate(locale, "palette.act_finished"),
            PaletteAction::FilterFinished,
            "terminés finished lu",
        ),
        (
            translate(locale, "palette.act_to_read"),
            PaletteAction::FilterToRead,
            "a lire to read",
        ),
        (
            translate(locale, "palette.act_all"),
            PaletteAction::FilterAll,
            "tous all bibliothèque library",
        ),
    ];

    let matched_actions: Vec<_> = all_actions
        .iter()
        .filter(|(label, _, keywords)| {
            q.is_empty() || label.to_lowercase().contains(&q) || keywords.contains(&q)
        })
        .collect();

    rsx! {
        div {
            class: "drawer-backdrop items-start justify-center pt-80",
            onclick: move |_| on_close.call(()),

            div {
                class: "command-palette-panel stack w-620 max-w-92vw bg-surface-deep border-indigo-40 rounded-2xl shadow-20-50-80 overflow-hidden",
                onclick: move |e| e.stop_propagation(),

                // Header search bar
                div {
                    class: "row gap-12 border-b-subtle bg-white-2 py-14 px-18",
                    span { class: "fs-xl text-accent", "⌘" }
                    input {
                        class: "flex-1 bg-transparent border-0 outline-none fs-base-plus text-primary font-inherit",
                        placeholder: translate(locale, "palette.placeholder"),
                        autofocus: true,
                        value: "{query}",
                        oninput: move |e| query.set(e.value()),
                    }
                    span {
                        class: "fs-xs rounded-sm bg-white-10 muted py-2 px-6",
                        "ESC"
                    }
                }

                // Tabs (BookOrbit order: All | Books | Authors | Series | Actions)
                div {
                    class: "flex gap-6 border-b-subtle bg-white-1-5 py-8 px-16",
                    for (t_id, t_label) in [
                        ("all", translate(locale, "media.all")),
                        ("books", translate(locale, "media.books")),
                        ("authors", translate(locale, "nav.authors")),
                        ("series", translate(locale, "nav.series")),
                        ("actions", translate(locale, "table.col_actions")),
                    ] {
                        button {
                            class: if tab == t_id {
                                "fs-xs rounded-md bg-indigo text-white border-0 font-semibold pointer py-3 px-10"
                            } else {
                                "fs-xs rounded-md bg-white-4 text-secondary border-subtle pointer py-3 px-10"
                            },
                            onclick: move |_| active_tab.set(t_id),
                            "{t_label}"
                        }
                    }
                }

                // Results list (BookOrbit order: Continue Reading / Books -> Authors -> Series -> Actions)
                div {
                    class: "max-h-420 overflow-y-auto p-8",

                    // 0. Continue reading when query is empty
                    if q.is_empty() && (tab == "all" || tab == "books") && !continue_reading.is_empty() {
                        div {
                            class: "fs-xs font-bold muted uppercase tracking-05px py-6 px-12",
                            {translate(locale, "library.continue_reading")}
                        }
                        for b in continue_reading.iter() {
                            {
                                let book_for_read = b.clone();
                                let pct = b.progress_percent.round() as i32;
                                rsx! {
                                    div {
                                        class: "palette-item row justify-between rounded-lg pointer py-9 px-14",
                                        onclick: move |_| {
                                            on_action.call(PaletteAction::ReadBook(book_for_read.clone()));
                                            on_close.call(());
                                        },
                                        div { class: "stack gap-2",
                                            span { class: "fs-md font-semibold text-primary", "{b.title}" }
                                            span { class: "fs-xs muted", "{b.author}" }
                                        }
                                        span { class: "fs-xs text-indigo-fg-soft font-semibold", "{pct}%" }
                                    }
                                }
                            }
                        }
                    }

                    // 1. Books section
                    if (tab == "all" || tab == "books") && !matched_books.is_empty() {
                        div {
                            class: "section-title",
                            {
                                let b_count = matched_books.len().to_string();
                                translate_fmt(locale, "palette.books_section", &[("count", &b_count)])
                            }
                        }
                        for b in matched_books.iter() {
                            {
                                let book_for_select = b.clone();
                                let book_for_read = b.clone();
                                let series_info = if let Some(ref s) = b.series {
                                    if let Some(idx) = b.series_index {
                                        format!(" • {s} #{idx}")
                                    } else {
                                        format!(" • {s}")
                                    }
                                } else {
                                    String::new()
                                };
                                rsx! {
                                    div {
                                        class: "palette-item row justify-between rounded-lg pointer transition-bg-ease py-10 px-14",
                                        onclick: move |_| {
                                            on_action.call(PaletteAction::SelectBook(book_for_select.clone()));
                                            on_close.call(());
                                        },
                                        div { class: "stack gap-2",
                                            span { class: "fs-md font-semibold text-primary", "{b.title}" }
                                            span { class: "fs-xs muted", "{b.author}{series_info}" }
                                        }
                                        div { class: "row gap-8",
                                            button {
                                                class: "btn btn-secondary fs-xs py-4 px-8",
                                                onclick: {
                                                    let b_r = book_for_read.clone();
                                                    move |e: Event<MouseData>| {
                                                        e.stop_propagation();
                                                        on_action.call(PaletteAction::ReadBook(b_r.clone()));
                                                        on_close.call(());
                                                    }
                                                },
                                                {translate(locale, "palette.read_btn")}
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // 2. Authors section
                    if (tab == "all" || tab == "authors") && !matched_authors.is_empty() {
                        div {
                            class: "section-title",
                            "{translate(locale, \"nav.authors\")}"
                        }
                        for author in matched_authors.iter() {
                            {
                                let a_clone = author.clone();
                                rsx! {
                                    div {
                                        class: "palette-item row justify-between rounded-lg pointer fs-md py-9 px-14",
                                        onclick: move |_| {
                                            on_action.call(PaletteAction::FilterAuthor(a_clone.clone()));
                                            on_close.call(());
                                        },
                                        span { "{author}" }
                                        span { class: "fs-xs muted", "{translate(locale, \"nav.authors\")}" }
                                    }
                                }
                            }
                        }
                    }

                    // 3. Series section
                    if (tab == "all" || tab == "series") && !matched_series.is_empty() {
                        div {
                            class: "section-title",
                            "{translate(locale, \"nav.series\")}"
                        }
                        for ser in matched_series.iter() {
                            {
                                let s_clone = ser.clone();
                                rsx! {
                                    div {
                                        class: "palette-item row justify-between rounded-lg pointer fs-md text-violet-fg-soft py-9 px-14",
                                        onclick: move |_| {
                                            on_action.call(PaletteAction::FilterSeries(s_clone.clone()));
                                            on_close.call(());
                                        },
                                        span { "{ser}" }
                                        span { class: "fs-xs muted", "{translate(locale, \"nav.series\")}" }
                                    }
                                }
                            }
                        }
                    }

                    // 4. Actions section
                    if (tab == "all" || tab == "actions") && !matched_actions.is_empty() {
                        div {
                            class: "section-title",
                            {translate(locale, "palette.quick_actions")}
                        }
                        for (label, action, _) in matched_actions.iter().take(if tab == "all" { 5 } else { 30 }) {
                            {
                                let act = (*action).clone();
                                rsx! {
                                    div {
                                        class: "palette-item row justify-between rounded-lg pointer fs-md text-primary transition-bg-ease py-10 px-14",
                                        onclick: move |_| {
                                            on_action.call(act.clone());
                                            on_close.call(());
                                        },
                                        span { "{label}" }
                                        span { class: "fs-xs text-accent", {translate(locale, "palette.run")} }
                                    }
                                }
                            }
                        }
                    }
                }

                // Footer tips
                div {
                    class: "row justify-between bg-black-30 border-t-subtle fs-xs muted py-8 px-16",
                    span { {translate(locale, "palette.tip")} }
                    span { "Vellum v1.0 • Rust Native" }
                }
            }
        }
    }
}
