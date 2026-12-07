use dioxus::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use vellum_core::{translate, translate_fmt, BookService, CalibreImportReport, Locale};

#[component]
pub fn CalibreImportModal(
    locale: Locale,
    book_service: Arc<BookService>,
    calibre_path: PathBuf,
    on_close: EventHandler<()>,
) -> Element {
    let mut copy_files = use_signal(|| true);
    let mut is_running = use_signal(|| false);
    let mut progress_done = use_signal(|| 0usize);
    let mut progress_total = use_signal(|| 0usize);
    let mut current_title = use_signal(String::new);
    let mut cancel_token = use_signal(|| None::<Arc<AtomicBool>>);
    let mut report = use_signal(|| None::<CalibreImportReport>);

    let start_import = {
        let bs = book_service.clone();
        let path = calibre_path.clone();
        move |_| {
            is_running.set(true);
            report.set(None);
            progress_done.set(0);
            progress_total.set(0);
            current_title.set(String::new());

            let flag = Arc::new(AtomicBool::new(false));
            cancel_token.set(Some(flag.clone()));

            let bs_task = bs.clone();
            let path_task = path.clone();
            let copy_task = *copy_files.read();

            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, usize, String)>();

            let handle = tokio::task::spawn_blocking(move || {
                bs_task.import_calibre_library_with_progress(
                    &path_task,
                    copy_task,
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

                let rep = match handle.await {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => CalibreImportReport {
                        errors: vec![e.to_string()],
                        cancelled: false,
                        ..Default::default()
                    },
                    Err(e) => CalibreImportReport {
                        errors: vec![translate_fmt(
                            locale,
                            "common.async_error",
                            &[("error", &e.to_string())],
                        )],
                        cancelled: false,
                        ..Default::default()
                    },
                };

                is_running.set(false);
                cancel_token.set(None);
                report.set(Some(rep));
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
                class: "modal-card stack w-520 max-w-94vw gap-16 p-24",
                onclick: move |e| e.stop_propagation(),

                // Header
                div {
                    class: "flex items-start justify-between",
                    div {
                        h2 { class: "fs-xl m-0", {translate(locale, "calibre.modal_title")} }
                        p {
                            class: "fs-sm muted break-all mx-0 mt-4 mb-0",
                            "{calibre_path.display()}"
                        }
                    }
                    button {
                        class: "btn btn-secondary",
                        disabled: *is_running.read(),
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Options before starting
                if !*is_running.read() && report.read().is_none() {
                    div {
                        class: "stack gap-12 rounded-lg bg-white-3 border-subtle p-12",
                        p {
                            class: "fs-md text-secondary leading-1-4 m-0",
                            {translate(locale, "calibre.modal_desc")}
                        }
                        label {
                            class: "flex items-start gap-10 pointer mt-4",
                            input {
                                r#type: "checkbox",
                                checked: *copy_files.read(),
                                onchange: move |e| copy_files.set(e.value() == "true" || e.value() == "on"),
                            }
                            div {
                                div { class: "fs-md font-medium", {translate(locale, "calibre.copy_files")} }
                                div { class: "fs-xs muted mt-2", {translate(locale, "calibre.copy_files_hint")} }
                            }
                        }
                    }
                }

                // Live Progress
                if *is_running.read() {
                    div {
                        class: "stack rounded-lg bg-indigo-8 border-indigo-25 gap-10 py-14 px-16",
                        div {
                            class: "flex justify-between fs-md font-semibold",
                            span {
                                {
                                    let d = done_val.to_string();
                                    let t = total_val.to_string();
                                    let p = format!("{pct:.0}");
                                    translate_fmt(locale, "calibre.progress", &[("done", &d), ("total", &t), ("pct", &p)])
                                }
                            }
                            span { "{pct:.0}%" }
                        }
                        div {
                            class: "w-full h-8 bg-white-8 rounded-pill overflow-hidden",
                            div {
                                class: "h-full bg-accent transition-width", style: "width: {pct}%;"
                            }
                        }
                        if !current_title.read().is_empty() {
                            div {
                                class: "fs-sm muted nowrap overflow-hidden text-ellipsis",
                                {translate_fmt(locale, "calibre.current_book", &[("title", &current_title.read())])}
                            }
                        }
                    }
                }

                // Summary Report
                if let Some(rep) = report.read().as_ref() {
                    div {
                        class: "stack rounded-lg bg-white-4 border-subtle fs-md gap-8 py-14 px-16",
                        div {
                            class: "row font-semibold gap-8",
                            if rep.cancelled {
                                span { class: "text-warning", "⚠️ {translate(locale, \"calibre.status_cancelled\")}" }
                            } else {
                                span { class: "text-success", "✅ {translate(locale, \"calibre.status_done\")}" }
                            }
                        }
                        div {
                            class: "text-secondary leading-1-4",
                            {
                                let b = rep.books_imported.to_string();
                                let f = rep.formats_imported.to_string();
                                let s = rep.series_count.to_string();
                                let t = rep.tags_count.to_string();
                                translate_fmt(
                                    locale,
                                    "calibre.summary_details",
                                    &[("books", &b), ("formats", &f), ("series", &s), ("tags", &t)],
                                )
                            }
                        }
                        if !rep.errors.is_empty() {
                            div {
                                class: "border-t-white-8 pt-6 mt-4",
                                div { class: "font-semibold text-danger-fg-soft mb-4", {translate_fmt(locale, "common.errors_count", &[("count", &rep.errors.len().to_string())])} }
                                for err in rep.errors.iter().take(5) {
                                    div { class: "fs-sm text-danger-fg-soft", "• {err}" }
                                }
                            }
                        }
                    }
                }

                // Actions Footer
                div {
                    class: "flex justify-end gap-10 mt-4",
                    if *is_running.read() {
                        button {
                            class: "btn btn-danger",
                            onclick: move |_| {
                                if let Some(ref flag) = *cancel_token.read() {
                                    flag.store(true, Ordering::Relaxed);
                                }
                            },
                            {translate(locale, "calibre.cancel_btn")}
                        }
                    } else if report.read().is_some() {
                        button {
                            class: "btn btn-primary",
                            onclick: move |_| on_close.call(()),
                            {translate(locale, "action.close")}
                        }
                    } else {
                        button {
                            class: "btn btn-secondary",
                            onclick: move |_| on_close.call(()),
                            {translate(locale, "action.close")}
                        }
                        button {
                            class: "btn btn-primary",
                            onclick: start_import,
                            {translate(locale, "calibre.start_import")}
                        }
                    }
                }
            }
        }
    }
}
