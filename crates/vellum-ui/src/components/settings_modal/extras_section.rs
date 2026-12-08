//! Sections complémentaires des paramètres : Watch Folder, colonnes personnalisées et export catalogue.

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, CatalogFormat, Locale};
use vellum_domain::{CustomColumnDefinition, CustomColumnType};

#[component]
pub(super) fn LibraryToolsSection(
    locale: Locale,
    custom_columns: Vec<CustomColumnDefinition>,
    on_create_custom_column: EventHandler<(String, String, CustomColumnType)>,
    on_delete_custom_column: EventHandler<String>,
    watch_folder_path: String,
    on_scan_watch_folder: EventHandler<String>,
    on_export_catalog: EventHandler<CatalogFormat>,
) -> Element {
    let mut new_col_key = use_signal(String::new);
    let mut new_col_label = use_signal(String::new);
    let mut new_col_type = use_signal(|| CustomColumnType::Text);
    let mut watch_dir_input = use_signal(|| watch_folder_path.clone());

    rsx! {
        // Watch Folder (Auto-Add)
        div { class: "stack gap-8 bg-white-3 border-subtle rounded-card p-14",
            div { class: "font-semibold fs-md", {translate(locale, "settings.watch_title")} }
            p { class: "fs-sm text-secondary",
                {translate(locale, "settings.watch_desc")}
            }
            div { class: "flex gap-8",
                input {
                    class: "search-input flex-1 fs-sm",
                    r#type: "text",
                    placeholder: translate(locale, "settings.watch_placeholder"),
                    value: "{watch_dir_input}",
                    oninput: move |e| watch_dir_input.set(e.value()),
                }
                button {
                    class: "btn btn-primary fs-sm",
                    onclick: move |_| {
                        let dir = watch_dir_input.read().trim().to_string();
                        if !dir.is_empty() {
                            on_scan_watch_folder.call(dir);
                        }
                    },
                    {translate(locale, "settings.watch_scan")}
                }
            }
        }

        // Colonnes personnalisées
        div { class: "stack gap-8 bg-white-3 border-subtle rounded-card p-14",
            div {
                class: "font-semibold fs-md",
                {
                    let count_str = custom_columns.len().to_string();
                    translate_fmt(locale, "settings.custom_cols_title", &[("count", &count_str)])
                }
            }
            if !custom_columns.is_empty() {
                div { class: "stack gap-4",
                    for col in custom_columns.iter() {
                        {
                            let col_id = col.id.clone();
                            rsx! {
                                div {
                                    class: "row justify-between bg-black-20 rounded-md fs-sm py-6 px-10",
                                    span { "{col.label} ({col.key}) • {col.column_type.as_str()}" }
                                    button {
                                        class: "bg-none border-0 text-danger-fg pointer font-bold",
                                        onclick: move |_| on_delete_custom_column.call(col_id.clone()),
                                        "×"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "flex gap-6 flex-wrap",
                input {
                    class: "search-input flex-1 min-w-110 fs-sm",
                    r#type: "text",
                    placeholder: translate(locale, "settings.custom_col_key_ph"),
                    value: "{new_col_key}",
                    oninput: move |e| new_col_key.set(e.value()),
                }
                input {
                    class: "search-input flex-1 min-w-130 fs-sm",
                    r#type: "text",
                    placeholder: translate(locale, "settings.custom_col_label_ph"),
                    value: "{new_col_label}",
                    oninput: move |e| new_col_label.set(e.value()),
                }
                select {
                    class: "sort-select fs-sm",
                    onchange: move |e| {
                        if let Some(t) = CustomColumnType::parse(&e.value()) {
                            new_col_type.set(t);
                        }
                    },
                    option { value: "text", {translate(locale, "settings.type_text")} }
                    option { value: "number", {translate(locale, "settings.type_number")} }
                    option { value: "boolean", {translate(locale, "settings.type_boolean")} }
                    option { value: "date", {translate(locale, "settings.type_date")} }
                    option { value: "rating", {translate(locale, "settings.type_rating")} }
                }
                button {
                    class: "btn btn-primary fs-sm",
                    onclick: move |_| {
                        let k = new_col_key.read().trim().to_string();
                        let l = new_col_label.read().trim().to_string();
                        let t = *new_col_type.read();
                        if !k.is_empty() && !l.is_empty() {
                            on_create_custom_column.call((k, l, t));
                            new_col_key.set(String::new());
                            new_col_label.set(String::new());
                        }
                    },
                    {translate(locale, "settings.add_btn")}
                }
            }
        }

        // Export du catalogue
        div { class: "stack gap-8 bg-white-3 border-subtle rounded-card p-14",
            div { class: "font-semibold fs-md", {translate(locale, "settings.export_title")} }
            p { class: "fs-sm text-secondary",
                {translate(locale, "settings.export_desc")}
            }
            div { class: "flex gap-8 flex-wrap",
                button {
                    class: "btn btn-secondary fs-sm",
                    onclick: move |_| on_export_catalog.call(CatalogFormat::Csv),
                    {translate(locale, "settings.export_csv")}
                }
                button {
                    class: "btn btn-secondary fs-sm",
                    onclick: move |_| on_export_catalog.call(CatalogFormat::Json),
                    {translate(locale, "settings.export_json")}
                }
                button {
                    class: "btn btn-secondary fs-sm",
                    onclick: move |_| on_export_catalog.call(CatalogFormat::Bibtex),
                    {translate(locale, "settings.export_bibtex")}
                }
            }
        }
    }
}
