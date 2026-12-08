#![allow(dead_code)]
use dioxus::prelude::*;
use vellum_core::{translate, Locale};
use vellum_domain::Book;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KanbanTargetStatus {
    ToRead,
    Reading,
    Finished,
    Favorite,
}

#[component]
pub fn KanbanBoard(
    locale: Locale,
    books: Vec<Book>,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
    on_change_status: EventHandler<(String, KanbanTargetStatus)>,
) -> Element {
    let to_read_books: Vec<Book> = books
        .iter()
        .filter(|b| b.progress_percent == 0.0 && !b.is_finished)
        .cloned()
        .collect();

    let reading_books: Vec<Book> = books
        .iter()
        .filter(|b| b.progress_percent > 0.0 && !b.is_finished)
        .cloned()
        .collect();

    let finished_books: Vec<Book> = books
        .iter()
        .filter(|b| b.is_finished || b.progress_percent >= 100.0)
        .cloned()
        .collect();

    let favorite_books: Vec<Book> = books
        .iter()
        .filter(|b| {
            b.rating.unwrap_or(0) >= 4
                || b.tags.iter().any(|t| {
                    let n = t.name.to_lowercase();
                    n.contains("coup de c") || n.contains("favori")
                })
        })
        .cloned()
        .collect();

    rsx! {
        div {
            class: "kanban-board-container flex-1 grid cols-4 gap-16 overflow-x-auto min-h-400 h-full px-0 pt-4 pb-16",

            // 1. Colonne : À lire (PAL)
            KanbanColumn {
                locale: locale,
                icon: "⏳",
                title: translate(locale, "kanban.to_read").to_string(),
                accent_color: "var(--sky-fg)",
                books: to_read_books,
                current_col: KanbanTargetStatus::ToRead,
                on_select: on_select,
                on_read: on_read,
                on_change_status: on_change_status,
            }

            // 2. Colonne : En cours
            KanbanColumn {
                locale: locale,
                icon: "📖",
                title: translate(locale, "kanban.reading").to_string(),
                accent_color: "var(--warning)",
                books: reading_books,
                current_col: KanbanTargetStatus::Reading,
                on_select: on_select,
                on_read: on_read,
                on_change_status: on_change_status,
            }

            // 3. Colonne : Terminés
            KanbanColumn {
                locale: locale,
                icon: "✅",
                title: translate(locale, "kanban.finished").to_string(),
                accent_color: "var(--success)",
                books: finished_books,
                current_col: KanbanTargetStatus::Finished,
                on_select: on_select,
                on_read: on_read,
                on_change_status: on_change_status,
            }

            // 4. Colonne : Coups de cœur
            KanbanColumn {
                locale: locale,
                icon: "⭐",
                title: translate(locale, "kanban.favorites").to_string(),
                accent_color: "var(--purple-fg)",
                books: favorite_books,
                current_col: KanbanTargetStatus::Favorite,
                on_select: on_select,
                on_read: on_read,
                on_change_status: on_change_status,
            }
        }
    }
}

#[component]
fn KanbanColumn(
    locale: Locale,
    icon: &'static str,
    title: String,
    accent_color: &'static str,
    books: Vec<Book>,
    current_col: KanbanTargetStatus,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
    on_change_status: EventHandler<(String, KanbanTargetStatus)>,
) -> Element {
    let count = books.len();

    rsx! {
        div {
            class: "kanban-column stack bg-card border-line rounded-xl min-w-250 overflow-hidden",

            // Column Header
            div {
                class: "row justify-between bg-white-2 py-12 px-14", style: "border-bottom: 2px solid {accent_color};",
                div { class: "row gap-8",
                    span { class: "fs-lg", "{icon}" }
                    span { class: "fs-base font-bold text-primary", "{title}" }
                }
                span {
                    class: "fs-xs font-bold bg-white-6 rounded-card py-2 px-8", style: "color: {accent_color};",
                    "{count}"
                }
            }

            // Books List inside Column
            div {
                class: "stack flex-1 overflow-y-auto gap-10 p-10",
                if books.is_empty() {
                    div {
                        class: "text-center text-secondary fs-sm italic py-30 px-10",
                        {translate(locale, "kanban.empty_col")}
                    }
                } else {
                    for book in books.into_iter() {
                        KanbanCard {
                            key: "{book.id}",
                            locale: locale,
                            book: book,
                            current_col: current_col,
                            on_select: on_select,
                            on_read: on_read,
                            on_change_status: on_change_status,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn KanbanCard(
    locale: Locale,
    book: Book,
    current_col: KanbanTargetStatus,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
    on_change_status: EventHandler<(String, KanbanTargetStatus)>,
) -> Element {
    let b_id = book.id.clone();
    let title = book.title.clone();
    let author = book.author.clone();
    let cover_path = book.cover_path.clone();
    let progress = book.progress_percent;
    let formats = book.formats.clone();

    let cover_src = crate::cover_cache::resolve_cover_src(&b_id, cover_path.as_deref(), true);

    rsx! {
        div {
            class: "kanban-card stack bg-base border-line rounded-lg gap-8 pointer transition-card-shadow p-10",
            onclick: {
                let book = book.clone();
                move |_| on_select.call(book.clone())
            },

            // Card Top: Thumbnail + Details
            div { class: "flex gap-10 items-start",
                // Cover Thumbnail
                div {
                    class: "row w-44 h-62 shrink-0 rounded-sm overflow-hidden bg-white-5 justify-center shadow-2-4-30",
                    if let Some(src) = cover_src {
                        img {
                            src: "{src}",
                            alt: "{title}",
                            class: "cover-fill",
                            loading: "lazy",
                        }
                    } else {
                        span { class: "fs-2xl", "📖" }
                    }
                }

                // Text Details
                div { class: "stack flex-1 min-w-0 gap-2",
                    div {
                        class: "line-clamp-2 fs-md font-bold text-primary leading-1-3 overflow-hidden text-ellipsis",
                        title: "{title}",
                        "{title}"
                    }
                    div {
                        class: "fs-xs text-secondary overflow-hidden text-ellipsis nowrap",
                        "{author}"
                    }

                    if let Some(ref s) = book.series {
                        span {
                            class: "fs-2xs text-violet-fg-soft overflow-hidden text-ellipsis nowrap mt-2",
                            "📚 {s}"
                        }
                    }

                    // Formats Chips
                    div { class: "flex gap-4 flex-wrap mt-4",
                        for fmt in formats.iter() {
                            span {
                                class: "fs-3xs font-bold rounded-sm bg-white-8 text-secondary py-1 px-4",
                                "{fmt.format.to_uppercase()}"
                            }
                        }
                    }
                }
            }

            // Progress bar if in reading column
            if current_col == KanbanTargetStatus::Reading {
                div { class: "mt-2",
                    div { class: "flex justify-between fs-2xs text-warning font-semibold mb-2",
                        span { {translate(locale, "kanban.progress")} }
                        span { "{progress as i32}%" }
                    }
                    div { class: "w-full h-4 bg-white-10 rounded-xs overflow-hidden",
                        div {
                            class: "h-full bg-warning rounded-xs transition-width-slow", style: "width: {progress}%;"
                        }
                    }
                }
            }

            // Quick Actions Bar
            div {
                class: "row justify-between border-t-white-5 pt-6 mt-4",
                onclick: move |e| e.stop_propagation(),

                // Action Read
                button {
                    class: "btn btn-secondary row fs-xs gap-4 py-3 px-8",
                    title: translate(locale, "kanban.open_reader"),
                    onclick: {
                        let book = book.clone();
                        move |_| on_read.call(book.clone())
                    },
                    {translate(locale, "kanban.read_btn")}
                }

                // Transition button based on current status
                match current_col {
                    KanbanTargetStatus::ToRead => {
                        let id = b_id.clone();
                        let ch = on_change_status;
                        rsx! {
                            button {
                                class: "btn btn-primary fs-2xs bg-warning-20 text-warning border-warning-40 py-3 px-8",
                                onclick: move |_| ch.call((id.clone(), KanbanTargetStatus::Reading)),
                                {translate(locale, "kanban.start")}
                            }
                        }
                    },
                    KanbanTargetStatus::Reading => {
                        let id = b_id.clone();
                        let ch = on_change_status;
                        rsx! {
                            button {
                                class: "btn btn-primary fs-2xs bg-success-20 text-success-fg border-success-40 py-3 px-8",
                                onclick: move |_| ch.call((id.clone(), KanbanTargetStatus::Finished)),
                                {translate(locale, "kanban.finish")}
                            }
                        }
                    },
                    KanbanTargetStatus::Finished => {
                        let id = b_id.clone();
                        let ch = on_change_status;
                        rsx! {
                            button {
                                class: "btn btn-secondary fs-2xs text-purple-fg py-3 px-8",
                                onclick: move |_| ch.call((id.clone(), KanbanTargetStatus::Favorite)),
                                {translate(locale, "kanban.favorite")}
                            }
                        }
                    },
                    KanbanTargetStatus::Favorite => {
                        let id = b_id.clone();
                        let ch = on_change_status;
                        rsx! {
                            button {
                                class: "btn btn-secondary fs-2xs py-3 px-8",
                                onclick: move |_| ch.call((id.clone(), KanbanTargetStatus::ToRead)),
                                {translate(locale, "kanban.move_to_read")}
                            }
                        }
                    },
                }
            }
        }
    }
}
