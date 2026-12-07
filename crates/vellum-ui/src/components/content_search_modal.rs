use dioxus::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;
use vellum_core::{translate, translate_fmt, BookService, Locale};
use vellum_domain::{Book, ContentSearchHit};

#[component]
pub fn ContentSearchModal(
    locale: Locale,
    book_service: Arc<BookService>,
    books: Vec<Book>,
    on_close: EventHandler<()>,
    on_select_book: EventHandler<Book>,
) -> Element {
    let mut query = use_signal(String::new);
    let mut results = use_signal(Vec::<ContentSearchHit>::new);
    let mut is_searching = use_signal(|| false);
    let mut is_indexing = use_signal(|| false);
    let mut status_msg = use_signal(|| None::<(String, bool)>);

    let book_map: HashMap<String, Book> = books.iter().map(|b| (b.id.clone(), b.clone())).collect();

    let run_search = {
        let bs = book_service.clone();
        move |_| {
            let q = query.read().trim().to_string();
            if q.is_empty() {
                results.set(Vec::new());
                return;
            }
            is_searching.set(true);
            status_msg.set(None);
            let bs_task = bs.clone();
            spawn(async move {
                let res =
                    tokio::task::spawn_blocking(move || bs_task.search_inside_books(&q, 40)).await;
                is_searching.set(false);
                match res {
                    Ok(Ok(hits)) => {
                        let count = hits.len().to_string();
                        results.set(hits);
                        status_msg.set(Some((
                            translate_fmt(locale, "search.hits_found", &[("count", &count)]),
                            true,
                        )));
                    }
                    Ok(Err(e)) => {
                        status_msg.set(Some((vellum_core::localized_error(locale, &e), false)))
                    }
                    Err(e) => status_msg.set(Some((
                        translate_fmt(locale, "common.async_error", &[("error", &e.to_string())]),
                        false,
                    ))),
                }
            });
        }
    };

    let run_index_all = {
        let bs = book_service.clone();
        let ids: Vec<String> = books.iter().map(|b| b.id.clone()).collect();
        move |_| {
            is_indexing.set(true);
            status_msg.set(Some((
                translate(locale, "search.indexing").to_string(),
                true,
            )));
            let bs_task = bs.clone();
            let ids_task = ids.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    let mut total_chapters = 0usize;
                    let mut indexed_books = 0usize;
                    for id in ids_task {
                        if let Ok(ch) = bs_task.index_book_content(&id) {
                            total_chapters += ch;
                            if ch > 0 {
                                indexed_books += 1;
                            }
                        }
                    }
                    (indexed_books, total_chapters)
                })
                .await;
                is_indexing.set(false);
                match res {
                    Ok((b_count, ch_count)) => {
                        let b_str = b_count.to_string();
                        let c_str = ch_count.to_string();
                        status_msg.set(Some((
                            translate_fmt(
                                locale,
                                "search.indexed",
                                &[("books", &b_str), ("chapters", &c_str)],
                            ),
                            true,
                        )));
                    }
                    Err(e) => status_msg.set(Some((
                        translate_fmt(
                            locale,
                            "common.task_interrupted",
                            &[("error", &e.to_string())],
                        ),
                        false,
                    ))),
                }
            });
        }
    };

    rsx! {
        div {
            class: "drawer-backdrop items-center justify-center",
            onclick: move |_| on_close.call(()),
            div {
                class: "modal-card stack w-760 max-w-94vw max-h-85vh gap-16 p-24",
                onclick: move |e| e.stop_propagation(),

                div {
                    class: "row justify-between",
                    div {
                        h2 { class: "fs-xl m-0", {translate(locale, "search.title")} }
                        p { class: "fs-sm muted mx-0 mt-4 mb-0", {translate(locale, "search.subtitle")} }
                    }
                    button {
                        class: "btn btn-secondary",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                div {
                    class: "row gap-8",
                    input {
                        class: "form-input flex-1",
                        placeholder: translate(locale, "search.placeholder"),
                        value: "{query}",
                        oninput: move |e| query.set(e.value()),
                        onkeydown: {
                            let mut rs = run_search.clone();
                            move |e: KeyboardEvent| {
                                if e.key() == Key::Enter {
                                    rs(());
                                }
                            }
                        },
                    }
                    button {
                        class: "btn btn-primary",
                        disabled: *is_searching.read(),
                        onclick: {
                            let mut rs = run_search.clone();
                            move |_| rs(())
                        },
                        {if *is_searching.read() { translate(locale, "search.searching") } else { translate(locale, "action.search") }}
                    }
                    button {
                        class: "btn btn-secondary",
                        disabled: *is_indexing.read(),
                        onclick: run_index_all,
                        {if *is_indexing.read() { translate(locale, "search.indexing_btn") } else { translate(locale, "search.index_all") }}
                    }
                }

                if let Some((msg, ok)) = status_msg.read().as_ref() {
                    div {
                        class: if *ok {
                            "rounded-md fs-md bg-green-12 text-success-fg-light border-green-30 py-8 px-12"
                        } else {
                            "rounded-md fs-md bg-danger-12 text-danger-fg-soft border-danger-30 py-8 px-12"
                        },
                        "{msg}"
                    }
                }

                div {
                    class: "stack flex-1 overflow-y-auto gap-10",
                    for hit in results.read().iter() {
                        {
                            let book_opt = book_map.get(&hit.book_id).cloned();
                            let title = book_opt
                                .as_ref()
                                .map(|b| format!("{} — {}", b.title, b.author))
                                .unwrap_or_else(|| hit.book_id.clone());
                            let ch_idx = (hit.chapter_index + 1).to_string();
                            let ch_title = hit.chapter_title.clone();
                            let snippet = hit.snippet.clone();
                            let chap_label = translate_fmt(
                                locale,
                                "search.chap_prefix",
                                &[("idx", &ch_idx), ("title", &ch_title)],
                            );
                            rsx! {
                                div {
                                    class: "rounded-lg bg-white-3 border-line pointer p-12",
                                    onclick: move |_| {
                                        if let Some(b) = book_opt.clone() {
                                            on_select_book.call(b);
                                            on_close.call(());
                                        }
                                    },
                                    div {
                                        class: "flex justify-between font-semibold fs-base mb-4",
                                        span { "{title}" }
                                        span { class: "fs-sm muted", "{chap_label}" }
                                    }
                                    p {
                                        class: "fs-md text-secondary leading-1-4 m-0",
                                        "{snippet}"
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
