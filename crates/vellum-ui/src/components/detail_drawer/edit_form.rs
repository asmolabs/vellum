use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, BookService, Locale};

use super::SaveMetadataRequest;

fn optional_trimmed(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[component]
pub fn MetadataEditForm(
    locale: Locale,
    book_id: String,
    #[props(default)] book_service: Option<Arc<BookService>>,
    mut edit_title: Signal<String>,
    mut edit_author: Signal<String>,
    mut edit_series: Signal<String>,
    mut edit_series_index: Signal<String>,
    mut edit_publisher: Signal<String>,
    mut edit_isbn: Signal<String>,
    mut edit_publish_date: Signal<String>,
    mut edit_tags: Signal<String>,
    mut edit_description: Signal<String>,
    on_cancel: EventHandler<()>,
    on_save: EventHandler<SaveMetadataRequest>,
) -> Element {
    let mut ai_detecting = use_signal(|| false);
    let mut ai_feedback = use_signal(|| None::<(bool, String)>);

    rsx! {
        div { class: "stack gap-14 py-4 px-0",
            if let Some(ref bs) = book_service {
                div { class: "stack gap-6",
                    button {
                        class: "btn btn-secondary fs-xs w-full py-6 px-10",
                        disabled: *ai_detecting.read(),
                        onclick: {
                            let bs = bs.clone();
                            let bid = book_id.clone();
                            move |_| {
                                ai_detecting.set(true);
                                ai_feedback.set(None);
                                let bs_task = bs.clone();
                                let bid_task = bid.clone();
                                let draft_title = edit_title.read().clone();
                                let draft_author = edit_author.read().clone();
                                let draft_desc = edit_description.read().clone();
                                spawn(async move {
                                    let res = tokio::task::spawn_blocking(move || {
                                        let ai_cfg = bs_task.settings().load_ai_config();
                                        let mut probe = bs_task
                                            .get_book_by_id(&bid_task)?
                                            .unwrap_or_else(|| {
                                                vellum_domain::Book::new(
                                                    draft_title.clone(),
                                                    draft_author.clone(),
                                                )
                                            });
                                        if !draft_title.trim().is_empty() {
                                            probe.title = draft_title;
                                        }
                                        if !draft_author.trim().is_empty() {
                                            probe.author = draft_author;
                                        }
                                        if !draft_desc.trim().is_empty() {
                                            probe.description = Some(draft_desc);
                                        }
                                        let analysis = bs_task
                                            .series()
                                            .analyze_book_series_with_ai(&probe, &ai_cfg)?;
                                        Ok::<_, vellum_domain::VellumError>((
                                            analysis,
                                            ai_cfg.auto_format_bracket_title,
                                        ))
                                    })
                                    .await;
                                    ai_detecting.set(false);
                                    match res {
                                        Ok(Ok((analysis, auto_bracket))) => {
                                            if let Some(ref corr_author) = analysis.corrected_author
                                            {
                                                if !corr_author.trim().is_empty() {
                                                    edit_author.set(corr_author.trim().to_string());
                                                }
                                            }
                                            if analysis.is_series {
                                                if let Some(ref s) = analysis.series {
                                                    edit_series.set(s.clone());
                                                    if let Some(idx) = analysis.series_index {
                                                        let idx_str = if idx.fract() == 0.0 {
                                                            format!("{}", idx as i64)
                                                        } else {
                                                            format!("{idx:.1}")
                                                        };
                                                        edit_series_index.set(idx_str);
                                                    }
                                                    let base_t = analysis
                                                        .clean_title
                                                        .clone()
                                                        .unwrap_or_else(|| {
                                                            edit_title.read().clone()
                                                        });
                                                    let next_title = if auto_bracket {
                                                        vellum_core::series_service::apply_series_title_prefix(
                                                            &base_t,
                                                            Some(s),
                                                            analysis.series_index,
                                                            false,
                                                        )
                                                    } else {
                                                        base_t
                                                    };
                                                    edit_title.set(next_title);
                                                    let msg = analysis.reason.unwrap_or_else(|| {
                                                        translate_fmt(
                                                            locale,
                                                            "drawer.ai_series_found",
                                                            &[("series", s)],
                                                        )
                                                    });
                                                    ai_feedback.set(Some((true, msg)));
                                                }
                                            } else {
                                                if let Some(ref ct) = analysis.clean_title {
                                                    edit_title.set(ct.clone());
                                                }
                                                let msg = analysis.reason.unwrap_or_else(|| {
                                                    translate(
                                                        locale,
                                                        "drawer.ai_series_standalone",
                                                    )
                                                    .to_string()
                                                });
                                                ai_feedback.set(Some((true, msg)));
                                            }
                                        }
                                        Ok(Err(e)) => {
                                            ai_feedback.set(Some((false, e.to_string())));
                                        }
                                        Err(e) => {
                                            ai_feedback.set(Some((false, e.to_string())));
                                        }
                                    }
                                });
                            }
                        },
                        if *ai_detecting.read() {
                            "{translate(locale, \"drawer.ai_detecting_series\")}"
                        } else {
                            "{translate(locale, \"drawer.ai_detect_series_btn\")}"
                        }
                    }
                    if let Some((ok, ref msg)) = *ai_feedback.read() {
                        div {
                            class: if ok {
                                "rounded-md bg-indigo-8 border-indigo-28 text-secondary fs-xs py-6 px-10"
                            } else {
                                "rounded-md bg-danger-20 border-c-danger-30 text-danger-fg fs-xs py-6 px-10"
                            },
                            "{msg}"
                        }
                    }
                }
            }

            div { class: "drawer-form-group",
                label { class: "drawer-form-label", {translate(locale, "drawer.form_title")} }
                input {
                    class: "drawer-input",
                    value: "{edit_title}",
                    oninput: move |e| edit_title.set(e.value()),
                }
            }

            div { class: "drawer-form-group",
                label { class: "drawer-form-label", {translate(locale, "drawer.form_author")} }
                input {
                    class: "drawer-input",
                    value: "{edit_author}",
                    oninput: move |e| edit_author.set(e.value()),
                }
            }

            div { class: "grid cols-2-1 gap-10",
                div { class: "drawer-form-group",
                    label { class: "drawer-form-label", {translate(locale, "drawer.form_series")} }
                    input {
                        class: "drawer-input",
                        placeholder: translate(locale, "drawer.form_series_placeholder"),
                        value: "{edit_series}",
                        oninput: move |e| edit_series.set(e.value()),
                    }
                }
                div { class: "drawer-form-group",
                    label { class: "drawer-form-label", {translate(locale, "drawer.form_series_index")} }
                    input {
                        class: "drawer-input",
                        placeholder: translate(locale, "drawer.form_series_index_placeholder"),
                        value: "{edit_series_index}",
                        oninput: move |e| edit_series_index.set(e.value()),
                    }
                }
            }

            div { class: "drawer-form-group",
                label { class: "drawer-form-label", {translate(locale, "drawer.form_publisher")} }
                input {
                    class: "drawer-input",
                    placeholder: translate(locale, "drawer.form_publisher_placeholder"),
                    value: "{edit_publisher}",
                    oninput: move |e| edit_publisher.set(e.value()),
                }
            }

            div { class: "grid cols-2 gap-10",
                div { class: "drawer-form-group",
                    label { class: "drawer-form-label", {translate(locale, "drawer.form_isbn")} }
                    input {
                        class: "drawer-input",
                        placeholder: translate(locale, "drawer.form_isbn_placeholder"),
                        value: "{edit_isbn}",
                        oninput: move |e| edit_isbn.set(e.value()),
                    }
                }
                div { class: "drawer-form-group",
                    label { class: "drawer-form-label", {translate(locale, "drawer.form_publish_date")} }
                    input {
                        class: "drawer-input",
                        placeholder: translate(locale, "drawer.form_publish_date_placeholder"),
                        value: "{edit_publish_date}",
                        oninput: move |e| edit_publish_date.set(e.value()),
                    }
                }
            }

            div { class: "drawer-form-group",
                label { class: "drawer-form-label", {translate(locale, "drawer.form_tags")} }
                input {
                    class: "drawer-input",
                    placeholder: translate(locale, "drawer.form_tags_placeholder"),
                    value: "{edit_tags}",
                    oninput: move |e| edit_tags.set(e.value()),
                }
            }

            div { class: "drawer-form-group",
                label { class: "drawer-form-label", {translate(locale, "drawer.form_description")} }
                textarea {
                    class: "drawer-textarea",
                    rows: "5",
                    value: "{edit_description}",
                    oninput: move |e| edit_description.set(e.value()),
                }
            }

            div { class: "flex justify-end gap-10 mt-10",
                button {
                    class: "btn btn-secondary",
                    onclick: move |_| on_cancel.call(()),
                    {translate(locale, "action.cancel")}
                }
                button {
                    class: "btn btn-primary",
                    onclick: move |_| {
                        let tags: Vec<String> = edit_tags
                            .read()
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        let series_index = edit_series_index.read().trim().parse::<f64>().ok();

                        on_save.call(SaveMetadataRequest {
                            book_id: book_id.clone(),
                            title: edit_title.read().clone(),
                            author: edit_author.read().clone(),
                            publisher: optional_trimmed(&edit_publisher.read()),
                            description: optional_trimmed(&edit_description.read()),
                            isbn: optional_trimmed(&edit_isbn.read()),
                            publish_date: optional_trimmed(&edit_publish_date.read()),
                            series: optional_trimmed(&edit_series.read()),
                            series_index,
                            tags,
                        });
                    },
                    {translate(locale, "drawer.form_save")}
                }
            }
        }
    }
}
