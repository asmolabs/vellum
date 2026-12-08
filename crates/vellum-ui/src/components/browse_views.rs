//! Écrans dédiés inspirés de `BookOrbit` : Auteurs, Séries/Sagas, Historique de lecture et Annotations.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use vellum_core::reader_store::{BookUserData, Highlight};
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::Book;

use crate::components::{letter_bucket, IconKind, JumpRail, LucideIcon};
use crate::cover_cache::resolve_cover_src;
use crate::state::ViewMode;

#[derive(Clone, PartialEq)]
struct AuthorItem {
    name: String,
    total: usize,
    sample_cover: Option<(String, Option<String>)>,
}

#[component]
pub fn AuthorsView(
    locale: Locale,
    books: Vec<Book>,
    mut search_query: Signal<String>,
    mut view_mode: Signal<ViewMode>,
) -> Element {
    let mut local_q = use_signal(String::new);
    let mut sort_by_count = use_signal(|| false);
    let active_letter = use_signal(|| None::<char>);
    let mut visible_count = use_signal(|| 60_usize);

    use_effect(move || {
        let _ = (
            local_q.read().clone(),
            *active_letter.read(),
            *sort_by_count.read(),
        );
        visible_count.set(60);
    });

    let authors_map = use_memo(move || {
        let mut map: HashMap<String, AuthorItem> = HashMap::new();
        for b in &books {
            let key = if b.author.trim().is_empty() {
                translate(locale, "browse.unknown_author").to_string()
            } else {
                b.author.trim().to_string()
            };
            let entry = map.entry(key.clone()).or_insert_with(|| AuthorItem {
                name: key,
                total: 0,
                sample_cover: None,
            });
            entry.total += 1;
            if entry.sample_cover.is_none() && b.cover_path.is_some() {
                entry.sample_cover = Some((b.id.clone(), b.cover_path.clone()));
            }
        }
        map
    });

    let q_lower = local_q.read().trim().to_lowercase();
    let letter_filter = *active_letter.read();
    let base_list: Vec<AuthorItem> = authors_map
        .read()
        .values()
        .filter(|a| q_lower.is_empty() || a.name.to_lowercase().contains(&q_lower))
        .cloned()
        .collect();
    let available_letters: HashSet<char> =
        base_list.iter().map(|a| letter_bucket(&a.name)).collect();
    let mut list: Vec<AuthorItem> = base_list
        .into_iter()
        .filter(|a| letter_filter.is_none_or(|ch| letter_bucket(&a.name) == ch))
        .collect();

    if *sort_by_count.read() {
        list.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
    } else {
        list.sort_by(|a, b| a.name.cmp(&b.name));
    }

    let total_matched = list.len();
    let cur_visible = (*visible_count.read()).min(total_matched);

    rsx! {
        div { class: "pane-stack",
            // BrowseHeader (BookOrbit style)
            div { class: "library-header",
                div { class: "browse-title-row",
                    div { class: "library-title-group",
                        div { class: "browse-eyebrow", {translate(locale, "nav.browse")} }
                        div { class: "row gap-10",
                            span {
                                class: "icon-badge",
                                LucideIcon { kind: IconKind::Users, size: 16 }
                            }
                            h2 { "{translate(locale, \"browse.authors_title\")}" }
                            span { class: "library-count mt-0", "{total_matched}" }
                        }
                    }
                }

                div { class: "browse-command-bar",
                    div {
                        class: "search-field",
                        span { class: "row muted",
                            LucideIcon { kind: IconKind::Search, size: 14 }
                        }
                        input {
                            r#type: "text",
                            value: "{local_q}",
                            placeholder: translate(locale, "action.search"),
                            class: "search-field-input",
                            oninput: move |e| local_q.set(e.value()),
                        }
                        if !local_q.read().is_empty() {
                            button {
                                class: "bg-none border-0 muted pointer",
                                onclick: move |_| local_q.set(String::new()),
                                "✕"
                            }
                        }
                    }

                    select {
                        class: "h-30 fs-sm rounded-md bg-base text-primary border-subtle outline-none pointer py-0 px-10",
                        value: if *sort_by_count.read() { "count" } else { "name" },
                        onchange: move |e| sort_by_count.set(e.value() == "count"),
                        option { value: "name", {translate(locale, "browse.sort_name")} }
                        option { value: "count", {translate(locale, "browse.sort_book_count")} }
                    }
                }
            }

            div { class: "flex gap-14 items-start",
                div { class: "stack flex-1 min-w-0 gap-14",
                    div { class: "grid cols-fill-220 gap-14",
                        for author_item in list[..cur_visible].iter() {
                            {
                                let author_q = author_item.name.clone();
                                let count = author_item.total;
                                let cover = author_item.sample_cover.as_ref().and_then(|(id, path)| resolve_cover_src(id, path.as_deref(), true));
                                rsx! {
                                    div {
                                        key: "auth-{author_item.name}",
                                        class: "row gap-12 rounded-xl bg-card border-subtle pointer transition-card py-12 px-14",
                                        onclick: move |_| {
                                            search_query.set(format!("author:\"{author_q}\""));
                                            view_mode.set(ViewMode::Grid);
                                        },
                                        div {
                                            class: "row w-46 h-46 rounded-full overflow-hidden bg-accent-glow border-subtle justify-center shrink-0",
                                            if let Some(src) = cover {
                                                img { src: "{src}", class: "cover-fill" }
                                            } else {
                                                span { class: "fs-lg font-bold text-accent", "{author_item.name.chars().next().unwrap_or('A')}" }
                                            }
                                        }
                                        div { class: "min-w-0 flex-1",
                                            div { class: "fs-md-plus font-semibold text-primary nowrap overflow-hidden text-ellipsis", "{author_item.name}" }
                                            div { class: "fs-xs-plus muted", {translate_fmt(locale, "status.books_count", &[("count", &count.to_string())])} }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if cur_visible < total_matched {
                        div { class: "flex justify-center py-16 px-0",
                            button {
                                class: "btn btn-secondary fs-sm rounded-lg py-6 px-16",
                                onclick: move |_| {
                                    let cur = *visible_count.peek();
                                    visible_count.set((cur + 60).min(total_matched));
                                },
                                "{translate(locale, \"common.load_more\")} ({cur_visible} / {total_matched})"
                            }
                        }
                    }
                }
                if !available_letters.is_empty() {
                    JumpRail {
                        available_letters,
                        locale,
                        active_letter,
                    }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
struct SeriesItem {
    name: String,
    total: usize,
    finished: usize,
    on_device_count: usize,
    covers: Vec<(String, Option<String>)>,
    lang_counts: HashMap<String, usize>,
}

#[component]
pub fn SeriesView(
    locale: Locale,
    books: Vec<Book>,
    mut selected_series: Signal<Option<String>>,
    mut view_mode: Signal<ViewMode>,
    #[props(default)] has_connected_device: bool,
    #[props(default)] on_device_book_ids: HashSet<String>,
) -> Element {
    let mut local_q = use_signal(String::new);
    let mut sort_by_count = use_signal(|| false);
    let active_letter = use_signal(|| None::<char>);
    let mut visible_count = use_signal(|| 60_usize);

    use_effect(move || {
        let _ = (
            local_q.read().clone(),
            *active_letter.read(),
            *sort_by_count.read(),
        );
        visible_count.set(60);
    });

    let series_map = use_memo(move || {
        let mut map: HashMap<String, SeriesItem> = HashMap::new();
        for b in &books {
            if let Some(ref s) = b.series {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    let entry = map
                        .entry(trimmed.to_string())
                        .or_insert_with(|| SeriesItem {
                            name: trimmed.to_string(),
                            total: 0,
                            finished: 0,
                            on_device_count: 0,
                            covers: Vec::with_capacity(3),
                            lang_counts: HashMap::new(),
                        });
                    entry.total += 1;
                    if b.is_finished {
                        entry.finished += 1;
                    }
                    if on_device_book_ids.contains(&b.id) {
                        entry.on_device_count += 1;
                    }
                    if let Some(lang) = vellum_core::effective_book_language(b) {
                        *entry.lang_counts.entry(lang).or_insert(0) += 1;
                    }
                    if entry.covers.len() < 3 && b.cover_path.is_some() {
                        entry.covers.push((b.id.clone(), b.cover_path.clone()));
                    }
                }
            }
        }
        map
    });

    let q_lower = local_q.read().trim().to_lowercase();
    let letter_filter = *active_letter.read();
    let base_series: Vec<SeriesItem> = series_map
        .read()
        .values()
        .filter(|s| q_lower.is_empty() || s.name.to_lowercase().contains(&q_lower))
        .cloned()
        .collect();
    let available_letters: HashSet<char> =
        base_series.iter().map(|s| letter_bucket(&s.name)).collect();
    let mut series_list: Vec<SeriesItem> = base_series
        .into_iter()
        .filter(|s| letter_filter.is_none_or(|ch| letter_bucket(&s.name) == ch))
        .collect();

    if *sort_by_count.read() {
        series_list.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
    } else {
        series_list.sort_by(|a, b| a.name.cmp(&b.name));
    }

    let total_matched = series_list.len();
    let cur_visible = (*visible_count.read()).min(total_matched);

    rsx! {
        div { class: "pane-stack",
            div { class: "library-header",
                div { class: "browse-title-row",
                    div { class: "library-title-group",
                        div { class: "browse-eyebrow", {translate(locale, "nav.browse")} }
                        div { class: "row gap-10",
                            span {
                                class: "icon-badge",
                                LucideIcon { kind: IconKind::Layers, size: 16 }
                            }
                            h2 { "{translate(locale, \"browse.series_title\")}" }
                            span { class: "library-count mt-0", "{total_matched}" }
                        }
                    }
                }

                div { class: "browse-command-bar",
                    div {
                        class: "search-field",
                        span { class: "row muted",
                            LucideIcon { kind: IconKind::Search, size: 14 }
                        }
                        input {
                            r#type: "text",
                            value: "{local_q}",
                            placeholder: translate(locale, "action.search"),
                            class: "search-field-input",
                            oninput: move |e| local_q.set(e.value()),
                        }
                    }

                    select {
                        class: "h-30 fs-sm rounded-md bg-base text-primary border-subtle outline-none pointer py-0 px-10",
                        value: if *sort_by_count.read() { "count" } else { "name" },
                        onchange: move |e| sort_by_count.set(e.value() == "count"),
                        option { value: "name", {translate(locale, "browse.sort_name")} }
                        option { value: "count", {translate(locale, "browse.sort_volume_count")} }
                    }
                }
            }

            if total_matched == 0 {
                div { class: "text-center muted p-40",
                    "{translate(locale, \"browse.series_empty\")}"
                }
            } else {
                div { class: "flex gap-14 items-start",
                    div { class: "stack flex-1 min-w-0 gap-14",
                        div { class: "grid cols-fill-260 gap-14",
                            for series_item in series_list[..cur_visible].iter() {
                                {
                                    let s_clone = series_item.name.clone();
                                    let count = series_item.total;
                                    let finished_count = series_item.finished;
                                    let pct = (finished_count * 100).checked_div(count).unwrap_or(0);
                                    let series_flag = series_item
                                        .lang_counts
                                        .iter()
                                        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                                        .and_then(|(code, _)| vellum_core::language_flag_and_name(code));
                                    let covers: Vec<String> = series_item
                                        .covers
                                        .iter()
                                        .filter_map(|(id, path)| resolve_cover_src(id, path.as_deref(), true))
                                        .collect();
                                    rsx! {
                                        div {
                                            key: "ser-{series_item.name}",
                                            class: "row gap-14 rounded-xl bg-card border-subtle pointer p-14",
                                            onclick: move |_| {
                                                selected_series.set(Some(s_clone.clone()));
                                                view_mode.set(ViewMode::Grid);
                                            },
                                            // BookOrbit-style 3-cover stacked fan
                                            div { class: "row relative w-68 h-80 shrink-0",
                                                if covers.is_empty() {
                                                    div {
                                                        class: "row w-54 h-78 rounded-md bg-accent-glow border-subtle justify-center text-accent",
                                                        LucideIcon { kind: IconKind::Layers, size: 20 }
                                                    }
                                                } else {
                                                    for (idx, src) in covers.iter().enumerate() {
                                                        img {
                                                            src: "{src}",
                                                            class: "absolute w-52 h-76 rounded-md object-cover border-subtle shadow-4-10-30", style: "left: {idx * 8}px; z-index: {10 - idx};",
                                                        }
                                                    }
                                                }
                                            }
                                            div { class: "stack flex-1 min-w-0 gap-6",
                                                div { class: "row min-w-0 gap-6",
                                                    if let Some((flag, lang_name)) = series_flag {
                                                        span { class: "fs-base leading-1 shrink-0", title: "{lang_name}", "{flag}" }
                                                    }
                                                    div { class: "fs-base font-bold text-primary nowrap overflow-hidden text-ellipsis", "{series_item.name}" }
                                                }
                                                div { class: "row flex-wrap fs-xs-plus muted gap-6",
                                                    span { {translate_fmt(locale, "browse.series_counts", &[("count", &count.to_string()), ("finished", &finished_count.to_string())])} }
                                                    if has_connected_device && series_item.on_device_count > 0 {
                                                        span { class: "format-pill bg-emerald-20 text-success-fg border-emerald-40 fs-2xs py-1 px-6",
                                                            "📱 {series_item.on_device_count}/{count}"
                                                        }
                                                    }
                                                }
                                                div { class: "h-5 bg-subtle rounded-sm overflow-hidden",
                                                    div { class: "h-full bg-accent", style: "width: {pct}%;" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if cur_visible < total_matched {
                            div { class: "flex justify-center py-16 px-0",
                                button {
                                    class: "btn btn-secondary fs-sm rounded-lg py-6 px-16",
                                    onclick: move |_| {
                                        let cur = *visible_count.peek();
                                        visible_count.set((cur + 60).min(total_matched));
                                    },
                                    "{translate(locale, \"common.load_more\")} ({cur_visible} / {total_matched})"
                                }
                            }
                        }
                    }
                    if !available_letters.is_empty() {
                        JumpRail {
                            available_letters,
                            locale,
                            active_letter,
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ReadingHistoryView(
    locale: Locale,
    books: Vec<Book>,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
) -> Element {
    let mut local_q = use_signal(String::new);
    let q_lower = local_q.read().trim().to_lowercase();

    let mut history: Vec<Book> = books
        .into_iter()
        .filter(|b| b.last_read_at.is_some() || b.progress_percent > 0.0 || b.is_finished)
        .filter(|b| {
            q_lower.is_empty()
                || b.title.to_lowercase().contains(&q_lower)
                || b.author.to_lowercase().contains(&q_lower)
        })
        .collect();
    history.sort_by(|a, b| b.last_read_at.cmp(&a.last_read_at));

    rsx! {
        div { class: "pane-stack",
            div { class: "library-header",
                div { class: "browse-title-row",
                    div { class: "library-title-group",
                        div { class: "browse-eyebrow", {translate(locale, "nav.reading_zone")} }
                        div { class: "row gap-10",
                            span {
                                class: "icon-badge",
                                LucideIcon { kind: IconKind::History, size: 16 }
                            }
                            h2 { "{translate(locale, \"browse.history_title\")}" }
                            span { class: "library-count mt-0", "{history.len()}" }
                        }
                    }
                }

                div { class: "browse-command-bar",
                    div {
                        class: "search-field",
                        span { class: "row muted",
                            LucideIcon { kind: IconKind::Search, size: 14 }
                        }
                        input {
                            r#type: "text",
                            value: "{local_q}",
                            placeholder: translate(locale, "action.search"),
                            class: "search-field-input",
                            oninput: move |e| local_q.set(e.value()),
                        }
                    }
                }
            }

            if history.is_empty() {
                div { class: "text-center muted p-40",
                    "{translate(locale, \"browse.history_empty\")}"
                }
            } else {
                div { class: "stack gap-10",
                    for b in history {
                        {
                            let b_sel = b.clone();
                            let b_read = b.clone();
                            let pct = b.progress_percent.round() as i32;
                            let date_str = b.last_read_at.as_deref().unwrap_or("-");
                            let cover_src = resolve_cover_src(&b.id, b.cover_path.as_deref(), true);
                            rsx! {
                                div {
                                    key: "hist-{b.id}",
                                    class: "row justify-between gap-12 rounded-xl bg-card border-subtle py-12 px-16",
                                    div {
                                        class: "row gap-12 flex-1 min-w-0 pointer",
                                        onclick: move |_| on_select.call(b_sel.clone()),
                                        div {
                                            class: "row w-36 h-52 rounded-md overflow-hidden bg-surface border-subtle shrink-0 justify-center",
                                            if let Some(src) = cover_src {
                                                img { src: "{src}", class: "cover-fill" }
                                            } else {
                                                LucideIcon { kind: IconKind::BookOpen, size: 15 }
                                            }
                                        }
                                        div { class: "min-w-0 flex-1",
                                            div { class: "fs-md-plus font-semibold text-primary nowrap overflow-hidden text-ellipsis", "{b.title}" }
                                            div { class: "fs-xs-plus muted", "{b.author} • {date_str}" }
                                        }
                                    }
                                    div { class: "row gap-12",
                                        span { class: "fs-sm font-bold text-accent", "{pct}%" }
                                        button {
                                            class: "btn btn-primary fs-xs-plus py-5 px-12",
                                            onclick: move |_| on_read.call(b_read.clone()),
                                            "{translate(locale, \"home.resume_btn\")}"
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

#[component]
pub fn AnnotationsView(
    books: Vec<Book>,
    locale: Locale,
    data_dir: std::path::PathBuf,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
) -> Element {
    let mut query = use_signal(String::new);
    let mut color_filter = use_signal(|| None::<String>);

    let book_map: HashMap<String, Book> = books.iter().map(|b| (b.id.clone(), b.clone())).collect();
    let all_highlights: Vec<Highlight> = BookUserData::load_all_highlights(&data_dir);
    let q_lower = query.read().trim().to_lowercase();
    let cur_color = color_filter.read().clone();

    let filtered: Vec<Highlight> = all_highlights
        .into_iter()
        .filter(|h| {
            if let Some(ref c) = cur_color {
                if &h.color != c {
                    return false;
                }
            }
            if !q_lower.is_empty() {
                let book_title = book_map
                    .get(&h.book_id)
                    .map(|b| b.title.to_lowercase())
                    .unwrap_or_default();
                let matches_text = h.selected_text.to_lowercase().contains(&q_lower)
                    || h.note
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&q_lower)
                    || book_title.contains(&q_lower);
                if !matches_text {
                    return false;
                }
            }
            true
        })
        .collect();

    rsx! {
        div { class: "pane-stack",
            div { class: "library-header",
                div { class: "browse-title-row",
                    div { class: "library-title-group",
                        div { class: "browse-eyebrow", {translate(locale, "nav.reading_zone")} }
                        div { class: "row gap-10",
                            span {
                                class: "w-30 h-30 rounded-lg bg-yellow-16 text-star inline-flex items-center justify-center",
                                LucideIcon { kind: IconKind::Highlighter, size: 16 }
                            }
                            h2 { {translate(locale, "browse.annotations_title")} }
                            span { class: "library-count mt-0", "{filtered.len()}" }
                        }
                    }
                }

                div { class: "browse-command-bar",
                    div {
                        class: "search-field",
                        span { class: "row muted",
                            LucideIcon { kind: IconKind::Search, size: 14 }
                        }
                        input {
                            r#type: "text",
                            value: "{query}",
                            placeholder: translate(locale, "browse.annotations_filter_ph"),
                            class: "search-field-input",
                            oninput: move |e| query.set(e.value()),
                        }
                    }
                    div { class: "row gap-4",
                        for (label, val) in [
                            (translate(locale, "browse.color_all"), None),
                            (translate(locale, "browse.color_yellow"), Some("yellow")),
                            (translate(locale, "browse.color_green"), Some("green")),
                            (translate(locale, "browse.color_blue"), Some("blue")),
                            (translate(locale, "browse.color_pink"), Some("pink")),
                        ] {
                            {
                                let is_on = cur_color.as_deref() == val;
                                rsx! {
                                    button {
                                        class: if is_on {
                                            "rounded-md bg-accent text-on-accent border-0 fs-xs-plus font-semibold pointer py-4 px-9"
                                        } else {
                                            "rounded-md bg-base muted border-subtle fs-xs-plus pointer py-4 px-9"
                                        },
                                        onclick: move |_| color_filter.set(val.map(str::to_string)),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if filtered.is_empty() {
                div { class: "text-center muted bg-card rounded-xl border-dashed-subtle p-48",
                    {translate(locale, "browse.annotations_empty")}
                }
            } else {
                div { class: "stack gap-10",
                    for h in filtered {
                        {
                            let book_opt = book_map.get(&h.book_id).cloned();
                            let book_title = book_opt.as_ref().map(|b| b.title.clone()).unwrap_or_else(|| translate(locale, "browse.unknown_book").to_string());
                            let book_author = book_opt.as_ref().map(|b| b.author.clone()).unwrap_or_default();
                            let bg = h.color_rgba();
                            rsx! {
                                div {
                                    key: "ann-{h.id}",
                                    class: "stack rounded-xl bg-card border-subtle gap-8 py-14 px-16",
                                    div { class: "row justify-between gap-8",
                                        div {
                                            class: "fs-sm-plus font-semibold text-accent pointer",
                                            onclick: {
                                                let b = book_opt.clone();
                                                move |_| {
                                                    if let Some(ref book) = b {
                                                        on_select.call(book.clone());
                                                    }
                                                }
                                            },
                                            "{book_title} — {book_author}"
                                        }
                                        div { class: "row gap-8",
                                            span { class: "fs-xs muted", "{h.chapter_title}" }
                                            if let Some(book) = book_opt.clone() {
                                                button {
                                                    class: "btn btn-secondary fs-xs py-3 px-8",
                                                    onclick: move |_| on_read.call(book.clone()),
                                                    {translate(locale, "browse.open")}
                                                }
                                            }
                                        }
                                    }
                                    blockquote {
                                        class: "rounded-md fs-md leading-1-5 text-primary py-8 px-12 m-0", style: "background: {bg};",
                                        "{h.selected_text}"
                                    }
                                    if let Some(ref note) = h.note {
                                        if !note.trim().is_empty() {
                                            div { class: "fs-sm text-secondary border-l-2-active pl-8",
                                                {translate_fmt(locale, "browse.note", &[("note", note)])}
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
