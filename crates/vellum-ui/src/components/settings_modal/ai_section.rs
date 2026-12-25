//! Section de configuration du moteur IA (Antigravity `agy`, Claude `claude`, Gemini CLI,
//! CLI personnalisé ou serveur HTTP Ollama / `OpenAI`) dans `SettingsModal`.

use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, BookService, Locale, SettingsService};
use vellum_domain::{AiAssistantConfig, AiBackendKind};

fn backend_label_key(kind: AiBackendKind) -> &'static str {
    match kind {
        AiBackendKind::AgyCli => "settings.ai_backend_agy",
        AiBackendKind::ClaudeCli => "settings.ai_backend_claude",
        AiBackendKind::GeminiCli => "settings.ai_backend_gemini",
        AiBackendKind::CustomCli => "settings.ai_backend_custom_cli",
        AiBackendKind::OllamaHttp => "settings.ai_backend_ollama",
        AiBackendKind::OpenAiHttp => "settings.ai_backend_openai",
    }
}

#[component]
pub(super) fn AiSettingsSection(locale: Locale, book_service: Arc<BookService>) -> Element {
    let initial_cfg = {
        let bs = book_service.clone();
        use_hook(move || bs.settings().load_ai_config())
    };

    let mut backend = use_signal(|| initial_cfg.backend);
    let mut cli_binary = use_signal(|| initial_cfg.cli_binary.clone());
    let mut custom_cli_args = use_signal(|| initial_cfg.custom_cli_args.clone());
    let mut custom_cli_use_stdin = use_signal(|| initial_cfg.custom_cli_use_stdin);
    let mut model = use_signal(|| initial_cfg.model.clone());
    let mut http_base_url = use_signal(|| initial_cfg.http_base_url.clone());
    let mut api_key = use_signal(|| initial_cfg.api_key.clone().unwrap_or_default());
    let mut auto_series_import = use_signal(|| initial_cfg.auto_suggest_series_on_import);
    let mut auto_bracket_title = use_signal(|| initial_cfg.auto_format_bracket_title);

    let mut is_testing = use_signal(|| false);
    let mut status_feedback = use_signal(|| None::<(bool, String)>);
    let mut available_models = use_signal(Vec::<(String, String)>::new);
    let models_loading = use_signal(|| false);

    let build_draft_config = move || -> AiAssistantConfig {
        let key_trimmed = api_key.read().trim().to_string();
        AiAssistantConfig {
            backend: *backend.read(),
            cli_binary: cli_binary.read().trim().to_string(),
            custom_cli_args: custom_cli_args.read().trim().to_string(),
            custom_cli_use_stdin: *custom_cli_use_stdin.read(),
            model: model.read().trim().to_string(),
            http_base_url: http_base_url.read().trim().to_string(),
            api_key: if key_trimmed.is_empty() {
                None
            } else {
                Some(key_trimmed)
            },
            auto_suggest_series_on_import: *auto_series_import.read(),
            auto_format_bracket_title: *auto_bracket_title.read(),
        }
    };

    let fetch_models = move || {
        let cfg = build_draft_config();
        let mut loading = models_loading;
        let mut models = available_models;
        loading.set(true);
        spawn(async move {
            let res =
                tokio::task::spawn_blocking(move || SettingsService::list_ai_models(&cfg)).await;
            loading.set(false);
            match res {
                Ok(Ok(list)) => models.set(list),
                Ok(Err(_)) | Err(_) => models.set(Vec::new()),
            }
        });
    };

    use_hook(move || {
        let fm = fetch_models;
        fm();
    });

    let draft = build_draft_config();
    let is_cli = draft.backend.is_cli();
    let detected_cli_path = SettingsService::resolve_ai_cli_path(&draft);
    let is_ready = SettingsService::is_ai_backend_ready(&draft);

    let (badge_text, badge_class) = if is_ready {
        (
            translate(locale, "settings.ai_status_ready"),
            "bg-success-20 text-success-fg border-c-success-40",
        )
    } else {
        (
            translate(locale, "settings.ai_status_missing"),
            "bg-warning-20 text-warning-fg border-c-warning-40",
        )
    };

    rsx! {
        div { class: "stack gap-12 bg-info-4 border-info-20 rounded-xl p-16",
            div { class: "row justify-between",
                div { class: "row gap-8",
                    span { class: "fs-lg", "🤖" }
                    span { class: "font-bold fs-base text-info-fg-soft",
                        {translate(locale, "settings.ai_title")}
                    }
                }
                span { class: "format-pill {badge_class}", "{badge_text}" }
            }

            p { class: "fs-sm text-secondary leading-1-5 m-0",
                {translate(locale, "settings.ai_desc")}
            }

            // Sélecteur de moteur IA
            div { class: "stack gap-6",
                label { class: "fs-sm font-semibold text-secondary",
                    {translate(locale, "settings.ai_backend_label")}
                }
                select {
                    class: "input fs-sm",
                    value: "{backend.read().as_code()}",
                    onchange: move |e| {
                        let next = AiBackendKind::from_code_or_label(&e.value());
                        backend.set(next);
                        status_feedback.set(None);
                        if !next.is_cli() && http_base_url.read().trim().is_empty() {
                            http_base_url.set(next.default_http_url().to_string());
                        }
                        if next == AiBackendKind::OpenAiHttp
                            && http_base_url.read().contains("11434")
                        {
                            http_base_url.set("https://api.openai.com/v1".to_string());
                        } else if next == AiBackendKind::OllamaHttp
                            && http_base_url.read().contains("api.openai.com")
                        {
                            http_base_url.set("http://localhost:11434/v1".to_string());
                        }
                        available_models.set(Vec::new());
                        let fm = fetch_models;
                        fm();
                    },
                    for kind in AiBackendKind::all().iter().copied() {
                        option {
                            value: "{kind.as_code()}",
                            "{translate(locale, backend_label_key(kind))}"
                        }
                    }
                }
            }

            if is_cli {
                // Configuration d'un moteur CLI (agy, claude, gemini, custom)
                div { class: "stack gap-6",
                    label { class: "fs-sm font-semibold text-secondary",
                        {translate(locale, "settings.ai_cli_binary_label")}
                    }
                    input {
                        class: "input fs-sm font-mono",
                        r#type: "text",
                        placeholder: translate(locale, "settings.ai_cli_binary_ph"),
                        value: "{cli_binary}",
                        oninput: move |e| {
                            cli_binary.set(e.value());
                            status_feedback.set(None);
                        },
                    }
                    if let Some(ref p) = detected_cli_path {
                        span { class: "fs-xs text-success-fg font-mono",
                            {translate_fmt(
                                locale,
                                "settings.ai_cli_detected",
                                &[("path", &p.display().to_string())],
                            )}
                        }
                    } else {
                        span { class: "fs-xs text-warning-fg",
                            {translate(locale, "settings.ai_cli_not_found")}
                        }
                    }
                }

                if *backend.read() == AiBackendKind::CustomCli {
                    div { class: "stack gap-6 bg-white-3 border-subtle rounded-lg p-12",
                        label { class: "fs-sm font-semibold text-secondary",
                            {translate(locale, "settings.ai_custom_args_label")}
                        }
                        input {
                            class: "input fs-sm font-mono",
                            r#type: "text",
                            placeholder: "-p {{prompt}}",
                            value: "{custom_cli_args}",
                            oninput: move |e| custom_cli_args.set(e.value()),
                        }
                        span { class: "fs-xs muted",
                            {translate(locale, "settings.ai_custom_args_hint")}
                        }
                        label { class: "row gap-8 pointer fs-sm mt-4",
                            input {
                                r#type: "checkbox",
                                checked: *custom_cli_use_stdin.read(),
                                onchange: move |e| custom_cli_use_stdin.set(e.checked()),
                            }
                            span { {translate(locale, "settings.ai_custom_stdin")} }
                        }
                    }
                }
            } else {
                // Configuration d'un moteur HTTP (Ollama / OpenAI-compatible)
                div { class: "stack gap-6",
                    label { class: "fs-sm font-semibold text-secondary",
                        {translate(locale, "settings.ai_http_url_label")}
                    }
                    input {
                        class: "input fs-sm font-mono",
                        r#type: "text",
                        placeholder: "http://localhost:11434/v1",
                        value: "{http_base_url}",
                        oninput: move |e| http_base_url.set(e.value()),
                    }
                }

                div { class: "stack gap-6",
                    label { class: "fs-sm font-semibold text-secondary",
                        {translate(locale, "settings.ai_api_key_label")}
                    }
                    input {
                        class: "input fs-sm font-mono",
                        r#type: "password",
                        placeholder: "sk-...",
                        value: "{api_key}",
                        oninput: move |e| api_key.set(e.value()),
                    }
                }
            }

            // Modèle optionnel (liste détectée + saisie manuelle libre)
            div { class: "stack gap-6",
                div { class: "row justify-between items-center",
                    label { class: "fs-sm font-semibold text-secondary",
                        {translate(locale, "settings.ai_model_label")}
                    }
                    button {
                        class: "btn btn-secondary fs-xs py-2 px-8",
                        disabled: *models_loading.read(),
                        onclick: move |_| {
                            let fm = fetch_models;
                            fm();
                        },
                        if *models_loading.read() {
                            "{translate(locale, \"settings.ai_model_loading\")}"
                        } else {
                            "🔄 {translate(locale, \"settings.ai_model_refresh_btn\")}"
                        }
                    }
                }
                if !available_models.read().is_empty() {
                    select {
                        class: "input fs-sm",
                        value: "{model}",
                        onchange: move |e| model.set(e.value()),
                        option { value: "", "{translate(locale, \"settings.ai_model_default_option\")}" }
                        for (id, label) in available_models.read().iter() {
                            option {
                                key: "{id}",
                                value: "{id}",
                                "{label} ({id})"
                            }
                        }
                    }
                    span { class: "fs-xs muted",
                        {translate(locale, "settings.ai_model_custom_hint")}
                    }
                }
                input {
                    class: "input fs-sm font-mono",
                    r#type: "text",
                    placeholder: if is_cli {
                        translate(locale, "settings.ai_model_ph_cli")
                    } else {
                        translate(locale, "settings.ai_model_ph_http")
                    },
                    value: "{model}",
                    oninput: move |e| model.set(e.value()),
                }
            }

            // Options d'automatisation à l'import
            div { class: "stack gap-8 bg-white-3 border-subtle rounded-lg p-12",
                label { class: "row gap-10 pointer fs-sm",
                    input {
                        r#type: "checkbox",
                        checked: *auto_series_import.read(),
                        onchange: move |e| auto_series_import.set(e.checked()),
                    }
                    span { class: "font-medium",
                        {translate(locale, "settings.ai_auto_series_import")}
                    }
                }
                label { class: "row gap-10 pointer fs-sm",
                    input {
                        r#type: "checkbox",
                        checked: *auto_bracket_title.read(),
                        onchange: move |e| auto_bracket_title.set(e.checked()),
                    }
                    span { class: "font-medium",
                        {translate(locale, "settings.ai_auto_bracket_rename")}
                    }
                }
            }

            if let Some((ok, ref msg)) = *status_feedback.read() {
                div {
                    class: if ok {
                        "rounded-lg bg-success-20 border-c-success-40 text-success-fg fs-xs py-8 px-12 font-mono"
                    } else {
                        "rounded-lg bg-danger-20 border-c-danger-30 text-danger-fg fs-xs py-8 px-12"
                    },
                    "{msg}"
                }
            }

            div { class: "row justify-end gap-10 mt-2",
                button {
                    class: "btn btn-secondary fs-sm",
                    disabled: *is_testing.read(),
                    onclick: move |_| {
                        let cfg = build_draft_config();
                        is_testing.set(true);
                        status_feedback.set(None);
                        spawn(async move {
                            let res = tokio::task::spawn_blocking(move || {
                                SettingsService::test_ai_config(&cfg)
                            })
                            .await;
                            is_testing.set(false);
                            match res {
                                Ok(Ok(reply)) => status_feedback.set(Some((true, reply))),
                                Ok(Err(e)) => status_feedback.set(Some((false, e))),
                                Err(e) => status_feedback.set(Some((false, e.to_string()))),
                            }
                        });
                    },
                    if *is_testing.read() {
                        "{translate(locale, \"settings.ai_testing\")}"
                    } else {
                        "{translate(locale, \"settings.ai_test_btn\")}"
                    }
                }
                button {
                    class: "btn btn-primary fs-sm",
                    onclick: {
                        let bs = book_service.clone();
                        move |_| {
                            let cfg = build_draft_config();
                            match bs.settings().save_ai_config(&cfg) {
                                Ok(()) => {
                                    status_feedback.set(Some((
                                        true,
                                        translate(locale, "settings.ai_saved_ok").to_string(),
                                    )));
                                }
                                Err(e) => {
                                    status_feedback.set(Some((false, e.to_string())));
                                }
                            }
                        }
                    },
                    "{translate(locale, \"settings.ai_save_btn\")}"
                }
            }
        }
    }
}
