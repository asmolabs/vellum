use dioxus::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use vellum_core::{
    translate, translate_fmt, BookService, BracketSeriesCandidate, BracketSeriesScanReport, Locale,
};

#[component]
pub fn BracketSeriesModal(
    locale: Locale,
    book_service: Arc<BookService>,
    on_close: EventHandler<()>,
    on_updated: EventHandler<()>,
) -> Element {
    let mut is_scanning = use_signal(|| false);
    let mut is_applying = use_signal(|| false);
    let mut is_renaming_all = use_signal(|| false);
    let mut scan_report = use_signal(|| None::<BracketSeriesScanReport>);
    let mut selected_ids = use_signal(HashSet::<String>::new);
    let mut success_count = use_signal(|| None::<usize>);
    let mut renamed_count = use_signal(|| None::<usize>);
    let mut error_msg = use_signal(|| None::<String>);

    // Scan automatique au montage
    use_effect({
        let bs = book_service.clone();
        move || {
            is_scanning.set(true);
            error_msg.set(None);
            let bs_task = bs.clone();
            spawn(async move {
                let res =
                    tokio::task::spawn_blocking(move || bs_task.series().scan_bracket_series())
                        .await;
                is_scanning.set(false);
                match res {
                    Ok(Ok(rep)) => {
                        let mut all_ids = HashSet::new();
                        for c in &rep.candidates {
                            all_ids.insert(c.book_id.clone());
                        }
                        selected_ids.set(all_ids);
                        scan_report.set(Some(rep));
                    }
                    Ok(Err(e)) => {
                        error_msg.set(Some(translate_fmt(
                            locale,
                            "common.error",
                            &[("error", &e.to_string())],
                        )));
                    }
                    Err(e) => {
                        error_msg.set(Some(translate_fmt(
                            locale,
                            "common.async_error",
                            &[("error", &e.to_string())],
                        )));
                    }
                }
            });
        }
    });

    let apply_action = {
        let bs = book_service.clone();
        move |_| {
            let Some(ref rep) = *scan_report.read() else {
                return;
            };
            let current_sel = selected_ids.read().clone();
            let to_apply: Vec<BracketSeriesCandidate> = rep
                .candidates
                .iter()
                .filter(|c| current_sel.contains(&c.book_id))
                .cloned()
                .collect();

            if to_apply.is_empty() {
                return;
            }

            is_applying.set(true);
            error_msg.set(None);
            let bs_task = bs.clone();
            spawn(async move {
                let count_to_apply = to_apply.len();
                let res = tokio::task::spawn_blocking(move || {
                    bs_task.series().apply_bracket_series(&to_apply)
                })
                .await;
                is_applying.set(false);
                match res {
                    Ok(Ok(_updated)) => {
                        success_count.set(Some(count_to_apply));
                        on_updated.call(());
                    }
                    Ok(Err(e)) => {
                        error_msg.set(Some(translate_fmt(
                            locale,
                            "common.error",
                            &[("error", &e.to_string())],
                        )));
                    }
                    Err(e) => {
                        error_msg.set(Some(translate_fmt(
                            locale,
                            "common.async_error",
                            &[("error", &e.to_string())],
                        )));
                    }
                }
            });
        }
    };

    let rename_all_action = {
        let bs = book_service.clone();
        move |_| {
            is_renaming_all.set(true);
            error_msg.set(None);
            renamed_count.set(None);
            let bs_task = bs.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    bs_task.series().rename_all_series_titles()
                })
                .await;
                is_renaming_all.set(false);
                match res {
                    Ok(Ok(count)) => {
                        renamed_count.set(Some(count));
                        on_updated.call(());
                    }
                    Ok(Err(e)) => {
                        error_msg.set(Some(translate_fmt(
                            locale,
                            "common.error",
                            &[("error", &e.to_string())],
                        )));
                    }
                    Err(e) => {
                        error_msg.set(Some(translate_fmt(
                            locale,
                            "common.async_error",
                            &[("error", &e.to_string())],
                        )));
                    }
                }
            });
        }
    };

    let report_opt = scan_report.read();
    let sel_len = selected_ids.read().len();

    rsx! {
        div { class: "modal-backdrop",
            div {
                class: "modal-content stack max-w-860 max-h-85vh gap-16 overflow-hidden p-24",

                // Header
                div { class: "flex justify-between items-start",
                    div {
                        h2 { class: "fs-xl-plus font-bold text-primary m-0",
                            "📚 {translate(locale, \"tools.bracket_series\")}"
                        }
                        p { class: "fs-md muted leading-1-4 mx-0 mt-4 mb-0",
                            "{translate(locale, \"tools.bracket_series_desc\")}"
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Error message
                if let Some(ref err) = *error_msg.read() {
                    div { class: "alert alert-error fs-md", "{err}" }
                }

                // Success message
                if let Some(count) = *success_count.read() {
                    div { class: "alert alert-success row fs-md justify-between",
                        span {
                            "✅ {translate_fmt(locale, \"tools.bracket_series_success\", &[(\"count\", &count.to_string())])}"
                        }
                        button {
                            class: "btn btn-primary fs-sm py-4 px-12",
                            onclick: move |_| on_close.call(()),
                            "{translate(locale, \"action.close\")}"
                        }
                    }
                }

                // Rename all series titles action bar & result
                div { class: "row justify-between gap-12 rounded-lg bg-secondary border-subtle py-10 px-14",
                    div { class: "fs-sm muted",
                        if let Some(count) = *renamed_count.read() {
                            span { class: "text-success-alt font-semibold",
                                {translate_fmt(locale, "tools.bracket_series_renamed", &[("count", &count.to_string())])}
                            }
                        } else {
                            span {
                                {translate(locale, "tools.bracket_series_rename_hint")}
                            }
                        }
                    }
                    button {
                        class: "btn btn-secondary nowrap fs-sm py-6 px-12",
                        disabled: *is_renaming_all.read() || *is_applying.read(),
                        onclick: rename_all_action,
                        if *is_renaming_all.read() {
                            {translate(locale, "tools.bracket_series_renaming")}
                        } else {
                            {translate(locale, "tools.bracket_series_rename_all")}
                        }
                    }
                }

                // Loading scan state
                if *is_scanning.read() {
                    div { class: "stack items-center justify-center gap-12 muted py-40 px-0",
                        span { class: "fs-4xl anim-spin", "⏳" }
                        span { class: "fs-base font-medium", "{translate(locale, \"tools.bracket_series_scanning\")}" }
                    }
                } else if let Some(ref rep) = *report_opt {
                    if rep.candidates.is_empty() {
                        div { class: "text-center muted fs-base p-30",
                            "{translate(locale, \"tools.bracket_series_no_match\")}"
                        }
                    } else if success_count.read().is_none() {
                        // Toolbar / Selection controls
                        div { class: "row justify-between bg-card rounded-lg border-subtle py-10 px-14",
                            div { class: "row gap-12 fs-md",
                                span { class: "font-semibold text-primary",
                                    {translate_fmt(locale, "tools.bracket_series_detected", &[("count", &rep.matched_count.to_string())])}
                                }
                                span { class: "muted",
                                    {translate_fmt(locale, "device_manager.selected_count", &[("count", &sel_len.to_string())])}
                                }
                            }
                            div { class: "flex gap-8",
                                button {
                                    class: "btn btn-secondary fs-xs py-4 px-8",
                                    onclick: {
                                        let all_ids = rep.candidates.iter().map(|c| c.book_id.clone()).collect::<HashSet<_>>();
                                        move |_| selected_ids.set(all_ids.clone())
                                    },
                                    "{translate(locale, \"tools.bracket_series_select_all\")}"
                                }
                                button {
                                    class: "btn btn-secondary fs-xs py-4 px-8",
                                    onclick: move |_| selected_ids.set(HashSet::new()),
                                    "{translate(locale, \"tools.bracket_series_deselect_all\")}"
                                }
                            }
                        }

                        // Preview Table
                        div {
                            class: "flex-1 overflow-y-auto border-subtle rounded-lg max-h-48vh",
                            table { class: "books-table w-full border-collapse fs-sm",
                                thead {
                                    tr { class: "sticky top-0 bg-surface z-2",
                                        th { class: "w-38 text-center", "" }
                                        th { "{translate(locale, \"tools.bracket_series_col_title\")}" }
                                        th { "{translate(locale, \"tools.bracket_series_col_series\")}" }
                                        th { class: "w-70 text-center", "{translate(locale, \"tools.bracket_series_col_index\")}" }
                                        th { class: "w-80 text-center", "{translate(locale, \"tools.bracket_series_col_lang\")}" }
                                    }
                                }
                                tbody {
                                    for c in rep.candidates.iter().take(400) {
                                        {
                                            let b_id = c.book_id.clone();
                                            let is_checked = selected_ids.read().contains(&b_id);
                                            let idx_str = c.series_index.map(|i| if i.fract() == 0.0 { format!("{}", i as i64) } else { format!("{:.1}", i) }).unwrap_or_else(|| "—".to_string());
                                            let lang_str = c.language.as_deref().unwrap_or("—");
                                            rsx! {
                                                tr {
                                                    key: "{c.book_id}",
                                                    class: "pointer",
                                                    onclick: {
                                                        let b_id_c = b_id.clone();
                                                        move |_| {
                                                            let mut set = selected_ids.read().clone();
                                                            if set.contains(&b_id_c) {
                                                                set.remove(&b_id_c);
                                                            } else {
                                                                set.insert(b_id_c.clone());
                                                            }
                                                            selected_ids.set(set);
                                                        }
                                                    },
                                                    td { class: "text-center",
                                                        input {
                                                            r#type: "checkbox",
                                                            checked: is_checked,
                                                            onclick: move |e| e.stop_propagation(),
                                                            onchange: {
                                                                let b_id_c = b_id.clone();
                                                                move |e: Event<FormData>| {
                                                                    let mut set = selected_ids.read().clone();
                                                                    if e.checked() {
                                                                        set.insert(b_id_c.clone());
                                                                    } else {
                                                                        set.remove(&b_id_c);
                                                                    }
                                                                    selected_ids.set(set);
                                                                }
                                                            }
                                                        }
                                                    }
                                                    td { class: "font-medium text-primary", "{c.title}" }
                                                    td { class: "font-semibold text-violet-fg", "📚 {c.series}" }
                                                    td { class: "text-center muted tabular-nums", "#{idx_str}" }
                                                    td { class: "text-center fs-xs muted", "{lang_str}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if rep.candidates.len() > 400 {
                            div { class: "fs-xs muted text-center",
                                {translate_fmt(locale, "tools.bracket_series_preview_limit", &[("count", &sel_len.to_string())])}
                            }
                        }

                        // Footer actions
                        div { class: "flex justify-end gap-10 border-t-subtle pt-8",
                            button {
                                class: "btn btn-secondary",
                                disabled: *is_applying.read(),
                                onclick: move |_| on_close.call(()),
                                "{translate(locale, \"action.cancel\")}"
                            }
                            button {
                                class: "btn btn-primary",
                                disabled: sel_len == 0 || *is_applying.read(),
                                onclick: apply_action,
                                if *is_applying.read() {
                                    "{translate(locale, \"tools.bracket_series_applying\")}"
                                } else {
                                    "{translate_fmt(locale, \"tools.bracket_series_apply\", &[(\"count\", &sel_len.to_string())])}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
