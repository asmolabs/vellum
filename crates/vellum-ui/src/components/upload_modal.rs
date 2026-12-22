//! Centre d'Upload & Téléchargement externe (Livres, Livres audio & Comics).

use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, BookService, Locale};

use crate::components::{IconKind, LucideIcon};

#[component]
pub fn UploadModal(
    book_service: Arc<BookService>,
    locale: Locale,
    opds: vellum_core::OpdsAccess,
    on_close: EventHandler<()>,
    on_pick_files: EventHandler<()>,
    on_pick_folder: EventHandler<()>,
    on_imported: EventHandler<String>,
) -> Element {
    let mut tab = use_signal(|| "files");
    let mut custom_url = use_signal(String::new);
    let mut custom_name = use_signal(|| "book.epub".to_string());
    let mut downloading_key = use_signal(|| None::<String>);
    let mut status_msg = use_signal(|| None::<(bool, String)>);

    let catalog = [
        (
            "frankenstein",
            "EPUB",
            "Frankenstein — Mary Shelley",
            translate(locale, "upload.catalog_gutenberg"),
            "https://www.gutenberg.org/ebooks/84.epub3.images",
            "Frankenstein.epub",
        ),
        (
            "dracula",
            "EPUB",
            "Dracula — Bram Stoker",
            translate(locale, "upload.catalog_gutenberg"),
            "https://www.gutenberg.org/ebooks/345.epub3.images",
            "Dracula.epub",
        ),
        (
            "sherlock",
            "EPUB",
            "The Adventures of Sherlock Holmes",
            translate(locale, "upload.catalog_gutenberg"),
            "https://www.gutenberg.org/ebooks/1661.epub3.images",
            "Sherlock_Holmes.epub",
        ),
        (
            "alice_audio",
            "MP3",
            "Alice's Adventures in Wonderland (Ch. 1)",
            translate(locale, "upload.catalog_librivox"),
            "https://archive.org/download/alice_wonderland_0711_librivox/wonderland_ch_01_64kb.mp3",
            "Alice_Wonderland_Ch01.mp3",
        ),
    ];

    rsx! {
        div {
            class: "modal-overlay",
            onclick: move |_| on_close.call(()),
            div {
                class: "stack w-min-620-94vw bg-surface border-active rounded-2xl shadow-24-64-60 gap-16 p-20",
                onclick: move |e| e.stop_propagation(),

                // Header
                div { class: "row justify-between",
                    div { class: "row gap-10",
                        span {
                            class: "w-32 h-32 rounded-lg bg-accent-glow text-accent inline-flex items-center justify-center",
                            LucideIcon { kind: IconKind::Upload, size: 17 }
                        }
                        div {
                            h3 { class: "fs-lg font-bold text-primary m-0", {translate(locale, "upload.title")} }
                            div { class: "fs-sm muted", {translate(locale, "upload.subtitle")} }
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        LucideIcon { kind: IconKind::X, size: 15 }
                    }
                }

                // Tabs
                div { class: "flex gap-6 rounded-card bg-base border-subtle p-4",
                    for (id, label, icon) in [
                        ("files", translate(locale, "upload.tab_files"), IconKind::Upload),
                        ("folder", translate(locale, "upload.tab_folder"), IconKind::FolderPlus),
                        ("url", translate(locale, "upload.tab_url"), IconKind::Download),
                        ("network", translate(locale, "upload.tab_network"), IconKind::Cloud),
                    ] {
                        {
                            let active = *tab.read() == id;
                            rsx! {
                                button {
                                    class: if active {
                                        "row flex-1 rounded-md border-0 bg-accent text-on-accent fs-sm font-semibold justify-center gap-6 pointer py-7 px-10"
                                    } else {
                                        "row flex-1 rounded-md border-0 bg-transparent text-secondary fs-sm justify-center gap-6 pointer py-7 px-10"
                                    },
                                    onclick: move |_| tab.set(id),
                                    LucideIcon { kind: icon, size: 14 }
                                    span { "{label}" }
                                }
                            }
                        }
                    }
                }

                if *tab.read() == "files" {
                    div {
                        class: "stack rounded-xl border-2-dashed-active bg-base items-center text-center gap-10 py-28 px-20",
                        LucideIcon { kind: IconKind::Upload, size: 28 }
                        div { class: "fs-base font-semibold text-primary", {translate(locale, "upload.files_title")} }
                        div { class: "fs-sm muted max-w-420",
                            {translate(locale, "upload.files_formats")}
                        }
                        button {
                            class: "btn btn-primary py-8 px-18 mt-6",
                            onclick: move |_| {
                                on_pick_files.call(());
                                on_close.call(());
                            },
                            LucideIcon { kind: IconKind::Plus, size: 15 }
                            span { {translate(locale, "upload.pick_files")} }
                        }
                    }
                } else if *tab.read() == "folder" {
                    div {
                        class: "stack rounded-xl border-subtle bg-base gap-12 py-24 px-20",
                        div { class: "flex items-start gap-12",
                            span { class: "rounded-lg bg-accent-glow text-accent p-8",
                                LucideIcon { kind: IconKind::Headphones, size: 18 }
                            }
                            div {
                                div { class: "fs-md-plus font-bold text-primary", {translate(locale, "upload.folder_audio_title")} }
                                div { class: "fs-sm muted", {translate(locale, "upload.folder_audio_desc")} }
                            }
                        }
                        div { class: "flex items-start gap-12",
                            span { class: "rounded-lg bg-accent-glow text-accent p-8",
                                LucideIcon { kind: IconKind::Image, size: 18 }
                            }
                            div {
                                div { class: "fs-md-plus font-bold text-primary", {translate(locale, "upload.folder_comics_title")} }
                                div { class: "fs-sm muted", {translate(locale, "upload.folder_comics_desc")} }
                            }
                        }
                        button {
                            class: "btn btn-primary justify-center py-9 px-16 mt-4",
                            onclick: move |_| {
                                on_pick_folder.call(());
                                on_close.call(());
                            },
                            LucideIcon { kind: IconKind::FolderPlus, size: 15 }
                            span { {translate(locale, "upload.pick_folder")} }
                        }
                    }
                } else if *tab.read() == "url" {
                    div { class: "stack gap-12",
                        // URL directe
                        div { class: "flex gap-8",
                            input {
                                class: "form-input",
                                r#type: "text",
                                placeholder: translate(locale, "upload.url_placeholder"),
                                value: "{custom_url}",
                                oninput: move |e| custom_url.set(e.value()),
                            }
                            input {
                                class: "form-input w-150",
                                r#type: "text",
                                placeholder: translate(locale, "upload.filename_placeholder"),
                                value: "{custom_name}",
                                oninput: move |e| custom_name.set(e.value()),
                            }
                            button {
                                class: "btn btn-primary",
                                disabled: downloading_key.read().is_some() || custom_url.read().trim().is_empty(),
                                onclick: {
                                    let bs = book_service.clone();
                                    move |_| {
                                        let u = custom_url.read().trim().to_string();
                                        let n = custom_name.read().trim().to_string();
                                        if u.is_empty() { return; }
                                        downloading_key.set(Some("custom".to_string()));
                                        let bs_c = bs.clone();
                                        spawn(async move {
                                            let res = tokio::task::spawn_blocking(move || bs_c.download_and_import_url(&u, &n)).await;
                                            downloading_key.set(None);
                                            match res {
                                                Ok(Ok(b)) => {
                                                    status_msg.set(Some((true, translate_fmt(locale, "upload.downloaded", &[("title", &b.title)]))));
                                                    on_imported.call(b.title);
                                                }
                                                Ok(Err(e)) => status_msg.set(Some((false, e.to_string()))),
                                                Err(e) => status_msg.set(Some((false, e.to_string()))),
                                            }
                                        });
                                    }
                                },
                                if downloading_key.read().as_deref() == Some("custom") {
                                    span { class: "anim-spin inline-flex", "⏳" }
                                } else {
                                    LucideIcon { kind: IconKind::Download, size: 14 }
                                }
                                span { {translate(locale, "action.import")} }
                            }
                        }

                        div { class: "fs-xs font-bold uppercase tracking-wider muted",
                            {translate(locale, "upload.catalog_title")}
                        }
                        div { class: "stack gap-6 max-h-220 overflow-y-auto",
                            for (key, fmt, title, sub, url, fname) in catalog {
                                {
                                    let is_busy = downloading_key.read().as_deref() == Some(key);
                                    let bs = book_service.clone();
                                    rsx! {
                                        div {
                                            key: "{key}",
                                            class: "row justify-between gap-10 rounded-lg bg-base border-subtle py-8 px-12",
                                            div { class: "min-w-0 flex-1",
                                                div { class: "row fs-sm-plus font-semibold text-primary gap-6",
                                                    span { class: "format-pill static", "{fmt}" }
                                                    span { class: "nowrap overflow-hidden text-ellipsis", "{title}" }
                                                }
                                                div { class: "fs-xs muted mt-2", "{sub}" }
                                            }
                                            button {
                                                class: "btn btn-secondary fs-xs-plus py-5 px-10",
                                                disabled: downloading_key.read().is_some(),
                                                onclick: move |_| {
                                                    downloading_key.set(Some(key.to_string()));
                                                    let bs_c = bs.clone();
                                                    let u = url.to_string();
                                                    let n = fname.to_string();
                                                    spawn(async move {
                                                        let res = tokio::task::spawn_blocking(move || bs_c.download_and_import_url(&u, &n)).await;
                                                        downloading_key.set(None);
                                                        match res {
                                                            Ok(Ok(b)) => {
                                                                status_msg.set(Some((true, translate_fmt(locale, "upload.downloaded", &[("title", &b.title)]))));
                                                                on_imported.call(b.title);
                                                            }
                                                            Ok(Err(e)) => status_msg.set(Some((false, e.to_string()))),
                                                            Err(e) => status_msg.set(Some((false, e.to_string()))),
                                                        }
                                                    });
                                                },
                                                if is_busy {
                                                    span { class: "anim-spin inline-flex", "⏳" }
                                                } else {
                                                    {translate(locale, "common.download")}
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    div { class: "stack gap-10",
                        for (title, sub, url, openable) in [
                            (
                                translate(locale, "upload.net_web_title"),
                                translate(locale, "upload.net_web_desc"),
                                opds.web_url(),
                                true,
                            ),
                            (
                                translate(locale, "upload.net_opds_title"),
                                translate(locale, "upload.net_opds_desc"),
                                opds.opds_url(),
                                false,
                            ),
                            (
                                translate(locale, "upload.net_koreader_title"),
                                translate(locale, "upload.net_koreader_desc"),
                                opds.base_url(),
                                false,
                            ),
                        ] {
                            div {
                                class: "row rounded-card bg-base border-subtle justify-between gap-12 p-12",
                                div { class: "min-w-0 flex-1",
                                    div { class: "fs-md font-semibold text-primary", "{title}" }
                                    div { class: "fs-xs muted mt-2", "{sub}" }
                                    code { class: "inline-block fs-xs-plus text-accent mt-4", "{url}" }
                                }
                                if openable {
                                    button {
                                        class: "btn btn-primary fs-xs-plus py-6 px-12",
                                        onclick: move |_| crate::platform::open_url(&url),
                                        {translate(locale, "browse.open")}
                                    }
                                }
                            }
                        }
                        div {
                            class: "rounded-card bg-base border-subtle fs-sm flex justify-between gap-12 py-10 px-12",
                            span { class: "text-secondary", {translate(locale, "upload.access_token")} }
                            code { class: "select-all text-accent", "{opds.token}" }
                        }
                    }
                }

                if let Some((ok, ref msg)) = *status_msg.read() {
                    div {
                        class: if ok {
                            "rounded-lg bg-success-15 border-success-40 text-success fs-sm py-8 px-12"
                        } else {
                            "rounded-lg bg-danger-15 border-danger-40 text-danger fs-sm py-8 px-12"
                        },
                        "{msg}"
                    }
                }
            }
        }
    }
}
