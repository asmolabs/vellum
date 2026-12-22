use std::sync::Arc;

use crate::state::ReaderSession;
use dioxus::prelude::*;
use vellum_core::i18n::{translate, translate_fmt, Locale};
use vellum_core::BookService;

#[component]
pub(super) fn ReaderSelectionOverlays(
    mut session: Signal<Option<ReaderSession>>,
    locale: Locale,
    book_service: Option<Arc<BookService>>,
    mut selected_text: Signal<Option<String>>,
    mut note_mode: Signal<bool>,
    mut note_input: Signal<String>,
    mut ai_modal_open: Signal<bool>,
    mut ai_query: Signal<String>,
    mut ai_result: Signal<Option<String>>,
    mut ai_loading: Signal<bool>,
    mut toast_msg: Signal<Option<String>>,
) -> Element {
    rsx! {
        if let Some(ref text) = *selected_text.read() {
            {
                let txt = text.clone();
                let color_choices = [
                    ("yellow", "var(--hl-yellow)", translate(locale, "reader.color_yellow")),
                    ("green", "var(--hl-green)", translate(locale, "reader.color_green")),
                    ("blue", "var(--hl-blue)", translate(locale, "reader.color_blue")),
                    ("pink", "var(--hl-pink)", translate(locale, "reader.color_pink")),
                ];
                rsx! {
                    div { class: "reader-selection-bar",
                        span { class: "fs-xs muted mr-4", {translate(locale, "reader.highlight_prefix")} }
                        for (color_name, swatch, label) in color_choices {
                            {
                                let t = txt.clone();
                                rsx! {
                                    div {
                                        class: "color-dot",
                                        style: "background-color: {swatch};",
                                        title: "{label}",
                                        onclick: move |_| {
                                            let mut mut_sess = session.write();
                                            if let Some(s) = mut_sess.as_mut() {
                                                s.add_highlight(color_name, &t, None);
                                            }
                                            selected_text.set(None);
                                        }
                                    }
                                }
                            }
                        }

                        div { class: "w-1 h-18 bg-white-15 my-0 mx-4" }

                        button {
                            class: "btn btn-icon fs-xs rounded-xl py-4 px-8",
                            title: translate(locale, "reader.add_note_title"),
                            onclick: move |_| note_mode.set(true),
                            {translate(locale, "reader.add_note_btn")}
                        }

                        button {
                            class: "btn btn-icon fs-xs rounded-xl text-purple py-4 px-8",
                            title: translate(locale, "reader.ai_define_title"),
                            onclick: {
                                let t = txt.clone();
                                move |_| {
                                    ai_query.set(t.clone());
                                    ai_result.set(None);
                                    ai_loading.set(true);
                                    ai_modal_open.set(true);
                                    selected_text.set(None);

                                    let prompt_text = t.clone();
                                    let bs_opt = book_service.clone();
                                    spawn(async move {
                                        let res = tokio::task::spawn_blocking(move || {
                                            if let Some(bs) = bs_opt {
                                                let cfg = bs.settings().load_ai_config();
                                                vellum_core::define_passage_with_ai_config(
                                                    &prompt_text,
                                                    &cfg,
                                                )
                                            } else {
                                                vellum_core::define_passage_with_ai(&prompt_text)
                                            }
                                        })
                                        .await;

                                        ai_loading.set(false);
                                        match res {
                                            Ok(Ok(content)) => ai_result.set(Some(content)),
                                            Ok(Err(e)) => ai_result.set(Some(translate_fmt(
                                                locale,
                                                "reader.ai_error",
                                                &[("error", &e.clone())],
                                            ))),
                                            Err(e) => ai_result.set(Some(translate_fmt(
                                                locale,
                                                "reader.ai_task_interrupted",
                                                &[("error", &e.to_string())],
                                            ))),
                                        }
                                    });
                                }
                            },
                            {translate(locale, "reader.ai_define_btn")}
                        }

                        button {
                            class: "btn btn-icon fs-xs py-2 px-6 ml-4",
                            onclick: move |_| selected_text.set(None),
                            "✕"
                        }
                    }
                }
            }
        }

        if *note_mode.read() {
            if let Some(ref txt) = *selected_text.read() {
                {
                    let text_val = txt.clone();
                    rsx! {
                        div {
                            class: "reader-ai-modal",
                            onclick: move |_| note_mode.set(false),
                            div {
                                class: "reader-ai-card",
                                onclick: move |e| e.stop_propagation(),
                                h3 { class: "fs-lg font-semibold", {translate(locale, "reader.note_modal_title")} }
                                blockquote { class: "fs-sm text-secondary border-l-2-accent pl-10 my-4 mx-0",
                                    "{text_val}"
                                }
                                textarea {
                                    class: "drawer-textarea",
                                    rows: 4,
                                    placeholder: translate(locale, "reader.note_placeholder"),
                                    value: "{note_input}",
                                    oninput: move |e| note_input.set(e.value()),
                                }
                                div { class: "flex justify-end gap-8 mt-10",
                                    button {
                                        class: "btn btn-secondary",
                                        onclick: move |_| note_mode.set(false),
                                        {translate(locale, "reader.cancel")}
                                    }
                                    button {
                                        class: "btn btn-primary",
                                        onclick: {
                                            let t = text_val.clone();
                                            move |_| {
                                                let note_str = note_input.read().trim().to_string();
                                                let opt_note = if note_str.is_empty() { None } else { Some(note_str) };
                                                let mut mut_sess = session.write();
                                                if let Some(s) = mut_sess.as_mut() {
                                                    s.add_highlight("yellow", &t, opt_note);
                                                }
                                                note_input.set(String::new());
                                                note_mode.set(false);
                                                selected_text.set(None);
                                            }
                                        },
                                        {translate(locale, "reader.save_note")}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if *ai_modal_open.read() {
            div {
                class: "reader-ai-modal",
                onclick: move |_| ai_modal_open.set(false),
                div {
                    class: "reader-ai-card",
                    onclick: move |e| e.stop_propagation(),
                    div { class: "row justify-between border-b-subtle pb-12",
                        div { class: "row gap-8",
                            span { class: "fs-2xl", "✨" }
                            span { class: "font-semibold fs-base-plus", {translate(locale, "reader.ai_modal_title")} }
                        }
                        button {
                            class: "btn btn-icon",
                            onclick: move |_| ai_modal_open.set(false),
                            "✕"
                        }
                    }

                    div { class: "fs-md font-semibold text-accent bg-indigo-8 rounded-md py-8 px-12",
                        "« {ai_query} »"
                    }

                    div { class: "min-h-90 max-h-300 overflow-y-auto fs-md leading-1-6 text-primary",
                        if *ai_loading.read() {
                            div { class: "row gap-10 muted py-20 px-0",
                                span { class: "anim-pulse", {translate(locale, "reader.ai_loading")} }
                            }
                        } else if let Some(ref res) = *ai_result.read() {
                            div { class: "pre-wrap", "{res}" }
                        }
                    }

                    div { class: "flex justify-end gap-8 border-t-subtle pt-12",
                        button {
                            class: "btn btn-secondary",
                            onclick: move |_| ai_modal_open.set(false),
                            {translate(locale, "reader.close")}
                        }
                        if let Some(ref res) = *ai_result.read() {
                            {
                                let note_text = res.clone();
                                let query_text = ai_query.read().clone();
                                rsx! {
                                    button {
                                        class: "btn btn-primary",
                                        onclick: move |_| {
                                            let mut mut_sess = session.write();
                                            if let Some(s) = mut_sess.as_mut() {
                                                s.add_highlight("blue", &query_text, Some(note_text.clone()));
                                            }
                                            ai_modal_open.set(false);
                                            toast_msg.set(Some(translate(locale, "reader.saved_note_toast").to_string()));
                                        },
                                        {translate(locale, "reader.save_ai_note")}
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
