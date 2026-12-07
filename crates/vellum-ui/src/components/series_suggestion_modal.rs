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

    // Panneau de règles personnalisées
    let mut rules_open = use_signal(|| false);
    let mut rules = use_signal(|| book_service.series().get_title_series_rules());
    let mut rule_name = use_signal(String::new);
    let mut rule_pattern = use_signal(String::new);
    let mut rule_template = use_signal(|| "{title}".to_string());
    let mut rule_error = use_signal(|| None::<String>);

    let cur = current_suggestion.read().clone();
    let subtitle_key = match cur.source {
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
                class: "modal-content",
                style: "max-width: 600px; width: 94vw; max-height: 88vh; overflow-y: auto; display: flex; flex-direction: column; gap: 14px; padding: 22px;",
                onclick: move |e| e.stop_propagation(),

                // Header
                div { style: "display: flex; justify-content: space-between; align-items: flex-start; gap: 12px;",
                    div {
                        h2 { style: "margin: 0; font-size: 18px; font-weight: 700; color: var(--text-primary);",
                            "📚 {translate(locale, \"series_suggest.title\")}"
                        }
                        p { style: "margin: 4px 0 0; font-size: 13px; color: var(--text-muted); line-height: 1.4;",
                            "{translate(locale, subtitle_key)}"
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Imported book info
                div { style: "padding: 10px 12px; border-radius: 8px; background: var(--bg-card); border: 1px solid var(--border-subtle); display: flex; flex-direction: column; gap: 3px;",
                    span { style: "font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.4px;",
                        "{translate(locale, \"series_suggest.book_label\")}"
                    }
                    span { style: "font-size: 14px; font-weight: 600; color: var(--text-primary);",
                        "{cur.original_title}"
                    }
                    span { style: "font-size: 12px; color: var(--text-secondary);",
                        "{cur.author}"
                    }
                }

                // Multiple choices pills
                if cur.choices.len() > 1 {
                    div { style: "display: flex; flex-direction: column; gap: 6px;",
                        span { style: "font-size: 12px; font-weight: 600; color: var(--text-secondary);",
                            "{translate_fmt(locale, \"series_suggest.choices_label\", &[(\"count\", &cur.choices.len().to_string())])}"
                        }
                        div { style: "display: flex; flex-wrap: wrap; gap: 6px;",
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
                                            style: if is_selected {
                                                "padding: 6px 10px; border-radius: 8px; border: 1px solid var(--accent-primary); background: var(--accent-glow); color: var(--text-primary); font-size: 12px; font-weight: 600; cursor: pointer;"
                                            } else {
                                                "padding: 6px 10px; border-radius: 8px; border: 1px solid var(--border-subtle); background: var(--bg-card); color: var(--text-secondary); font-size: 12px; cursor: pointer;"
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
                div { style: "display: flex; gap: 10px; align-items: flex-end;",
                    div { style: "flex: 1; display: flex; flex-direction: column; gap: 5px;",
                        label { style: "font-size: 12px; font-weight: 600; color: var(--text-secondary);",
                            "{translate(locale, \"series_suggest.series_label\")}"
                        }
                        input {
                            class: "input",
                            value: "{series_input}",
                            oninput: move |e| series_input.set(e.value()),
                        }
                    }
                    div { style: "width: 100px; display: flex; flex-direction: column; gap: 5px;",
                        label { style: "font-size: 12px; font-weight: 600; color: var(--text-secondary);",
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
                        class: "input",
                        style: "font-size: 12px;",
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
                div { style: "padding: 12px; border-radius: 8px; background: rgba(99, 102, 241, 0.08); border: 1px solid rgba(99, 102, 241, 0.28); display: flex; flex-direction: column; gap: 8px;",
                    label { style: "display: flex; align-items: center; gap: 8px; cursor: pointer; font-size: 13px; font-weight: 600; color: var(--text-primary);",
                        input {
                            r#type: "checkbox",
                            checked: *rename_checked.read(),
                            onchange: move |e| rename_checked.set(e.checked()),
                        }
                        span { "{translate(locale, \"series_suggest.rename_toggle\")}" }
                    }
                    if *rename_checked.read() || has_clean_title_option && *rename_checked.read() {
                        div { style: "display: flex; flex-direction: column; gap: 5px; padding-left: 2px;",
                            div { style: "font-size: 11px; color: var(--text-muted);",
                                "{translate(locale, \"series_suggest.before_label\")} "
                                span { style: "text-decoration: line-through;", "{cur.original_title}" }
                            }
                            label { style: "font-size: 11px; font-weight: 600; color: var(--text-secondary);",
                                "{translate(locale, \"series_suggest.after_label\")}"
                            }
                            input {
                                class: "input",
                                value: "{clean_title_input}",
                                oninput: move |e| clean_title_input.set(e.value()),
                            }
                        }
                    }
                }

                // Collapsible custom title rules editor
                div { style: "border: 1px solid var(--border-subtle); border-radius: 8px; overflow: hidden;",
                    button {
                        style: "width: 100%; padding: 8px 12px; background: var(--bg-card); border: none; color: var(--text-secondary); font-size: 12px; font-weight: 600; text-align: left; cursor: pointer; display: flex; justify-content: space-between; align-items: center;",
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
                        div { style: "padding: 10px 12px; display: flex; flex-direction: column; gap: 8px; background: rgba(0,0,0,0.15);",
                            p { style: "margin: 0; font-size: 11px; color: var(--text-muted); line-height: 1.4;",
                                "{translate(locale, \"series_suggest.rules_hint\")}"
                            }
                            if let Some(ref err) = *rule_error.read() {
                                div { style: "font-size: 11px; color: #f87171;", "{err}" }
                            }
                            div { style: "display: flex; flex-direction: column; gap: 6px;",
                                input {
                                    class: "input",
                                    style: "font-size: 11px;",
                                    placeholder: translate(locale, "series_suggest.rule_name_ph"),
                                    value: "{rule_name}",
                                    oninput: move |e| rule_name.set(e.value()),
                                }
                                input {
                                    class: "input",
                                    style: "font-size: 11px; font-family: monospace;",
                                    placeholder: translate(locale, "series_suggest.rule_pattern_ph"),
                                    value: "{rule_pattern}",
                                    oninput: move |e| rule_pattern.set(e.value()),
                                }
                                div { style: "display: flex; gap: 6px;",
                                    input {
                                        class: "input",
                                        style: "flex: 1; font-size: 11px; font-family: monospace;",
                                        placeholder: translate(locale, "series_suggest.rule_tpl_ph"),
                                        value: "{rule_template}",
                                        oninput: move |e| rule_template.set(e.value()),
                                    }
                                    button {
                                        class: "btn btn-secondary",
                                        style: "font-size: 11px; padding: 5px 10px;",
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
                                                    rule_error.set(Some(translate_fmt(locale, "series_suggest.rule_invalid_regex", &[("error", &e.to_string())])));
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
                                div { style: "font-size: 11px; color: var(--text-muted);",
                                    "{translate(locale, \"series_suggest.rule_empty\")}"
                                }
                            } else {
                                div { style: "display: flex; flex-direction: column; gap: 4px;",
                                    for r in rules.read().iter() {
                                        {
                                            let rid = r.id.clone();
                                            let bs = book_service.clone();
                                            let mut reeval = reevaluate_for_book.clone();
                                            rsx! {
                                                div {
                                                    key: "{r.id}",
                                                    style: "display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 4px 8px; border-radius: 6px; background: var(--bg-card); font-size: 11px;",
                                                    div { style: "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;",
                                                        strong { "{r.name}" }
                                                        span { style: "color: var(--text-muted); margin-left: 6px; font-family: monospace;", "{r.pattern} → {r.title_template}" }
                                                    }
                                                    button {
                                                        class: "btn btn-icon",
                                                        style: "font-size: 11px; padding: 2px 6px;",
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
                div { style: "display: flex; justify-content: flex-end; gap: 10px; margin-top: 2px;",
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
