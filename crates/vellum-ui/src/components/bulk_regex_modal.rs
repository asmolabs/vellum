use dioxus::prelude::*;
use std::sync::Arc;
use vellum_core::{
    translate, translate_fmt, BookService, BulkRegexReport, BulkRegexRequest, Locale,
    RegexTargetField,
};

#[component]
pub fn BulkRegexModal(
    locale: Locale,
    book_service: Arc<BookService>,
    target_book_ids: Vec<String>,
    on_close: EventHandler<()>,
    on_updated: EventHandler<()>,
) -> Element {
    let mut field = use_signal(|| RegexTargetField::Title);
    let mut pattern = use_signal(String::new);
    let mut replacement = use_signal(String::new);
    let mut report = use_signal(|| None::<BulkRegexReport>);
    let mut is_running = use_signal(|| false);
    let mut error_msg = use_signal(|| None::<String>);

    let run_op = {
        let bs = book_service.clone();
        let ids = target_book_ids.clone();
        move |dry_run: bool| {
            let pat = pattern.read().clone();
            if pat.is_empty() {
                error_msg.set(Some(translate(locale, "bulk.regex_empty_err").to_string()));
                return;
            }
            is_running.set(true);
            error_msg.set(None);
            let req = BulkRegexRequest {
                book_ids: ids.clone(),
                field: *field.read(),
                pattern: pat,
                replacement: replacement.read().clone(),
                dry_run,
            };
            let bs_task = bs.clone();
            spawn(async move {
                let res =
                    tokio::task::spawn_blocking(move || bs_task.bulk_regex_replace(req)).await;
                is_running.set(false);
                match res {
                    Ok(Ok(rep)) => {
                        report.set(Some(rep));
                        if !dry_run {
                            on_updated.call(());
                        }
                    }
                    Ok(Err(e)) => error_msg.set(Some(translate_fmt(
                        locale,
                        "common.error",
                        &[("error", &e.to_string())],
                    ))),
                    Err(e) => error_msg.set(Some(translate_fmt(
                        locale,
                        "common.async_error",
                        &[("error", &e.to_string())],
                    ))),
                }
            });
        }
    };

    let target_count = target_book_ids.len().to_string();

    rsx! {
        div {
            class: "drawer-backdrop items-center justify-center",
            onclick: move |_| on_close.call(()),
            div {
                class: "modal-card stack w-680 max-w-94vw max-h-85vh gap-14 p-24",
                onclick: move |e| e.stop_propagation(),

                div {
                    class: "row justify-between",
                    div {
                        h2 { class: "fs-xl m-0", {translate(locale, "bulk.regex_title")} }
                        p { class: "fs-sm muted mx-0 mt-4 mb-0", {translate_fmt(locale, "bulk.regex_target_count", &[("count", &target_count)])} }
                    }
                    button {
                        class: "btn btn-secondary",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                div {
                    class: "grid cols-label-160 gap-10 items-center",
                    label { class: "fs-md font-semibold", {translate(locale, "bulk.regex_field")} }
                    select {
                        class: "form-input",
                        onchange: move |e| {
                            let next = match e.value().as_str() {
                                "author" => RegexTargetField::Author,
                                "series" => RegexTargetField::Series,
                                "publisher" => RegexTargetField::Publisher,
                                _ => RegexTargetField::Title,
                            };
                            field.set(next);
                        },
                        option { value: "title", selected: *field.read() == RegexTargetField::Title, {translate(locale, "table.col_title")} }
                        option { value: "author", selected: *field.read() == RegexTargetField::Author, {translate(locale, "table.col_author")} }
                        option { value: "series", selected: *field.read() == RegexTargetField::Series, {translate(locale, "table.col_series")} }
                        option { value: "publisher", selected: *field.read() == RegexTargetField::Publisher, {translate(locale, "bulk.field_publisher")} }
                    }

                    label { class: "fs-md font-semibold", {translate(locale, "bulk.regex_pattern")} }
                    input {
                        class: "form-input",
                        placeholder: r"ex: \s*\[.*?\]$",
                        value: "{pattern}",
                        oninput: move |e| pattern.set(e.value()),
                    }

                    label { class: "fs-md font-semibold", {translate(locale, "bulk.regex_replacement")} }
                    input {
                        class: "form-input",
                        placeholder: translate(locale, "bulk.regex_replacement_ph"),
                        value: "{replacement}",
                        oninput: move |e| replacement.set(e.value()),
                    }
                }

                if let Some(err) = error_msg.read().as_ref() {
                    div {
                        class: "rounded-md fs-md bg-danger-12 text-danger-fg-soft border-danger-30 py-8 px-12",
                        "{err}"
                    }
                }

                div {
                    class: "flex gap-10 justify-end",
                    button {
                        class: "btn btn-secondary",
                        disabled: *is_running.read(),
                        onclick: {
                            let mut r = run_op.clone();
                            move |_| r(true)
                        },
                        {translate(locale, "bulk.regex_preview")}
                    }
                    button {
                        class: "btn btn-primary",
                        disabled: *is_running.read(),
                        onclick: {
                            let mut r = run_op.clone();
                            move |_| r(false)
                        },
                        {translate(locale, "bulk.regex_apply")}
                    }
                }

                if let Some(rep) = report.read().as_ref() {
                    {
                        let matched = rep.matched_count.to_string();
                        let updated = rep.updated_count.to_string();
                        rsx! {
                            div {
                                class: "stack flex-1 overflow-y-auto border-t-line gap-8 pt-12",
                                div {
                                    class: "fs-md font-semibold",
                                    {translate_fmt(locale, "bulk.regex_summary", &[("matched", &matched), ("updated", &updated)])}
                                }
                                for ch in rep.changes.iter() {
                                    div {
                                        class: "rounded-md bg-white-3 fs-sm py-8 px-10",
                                        div { class: "text-danger-fg-soft", "− {ch.before}" }
                                        div { class: "text-success-fg-light", "+ {ch.after}" }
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
