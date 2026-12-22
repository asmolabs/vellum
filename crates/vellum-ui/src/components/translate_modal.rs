use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::{translate, BookService, Locale};
use vellum_domain::{AiBackendKind, Book};

#[derive(Clone, Debug)]
pub struct TranslationRequest {
    pub book_id: String,
    pub target_lang: String,
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub bilingual_mode: bool,
}

#[component]
pub fn TranslateModal(
    locale: Locale,
    book: Book,
    #[props(default)] book_service: Option<Arc<BookService>>,
    on_close: EventHandler<()>,
    on_start_translate: EventHandler<TranslationRequest>,
    is_translating: bool,
) -> Element {
    let book_title = book.title.clone();
    let initial_ai = {
        let bs_opt = book_service;
        use_hook(move || {
            bs_opt.as_ref().map_or_else(
                vellum_core::SettingsService::detect_default_ai_config,
                |bs| bs.settings().load_ai_config(),
            )
        })
    };
    let mut target_lang = use_signal(|| "Français".to_string());
    let mut provider = use_signal(|| initial_ai.backend.as_code().to_string());
    let mut model = use_signal(|| initial_ai.model.clone());
    let mut custom_url = use_signal(|| initial_ai.http_base_url.clone());
    let mut api_key = use_signal(|| initial_ai.api_key.clone().unwrap_or_default());
    let mut bilingual_mode = use_signal(|| false);

    let active_backend = AiBackendKind::from_code_or_label(&provider.read());
    let is_cli = active_backend.is_cli();
    let needs_api_key = active_backend == AiBackendKind::OpenAiHttp;

    rsx! {
        div {
            class: "drawer-backdrop",
            onclick: move |_| {
                if !is_translating {
                    on_close.call(());
                }
            },

            div {
                class: "drawer-panel w-580 max-h-90vh overflow-y-auto",
                onclick: move |e| e.stop_propagation(),

                div { class: "drawer-header",
                    div { class: "stack",
                        span { class: "font-bold fs-lg", {translate(locale, "translate.title")} }
                        span { class: "fs-xs muted", "{book_title}" }
                    }
                    if !is_translating {
                        button {
                            class: "btn btn-icon",
                            onclick: move |_| on_close.call(()),
                            "✕"
                        }
                    }
                }

                div { class: "stack gap-16 py-4 px-0",
                    // Info Banner
                    div { class: "bg-indigo-8 border-indigo-25 rounded-lg fs-sm leading-1-5 text-secondary py-12 px-14",
                        {translate(locale, "translate.banner")}
                    }

                    // 1. Langue cible
                    div { class: "stack gap-6",
                        label { class: "fs-sm font-semibold muted", {translate(locale, "translate.target_lang")} }
                        select {
                            class: "bg-white-5 border-subtle rounded-md text-primary fs-md outline-none py-8 px-12",
                            value: "{target_lang}",
                            disabled: is_translating,
                            onchange: move |e| target_lang.set(e.value()),
                            option { value: "Français", "🇫🇷 Français" }
                            option { value: "Anglais", "🇬🇧 English" }
                            option { value: "Espagnol", "🇪🇸 Español" }
                            option { value: "Allemand", "🇩🇪 Deutsch" }
                            option { value: "Italien", "🇮🇹 Italiano" }
                            option { value: "Japonais", "🇯🇵 日本語" }
                            option { value: "Portugais", "🇵🇹 Português" }
                        }
                    }

                    // 2. Fournisseur d'IA
                    div { class: "stack gap-6",
                        label { class: "fs-sm font-semibold muted", {translate(locale, "translate.provider")} }
                        select {
                            class: "bg-white-5 border-subtle rounded-md text-primary fs-md outline-none py-8 px-12",
                            value: "{provider}",
                            disabled: is_translating,
                            onchange: move |e| {
                                let val = e.value();
                                let kind = AiBackendKind::from_code_or_label(&val);
                                provider.set(val);
                                if kind == AiBackendKind::OllamaHttp {
                                    custom_url.set("http://localhost:11434/v1".to_string());
                                    if model.read().trim().is_empty() {
                                        model.set("qwen2.5:14b".to_string());
                                    }
                                } else if kind == AiBackendKind::OpenAiHttp {
                                    custom_url.set("https://api.openai.com/v1".to_string());
                                    if model.read().trim().is_empty() {
                                        model.set("gpt-4o-mini".to_string());
                                    }
                                } else if kind.is_cli() {
                                    model.set(String::new());
                                }
                            },
                            option { value: "agy_cli", {translate(locale, "translate.provider_agy")} }
                            option { value: "claude_cli", {translate(locale, "translate.provider_claude")} }
                            option { value: "gemini_cli", {translate(locale, "translate.provider_gemini")} }
                            option { value: "custom_cli", {translate(locale, "translate.provider_custom_cli")} }
                            option { value: "ollama_http", {translate(locale, "translate.provider_ollama")} }
                            option { value: "openai_http", {translate(locale, "translate.provider_openai")} }
                        }
                    }

                    // 3. Modèle et Endpoint
                    div { class: if is_cli { "stack gap-6" } else { "grid cols-2 gap-12" },
                        div { class: "stack gap-6",
                            label { class: "fs-sm font-semibold muted", {translate(locale, "translate.model")} }
                            input {
                                class: "bg-white-5 border-subtle rounded-md text-primary fs-md outline-none py-8 px-12",
                                placeholder: if is_cli {
                                    translate(locale, "settings.ai_model_ph_cli")
                                } else {
                                    translate(locale, "settings.ai_model_ph_http")
                                },
                                value: "{model}",
                                disabled: is_translating,
                                oninput: move |e| model.set(e.value()),
                            }
                        }
                        if !is_cli {
                            div { class: "stack gap-6",
                                label { class: "fs-sm font-semibold muted", {translate(locale, "translate.api_url")} }
                                input {
                                    class: "bg-white-5 border-subtle rounded-md text-primary fs-md outline-none py-8 px-12",
                                    value: "{custom_url}",
                                    disabled: is_translating,
                                    oninput: move |e| custom_url.set(e.value()),
                                }
                            }
                        }
                    }

                    // Clé API si OpenAI / serveur HTTP distant
                    if needs_api_key {
                        div { class: "stack gap-6",
                            label { class: "fs-sm font-semibold muted", {translate(locale, "translate.api_key")} }
                            input {
                                class: "bg-white-5 border-subtle rounded-md text-primary fs-md outline-none py-8 px-12",
                                type: "password",
                                placeholder: "sk-...",
                                value: "{api_key}",
                                disabled: is_translating,
                                oninput: move |e| api_key.set(e.value()),
                            }
                        }
                    }

                    // 4. Mode bilingue
                    div { class: "row gap-10 bg-white-3 border-subtle rounded-lg pointer py-10 px-12",
                        onclick: move |_| {
                            if !is_translating {
                                let cur = *bilingual_mode.read();
                                bilingual_mode.set(!cur);
                            }
                        },
                        input {
                            type: "checkbox",
                            checked: *bilingual_mode.read(),
                            disabled: is_translating,
                            class: "pointer",
                        }
                        div { class: "stack",
                            span { class: "fs-md font-medium", {translate(locale, "translate.bilingual_title")} }
                            span { class: "fs-xs muted", {translate(locale, "translate.bilingual_desc")} }
                        }
                    }

                    // Statut de traduction
                    if is_translating {
                        div { class: "stack gap-8 bg-indigo-10 border-accent rounded-lg items-center p-14",
                            div { class: "fs-md font-semibold text-accent", {translate(locale, "translate.in_progress")} }
                            div { class: "fs-xs text-secondary text-center",
                                {translate(locale, "translate.in_progress_desc")}
                            }
                        }
                    }
                }

                // Actions Footer
                div { class: "border-t-subtle flex justify-end gap-10 pt-16 mt-24",
                    if !is_translating {
                        button {
                            class: "btn btn-secondary",
                            onclick: move |_| on_close.call(()),
                            {translate(locale, "action.cancel")}
                        }
                        button {
                            class: "btn btn-primary",
                            onclick: {
                                let b_id = book.id.clone();
                                move |_| {
                                    let req = TranslationRequest {
                                        book_id: b_id.clone(),
                                        target_lang: target_lang.read().clone(),
                                        provider: provider.read().clone(),
                                        model: model.read().clone(),
                                        base_url: Some(custom_url.read().clone()),
                                        api_key: if api_key.read().trim().is_empty() { None } else { Some(api_key.read().trim().to_string()) },
                                        bilingual_mode: *bilingual_mode.read(),
                                    };
                                    on_start_translate.call(req);
                                }
                            },
                            {translate(locale, "translate.start")}
                        }
                    } else {
                        span { class: "fs-sm muted self-center", {translate(locale, "translate.bg_running")} }
                    }
                }
            }
        }
    }
}
