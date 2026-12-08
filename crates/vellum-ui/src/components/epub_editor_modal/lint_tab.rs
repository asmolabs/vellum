//! Onglet de diagnostic et réparation automatique EPUB.

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::{EpubDiagnostics, EpubIssueSeverity};

#[component]
pub(super) fn EpubLintTab(
    locale: Locale,
    diagnostics: Signal<Option<EpubDiagnostics>>,
    is_operating: Signal<bool>,
    on_repair: EventHandler<()>,
) -> Element {
    rsx! {
        if let Some(diag) = diagnostics.read().as_ref() {
            // 1. Metric Cards
            div { class: "grid cols-fit-130 gap-10",
                div { class: "info-card",
                    div { class: "fs-xs text-secondary", {translate(locale, "epub.compliance")} }
                    div { class: "fs-base font-bold mt-4",
                        if diag.is_valid {
                            span { class: "text-success-fg", {translate(locale, "epub.valid")} }
                        } else {
                            span { class: "text-danger-fg", {translate(locale, "epub.invalid")} }
                        }
                    }
                }

                div { class: "info-card",
                    div { class: "fs-xs text-secondary", {translate(locale, "epub.standard")} }
                    div { class: "fs-base font-bold text-primary mt-4",
                        "EPUB {diag.epub_version}"
                    }
                }

                div { class: "info-card",
                    div { class: "fs-xs text-secondary", {translate(locale, "epub.spine")} }
                    div { class: "fs-base font-bold text-primary mt-4",
                        "{diag.spine_count}"
                    }
                }

                div { class: "info-card",
                    div { class: "fs-xs text-secondary", {translate(locale, "epub.toc_entries")} }
                    div { class: "fs-base font-bold text-primary mt-4",
                        "{diag.toc_entries_count}"
                    }
                }

                div { class: "info-card",
                    div { class: "fs-xs text-secondary", {translate(locale, "epub.cover")} }
                    div { class: "fs-base font-bold mt-4",
                        if diag.has_cover {
                            span { class: "text-success-fg", {translate(locale, "epub.cover_ok")} }
                        } else {
                            span { class: "text-warning-fg", {translate(locale, "epub.cover_missing")} }
                        }
                    }
                }

                div { class: "info-card",
                    div { class: "fs-xs text-secondary", {translate(locale, "epub.size")} }
                    div { class: "fs-base font-bold text-primary mt-4",
                        "{format_bytes(locale, diag.total_size_bytes)}"
                    }
                }
            }

            // 2. Action to Clean and Repair
            div { class: "row justify-between bg-info-8 border-info-25 rounded-lg py-12 px-14",
                div {
                    div { class: "fs-md font-semibold text-info-fg", {translate(locale, "epub.repair_title")} }
                    div { class: "fs-sm text-secondary mt-2",
                        {translate(locale, "epub.repair_desc")}
                    }
                }
                button {
                    class: "btn btn-primary fs-md nowrap py-7 px-16",
                    disabled: *is_operating.read(),
                    onclick: move |_| on_repair.call(()),
                    {if *is_operating.read() { translate(locale, "epub.repairing") } else { translate(locale, "epub.repair_btn") }}
                }
            }

            // 3. Issues List
            div { class: "stack gap-8 mt-4",
                h4 { class: "fs-md font-semibold text-secondary m-0",
                    {
                        let iss_n = diag.issues.len().to_string();
                        translate_fmt(locale, "epub.issues_heading", &[("count", &iss_n)])
                    }
                }

                if diag.issues.is_empty() {
                    div { class: "text-center text-success-fg bg-success-8 rounded-lg fs-md p-16",
                        {translate(locale, "epub.no_issues")}
                    }
                } else {
                    for issue in &diag.issues {
                        {
                            let (badge_tone, badge_text) = match issue.severity {
                                EpubIssueSeverity::Error => ("tone-danger", translate(locale, "epub.sev_error")),
                                EpubIssueSeverity::Warning => ("tone-warning", translate(locale, "epub.sev_warn")),
                                EpubIssueSeverity::Info => ("tone-info", translate(locale, "epub.sev_info")),
                            };
                            let file_desc = issue.file.as_deref().unwrap_or("");
                            rsx! {
                                div { class: "flex gap-10 items-start bg-card border-line rounded-md py-10 px-12",
                                    span {
                                        class: "fs-2xs font-bold rounded-sm py-3 px-6 {badge_tone} bg-tone-15 text-tone",
                                        "{badge_text}"
                                    }
                                    div { class: "flex-1",
                                        div { class: "fs-md text-primary font-medium",
                                            "{issue.message}"
                                        }
                                        if !file_desc.is_empty() {
                                            div { class: "fs-xs font-mono text-secondary mt-2",
                                                {translate_fmt(locale, "epub.file_prefix", &[("file", file_desc)])}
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
    }
}

fn format_bytes(locale: Locale, bytes: u64) -> String {
    if bytes < 1024 {
        translate_fmt(locale, "common.size_bytes", &[("size", &bytes.to_string())])
    } else if bytes < 1024 * 1024 {
        let size = format!("{:.1}", bytes as f64 / 1024.0);
        translate_fmt(locale, "common.size_kb", &[("size", &size)])
    } else {
        let size = format!("{:.1}", bytes as f64 / (1024.0 * 1024.0));
        translate_fmt(locale, "common.size_mb", &[("size", &size)])
    }
}
