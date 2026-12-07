use dioxus::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use vellum_core::{translate, translate_fmt, BookService, BulkConvertReport, Locale};

#[component]
pub fn BulkConvertModal(
    locale: Locale,
    book_service: Arc<BookService>,
    target_book_ids: Vec<String>,
    on_close: EventHandler<()>,
    on_converted: EventHandler<BulkConvertReport>,
) -> Element {
    let mut target_format = use_signal(|| "epub".to_string());
    let mut is_running = use_signal(|| false);
    let mut progress_done = use_signal(|| 0usize);
    let mut progress_total = use_signal(|| 0usize);
    let mut current_title = use_signal(String::new);
    let mut cancel_token = use_signal(|| None::<Arc<AtomicBool>>);
    let mut report = use_signal(|| None::<BulkConvertReport>);

    let count = target_book_ids.len();

    let run_convert = {
        let bs = book_service.clone();
        let ids = target_book_ids.clone();
        move |_| {
            is_running.set(true);
            report.set(None);
            progress_done.set(0);
            progress_total.set(ids.len());
            current_title.set(String::new());

            let flag = Arc::new(AtomicBool::new(false));
            cancel_token.set(Some(flag.clone()));

            let fmt = target_format.read().clone();
            let bs_task = bs.clone();
            let ids_task = ids.clone();

            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, usize, String)>();

            let handle = tokio::task::spawn_blocking(move || {
                bs_task.bulk_convert_books_with_progress(
                    &ids_task,
                    &fmt,
                    Some(flag.as_ref()),
                    |done, total, title| {
                        let _ = tx.send((done, total, title.to_string()));
                    },
                )
            });

            spawn(async move {
                while let Some((done, total, title)) = rx.recv().await {
                    progress_done.set(done);
                    progress_total.set(total);
                    current_title.set(title);
                }

                let rep = handle.await.unwrap_or_else(|e| BulkConvertReport {
                    target_format: String::new(),
                    converted_count: 0,
                    skipped_count: 0,
                    errors: vec![translate_fmt(
                        locale,
                        "common.async_error",
                        &[("error", &e.to_string())],
                    )],
                    cancelled: false,
                });

                is_running.set(false);
                cancel_token.set(None);
                report.set(Some(rep.clone()));
                on_converted.call(rep);
            });
        }
    };

    let done_val = *progress_done.read();
    let total_val = *progress_total.read();
    let pct = if total_val > 0 {
        ((done_val as f64 / total_val as f64) * 100.0).min(100.0)
    } else {
        0.0
    };

    rsx! {
        div {
            class: "drawer-backdrop items-center justify-center",
            onclick: move |_| {
                if !*is_running.read() {
                    on_close.call(());
                }
            },
            div {
                class: "modal-card stack w-480 max-w-94vw gap-16 p-24",
                onclick: move |e| e.stop_propagation(),

                div {
                    class: "row justify-between",
                    div {
                        h2 { class: "fs-xl m-0", {translate(locale, "bulk.convert_title")} }
                        p {
                            class: "fs-sm muted mx-0 mt-4 mb-0",
                            {
                                let count_str = count.to_string();
                                translate_fmt(locale, "bulk.selected_count", &[("count", &count_str)])
                            }
                        }
                    }
                    button {
                        class: "btn btn-secondary",
                        disabled: *is_running.read(),
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                div {
                    class: "stack gap-8",
                    label { class: "fs-md font-semibold", {translate(locale, "bulk.target_format")} }
                    select {
                        class: "form-input",
                        disabled: *is_running.read(),
                        value: "{target_format}",
                        onchange: move |e| target_format.set(e.value()),
                        option { value: "epub", {translate(locale, "bulk.fmt_epub")} }
                        option { value: "kepub", {translate(locale, "bulk.fmt_kepub")} }
                        option { value: "pdf", {translate(locale, "bulk.fmt_pdf")} }
                        option { value: "cbz", {translate(locale, "bulk.fmt_cbz")} }
                        option { value: "txt", {translate(locale, "bulk.fmt_txt")} }
                    }
                }

                if *is_running.read() {
                    div {
                        class: "stack rounded-lg bg-indigo-8 border-indigo-25 gap-6 py-10 px-12",
                        div { class: "flex justify-between fs-sm font-semibold",
                            span {
                                {
                                    let d = done_val.to_string();
                                    let t = total_val.to_string();
                                    translate_fmt(locale, "bulk.progress", &[("done", &d), ("total", &t)])
                                }
                            }
                            span { "{pct:.0}%" }
                        }
                        div { class: "w-full h-6 bg-white-8 rounded-pill overflow-hidden",
                            div { class: "h-full bg-accent transition-width", style: "width: {pct}%;" }
                        }
                        if !current_title.read().is_empty() {
                            div { class: "fs-xs muted nowrap overflow-hidden text-ellipsis",
                                {translate_fmt(locale, "bulk.running", &[("title", &current_title.read())])}
                            }
                        }
                    }
                }

                if let Some(rep) = report.read().as_ref() {
                    {
                        let err_count = rep.errors.len().to_string();
                        let converted = rep.converted_count.to_string();
                        let skipped = rep.skipped_count.to_string();
                        let status_prefix = if rep.cancelled {
                            translate(locale, "bulk.status_cancelled")
                        } else {
                            translate(locale, "bulk.status_result")
                        };
                        rsx! {
                            div {
                                class: "stack rounded-lg bg-white-4 border-subtle fs-md gap-6 py-10 px-12",
                                div { class: "font-semibold",
                                    {translate_fmt(
                                        locale,
                                        "bulk.convert_summary",
                                        &[
                                            ("prefix", status_prefix),
                                            ("fmt", &rep.target_format),
                                            ("converted", &converted),
                                            ("skipped", &skipped),
                                            ("errors", &err_count),
                                        ],
                                    )}
                                }
                                for err in rep.errors.iter().take(5) {
                                    div { class: "fs-sm text-danger-fg-soft", "• {err}" }
                                }
                            }
                        }
                    }
                }

                div {
                    class: "flex justify-end gap-10",
                    if *is_running.read() {
                        button {
                            class: "btn btn-danger",
                            onclick: move |_| {
                                if let Some(ref flag) = *cancel_token.read() {
                                    flag.store(true, Ordering::Relaxed);
                                }
                            },
                            {translate(locale, "bulk.cancel_batch")}
                        }
                    } else {
                        button {
                            class: "btn btn-secondary",
                            onclick: move |_| on_close.call(()),
                            {translate(locale, "action.close")}
                        }
                        button {
                            class: "btn btn-primary",
                            onclick: run_convert,
                            {translate(locale, "bulk.start_convert")}
                        }
                    }
                }
            }
        }
    }
}
