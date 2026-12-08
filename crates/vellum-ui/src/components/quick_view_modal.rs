//! Aperçu rapide d'un livre (inspiré de `BookQuickView` dans `BookOrbit`).

use crate::components::{IconKind, LucideIcon};
use crate::cover_cache::resolve_cover_src;
use crate::library_logic::{compute_metadata_score, metadata_score_tooltip};
use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::Book;

#[component]
pub fn BookQuickView(
    book: Book,
    locale: Locale,
    on_close: EventHandler<()>,
    on_read: EventHandler<Book>,
    on_open_details: EventHandler<Book>,
    #[props(default)] on_download: Option<EventHandler<Book>>,
) -> Element {
    let cover_src = resolve_cover_src(&book.id, book.cover_path.as_deref(), true);
    let (score, missing) = compute_metadata_score(&book);
    let score_tip = metadata_score_tooltip(locale, &missing);
    let score_tone = if score >= 80 {
        "tone-success"
    } else if score >= 50 {
        "tone-warning"
    } else {
        "tone-danger"
    };

    rsx! {
        div {
            class: "modal-overlay",
            onclick: move |_| on_close.call(()),
            div {
                class: "stack w-min-640-94vw bg-card border-active rounded-2xl shadow-24-60-55 gap-16 p-20",
                onclick: move |e| e.stop_propagation(),

                div { class: "flex gap-18 items-start",
                    // Cover
                    div {
                        class: "w-120 shrink-0 aspect-cover rounded-card overflow-hidden bg-surface-raised border-subtle",
                        if let Some(src) = cover_src {
                            img { src: "{src}", class: "cover-fill" }
                        } else {
                            div { class: "cover-fallback",
                                span { class: "fallback-title", "{book.title}" }
                            }
                        }
                    }

                    // Details
                    div { class: "stack flex-1 min-w-0 gap-8",
                        div { class: "flex justify-between items-start gap-8",
                            div {
                                h3 { class: "fs-xl font-bold text-primary m-0", "{book.title}" }
                                div { class: "fs-md text-secondary mt-2", "{book.author}" }
                            }
                            button {
                                class: "bg-none border-0 muted pointer fs-lg py-2 px-6",
                                onclick: move |_| on_close.call(()),
                                "✕"
                            }
                        }

                        // Metadata pills: Series, Rating, Formats, Metadata Score
                        div { class: "row flex-wrap gap-6",
                            if let Some(ref s) = book.series {
                                if !s.trim().is_empty() {
                                    span {
                                        class: "rounded-md bg-violet-16 text-violet-fg-soft fs-xs font-semibold py-2 px-8",
                                        if let Some(idx) = book.series_index { "{s} #{idx}" } else { "{s}" }
                                    }
                                }
                            }
                            if let Some(r) = book.rating {
                                span { class: "rounded-md bg-amber-16 text-warning-fg-light fs-xs font-semibold py-2 px-8",
                                    "★ {r:.1}"
                                }
                            }
                            for fmt in &book.formats {
                                span { class: "format-pill", "{fmt.format.to_uppercase()}" }
                            }
                            span {
                                title: "{score_tip}",
                                class: "rounded-md bg-white-6 fs-xs font-semibold py-2 px-8 text-tone {score_tone}",
                                {translate_fmt(locale, "meta.score", &[("score", &score.to_string())])}
                            }
                        }

                        // Synopsis
                        div {
                            class: "fs-sm-plus leading-1-5 text-secondary max-h-130 overflow-y-auto",
                            if let Some(ref desc) = book.description {
                                if !desc.trim().is_empty() {
                                    "{desc}"
                                } else {
                                    span { class: "muted italic", {translate(locale, "drawer.no_description")} }
                                }
                            } else {
                                span { class: "muted italic", {translate(locale, "drawer.no_description")} }
                            }
                        }
                    }
                }

                // Footer actions
                div { class: "flex justify-end gap-10 border-t-subtle pt-12",
                    if let Some(dl_cb) = on_download {
                        button {
                            class: "btn btn-secondary inline-flex items-center gap-6 mr-auto",
                            onclick: {
                                let b = book.clone();
                                move |_| dl_cb.call(b.clone())
                            },
                            LucideIcon { kind: IconKind::Download, size: 14 }
                            span { {translate(locale, "common.download")} }
                        }
                    }
                    button {
                        class: "btn btn-secondary",
                        onclick: {
                            let b = book.clone();
                            move |_| {
                                on_open_details.call(b.clone());
                                on_close.call(());
                            }
                        },
                        {translate(locale, "quick_view.details_edit")}
                    }
                    button {
                        class: "btn btn-primary inline-flex items-center gap-6",
                        onclick: {
                            let b = book.clone();
                            move |_| {
                                on_read.call(b.clone());
                                on_close.call(());
                            }
                        },
                        LucideIcon { kind: IconKind::BookOpen, size: 15 }
                        span { {translate(locale, "table.read_short")} }
                    }
                }
            }
        }
    }
}
