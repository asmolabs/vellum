//! Onglet d'édition de la table des matières (TOC) d'un EPUB.

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::EpubTocEntry;

#[component]
pub(super) fn EpubTocTab(
    locale: Locale,
    mut toc_entries: Signal<Vec<EpubTocEntry>>,
    is_operating: Signal<bool>,
    on_auto_generate_toc: EventHandler<()>,
    on_save_toc: EventHandler<()>,
) -> Element {
    rsx! {
        div { class: "row justify-between border-b-line pb-8",
            div { class: "flex gap-8",
                button {
                    class: "btn btn-secondary fs-sm font-semibold py-6 px-12",
                    disabled: *is_operating.read(),
                    onclick: move |_| on_auto_generate_toc.call(()),
                    {translate(locale, "epub.toc_auto_detect")}
                }
                button {
                    class: "btn btn-secondary fs-sm py-6 px-12",
                    disabled: *is_operating.read(),
                    onclick: move |_| {
                        let mut list = toc_entries.read().clone();
                        let next_idx = list.len() + 1;
                        let idx_str = next_idx.to_string();
                        list.push(EpubTocEntry {
                            id: format!("navpoint-{next_idx}"),
                            label: translate_fmt(locale, "epub.toc_new_chapter", &[("idx", &idx_str)]),
                            href: "ch1.xhtml".to_string(),
                            play_order: next_idx,
                            children: Vec::new(),
                        });
                        toc_entries.set(list);
                    },
                    {translate(locale, "epub.toc_add")}
                }
            }

            button {
                class: "btn btn-primary fs-sm font-semibold py-6 px-16",
                disabled: *is_operating.read(),
                onclick: move |_| on_save_toc.call(()),
                {if *is_operating.read() { translate(locale, "epub.toc_saving") } else { translate(locale, "epub.toc_save") }}
            }
        }

        // Chapters list
        if toc_entries.read().is_empty() {
            div { class: "text-center text-secondary py-32 px-16",
                p { class: "fs-base mb-12", {translate(locale, "epub.toc_empty")} }
                button {
                    class: "btn btn-primary fs-md",
                    onclick: move |_| on_auto_generate_toc.call(()),
                    {translate(locale, "epub.toc_generate")}
                }
            }
        } else {
            div { class: "stack gap-8",
                for (idx, entry) in toc_entries.read().iter().enumerate() {
                    {
                        let item_idx = idx;
                        let item_label = entry.label.clone();
                        let item_href = entry.href.clone();
                        let can_up = item_idx > 0;
                        let can_down = item_idx + 1 < toc_entries.read().len();

                        rsx! {
                            div {
                                key: "{item_idx}",
                                class: "row gap-8 bg-card border-line rounded-md py-8 px-10",

                                // Index badge
                                span { class: "fs-xs font-bold text-secondary w-26 text-center",
                                    "#{item_idx + 1}"
                                }

                                // Title Input
                                input {
                                    class: "drawer-input flex-1 fs-md py-6 px-10",
                                    value: "{item_label}",
                                    oninput: move |e| {
                                        let mut list = toc_entries.read().clone();
                                        if item_idx < list.len() {
                                            list[item_idx].label = e.value();
                                            toc_entries.set(list);
                                        }
                                    },
                                }

                                // Target Href chip
                                span {
                                    class: "fs-xs font-mono text-secondary bg-white-5 rounded-sm max-w-180 overflow-hidden text-ellipsis nowrap py-4 px-8",
                                    title: "{item_href}",
                                    "{item_href}"
                                }

                                // Reorder buttons
                                button {
                                    class: "btn btn-icon w-28 h-28 fs-2xs",
                                    disabled: !can_up,
                                    onclick: move |_| {
                                        let mut list = toc_entries.read().clone();
                                        if item_idx > 0 && item_idx < list.len() {
                                            list.swap(item_idx, item_idx - 1);
                                            for (i, item) in list.iter_mut().enumerate() {
                                                item.play_order = i + 1;
                                            }
                                            toc_entries.set(list);
                                        }
                                    },
                                    "▲"
                                }

                                button {
                                    class: "btn btn-icon w-28 h-28 fs-2xs",
                                    disabled: !can_down,
                                    onclick: move |_| {
                                        let mut list = toc_entries.read().clone();
                                        if item_idx + 1 < list.len() {
                                            list.swap(item_idx, item_idx + 1);
                                            for (i, item) in list.iter_mut().enumerate() {
                                                item.play_order = i + 1;
                                            }
                                            toc_entries.set(list);
                                        }
                                    },
                                    "▼"
                                }

                                // Delete button
                                button {
                                    class: "btn btn-icon w-28 h-28 fs-sm text-danger-fg",
                                    onclick: move |_| {
                                        let mut list = toc_entries.read().clone();
                                        if item_idx < list.len() {
                                            list.remove(item_idx);
                                            for (i, item) in list.iter_mut().enumerate() {
                                                item.play_order = i + 1;
                                            }
                                            toc_entries.set(list);
                                        }
                                    },
                                    "🗑️"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
