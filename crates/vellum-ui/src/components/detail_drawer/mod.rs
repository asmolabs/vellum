mod edit_form;

use dioxus::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use vellum_core::{translate, translate_fmt, BookService, Locale};
use vellum_domain::{Book, CustomColumnDefinition};

use self::edit_form::MetadataEditForm;

/// Données soumises lors de l'enregistrement des métadonnées d'un livre.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveMetadataRequest {
    pub book_id: String,
    pub title: String,
    pub author: String,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub isbn: Option<String>,
    pub publish_date: Option<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub tags: Vec<String>,
}

#[component]
pub fn DetailDrawer(
    locale: Locale,
    book: Book,
    convertible_formats: Vec<String>,
    connected_devices: Vec<vellum_core::ConnectedDevice>,
    on_close: EventHandler<()>,
    on_read: EventHandler<Book>,
    on_delete: EventHandler<String>,
    on_convert: EventHandler<(String, String)>,
    on_change_cover: EventHandler<(String, PathBuf)>,
    on_save_metadata: EventHandler<SaveMetadataRequest>,
    on_enrich_metadata: EventHandler<String>,
    on_open_translate: EventHandler<Book>,
    on_export_to_device: EventHandler<(String, vellum_domain::DeviceKind)>,
    can_send_kindle: bool,
    is_sending_kindle: bool,
    on_send_to_kindle: EventHandler<Book>,
    on_export_file: EventHandler<(String, Option<String>)>,
    on_export_notes_md: EventHandler<String>,
    on_open_epub_editor: EventHandler<Book>,
    on_polish_epub: EventHandler<String>,
    custom_columns: Vec<CustomColumnDefinition>,
    custom_values: BTreeMap<String, String>,
    on_save_custom_value: EventHandler<(String, String, String)>,
    #[props(default)] on_change_status: Option<
        EventHandler<(String, crate::components::KanbanTargetStatus)>,
    >,
    #[props(default)] on_attach_format: Option<EventHandler<String>>,
    #[props(default)] on_rate_book: Option<EventHandler<(String, Option<i32>)>>,
    #[props(default)] on_go_to_series: Option<EventHandler<String>>,
    #[props(default)] book_service: Option<Arc<BookService>>,
) -> Element {
    let mut is_editing = use_signal(|| false);
    let mut show_more_actions = use_signal(|| false);
    let mut backdrop_press_started = use_signal(|| false);

    let mut edit_title = use_signal(|| book.title.clone());
    let mut edit_author = use_signal(|| book.author.clone());
    let edit_series = use_signal(|| book.series.clone().unwrap_or_default());
    let edit_series_index =
        use_signal(|| book.series_index.map(|i| i.to_string()).unwrap_or_default());
    let mut edit_publisher = use_signal(|| book.publisher.clone().unwrap_or_default());
    let edit_publish_date = use_signal(|| book.publish_date.clone().unwrap_or_default());
    let edit_isbn = use_signal(|| book.isbn.clone().unwrap_or_default());
    let mut edit_description = use_signal(|| book.description.clone().unwrap_or_default());
    let mut edit_tags = use_signal(|| {
        book.tags
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    });

    let title = book.title.clone();
    let author = book.author.clone();
    let publisher = book
        .publisher
        .clone()
        .unwrap_or_else(|| translate(locale, "drawer.unknown_publisher").to_string());
    let description = book
        .description
        .clone()
        .unwrap_or_else(|| translate(locale, "drawer.no_description").to_string());
    let formats = book.formats.clone();
    let tags = book.tags.clone();
    let book_id = book.id.clone();

    let cover_src =
        crate::cover_cache::resolve_cover_src(&book_id, book.cover_path.as_deref(), false);

    let init_t = title.clone();
    let init_a = author.clone();
    let init_p = book.publisher.clone().unwrap_or_default();
    let init_d = book.description.clone().unwrap_or_default();
    let init_tags = tags
        .iter()
        .map(|t| t.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    rsx! {
        div {
            class: "drawer-backdrop",
            onmousedown: move |_| backdrop_press_started.set(true),
            onclick: move |_| {
                if *backdrop_press_started.peek() {
                    backdrop_press_started.set(false);
                    on_close.call(());
                }
            },

            div {
                class: "drawer-panel",
                onmousedown: move |evt| {
                    evt.stop_propagation();
                    backdrop_press_started.set(false);
                },
                onmouseup: move |_| {
                    backdrop_press_started.set(false);
                },
                onclick: move |evt| evt.stop_propagation(),

                div { class: "drawer-header",
                    span { class: "font-semibold muted fs-md",
                        if *is_editing.read() {
                            {translate(locale, "drawer.editing_title")}
                        } else {
                            {translate(locale, "drawer.details_title")}
                        }
                    }
                    div { class: "row gap-8",
                        {
                            let (score, missing) = crate::library_logic::compute_metadata_score(&book);
                            let tone = if score >= 80 { "tone-success" } else if score >= 50 { "tone-warning" } else { "tone-danger" };
                            let tip = crate::library_logic::metadata_score_tooltip(locale, &missing);
                            rsx! {
                                span {
                                    title: "{tip}",
                                    class: "rounded-md bg-white-6 fs-xs font-bold py-3 px-8 text-tone {tone}",
                                    {translate_fmt(locale, "meta.score", &[("score", &score.to_string())])}
                                }
                            }
                        }
                        if !*is_editing.read() {
                            button {
                                class: "drawer-action-btn fs-xs py-4 px-10",
                                onclick: {
                                    let t = init_t.clone();
                                    let a = init_a.clone();
                                    let p = init_p.clone();
                                    let d = init_d.clone();
                                    let tg = init_tags.clone();
                                    move |_| {
                                        edit_title.set(t.clone());
                                        edit_author.set(a.clone());
                                        edit_publisher.set(p.clone());
                                        edit_description.set(d.clone());
                                        edit_tags.set(tg.clone());
                                        is_editing.set(true);
                                    }
                                },
                                {translate(locale, "drawer.edit_btn")}
                            }
                        }

                        button {
                            class: "btn btn-icon",
                            onclick: move |_| on_close.call(()),
                            "✕"
                        }
                    }
                }

                if *is_editing.read() {
                    MetadataEditForm {
                        locale: locale,
                        book_id: book_id.clone(),
                        book_service: book_service.clone(),
                        edit_title,
                        edit_author,
                        edit_series,
                        edit_series_index,
                        edit_publisher,
                        edit_isbn,
                        edit_publish_date,
                        edit_tags,
                        edit_description,
                        on_cancel: move |_| is_editing.set(false),
                        on_save: move |req| {
                            on_save_metadata.call(req);
                            is_editing.set(false);
                        },
                    }
                } else {
                    div { class: "drawer-cover-row",
                        div { class: "stack gap-8 items-center",
                            if let Some(src) = cover_src {
                                img { class: "drawer-cover", src: "{src}" }
                            } else {
                                div { class: "drawer-cover row bg-surface-muted justify-center",
                                    "📖"
                                }
                            }

                            button {
                                class: "drawer-action-btn fs-xs w-full py-4 px-8",
                                onclick: {
                                    let b_id = book_id.clone();
                                    let pick_title = translate(locale, "drawer.pick_cover_title").to_string();
                                    move |_| {
                                        let file = crate::platform::pick_file(
                                            &pick_title,
                                            &[(translate(locale, "drawer.cover_filter"), &["jpg", "jpeg", "png", "webp"])],
                                        );
                                        if let Some(path) = file {
                                            on_change_cover.call((b_id.clone(), path));
                                        }
                                    }
                                },
                                {translate(locale, "drawer.cover_btn")}
                            }
                        }

                        div { class: "drawer-meta-col",
                            h3 { class: "drawer-title", "{title}" }
                            if let Some(ref s) = book.series {
                                div {
                                    class: "row flex-wrap items-center gap-8 mt-4",
                                    span {
                                        class: "fs-md font-semibold text-violet-fg",
                                        if let Some(idx) = book.series_index {
                                            {translate_fmt(locale, "drawer.series_volume", &[("series", s), ("index", &idx.to_string())])}
                                        } else {
                                            "📚 {s}"
                                        }
                                    }
                                    if let Some(go_cb) = on_go_to_series {
                                        {
                                            let series_target = s.clone();
                                            rsx! {
                                                button {
                                                    class: "btn btn-secondary fs-xs py-2 px-8 border-c-violet-45 text-violet-fg-soft",
                                                    title: translate(locale, "drawer.go_to_series_tooltip"),
                                                    onclick: move |_| go_cb.call(series_target.clone()),
                                                    {translate(locale, "drawer.go_to_series")}
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "drawer-author", "{author}" }
                            div { class: "fs-sm muted mt-4", "{publisher}" }
                            if let Some(ref isbn_val) = book.isbn {
                                div { class: "fs-xs muted font-mono mt-3", "ISBN: {isbn_val}" }
                            }
                            if let Some(ref date_val) = book.publish_date {
                                div { class: "fs-xs muted mt-2", {translate_fmt(locale, "drawer.published", &[("date", date_val)])} }
                            }

                            // Quick Status & Rating pills (BookOrbit BookDetailView style)
                            if let Some(status_cb) = on_change_status {
                                div { class: "flex gap-5 flex-wrap mt-8",
                                    for (label, target, is_cur) in [
                                        (
                                            translate(locale, "nav.to_read"),
                                            crate::components::KanbanTargetStatus::ToRead,
                                            !book.is_finished && book.progress_percent == 0.0,
                                        ),
                                        (
                                            translate(locale, "nav.reading"),
                                            crate::components::KanbanTargetStatus::Reading,
                                            !book.is_finished && book.progress_percent > 0.0,
                                        ),
                                        (
                                            translate(locale, "nav.finished"),
                                            crate::components::KanbanTargetStatus::Finished,
                                            book.is_finished,
                                        ),
                                    ] {
                                        {
                                            let b_id = book_id.clone();
                                            rsx! {
                                                button {
                                                    class: if is_cur {
                                                        "fs-xs rounded-md bg-accent text-on-accent border-accent font-semibold pointer py-3 px-9"
                                                    } else {
                                                        "fs-xs rounded-md bg-base text-secondary border-subtle pointer py-3 px-9"
                                                    },
                                                    onclick: move |_| status_cb.call((b_id.clone(), target)),
                                                    "{label}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Quick Star Rating 1..5 (Calibre + BookOrbit style)
                            if let Some(rate_cb) = on_rate_book {
                                div { class: "row gap-3 mt-6",
                                    for star in 1_i32..=5 {
                                        {
                                            let b_id = book_id.clone();
                                            let cur_r = book.rating.unwrap_or(0);
                                            let filled = cur_r >= star;
                                            let next_val = if book.rating == Some(star) { None } else { Some(star) };
                                            rsx! {
                                                button {
                                                    title: "{star} ★",
                                                    class: if filled {
                                                        "bg-none border-0 text-warning-fg fs-lg pointer leading-1 py-0 px-2"
                                                    } else {
                                                        "bg-none border-0 muted fs-lg pointer leading-1 opacity-45 py-0 px-2"
                                                    },
                                                    onclick: move |_| rate_cb.call((b_id.clone(), next_val)),
                                                    "★"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            if book.progress_percent > 0.0 {
                                div { class: "mt-10",
                                    div { class: "flex justify-between fs-xs mb-4",
                                        span { {translate(locale, "drawer.progress")} }
                                        span { "{book.progress_percent:.0}%" }
                                    }
                                    div { class: "progress-track",
                                        div { class: "progress-bar", style: "width: {book.progress_percent}%;" }
                                    }
                                }
                            }

                            div { class: "stack gap-8 mt-auto",
                                button {
                                    class: "btn btn-primary w-full justify-center",
                                    onclick: {
                                        let book_clone = book.clone();
                                        move |_| on_read.call(book_clone.clone())
                                    },
                                    {translate(locale, "drawer.read_book")}
                                }

                                div { class: "grid cols-2 gap-8",
                                    button {
                                        class: "drawer-action-btn justify-center bg-info-12 text-info-fg border-c-info-30 font-semibold",
                                        onclick: {
                                            let b_id = book_id.clone();
                                            move |_| on_enrich_metadata.call(b_id.clone())
                                        },
                                        {translate(locale, "drawer.enrich")}
                                    }
                                    button {
                                        class: "drawer-action-btn justify-center bg-violet-12 text-violet-fg-soft border-c-violet-30 font-semibold",
                                        onclick: {
                                            let b_id = book_id.clone();
                                            move |_| on_export_file.call((b_id.clone(), None))
                                        },
                                        {translate(locale, "drawer.export")}
                                    }
                                }

                                button {
                                    class: "drawer-action-btn w-full justify-between fs-sm text-secondary",
                                    onclick: move |_| {
                                        let cur = *show_more_actions.read();
                                        show_more_actions.set(!cur);
                                    },
                                    span { {translate(locale, "drawer.more_actions")} }
                                    span { if *show_more_actions.read() { "▴" } else { "▾" } }
                                }

                                if *show_more_actions.read() {
                                    div {
                                        class: "stack gap-6 rounded-card bg-white-3 border-subtle p-8",
                                        button {
                                            class: "drawer-action-btn w-full justify-center bg-indigo-12 text-indigo-fg border-c-indigo-30 font-semibold",
                                            onclick: {
                                                let book_clone = book.clone();
                                                move |_| on_open_translate.call(book_clone.clone())
                                            },
                                            {translate(locale, "drawer.ai_translate")}
                                        }

                                        button {
                                            class: "drawer-action-btn w-full justify-center bg-emerald-12 text-success-fg border-c-emerald-30 font-semibold",
                                            onclick: {
                                                let b_id = book_id.clone();
                                                move |_| on_export_notes_md.call(b_id.clone())
                                            },
                                            {translate(locale, "drawer.export_notes")}
                                        }

                                        if can_send_kindle {
                                            button {
                                                class: "drawer-action-btn w-full justify-center bg-warning-12 text-warning-fg border-c-warning-30 font-semibold",
                                                disabled: is_sending_kindle,
                                                onclick: {
                                                    let book_clone = book.clone();
                                                    move |_| on_send_to_kindle.call(book_clone.clone())
                                                },
                                                span { if is_sending_kindle { "⏳" } else { "✉️" } }
                                                {if is_sending_kindle { translate(locale, "drawer.sending_kindle") } else { translate(locale, "drawer.send_kindle") }}
                                            }
                                        }

                                        if book.formats.iter().any(|f| f.format.eq_ignore_ascii_case("epub") || f.format.eq_ignore_ascii_case("kepub")) {
                                            div { class: "grid cols-2 gap-6",
                                                button {
                                                    class: "drawer-action-btn justify-center fs-xs-plus bg-sky-deep-12 text-sky-fg border-c-sky-deep-30 font-semibold",
                                                    onclick: {
                                                        let book_clone = book.clone();
                                                        move |_| on_open_epub_editor.call(book_clone.clone())
                                                    },
                                                    {translate(locale, "drawer.toc_epub")}
                                                }
                                                button {
                                                    class: "drawer-action-btn justify-center fs-xs-plus bg-warning-12 text-warning-fg border-c-warning-30 font-semibold",
                                                    onclick: {
                                                        let b_id = book_id.clone();
                                                        move |_| on_polish_epub.call(b_id.clone())
                                                    },
                                                    {translate(locale, "drawer.polish_epub")}
                                                }
                                            }
                                        }
                                    }
                                }

                                if !custom_columns.is_empty() {
                                    div {
                                        class: "stack rounded-lg bg-white-3 border-white-6 gap-6 p-10 mt-8",
                                        div {
                                            class: "fs-xs font-bold muted uppercase tracking-wide",
                                            {translate(locale, "drawer.custom_columns")}
                                        }
                                        for col in custom_columns.iter() {
                                            {
                                                let b_id = book_id.clone();
                                                let col_key = col.key.clone();
                                                let col_label = col.label.clone();
                                                let val = custom_values.get(&col.key).cloned().unwrap_or_default();
                                                rsx! {
                                                    div {
                                                        class: "row justify-between gap-8",
                                                        label { class: "fs-sm text-secondary", "{col_label}" }
                                                        input {
                                                            r#type: "text",
                                                            class: "w-140 fs-sm rounded-sm bg-black-25 text-slate-fg-light border-white-10 py-3 px-6",
                                                            value: "{val}",
                                                            onchange: move |e| on_save_custom_value.call((b_id.clone(), col_key.clone(), e.value())),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                if !connected_devices.is_empty() {
                                    for dev in connected_devices.iter() {
                                        {
                                            let b_id = book_id.clone();
                                            let dev_kind = dev.kind;
                                            let dev_name = dev.name.clone();
                                            let icon = match dev_kind {
                                                vellum_domain::DeviceKind::Kobo => "📱 Kobo (KEPUB)",
                                                vellum_domain::DeviceKind::Kindle => "📱 Kindle (AZW3/MOBI)",
                                                vellum_domain::DeviceKind::Generic => translate(locale, "drawer.generic_device"),
                                            };
                                            rsx! {
                                                button {
                                                    class: "drawer-action-btn w-full justify-center bg-success-12 text-success-fg border-c-success-30 font-semibold",
                                                    onclick: move |_| on_export_to_device.call((b_id.clone(), dev_kind)),
                                                    title: translate_fmt(locale, "drawer.export_to_title", &[("device", &dev_name)]),
                                                    {translate_fmt(locale, "drawer.send_to_device", &[("device", icon)])}
                                                }
                                            }
                                        }
                                    }
                                } else if *show_more_actions.read() {
                                    div { class: "flex gap-6",
                                        button {
                                            class: "drawer-action-btn flex-1 fs-xs justify-center",
                                            onclick: {
                                                let b_id = book_id.clone();
                                                move |_| on_export_to_device.call((b_id.clone(), vellum_domain::DeviceKind::Kobo))
                                            },
                                            {translate(locale, "drawer.to_kobo")}
                                        }
                                        button {
                                            class: "drawer-action-btn flex-1 fs-xs justify-center",
                                            onclick: {
                                                let b_id = book_id.clone();
                                                move |_| on_export_to_device.call((b_id.clone(), vellum_domain::DeviceKind::Kindle))
                                            },
                                            {translate(locale, "drawer.to_kindle")}
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if !tags.is_empty() {
                        div {
                            div { class: "sidebar-section-title", {translate(locale, "drawer.categories_tags")} }
                            div { class: "tags-cloud",
                                for t in tags.iter() {
                                    span { class: "tag-pill", "#{t.name}" }
                                }
                            }
                        }
                    }

                    div {
                        div {
                            class: "row justify-between mb-6",
                            div { class: "sidebar-section-title mb-0", {translate(locale, "drawer.files_formats")} }
                            if let Some(attach_cb) = on_attach_format {
                                button {
                                    class: "btn btn-secondary fs-xs inline-flex items-center gap-4 py-3 px-8",
                                    onclick: {
                                        let b_id = book_id.clone();
                                        move |_| attach_cb.call(b_id.clone())
                                    },
                                    crate::components::LucideIcon { kind: crate::components::IconKind::Plus, size: 12 }
                                    span { {translate(locale, "drawer.add_format")} }
                                }
                            }
                        }
                        div { class: "stack gap-6",
                            for fmt in formats.iter() {
                                {
                                    let b_id = book_id.clone();
                                    let fmt_ext = fmt.format.clone();
                                    rsx! {
                                        div {
                                            class: "row justify-between bg-base border-subtle rounded-lg fs-sm gap-8 py-8 px-12",
                                            div { class: "row gap-8 min-w-0 flex-1",
                                                span { class: "format-pill", "{fmt.format.to_uppercase()}" }
                                                span { class: "text-primary nowrap overflow-hidden text-ellipsis", "{fmt.filename}" }
                                            }
                                            div { class: "row gap-8 shrink-0",
                                                span { class: "muted", "{fmt.filesize / 1024} KB" }
                                                button {
                                                    class: "btn btn-secondary fs-xs inline-flex items-center py-3 px-7",
                                                    title: translate(locale, "drawer.download_format"),
                                                    onclick: move |_| on_export_file.call((b_id.clone(), Some(fmt_ext.clone()))),
                                                    crate::components::LucideIcon { kind: crate::components::IconKind::Download, size: 12 }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if !convertible_formats.is_empty() {
                            div { class: "bg-indigo-8 border-dashed-indigo-30 rounded-lg py-10 px-12 mt-10",
                                div { class: "fs-xs font-semibold text-accent mb-6", {translate(locale, "drawer.convert_to")} }
                                div { class: "flex flex-wrap gap-6",
                                    for target in convertible_formats.iter() {
                                        {
                                            let b_id = book_id.clone();
                                            let tgt = target.clone();
                                            rsx! {
                                                button {
                                                    class: "btn btn-secondary fs-xs rounded-md py-3 px-8",
                                                    onclick: move |_| on_convert.call((b_id.clone(), tgt.clone())),
                                                    "⚡ {target}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    div {
                        div { class: "sidebar-section-title", {translate(locale, "drawer.synopsis")} }
                        div { class: "drawer-description", "{description}" }
                    }

                    div { class: "border-t-subtle flex justify-end pt-16 mt-auto",
                        button {
                            class: "btn btn-secondary text-danger border-c-danger-30 fs-sm",
                            onclick: {
                                let b_id = book_id.clone();
                                move |_| on_delete.call(b_id.clone())
                            },
                            {translate(locale, "drawer.delete_book")}
                        }
                    }
                }
            }
        }
    }
}
