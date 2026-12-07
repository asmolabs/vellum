//! Section des paramètres d'envoi sans-fil Kindle via SMTP.

use dioxus::prelude::*;
use vellum_core::{translate, Locale};
use vellum_domain::SmtpConfig;

#[component]
pub(super) fn SmtpSettingsSection(
    locale: Locale,
    smtp_config: SmtpConfig,
    is_testing_smtp: bool,
    smtp_test_message: Option<(bool, String)>,
    on_save_smtp: EventHandler<SmtpConfig>,
    on_test_smtp: EventHandler<SmtpConfig>,
) -> Element {
    let mut smtp_enabled = use_signal(|| smtp_config.enabled);
    let mut smtp_host = use_signal(|| smtp_config.host.clone());
    let mut smtp_port = use_signal(|| smtp_config.port.to_string());
    let mut smtp_user = use_signal(|| smtp_config.username.clone());
    let mut smtp_pass = use_signal(|| smtp_config.password.clone());
    let mut smtp_from = use_signal(|| smtp_config.from_address.clone());
    let mut smtp_kindle = use_signal(|| smtp_config.kindle_email.clone());

    let (smtp_badge_text, smtp_badge_class) =
        if *smtp_enabled.read() && !smtp_kindle.read().is_empty() {
            (
                translate(locale, "settings.status_configured"),
                "bg-success-20 text-success-fg border-c-success-40",
            )
        } else if *smtp_enabled.read() {
            (
                translate(locale, "settings.status_incomplete"),
                "bg-warning-20 text-warning-fg border-c-warning-40",
            )
        } else {
            (
                translate(locale, "settings.status_disabled"),
                "bg-slate-20 text-slate-fg border-c-slate-30",
            )
        };

    let build_current_smtp = move || {
        let p: u16 = smtp_port.read().trim().parse().unwrap_or(587);
        SmtpConfig {
            enabled: *smtp_enabled.read(),
            host: smtp_host.read().trim().to_string(),
            port: p,
            username: smtp_user.read().trim().to_string(),
            password: smtp_pass.read().clone(),
            from_address: smtp_from.read().trim().to_string(),
            kindle_email: smtp_kindle.read().trim().to_string(),
        }
    };

    rsx! {
        div { class: "stack gap-12 bg-warning-4 border-warning-20 rounded-xl p-16",
            div { class: "row justify-between",
                div { class: "row gap-8",
                    span { class: "fs-lg", "✉️" }
                    span { class: "font-bold fs-base text-warning-fg-soft", {translate(locale, "settings.smtp_title")} }
                }
                span {
                    class: "format-pill {smtp_badge_class}",
                    "{smtp_badge_text}"
                }
            }

            p { class: "fs-sm text-secondary leading-1-5",
                {translate(locale, "settings.smtp_desc")}
            }

            label { class: "row gap-10 pointer fs-sm",
                input {
                    r#type: "checkbox",
                    checked: *smtp_enabled.read(),
                    onchange: move |e| smtp_enabled.set(e.value() == "true"),
                }
                span { class: "font-semibold", {translate(locale, "settings.smtp_enable")} }
            }

            if *smtp_enabled.read() {
                div { class: "stack gap-10 mt-4",
                    div { class: "grid cols-2-1 gap-10",
                        div { class: "drawer-form-group",
                            label { class: "drawer-form-label", {translate(locale, "settings.smtp_host")} }
                            input {
                                class: "drawer-input",
                                placeholder: "smtp.gmail.com",
                                value: "{smtp_host}",
                                oninput: move |e| smtp_host.set(e.value()),
                            }
                        }
                        div { class: "drawer-form-group",
                            label { class: "drawer-form-label", {translate(locale, "settings.smtp_port")} }
                            input {
                                class: "drawer-input",
                                placeholder: "587",
                                value: "{smtp_port}",
                                oninput: move |e| smtp_port.set(e.value()),
                            }
                        }
                    }

                    div { class: "grid cols-2 gap-10",
                        div { class: "drawer-form-group",
                            label { class: "drawer-form-label", {translate(locale, "settings.smtp_user")} }
                            input {
                                class: "drawer-input",
                                placeholder: translate(locale, "settings.smtp_email_placeholder"),
                                value: "{smtp_user}",
                                oninput: move |e| smtp_user.set(e.value()),
                            }
                        }
                        div { class: "drawer-form-group",
                            label { class: "drawer-form-label", {translate(locale, "settings.smtp_pass")} }
                            input {
                                class: "drawer-input",
                                r#type: "password",
                                placeholder: translate(locale, "settings.smtp_pass_placeholder"),
                                value: "{smtp_pass}",
                                oninput: move |e| smtp_pass.set(e.value()),
                            }
                        }
                    }

                    div { class: "grid cols-2 gap-10",
                        div { class: "drawer-form-group",
                            label { class: "drawer-form-label", {translate(locale, "settings.smtp_from")} }
                            input {
                                class: "drawer-input",
                                placeholder: translate(locale, "settings.smtp_email_placeholder"),
                                value: "{smtp_from}",
                                oninput: move |e| smtp_from.set(e.value()),
                            }
                        }
                        div { class: "drawer-form-group",
                            label { class: "drawer-form-label", {translate(locale, "settings.smtp_kindle")} }
                            input {
                                class: "drawer-input",
                                placeholder: translate(locale, "settings.smtp_kindle_placeholder"),
                                value: "{smtp_kindle}",
                                oninput: move |e| smtp_kindle.set(e.value()),
                            }
                        }
                    }

                    if let Some((ok, msg)) = smtp_test_message.as_ref() {
                        div {
                            class: if *ok {
                                "fs-sm rounded-md bg-success-15 border-success-30 text-success-fg-soft py-8 px-12"
                            } else {
                                "fs-sm rounded-md bg-danger-15 border-danger-30 text-danger-fg-soft py-8 px-12"
                            },
                            "{msg}"
                        }
                    }

                    div { class: "flex justify-end gap-8 mt-6",
                        button {
                            class: "btn btn-secondary fs-sm py-6 px-12",
                            disabled: is_testing_smtp,
                            onclick: {
                                let build = build_current_smtp;
                                move |_| on_test_smtp.call(build())
                            },
                            {if is_testing_smtp { translate(locale, "settings.smtp_testing") } else { translate(locale, "settings.smtp_test_btn") }}
                        }
                        button {
                            class: "btn btn-primary fs-sm py-6 px-14",
                            onclick: {
                                let build = build_current_smtp;
                                move |_| on_save_smtp.call(build())
                            },
                            {translate(locale, "settings.smtp_save_btn")}
                        }
                    }
                }
            }
        }
    }
}
