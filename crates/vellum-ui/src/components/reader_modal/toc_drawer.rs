use crate::state::ReaderSession;
use dioxus::prelude::*;
use vellum_core::i18n::{translate, translate_fmt, Locale};

use super::jump_and_notify;

#[component]
pub(super) fn ReaderTocDrawer(
    mut session: Signal<Option<ReaderSession>>,
    locale: Locale,
    mut active_drawer: Signal<Option<String>>,
    mut drawer_tab: Signal<String>,
    mut toc_filter: Signal<String>,
    filtered_toc: Vec<(usize, String)>,
    total_chapters: usize,
    cur_page: usize,
    on_progress_update: EventHandler<(usize, usize, f64)>,
) -> Element {
    let user_data = session
        .read()
        .as_ref()
        .map(|s| s.user_data.clone())
        .unwrap_or_default();

    rsx! {
        div {
            class: "reader-toc-backdrop",
            onclick: move |_| active_drawer.set(None),

            div {
                class: "reader-toc-drawer",
                onclick: move |e| e.stop_propagation(),

                div { class: "reader-toc-header",
                    div { class: "stack",
                        span { class: "font-semibold fs-base text-primary", {translate(locale, "reader.toc_header")} }
                        span { class: "fs-xs muted",
                            {translate_fmt(
                                locale,
                                "reader.toc_summary",
                                &[
                                    ("chapters", &total_chapters.to_string()),
                                    ("bookmarks", &user_data.bookmarks.len().to_string()),
                                    ("notes", &user_data.highlights.len().to_string()),
                                ],
                            )}
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| active_drawer.set(None),
                        "✕"
                    }
                }

                div { class: "reader-drawer-tabs",
                    button {
                        class: if *drawer_tab.read() == "toc" { "reader-drawer-tab active" } else { "reader-drawer-tab" },
                        onclick: move |_| drawer_tab.set("toc".to_string()),
                        {translate(locale, "reader.tab_toc")}
                    }
                    button {
                        class: if *drawer_tab.read() == "bookmarks" { "reader-drawer-tab active" } else { "reader-drawer-tab" },
                        onclick: move |_| drawer_tab.set("bookmarks".to_string()),
                        {translate_fmt(
                            locale,
                            "reader.tab_bookmarks",
                            &[("count", &user_data.bookmarks.len().to_string())],
                        )}
                    }
                    button {
                        class: if *drawer_tab.read() == "highlights" { "reader-drawer-tab active" } else { "reader-drawer-tab" },
                        onclick: move |_| drawer_tab.set("highlights".to_string()),
                        {translate_fmt(
                            locale,
                            "reader.tab_highlights",
                            &[("count", &user_data.highlights.len().to_string())],
                        )}
                    }
                }

                if *drawer_tab.read() == "toc" {
                    div { class: "border-b-subtle py-10 px-14",
                        input {
                            class: "w-full bg-white-5 border-subtle rounded-md text-primary fs-sm outline-none py-8 px-12",
                            placeholder: translate(locale, "reader.toc_filter_placeholder"),
                            value: "{toc_filter}",
                            oninput: move |e| toc_filter.set(e.value()),
                        }
                    }

                    div { class: "reader-toc-list",
                        if filtered_toc.is_empty() {
                            div { class: "text-center muted fs-sm py-30 px-10",
                                {translate(locale, "reader.toc_empty")}
                            }
                        } else {
                            for (idx, title) in filtered_toc.iter() {
                                {
                                    let is_current = *idx == cur_page;
                                    let target_idx = *idx;
                                    let title_display = title.clone();
                                    rsx! {
                                        button {
                                            key: "{target_idx}",
                                            class: if is_current { "reader-toc-item active" } else { "reader-toc-item" },
                                            onclick: move |_| jump_and_notify(session, active_drawer, on_progress_update, target_idx),
                                            span { class: "overflow-hidden text-ellipsis nowrap max-w-250",
                                                "{title_display}"
                                            }
                                            span { class: "fs-xs opacity-60 ml-8",
                                                "p. {target_idx + 1}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if *drawer_tab.read() == "bookmarks" {
                    div { class: "reader-toc-list",
                        if user_data.bookmarks.is_empty() {
                            div { class: "text-center muted fs-sm py-40 px-20",
                                p { class: "fs-3xl mb-8", "🔖" }
                                p { {translate(locale, "reader.bookmarks_empty")} }
                                p { class: "fs-xs opacity-70 mt-6", {translate(locale, "reader.bookmarks_hint")} }
                            }
                        } else {
                            for bm in user_data.bookmarks.iter() {
                                {
                                    let bm_id = bm.id.clone();
                                    let bm_ch = bm.chapter_index;
                                    let bm_title = bm.chapter_title.clone();
                                    let bm_preview = bm.preview.clone();
                                    let bm_pct = bm.progress_percent;
                                    rsx! {
                                        div {
                                            key: "{bm_id}",
                                            class: "reader-annotation-item",
                                            div { class: "row justify-between",
                                                span {
                                                    class: "font-semibold fs-sm text-accent pointer",
                                                    onclick: move |_| jump_and_notify(session, active_drawer, on_progress_update, bm_ch),
                                                    "🔖 {bm_title} ({bm_pct:.0}%)"
                                                }
                                                button {
                                                    class: "btn btn-icon fs-xs py-2 px-6",
                                                    title: translate(locale, "reader.bookmark_delete"),
                                                    onclick: {
                                                        let id = bm_id.clone();
                                                        move |_| {
                                                            let mut mut_sess = session.write();
                                                            if let Some(s) = mut_sess.as_mut() {
                                                                s.remove_bookmark(&id);
                                                            }
                                                        }
                                                    },
                                                    "🗑"
                                                }
                                            }
                                            span {
                                                class: "fs-xs text-secondary leading-1-4 pointer",
                                                onclick: move |_| jump_and_notify(session, active_drawer, on_progress_update, bm_ch),
                                                "{bm_preview}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if *drawer_tab.read() == "highlights" {
                    div { class: "reader-toc-list",
                        if user_data.highlights.is_empty() {
                            div { class: "text-center muted fs-sm py-40 px-20",
                                p { class: "fs-3xl mb-8", "🖍" }
                                p { {translate(locale, "reader.highlights_empty")} }
                                p { class: "fs-xs opacity-70 mt-6", {translate(locale, "reader.highlights_hint")} }
                            }
                        } else {
                            for h in user_data.highlights.iter() {
                                {
                                    let h_id = h.id.clone();
                                    let h_ch = h.chapter_index;
                                    let h_title = h.chapter_title.clone();
                                    let h_text = h.selected_text.clone();
                                    let h_note = h.note.clone();
                                    let dot_color = match h.color.as_str() {
                                        "green" => "var(--hl-green)",
                                        "blue" => "var(--hl-blue)",
                                        "pink" => "var(--hl-pink)",
                                        _ => "var(--hl-yellow)",
                                    };
                                    rsx! {
                                        div {
                                            key: "{h_id}",
                                            class: "reader-annotation-item",
                                            div { class: "row justify-between",
                                                div { class: "row gap-6",
                                                    div { class: "w-8 h-8 rounded-full", style: "background: {dot_color};" }
                                                    span { class: "fs-xs font-semibold muted", "{h_title}" }
                                                }
                                                button {
                                                    class: "btn btn-icon fs-xs py-2 px-6",
                                                    title: translate(locale, "reader.highlight_delete"),
                                                    onclick: {
                                                        let id = h_id.clone();
                                                        move |_| {
                                                            let mut mut_sess = session.write();
                                                            if let Some(s) = mut_sess.as_mut() {
                                                                s.remove_highlight(&id);
                                                            }
                                                        }
                                                    },
                                                    "🗑"
                                                }
                                            }
                                            span {
                                                class: "fs-sm text-primary italic leading-1-4 pointer pl-8", style: "border-left: 2px solid {dot_color};",
                                                onclick: move |_| jump_and_notify(session, active_drawer, on_progress_update, h_ch),
                                                "« {h_text} »"
                                            }
                                            if let Some(note) = h_note {
                                                span { class: "fs-xs text-accent pl-10 mt-4",
                                                    "💬 {note}"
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
