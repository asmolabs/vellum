use crate::components::{IconKind, LucideIcon};
use crate::cover_cache::resolve_cover_src;
use crate::state::MediaType;
use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::Book;

#[component]
pub fn BookCard(
    book: Book,
    locale: Locale,
    is_selected: bool,
    selection_mode: bool,
    on_toggle_select: EventHandler<String>,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
    #[props(default)] series_stack: Option<(String, usize)>,
    #[props(default)] series_language: Option<String>,
    #[props(default)] on_device: bool,
    #[props(default)] series_on_device: Option<(usize, usize)>,
    #[props(default)] on_quick_view: Option<EventHandler<Book>>,
    #[props(default = false)] show_label: bool,
) -> Element {
    let title = book.title.clone();
    let author = book.author.clone();
    let formats = book.formats.clone();
    let progress = book.progress_percent;
    let is_finished = book.is_finished;
    let book_id = book.id.clone();
    let effective_lang = series_language
        .clone()
        .or_else(|| vellum_core::effective_book_language(&book));
    let lang_badge = effective_lang
        .as_deref()
        .and_then(vellum_core::language_flag_and_name);

    let is_audiobook_only =
        MediaType::Audiobooks.matches_book(&book) && !MediaType::Books.matches_book(&book);
    let cover_ratio = if is_audiobook_only {
        "aspect-square"
    } else {
        "aspect-cover"
    };
    let cover_src = resolve_cover_src(&book_id, book.cover_path.as_deref(), true);

    rsx! {
        div {
            class: if is_selected { "book-card selected" } else { "book-card" },
            title: "{title} — {author}",
            class: if is_selected { "border-c-indigo-fg glow-indigo scale-102" } else { "" },
            onclick: {
                let book = book.clone();
                let b_id = book.id.clone();
                move |_e: Event<MouseData>| {
                    if selection_mode {
                        on_toggle_select.call(b_id.clone());
                    } else {
                        on_select.call(book.clone());
                    }
                }
            },
            ondoubleclick: {
                let book = book.clone();
                move |_| on_read.call(book.clone())
            },

            div { class: "cover-container {cover_ratio}",
                // Selection Checkbox Button
                div {
                    class: if is_selected { "card-select-btn selected" } else { "card-select-btn" },
                    class: if is_selected || selection_mode {
                        "row absolute top-8 left-8 w-22 h-22 rounded-full justify-center z-5 pointer bg-indigo border-2-white shadow-2-6-50 fs-xs font-bold text-white"
                    } else {
                        "row absolute top-8 left-8 w-22 h-22 rounded-full justify-center z-5 pointer bg-black-50 border-2-white-40 opacity-0 transition-opacity"
                    },
                    onclick: {
                        let b_id = book_id.clone();
                        move |e: Event<MouseData>| {
                            e.stop_propagation();
                            on_toggle_select.call(b_id.clone());
                        }
                    },
                    if is_selected { "✓" } else { "" }
                }

                // Series stack badge OR Reading status badge (top-right, BookOrbit style)
                if let Some((_, count)) = series_stack {
                    div {
                        class: "row absolute top-8 right-8 rounded-pill bg-indigo-92 text-white fs-2xs font-bold gap-4 z-5 shadow-2-6-40 py-2 px-7",
                        {translate_fmt(locale, "card.volumes_count", &[("count", &count.to_string())])}
                    }
                } else if is_finished {
                    div {
                        class: "row absolute top-8 right-8 rounded-pill bg-success-90 text-white fs-2xs font-bold gap-3 z-4 shadow-2-6-35 py-2 px-6",
                        "✓"
                    }
                } else if progress > 0.0 {
                    div {
                        class: "absolute top-8 right-8 rounded-pill bg-navy-82 border-white-16 text-slate-fg-light fs-2xs font-bold tabular-nums z-4 py-2 px-6",
                        "{progress.round() as u32}%"
                    }
                }

                if let Some(src) = cover_src {
                    img {
                        class: "cover-image",
                        src: "{src}",
                        alt: "{title}",
                        loading: "lazy",
                    }
                } else {
                    div { class: "cover-fallback",
                        span { class: "fallback-title", "{title}" }
                        span { class: "fallback-author", "{author}" }
                    }
                }

                // Format & Language Badges (bottom-left, BookOrbit style)
                div {
                    class: "format-badges top-auto right-auto bottom-8 left-8",
                    if let Some((flag, lang_name)) = lang_badge {
                        span {
                            class: "format-pill fs-sm leading-1 px-5 py-2",
                            title: "{lang_name}",
                            "{flag}"
                        }
                    }
                    for fmt in formats.iter().take(2) {
                        span { class: "format-pill", "{fmt.format.to_uppercase()}" }
                    }
                    if let Some((on_dev, total)) = series_on_device {
                        if on_dev > 0 {
                            span {
                                class: "format-pill",
                                title: "{on_dev} sur {total} présent(s) sur la liseuse",
                                style: "background: rgba(16, 185, 129, 0.9); color: #fff; border-color: rgba(16, 185, 129, 0.9);",
                                "📱 {on_dev}/{total}"
                            }
                        }
                    } else if on_device {
                        span {
                            class: "format-pill",
                            title: "Présent sur la liseuse",
                            style: "background: rgba(16, 185, 129, 0.9); color: #fff; border-color: rgba(16, 185, 129, 0.9);",
                            "📱"
                        }
                    }
                }

                // Hover quick-view & quick-read buttons (bottom-right, BookOrbit style)
                if let Some(qv) = on_quick_view {
                    button {
                        class: "book-card-play right-48 bg-navy-85",
                        title: translate(locale, "card.quick_view"),
                        onclick: {
                            let book = book.clone();
                            move |e: Event<MouseData>| {
                                e.stop_propagation();
                                qv.call(book.clone());
                            }
                        },
                        LucideIcon { kind: IconKind::Eye, size: 14 }
                    }
                }
                button {
                    class: "book-card-play",
                    title: "{title}",
                    onclick: {
                        let book = book.clone();
                        move |e: Event<MouseData>| {
                            e.stop_propagation();
                            on_read.call(book.clone());
                        }
                    },
                    if is_audiobook_only {
                        LucideIcon { kind: IconKind::Headphones, size: 15 }
                    } else {
                        LucideIcon { kind: IconKind::BookOpen, size: 15 }
                    }
                }

                if progress > 0.0 {
                    div {
                        class: "absolute bottom-0 left-0 right-0 h-3 bg-black-45",
                        div {
                            class: "progress-bar",
                            style: "width: {progress.clamp(0.0, 100.0)}%;",
                        }
                    }
                }
            }

            if show_label {
                div { class: "book-card-meta",
                    div { class: "book-card-title", "{title}" }
                    div { class: "book-card-author",
                        if author.is_empty() { "—" } else { "{author}" }
                    }
                }
            }
        }
    }
}
