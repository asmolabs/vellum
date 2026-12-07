use crate::state::ReaderSession;
use dioxus::prelude::*;
use vellum_core::i18n::{translate, translate_fmt, Locale};
use vellum_core::reader_store::SearchResult;

use super::jump_and_notify;

fn execute_reader_search(
    session: Signal<Option<ReaderSession>>,
    search_query: Signal<String>,
    mut search_results: Signal<Vec<SearchResult>>,
    mut is_searching: Signal<bool>,
) {
    let q = search_query.read().clone();
    if !q.trim().is_empty() {
        is_searching.set(true);
        let res = session
            .read()
            .as_ref()
            .map(|s| s.search(&q))
            .unwrap_or_default();
        search_results.set(res);
        is_searching.set(false);
    }
}

#[component]
pub(super) fn ReaderSearchDrawer(
    session: Signal<Option<ReaderSession>>,
    locale: Locale,
    mut active_drawer: Signal<Option<String>>,
    mut search_query: Signal<String>,
    search_results: Signal<Vec<SearchResult>>,
    is_searching: Signal<bool>,
    on_progress_update: EventHandler<(usize, usize, f64)>,
) -> Element {
    rsx! {
        div {
            class: "reader-search-backdrop",
            onclick: move |_| active_drawer.set(None),

            div {
                class: "reader-search-drawer",
                onclick: move |e| e.stop_propagation(),

                div { class: "row border-b-subtle justify-between py-16 px-20",
                    span { class: "font-semibold fs-base text-primary", {translate(locale, "reader.search_header")} }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| active_drawer.set(None),
                        "✕"
                    }
                }

                div { class: "border-b-subtle flex gap-8 py-12 px-16",
                    input {
                        class: "flex-1 bg-white-6 border-subtle rounded-md text-primary fs-md outline-none py-8 px-12",
                        placeholder: translate(locale, "reader.search_placeholder"),
                        autofocus: true,
                        value: "{search_query}",
                        oninput: move |e| search_query.set(e.value()),
                        onkeydown: move |e: KeyboardEvent| {
                            if e.key().to_string() == "Enter" {
                                execute_reader_search(session, search_query, search_results, is_searching);
                            }
                        },
                    }
                    button {
                        class: "btn btn-primary",
                        onclick: move |_| execute_reader_search(session, search_query, search_results, is_searching),
                        {translate(locale, "reader.search_btn")}
                    }
                }

                div { class: "flex-1 overflow-y-auto py-12 px-16",
                    if *is_searching.read() {
                        div { class: "text-center muted fs-sm p-30",
                            {translate(locale, "reader.search_loading")}
                        }
                    } else if search_results.read().is_empty() {
                        div { class: "text-center muted fs-sm py-40 px-10",
                            if search_query.read().trim().is_empty() {
                                {translate(locale, "reader.search_empty_prompt")}
                            } else {
                                {translate(locale, "reader.search_no_results")}
                            }
                        }
                    } else {
                        div { class: "fs-xs muted mb-10",
                            {translate_fmt(
                                locale,
                                "reader.search_results_count",
                                &[("count", &search_results.read().len().to_string())],
                            )}
                        }
                        for item in search_results.read().iter() {
                            {
                                let ch_idx = item.chapter_index;
                                let ch_title = item.chapter_title.clone();
                                let before = item.snippet_before.clone();
                                let matched = item.matched_text.clone();
                                let after = item.snippet_after.clone();
                                rsx! {
                                    div {
                                        class: "reader-search-card",
                                        onclick: move |_| jump_and_notify(session, active_drawer, on_progress_update, ch_idx),
                                        div { class: "fs-xs font-semibold text-accent",
                                            "{ch_title}"
                                        }
                                        div { class: "reader-search-snippet",
                                            span { "{before}" }
                                            mark { "{matched}" }
                                            span { "{after}" }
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
