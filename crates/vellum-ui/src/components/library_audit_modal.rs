use dioxus::prelude::*;
use std::sync::Arc;
use vellum_core::{translate, translate_fmt, BookService, Locale};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuditTab {
    Duplicates,
    Incomplete,
    MissingFiles,
}

#[component]
pub fn LibraryAuditModal(
    locale: Locale,
    book_service: Arc<BookService>,
    on_close: EventHandler<()>,
    on_updated: EventHandler<()>,
) -> Element {
    let mut audit_report = use_signal(|| None::<vellum_domain::LibraryHealthReport>);
    let mut is_loading = use_signal(|| true);
    let mut active_tab = use_signal(|| AuditTab::Duplicates);
    let is_processing = use_signal(|| false);
    let notification = use_signal(|| None::<(String, bool)>);
    let enriching_id = use_signal(|| None::<String>);
    let ignored_pairs = use_signal(std::collections::HashSet::<(String, String)>::new);

    {
        let bs_init = book_service.clone();
        use_effect(move || {
            let bs_task = bs_init.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || bs_task.audit_library()).await;
                if let Ok(Ok(rep)) = res {
                    audit_report.set(Some(rep));
                }
                is_loading.set(false);
            });
        });
    }

    let bs = book_service.clone();

    // Action : Fusionner deux livres
    let run_merge = {
        let bs = bs.clone();
        let mut is_proc = is_processing;
        let mut rep = audit_report;
        let mut notif = notification;
        let on_upd = on_updated;
        move |(target_id, source_id): (String, String)| {
            is_proc.set(true);
            notif.set(None);
            let bs_cloned = bs.clone();
            spawn(async move {
                let bs_task = bs_cloned.clone();
                let res = tokio::task::spawn_blocking(move || {
                    bs_task.merge_books(&target_id, &source_id)
                })
                .await;
                is_proc.set(false);
                match res {
                    Ok(Ok(merged)) => {
                        notif.set(Some((
                            translate_fmt(locale, "audit.merged", &[("title", &merged.title)]),
                            true,
                        )));
                        if let Ok(new_rep) = bs_cloned.audit_library() {
                            rep.set(Some(new_rep));
                        }
                        on_upd.call(());
                    }
                    Ok(Err(e)) => {
                        notif.set(Some((vellum_core::localized_error(locale, &e), false)));
                    }
                    Err(e) => {
                        notif.set(Some((
                            translate_fmt(
                                locale,
                                "common.async_error",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        )));
                    }
                }
            });
        }
    };

    // Action : Enrichir via Google Books
    let run_enrich = {
        let bs = bs.clone();
        let mut rep = audit_report;
        let mut notif = notification;
        let mut enr_id = enriching_id;
        let on_upd = on_updated;
        move |book_id: String| {
            enr_id.set(Some(book_id.clone()));
            notif.set(None);
            let bs_cloned = bs.clone();
            spawn(async move {
                let bs_task = bs_cloned.clone();
                let res = tokio::task::spawn_blocking(move || bs_task.enrich_book(&book_id)).await;
                enr_id.set(None);
                match res {
                    Ok(Ok(enriched)) => {
                        notif.set(Some((
                            translate_fmt(locale, "audit.enriched", &[("title", &enriched.title)]),
                            true,
                        )));
                        if let Ok(new_rep) = bs_cloned.audit_library() {
                            rep.set(Some(new_rep));
                        }
                        on_upd.call(());
                    }
                    Ok(Err(e)) => {
                        notif.set(Some((vellum_core::localized_error(locale, &e), false)));
                    }
                    Err(e) => {
                        notif.set(Some((
                            translate_fmt(
                                locale,
                                "common.async_error",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        )));
                    }
                }
            });
        }
    };

    // Action : Relancer un audit complet
    let run_refresh = {
        let bs = bs.clone();
        let mut rep = audit_report;
        let mut notif = notification;
        let mut loading = is_loading;
        move |_| {
            loading.set(true);
            let bs_task = bs.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || bs_task.audit_library()).await;
                loading.set(false);
                match res {
                    Ok(Ok(new_rep)) => {
                        rep.set(Some(new_rep));
                        notif.set(Some((
                            translate(locale, "audit.refreshed").to_string(),
                            true,
                        )));
                    }
                    Ok(Err(e)) => {
                        notif.set(Some((vellum_core::localized_error(locale, &e), false)));
                    }
                    Err(e) => {
                        notif.set(Some((
                            translate_fmt(
                                locale,
                                "common.async_error",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        )));
                    }
                }
            });
        }
    };

    let report_opt = audit_report.read().clone();

    rsx! {
        div {
            class: "drawer-backdrop",
            onclick: move |_| on_close.call(()),

            div {
                class: "drawer-panel stack w-860 max-w-95vw max-h-92vh",
                onclick: move |evt| evt.stop_propagation(),

                // Header
                div { class: "drawer-header border-b-line pb-12 mb-12",
                    div { class: "row gap-10",
                        span { class: "fs-3xl-plus", "🛡️" }
                        div {
                            h3 { class: "fs-lg-plus font-bold m-0", {translate(locale, "audit.title")} }
                            p { class: "fs-sm text-secondary m-0", {translate(locale, "audit.subtitle")} }
                        }
                    }
                    div { class: "row gap-8",
                        button {
                            class: "btn btn-secondary fs-sm py-4 px-10",
                            onclick: run_refresh.clone(),
                            {translate(locale, "audit.rescan")}
                        }
                        button {
                            class: "btn btn-icon",
                            onclick: move |_| on_close.call(()),
                            "✕"
                        }
                    }
                }

                // Notification Banner
                if let Some((msg, is_success)) = notification.read().as_ref() {
                    div {
                        class: if *is_success {
                            "rounded-md fs-md bg-success-15 text-success-fg border-success-30 py-10 px-14 mb-12"
                        } else {
                            "rounded-md fs-md bg-danger-15 text-danger-fg border-danger-30 py-10 px-14 mb-12"
                        },
                        "{msg}"
                    }
                }

                if *is_loading.read() && report_opt.is_none() {
                    div { style: "padding: 48px 24px; text-align: center; color: var(--text-muted); font-size: 13px;",
                        "Analyse de la bibliothèque en cours..."
                    }
                } else if let Some(report) = report_opt {
                    // Global Score Banner
                    {
                        let score = report.overall_score;
                        let (score_tone, score_label) = if score >= 90 {
                            ("tone-success", translate(locale, "audit.score_good"))
                        } else if score >= 70 {
                            ("tone-warning", translate(locale, "audit.score_warn"))
                        } else {
                            ("tone-danger", translate(locale, "audit.score_bad"))
                        };
                        let total_b = report.total_books.to_string();
                        let total_f = report.total_formats.to_string();
                        let clean_b = report.clean_books_count.to_string();
                        let dups_n = report.duplicate_pairs.len().to_string();
                        let inc_n = report.incomplete_issues.len().to_string();
                        let miss_n = report.missing_file_issues.len().to_string();

                        rsx! {
                            div {
                                class: "row justify-between rounded-card py-14 px-18 mb-14 {score_tone} bg-tone-15 border-tone-fg-27",
                                div { class: "row gap-16",
                                    div {
                                        class: "fs-5xl font-extrabold leading-1 text-tone",
                                        "{score}%"
                                    }
                                    div {
                                        div { class: "fs-base font-bold text-tone", "{score_label}" }
                                        div { class: "fs-sm text-secondary mt-2",
                                            {translate_fmt(locale, "audit.summary", &[("books", &total_b), ("formats", &total_f), ("clean", &clean_b)])}
                                        }
                                    }
                                }
                                div { class: "flex gap-8",
                                    span { class: "tag bg-indigo-20 text-indigo-fg-soft fs-xs",
                                        {translate_fmt(locale, "audit.dups_chip", &[("count", &dups_n)])}
                                    }
                                    span { class: "tag bg-warning-20 text-warning-fg-light fs-xs",
                                        {translate_fmt(locale, "audit.incomplete_chip", &[("count", &inc_n)])}
                                    }
                                    if !report.missing_file_issues.is_empty() {
                                        span { class: "tag bg-danger-20 text-danger-fg-soft fs-xs",
                                            {translate_fmt(locale, "audit.missing_chip", &[("count", &miss_n)])}
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Tabs
                    {
                        let dups_n = report.duplicate_pairs.len().to_string();
                        let inc_n = report.incomplete_issues.len().to_string();
                        let miss_n = report.missing_file_issues.len().to_string();
                        rsx! {
                            div { class: "flex gap-8 border-b-line pb-8 mb-14",
                                button {
                                    class: if *active_tab.read() == AuditTab::Duplicates { "btn btn-primary" } else { "btn btn-secondary" },
                                    class: "fs-sm py-6 px-14",
                                    onclick: move |_| active_tab.set(AuditTab::Duplicates),
                                    {translate_fmt(locale, "audit.tab_dups", &[("count", &dups_n)])}
                                }
                                button {
                                    class: if *active_tab.read() == AuditTab::Incomplete { "btn btn-primary" } else { "btn btn-secondary" },
                                    class: "fs-sm py-6 px-14",
                                    onclick: move |_| active_tab.set(AuditTab::Incomplete),
                                    {translate_fmt(locale, "audit.tab_incomplete", &[("count", &inc_n)])}
                                }
                                button {
                                    class: if *active_tab.read() == AuditTab::MissingFiles { "btn btn-primary" } else { "btn btn-secondary" },
                                    class: "fs-sm py-6 px-14",
                                    onclick: move |_| active_tab.set(AuditTab::MissingFiles),
                                    {translate_fmt(locale, "audit.tab_missing", &[("count", &miss_n)])}
                                }
                            }
                        }
                    }

                    // Tab Body
                    div { class: "stack flex-1 overflow-y-auto gap-12 pr-4",
                        match *active_tab.read() {
                            AuditTab::Duplicates => rsx! {
                                if report.duplicate_pairs.is_empty() {
                                    div { class: "empty-state",
                                        {translate(locale, "audit.no_dups")}
                                    }
                                } else {
                                    for pair in report.duplicate_pairs.iter() {
                                        {
                                            let pair_key = (pair.primary_book.id.clone(), pair.duplicate_book.id.clone());
                                            let is_ignored = ignored_pairs.read().contains(&pair_key);

                                            if is_ignored {
                                                rsx! {}
                                            } else {
                                                let p_id = pair.primary_book.id.clone();
                                                let d_id = pair.duplicate_book.id.clone();
                                                let p_title = pair.primary_book.title.clone();
                                                let d_title = pair.duplicate_book.title.clone();
                                                let p_author = pair.primary_book.author.clone();
                                                let d_author = pair.duplicate_book.author.clone();
                                                let p_fmts = pair.primary_book.formats.clone();
                                                let d_fmts = pair.duplicate_book.formats.clone();
                                                let reason = pair.reason.clone();
                                                let pct = ((pair.similarity_score * 100.0).round() as u32).to_string();

                                                let mut merge_a = run_merge.clone();
                                                let mut merge_b = run_merge.clone();
                                                let mut ign = ignored_pairs;
                                                let key_c = pair_key.clone();

                                                rsx! {
                                                    div {
                                                        class: "panel-card",
                                                        // Badge similarity
                                                        div { class: "row justify-between",
                                                            span {
                                                                class: "fs-sm font-bold text-violet-fg bg-violet-15 rounded-md py-3 px-10",
                                                                {translate_fmt(locale, "audit.similarity", &[("pct", &pct), ("reason", &reason)])}
                                                            }
                                                            button {
                                                                class: "btn btn-secondary fs-xs py-2 px-8",
                                                                onclick: move |_| {
                                                                    let mut set = ign.read().clone();
                                                                    set.insert(key_c.clone());
                                                                    ign.set(set);
                                                                },
                                                                {translate(locale, "audit.ignore")}
                                                            }
                                                        }

                                                        // Two books side by side
                                                        div { class: "grid cols-2 gap-12",
                                                            // Book A
                                                            div { class: "stack bg-base border-line rounded-lg justify-between gap-8 p-12",
                                                                div {
                                                                    div { class: "fs-xs font-bold text-secondary", {translate(locale, "audit.book_a")} }
                                                                    div { class: "fs-base font-bold text-primary mt-2", "{p_title}" }
                                                                    div { class: "fs-sm text-secondary", {translate_fmt(locale, "audit.by_author", &[("author", &p_author)])} }
                                                                    div { class: "flex gap-4 flex-wrap mt-6",
                                                                        for f in p_fmts.iter() {
                                                                            span { class: "format-badge", "{f.format.to_uppercase()}" }
                                                                        }
                                                                    }
                                                                }
                                                                button {
                                                                    class: "btn btn-primary fs-sm w-full py-6 px-10",
                                                                    disabled: *is_processing.read(),
                                                                    onclick: {
                                                                        let p = p_id.clone();
                                                                        let d = d_id.clone();
                                                                        move |_| merge_a((p.clone(), d.clone()))
                                                                    },
                                                                    {translate(locale, "audit.keep_a")}
                                                                }
                                                            }

                                                            // Book B
                                                            div { class: "stack bg-base border-line rounded-lg justify-between gap-8 p-12",
                                                                div {
                                                                    div { class: "fs-xs font-bold text-secondary", {translate(locale, "audit.book_b")} }
                                                                    div { class: "fs-base font-bold text-primary mt-2", "{d_title}" }
                                                                    div { class: "fs-sm text-secondary", {translate_fmt(locale, "audit.by_author", &[("author", &d_author)])} }
                                                                    div { class: "flex gap-4 flex-wrap mt-6",
                                                                        for f in d_fmts.iter() {
                                                                            span { class: "format-badge", "{f.format.to_uppercase()}" }
                                                                        }
                                                                    }
                                                                }
                                                                button {
                                                                    class: "btn btn-secondary fs-sm w-full py-6 px-10",
                                                                    disabled: *is_processing.read(),
                                                                    onclick: {
                                                                        let p = p_id.clone();
                                                                        let d = d_id.clone();
                                                                        move |_| merge_b((d.clone(), p.clone()))
                                                                    },
                                                                    {translate(locale, "audit.keep_b")}
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },

                            AuditTab::Incomplete => rsx! {
                                if report.incomplete_issues.is_empty() {
                                    div { class: "empty-state",
                                        {translate(locale, "audit.no_incomplete")}
                                    }
                                } else {
                                    for issue in report.incomplete_issues.iter() {
                                        {
                                            let b_id = issue.book.id.clone();
                                            let title = issue.book.title.clone();
                                            let author = issue.book.author.clone();
                                            let is_enriching = enriching_id.read().as_ref() == Some(&b_id);
                                            let mut enr = run_enrich.clone();

                                            rsx! {
                                                div {
                                                    class: "row bg-card border-line rounded-lg justify-between gap-12 p-12",
                                                    div { class: "flex-1",
                                                        div { class: "fs-base font-bold text-primary", "{title}" }
                                                        div { class: "fs-sm text-secondary mb-6", {translate_fmt(locale, "audit.by_author", &[("author", &author)])} }
                                                        div { class: "flex gap-6 flex-wrap",
                                                            if issue.missing_cover {
                                                                span { class: "fs-xs rounded-sm bg-danger-15 text-danger-fg py-2 px-6", {translate(locale, "audit.missing_cover")} }
                                                            }
                                                            if issue.missing_author {
                                                                span { class: "fs-xs rounded-sm bg-warning-15 text-warning-fg py-2 px-6", {translate(locale, "audit.missing_author")} }
                                                            }
                                                            if issue.missing_description {
                                                                span { class: "fs-xs rounded-sm bg-indigo-15 text-indigo-fg-soft py-2 px-6", {translate(locale, "audit.missing_desc")} }
                                                            }
                                                            if issue.missing_isbn {
                                                                span { class: "fs-xs rounded-sm bg-slate-15 text-slate-fg py-2 px-6", {translate(locale, "audit.missing_isbn")} }
                                                            }
                                                            if issue.missing_tags {
                                                                span { class: "fs-xs rounded-sm bg-slate-15 text-slate-fg py-2 px-6", {translate(locale, "audit.missing_tags")} }
                                                            }
                                                        }
                                                    }
                                                    button {
                                                        class: "btn btn-primary fs-sm nowrap py-6 px-12",
                                                        disabled: is_enriching,
                                                        onclick: {
                                                            let bid = b_id.clone();
                                                            move |_| enr(bid.clone())
                                                        },
                                                        {if is_enriching { translate(locale, "audit.searching") } else { translate(locale, "audit.enrich_btn") }}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },

                            AuditTab::MissingFiles => rsx! {
                                if report.missing_file_issues.is_empty() {
                                    div { class: "empty-state",
                                        {translate(locale, "audit.all_ok")}
                                    }
                                } else {
                                    div { class: "stack gap-8",
                                        for issue in report.missing_file_issues.iter() {
                                            div {
                                                class: "row bg-danger-10 border-danger-30 rounded-lg justify-between py-10 px-14",
                                                div {
                                                    div { class: "fs-md font-bold text-danger-fg", "⚠️ {issue.book_title}" }
                                                    div { class: "fs-xs text-secondary font-mono mt-2",
                                                        {translate_fmt(locale, "audit.missing_file", &[("fmt", &issue.format.to_uppercase()), ("path", &issue.expected_path)])}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                        }
                    }
                } else {
                    div { class: "text-center text-secondary p-50",
                        {translate(locale, "audit.analyzing")}
                    }
                }
            }
        }
    }
}
