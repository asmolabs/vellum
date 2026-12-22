use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::{
    translate, translate_fmt, BookService, Locale, SeriesSuggestion, SeriesSuggestionSource,
    TitleSeriesRule,
};

#[component]
pub fn SeriesSuggestionModal(
    locale: Locale,
    book_service: Arc<BookService>,
    suggestion: SeriesSuggestion,
    on_apply: EventHandler<(String, String, Option<f64>, Option<String>)>,
    on_close: EventHandler<()>,
) -> Element {
    let mut current_suggestion = use_signal(|| suggestion.clone());
    let mut selected_choice_idx = use_signal(|| 0usize);
    let mut series_input = use_signal(|| suggestion.suggested_series.clone());
    let mut index_input = use_signal(|| {
        suggestion
            .suggested_index
            .map(|i| {
                if i.fract() == 0.0 {
                    format!("{}", i as i64)
                } else {
                    format!("{i:.1}")
                }
            })
            .unwrap_or_default()
    });
    let mut rename_checked = use_signal(|| suggestion.suggested_clean_title.is_some());
    let mut clean_title_input = use_signal(|| {
        suggestion
            .suggested_clean_title
            .clone()
            .unwrap_or_else(|| suggestion.original_title.clone())
    });

    // Panneau de règles personnalisées & état IA
    let mut rules_open = use_signal(|| false);
    let mut rules = use_signal(|| book_service.series().get_title_series_rules());
    let mut rule_name = use_signal(String::new);
    let mut rule_pattern = use_signal(String::new);
    let mut rule_template = use_signal(|| "{title}".to_string());
    let mut rule_error = use_signal(|| None::<String>);
    let mut ai_loading = use_signal(|| false);
    let mut ai_status = use_signal(|| None::<(bool, String)>);

    let cur = current_suggestion.read().clone();
    let subtitle_key = match cur.source {
        SeriesSuggestionSource::AiAssistant => "series_suggest.subtitle_ai",
        SeriesSuggestionSource::CustomRule
        | SeriesSuggestionSource::TitleBracket
        | SeriesSuggestionSource::TitlePattern => "series_suggest.subtitle_title",
        SeriesSuggestionSource::LibraryAuthor => "series_suggest.subtitle_author",
        SeriesSuggestionSource::LibraryTitleMatch => "series_suggest.subtitle_match",
    };

    let has_clean_title_option = cur
        .choices
        .get(*selected_choice_idx.read())
        .and_then(|c| c.clean_title.as_ref())
        .is_some()
        || cur.suggested_clean_title.is_some();

    let book_id = cur.book_id.clone();

    let reevaluate_for_book = {
        let bs = book_service.clone();
        let bid = cur.book_id.clone();
        move || {
            if let Ok(Some(book)) = bs.get_book_by_id(&bid) {
                if let Ok(Some(next)) = bs.series().suggest_series_for_book(&book) {
                    selected_choice_idx.set(0);
                    series_input.set(next.suggested_series.clone());
                    index_input.set(
                        next.suggested_index
                            .map(|i| {
                                if i.fract() == 0.0 {
                                    format!("{}", i as i64)
                                } else {
                                    format!("{i:.1}")
                                }
                            })
                            .unwrap_or_default(),
                    );
                    rename_checked.set(next.suggested_clean_title.is_some());
                    clean_title_input.set(
                        next.suggested_clean_title
                            .clone()
                            .unwrap_or_else(|| next.original_title.clone()),
                    );
                    current_suggestion.set(next);
                }
            }
        }
    };

    rsx! {
        div {
            class: "modal-backdrop",
            onclick: move |_| on_close.call(()),
            div {
                class: "modal-content stack max-w-600 w-94vw max-h-88vh overflow-y-auto gap-14 p-22",
                onclick: move |e| e.stop_propagation(),

                // Header
                div { class: "flex justify-between items-start gap-12",
                    div {
                        h2 { class: "fs-xl font-bold text-primary m-0",
                            "📚 {translate(locale, \"series_suggest.title\")}"
                        }
                        p { class: "fs-md muted leading-1-4 mx-0 mt-4 mb-0",
                            "{translate(locale, subtitle_key)}"
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Imported book info + bouton d'analyse IA à la demande
                div { class: "row justify-between items-center rounded-lg bg-card border-subtle gap-10 py-10 px-12",
                    div { class: "stack gap-3 flex-1 min-w-0",
                        span { class: "fs-xs font-semibold muted uppercase tracking-04px",
                            "{translate(locale, \"series_suggest.book_label\")}"
                        }
                        span { class: "fs-base font-semibold text-primary",
                            "{cur.original_title}"
                        }
                        span { class: "fs-sm text-secondary",
                            "{cur.author}"
                        }
                    }
                    button {
                        class: "btn btn-secondary fs-xs py-6 px-10 nowrap",
                        disabled: *ai_loading.read(),
                        onclick: {
                            let bs = book_service.clone();
                            let bid = book_id.clone();
                            move |_| {
                                ai_loading.set(true);
                                ai_status.set(None);
                                let bs_task = bs.clone();
                                let bid_task = bid.clone();
                                spawn(async move {
                                    let res = tokio::task::spawn_blocking(move || {
                                        let ai_cfg = bs_task.settings().load_ai_config();
                                        let book = bs_task
                                            .get_book_by_id(&bid_task)?
                                            .ok_or_else(|| {
                                                vellum_domain::VellumError::BookNotFound(
                                                    bid_task.clone(),
                                                )
                                            })?;
                                        let sugg = bs_task
                                            .series()
                                            .suggest_series_for_book_with_ai(&book, &ai_cfg)?;
                                        Ok::<_, vellum_domain::VellumError>((
                                            sugg,
                                            ai_cfg.auto_format_bracket_title,
                                        ))
                                    })
                                    .await;
                                    ai_loading.set(false);
                                    match res {
                                        Ok(Ok((Some(next), auto_rename))) => {
                                            let is_ai =
                                                next.source == SeriesSuggestionSource::AiAssistant;
                                            let reason = next
                                                .choices
                                                .first()
                                                .and_then(|c| c.rule_name.clone());
                                            selected_choice_idx.set(0);
                                            series_input.set(next.suggested_series.clone());
                                            index_input.set(
                                                next.suggested_index
                                                    .map(|i| {
                                                        if i.fract() == 0.0 {
                                                            format!("{}", i as i64)
                                                        } else {
                                                            format!("{i:.1}")
                                                        }
                                                    })
                                                    .unwrap_or_default(),
                                            );
                                            if let Some(ref ct) = next.suggested_clean_title {
                                                rename_checked.set(auto_rename);
                                                clean_title_input.set(ct.clone());
                                            }
                                            current_suggestion.set(next);
                                            if !is_ai {
                                                ai_status.set(Some((
                                                    true,
                                                    translate(locale, "series_suggest.ai_standalone")
                                                        .to_string(),
                                                )));
                                            } else if let Some(msg) = reason {
                                                ai_status.set(Some((true, msg)));
                                            }
                                        }
                                        Ok(Ok((None, _))) => {
                                            ai_status.set(Some((
                                                true,
                                                translate(locale, "series_suggest.ai_standalone")
                                                    .to_string(),
                                            )));
                                        }
                                        Ok(Err(e)) => {
                                            ai_status.set(Some((false, e.to_string())));
                                        }
                                        Err(e) => {
                                            ai_status.set(Some((false, e.to_string())));
                                        }
                                    }
                                });
                            }
                        },
                        if *ai_loading.read() {
                            "{translate(locale, \"series_suggest.asking_ai\")}"
                        } else {
                            "{translate(locale, \"series_suggest.ask_ai_btn\")}"
                        }
                    }
                }

                if let Some((ok, ref msg)) = *ai_status.read() {
                    div {
                        class: if ok {
                            "rounded-lg bg-indigo-8 border-indigo-28 text-secondary fs-xs py-8 px-12"
                        } else {
                            "rounded-lg bg-danger-20 border-c-danger-30 text-danger-fg fs-xs py-8 px-12"
                        },
                        "{msg}"
                    }
                }

                // Multiple choices pills
                if cur.choices.len() > 1 {
                    div { class: "stack gap-6",
                        span { class: "fs-sm font-semibold text-secondary",
                            "{translate_fmt(locale, \"series_suggest.choices_label\", &[(\"count\", &cur.choices.len().to_string())])}"
                        }
                        div { class: "flex flex-wrap gap-6",
                            for (idx, choice) in cur.choices.iter().enumerate() {
                                {
                                    let is_selected = *selected_choice_idx.read() == idx;
                                    let choice_clone = choice.clone();
                                    let orig_title = cur.original_title.clone();
                                    let idx_label = choice
                                        .series_index
                                        .map(|i| {
                                            if i.fract() == 0.0 {
                                                format!(" #{}", i as i64)
                                            } else {
                                                format!(" #{i:.1}")
                                            }
                                        })
                                        .unwrap_or_default();
                                    let rule_badge = choice
                                        .rule_name
                                        .as_ref()
                                        .map(|r| format!(" ({r})"))
                                        .unwrap_or_default();
                                    rsx! {
                                        button {
                                            key: "{idx}-{choice.series}",
                                            class: if is_selected {
                                                "rounded-lg border-accent bg-accent-glow text-primary fs-sm font-semibold pointer py-6 px-10"
                                            } else {
                                                "rounded-lg border-subtle bg-card text-secondary fs-sm pointer py-6 px-10"
                                            },
                                            onclick: move |_| {
                                                selected_choice_idx.set(idx);
                                                series_input.set(choice_clone.series.clone());
                                                index_input.set(
                                                    choice_clone
                                                        .series_index
                                                        .map(|i| {
                                                            if i.fract() == 0.0 {
                                                                format!("{}", i as i64)
                                                            } else {
                                                                format!("{i:.1}")
                                                            }
                                                        })
                                                        .unwrap_or_default(),
                                                );
                                                if let Some(ref ct) = choice_clone.clean_title {
                                                    rename_checked.set(true);
                                                    clean_title_input.set(ct.clone());
                                                } else {
                                                    rename_checked.set(false);
                                                    clean_title_input.set(orig_title.clone());
                                                }
                                            },
                                            "{choice.series}{idx_label}{rule_badge}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Series & Volume inputs
                div { class: "flex gap-10 items-end",
                    div { class: "stack flex-1 gap-5",
                        label { class: "fs-sm font-semibold text-secondary",
                            "{translate(locale, \"series_suggest.series_label\")}"
                        }
                        input {
                            class: "input",
                            value: "{series_input}",
                            oninput: move |e| series_input.set(e.value()),
                        }
                    }
                    div { class: "stack w-100 gap-5",
                        label { class: "fs-sm font-semibold text-secondary",
                            "{translate(locale, \"series_suggest.index_label\")}"
                        }
                        input {
                            class: "input",
                            placeholder: "1",
                            value: "{index_input}",
                            oninput: move |e| index_input.set(e.value()),
                        }
                    }
                }

                // Quick pick from existing library series
                if !cur.existing_series.is_empty() {
                    select {
                        class: "input fs-sm",
                        value: "",
                        onchange: move |e| {
                            let val = e.value();
                            if !val.trim().is_empty() {
                                series_input.set(val);
                            }
                        },
                        option { value: "", "{translate(locale, \"series_suggest.existing_pick\")}" }
                        for s in cur.existing_series.iter() {
                            option { value: "{s}", "{s}" }
                        }
                    }
                }

                // Optional title rename section
                div { class: "stack rounded-lg bg-indigo-8 border-indigo-28 gap-8 p-12",
                    label { class: "row gap-8 pointer fs-md font-semibold text-primary",
                        input {
                            r#type: "checkbox",
                            checked: *rename_checked.read(),
                            onchange: move |e| rename_checked.set(e.checked()),
                        }
                        span { "{translate(locale, \"series_suggest.rename_toggle\")}" }
                    }
                    if *rename_checked.read() || has_clean_title_option && *rename_checked.read() {
                        div { class: "stack gap-5 pl-2",
                            div { class: "fs-xs muted",
                                "{translate(locale, \"series_suggest.before_label\")} "
                                span { class: "line-through", "{cur.original_title}" }
                            }
                            label { class: "fs-xs font-semibold text-secondary",
                                "{translate(locale, \"series_suggest.after_label\")}"
                            }
                            input {
                                class: "input",
                                value: "{clean_title_input}",
                                oninput: move |e| clean_title_input.set(e.value()),
                            }
                            {
                                let preview_series = series_input.read().trim().to_string();
                                let preview_idx = index_input.read().trim().parse::<f64>().ok();
                                let preview_base = clean_title_input.read().trim().to_string();
                                let final_preview = if preview_series.is_empty() || preview_base.is_empty() {
                                    preview_base
                                } else {
                                    vellum_core::series_service::apply_series_title_prefix(
                                        &preview_base,
                                        Some(&preview_series),
                                        preview_idx,
                                        false,
                                    )
                                };
                                rsx! {
                                    if !final_preview.is_empty() {
                                        div { class: "fs-xs text-accent font-semibold mt-2",
                                            {translate_fmt(
                                                locale,
                                                "series_suggest.final_preview",
                                                &[("title", &final_preview)],
                                            )}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Collapsible custom title rules editor
                div { class: "border-subtle rounded-lg overflow-hidden",
                    button {
                        class: "row w-full bg-card border-0 text-secondary fs-sm font-semibold text-left pointer justify-between py-8 px-12",
                        onclick: move |_| {
                            let next = !*rules_open.read();
                            rules_open.set(next);
                        },
                        span {
                            "{translate_fmt(locale, \"series_suggest.rules_toggle\", &[(\"count\", &rules.read().len().to_string())])}"
                        }
                        span { if *rules_open.read() { "▲" } else { "▼" } }
                    }
                    if *rules_open.read() {
                        div { class: "stack gap-8 bg-black-15 py-10 px-12",
                            p { class: "fs-xs muted leading-1-4 m-0",
                                "{translate(locale, \"series_suggest.rules_hint\")}"
                            }
                            if let Some(ref err) = *rule_error.read() {
                                div { class: "fs-xs text-danger-fg", "{err}" }
                            }
                            div { class: "stack gap-6",
                                input {
                                    class: "input fs-xs",
                                    placeholder: translate(locale, "series_suggest.rule_name_ph"),
                                    value: "{rule_name}",
                                    oninput: move |e| rule_name.set(e.value()),
                                }
                                input {
                                    class: "input fs-xs font-mono",
                                    placeholder: translate(locale, "series_suggest.rule_pattern_ph"),
                                    value: "{rule_pattern}",
                                    oninput: move |e| rule_pattern.set(e.value()),
                                }
                                div { class: "flex gap-6",
                                    input {
                                        class: "input flex-1 fs-xs font-mono",
                                        placeholder: translate(locale, "series_suggest.rule_tpl_ph"),
                                        value: "{rule_template}",
                                        oninput: move |e| rule_template.set(e.value()),
                                    }
                                    button {
                                        class: "btn btn-secondary fs-xs py-5 px-10",
                                        onclick: {
                                            let bs = book_service.clone();
                                            let mut reeval = reevaluate_for_book.clone();
                                            move |_| {
                                                let n = rule_name.read().trim().to_string();
                                                let p = rule_pattern.read().trim().to_string();
                                                let t = rule_template.read().trim().to_string();
                                                if n.is_empty() || p.is_empty() {
                                                    rule_error.set(Some(translate(locale, "series_suggest.rule_missing_fields").to_string()));
                                                    return;
                                                }
                                                if let Err(e) = vellum_core::validate_title_series_pattern(&p) {
                                                    rule_error.set(Some(translate_fmt(locale, "series_suggest.rule_invalid_regex", &[("error", &e.clone())])));
                                                    return;
                                                }
                                                rule_error.set(None);
                                                let mut next = rules.read().clone();
                                                next.push(TitleSeriesRule::new(n, p, if t.is_empty() { "{title}".to_string() } else { t }));
                                                if bs.series().save_title_series_rules(&next).is_ok() {
                                                    rules.set(next);
                                                    rule_name.set(String::new());
                                                    rule_pattern.set(String::new());
                                                    reeval();
                                                }
                                            }
                                        },
                                        "{translate(locale, \"series_suggest.rule_add\")}"
                                    }
                                }
                            }
                            if rules.read().is_empty() {
                                div { class: "fs-xs muted",
                                    "{translate(locale, \"series_suggest.rule_empty\")}"
                                }
                            } else {
                                div { class: "stack gap-4",
                                    for r in rules.read().iter() {
                                        {
                                            let rid = r.id.clone();
                                            let bs = book_service.clone();
                                            let mut reeval = reevaluate_for_book.clone();
                                            rsx! {
                                                div {
                                                    key: "{r.id}",
                                                    class: "row justify-between gap-8 rounded-md bg-card fs-xs py-4 px-8",
                                                    div { class: "overflow-hidden text-ellipsis nowrap",
                                                        strong { "{r.name}" }
                                                        span { class: "muted font-mono ml-6", "{r.pattern} → {r.title_template}" }
                                                    }
                                                    button {
                                                        class: "btn btn-icon fs-xs py-2 px-6",
                                                        onclick: move |_| {
                                                            let next: Vec<TitleSeriesRule> = rules
                                                                .read()
                                                                .iter()
                                                                .filter(|item| item.id != rid)
                                                                .cloned()
                                                                .collect();
                                                            if bs.series().save_title_series_rules(&next).is_ok() {
                                                                rules.set(next);
                                                                reeval();
                                                            }
                                                        },
                                                        "🗑"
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

                // Footer actions
                div { class: "flex justify-end gap-10 mt-2",
                    button {
                        class: "btn btn-secondary",
                        onclick: move |_| on_close.call(()),
                        "{translate(locale, \"series_suggest.ignore\")}"
                    }
                    button {
                        class: "btn btn-primary",
                        disabled: series_input.read().trim().is_empty(),
                        onclick: move |_| {
                            let series = series_input.read().trim().to_string();
                            let idx = index_input.read().trim().parse::<f64>().ok();
                            let new_title = if *rename_checked.read() {
                                let t = clean_title_input.read().trim().to_string();
                                if t.is_empty() { None } else { Some(t) }
                            } else {
                                None
                            };
                            on_apply.call((book_id.clone(), series, idx, new_title));
                        },
                        "{translate(locale, \"series_suggest.apply\")}"
                    }
                }
            }
        }
    }
}
