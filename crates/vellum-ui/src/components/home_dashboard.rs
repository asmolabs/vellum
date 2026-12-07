//! Tableau de bord d'accueil inspiré de BookOrbit (widgets stats, reprendre la lecture, sagas et ajouts récents).

use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::{Book, ReadingStats};

use crate::components::{IconKind, LucideIcon};
use crate::cover_cache::resolve_cover_src;
use crate::state::{FilterStatus, ViewMode};

#[component]
pub fn HomeDashboard(
    locale: Locale,
    total_books: usize,
    in_progress_count: usize,
    finished_count: usize,
    series_list: Vec<(String, usize)>,
    continue_reading: Vec<Book>,
    recent_books: Vec<Book>,
    stats: Option<ReadingStats>,
    mut current_filter: Signal<FilterStatus>,
    mut selected_series: Signal<Option<String>>,
    mut view_mode: Signal<ViewMode>,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
) -> Element {
    let total_books = stats.as_ref().map(|s| s.total_books).unwrap_or(total_books);
    let in_progress = stats
        .as_ref()
        .map(|s| s.in_progress_books)
        .unwrap_or(in_progress_count);
    let finished = stats
        .as_ref()
        .map(|s| s.finished_books)
        .unwrap_or(finished_count);
    let series_count = series_list.len();

    rsx! {
        div {
            class: "stack gap-22 overflow-y-auto px-24 pt-12 pb-32",

            div { class: "browse-title-row",
                div {
                    div { class: "browse-eyebrow", "Vellum Hub" }
                    div { class: "row gap-10",
                        span {
                            class: "icon-badge",
                            LucideIcon { kind: IconKind::LayoutDashboard, size: 16 }
                        }
                        h2 { class: "fs-2xl-plus font-bold tracking-tight m-0", {translate(locale, "home.dashboard")} }
                    }
                }
            }

            // 1. Widgets KPI (cliquables pour filtrer directement)
            div {
                class: "grid cols-fit-160 gap-12",
                div {
                    class: "row rounded-xl bg-card border-subtle pointer justify-between transition-border p-16",
                    onclick: move |_| {
                        current_filter.set(FilterStatus::All);
                        selected_series.set(None);
                        view_mode.set(ViewMode::Grid);
                    },
                    div {
                        div { class: "eyebrow", "{translate(locale, \"home.kpi_total\")}" }
                        div { class: "fs-3xl font-extrabold text-primary tabular-nums mt-4", "{total_books}" }
                    }
                    span {
                        class: "w-36 h-36 rounded-card bg-accent-glow text-accent inline-flex items-center justify-center",
                        LucideIcon { kind: IconKind::Library, size: 18 }
                    }
                }
                div {
                    class: "row rounded-xl bg-card border-subtle pointer justify-between transition-border p-16",
                    onclick: move |_| {
                        current_filter.set(FilterStatus::Reading);
                        selected_series.set(None);
                        view_mode.set(ViewMode::Grid);
                    },
                    div {
                        div { class: "eyebrow", "{translate(locale, \"home.kpi_reading\")}" }
                        div { class: "fs-3xl font-extrabold text-sky-fg tabular-nums mt-4", "{in_progress}" }
                    }
                    span {
                        class: "w-36 h-36 rounded-card bg-sky-15 text-sky-fg inline-flex items-center justify-center",
                        LucideIcon { kind: IconKind::BookOpen, size: 18 }
                    }
                }
                div {
                    class: "row rounded-xl bg-card border-subtle pointer justify-between transition-border p-16",
                    onclick: move |_| {
                        current_filter.set(FilterStatus::Finished);
                        selected_series.set(None);
                        view_mode.set(ViewMode::Grid);
                    },
                    div {
                        div { class: "eyebrow", "{translate(locale, \"home.kpi_finished\")}" }
                        div { class: "fs-3xl font-extrabold text-success tabular-nums mt-4", "{finished}" }
                    }
                    span {
                        class: "w-36 h-36 rounded-card bg-success-15 text-success inline-flex items-center justify-center",
                        LucideIcon { kind: IconKind::CheckCircle, size: 18 }
                    }
                }
                div {
                    class: "row rounded-xl bg-card border-subtle pointer justify-between p-16",
                    onclick: move |_| view_mode.set(ViewMode::Series),
                    div {
                        div { class: "eyebrow", "{translate(locale, \"home.kpi_series\")}" }
                        div { class: "fs-3xl font-extrabold text-violet-fg tabular-nums mt-4", "{series_count}" }
                    }
                    span {
                        class: "w-36 h-36 rounded-card bg-violet-15 text-violet-fg inline-flex items-center justify-center",
                        LucideIcon { kind: IconKind::Layers, size: 18 }
                    }
                }
            }

            // 2. Reprendre la lecture (étagère horizontale avec couvertures et barres de progression)
            if !continue_reading.is_empty() {
                section { class: "stack gap-10",
                    h3 { class: "fs-base font-bold text-primary m-0", "{translate(locale, \"library.continue_reading\")}" }
                    div { class: "flex gap-14 overflow-x-auto pb-6",
                        for b in continue_reading {
                            {
                                let b_read = b.clone();
                                let b_sel = b.clone();
                                let cover_src = resolve_cover_src(&b.id, b.cover_path.as_deref(), false);
                                let pct = b.progress_percent.round() as i32;
                                rsx! {
                                    div {
                                        key: "home-cont-{b.id}",
                                        class: "row min-w-246 max-w-246 gap-12 rounded-xl bg-card border-subtle p-10",
                                        div {
                                            class: "row w-54 h-80 rounded-md overflow-hidden bg-surface border-subtle shrink-0 pointer justify-center",
                                            onclick: move |_| on_select.call(b_sel.clone()),
                                            if let Some(src) = cover_src {
                                                img { src: "{src}", class: "cover-fill" }
                                            } else {
                                                LucideIcon { kind: IconKind::BookOpen, size: 20 }
                                            }
                                        }
                                        div { class: "stack flex-1 min-w-0 gap-6",
                                            div { class: "fs-md font-semibold text-primary nowrap overflow-hidden text-ellipsis", "{b.title}" }
                                            div { class: "fs-xs muted nowrap overflow-hidden text-ellipsis", "{b.author}" }
                                            div { class: "h-4 bg-subtle rounded-sm overflow-hidden",
                                                div { class: "h-full bg-accent", style: "width: {pct}%;" }
                                            }
                                            div { class: "row justify-between",
                                                span { class: "fs-xs font-semibold text-accent", "{pct}%" }
                                                button {
                                                    class: "btn btn-primary fs-xs py-3 px-10",
                                                    onclick: move |_| on_read.call(b_read.clone()),
                                                    "{translate(locale, \"home.resume_btn\")}"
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

            // 3. Étagères par Sagas / Séries
            if !series_list.is_empty() {
                section { class: "stack gap-10",
                    h3 { class: "fs-base font-bold m-0", "{translate(locale, \"home.shelves_series\")}" }
                    div { class: "flex gap-10 overflow-x-auto pb-4",
                        for (series_name, count) in series_list.into_iter().take(12) {
                            {
                                let s_name = series_name.clone();
                                rsx! {
                                    button {
                                        key: "home-ser-{series_name}",
                                        class: "btn btn-secondary stack rounded-card items-start gap-4 min-w-150 shrink-0 py-10 px-14",
                                        onclick: move |_| {
                                            selected_series.set(Some(s_name.clone()));
                                            view_mode.set(ViewMode::Grid);
                                        },
                                        span { class: "fs-sm font-bold text-violet-fg-soft", "📚 {series_name}" }
                                        span { class: "fs-xs muted", {translate_fmt(locale, "home.volumes_short", &[("count", &count.to_string())])} }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 4. Ajouts récents
            if !recent_books.is_empty() {
                section { class: "stack gap-10",
                    h3 { class: "fs-base font-bold m-0", "{translate(locale, \"home.recent_adds\")}" }
                    div { class: "flex gap-14 overflow-x-auto pb-6",
                        for b in recent_books {
                            {
                                let b_sel = b.clone();
                                let cover_src = resolve_cover_src(&b.id, b.cover_path.as_deref(), false);
                                rsx! {
                                    div {
                                        key: "home-rec-{b.id}",
                                        class: "stack min-w-126 max-w-126 gap-6 pointer",
                                        onclick: move |_| on_select.call(b_sel.clone()),
                                        div {
                                            class: "row w-126 h-184 rounded-card overflow-hidden bg-surface-slate border-subtle justify-center",
                                            if let Some(src) = cover_src {
                                                img { src: "{src}", class: "cover-fill" }
                                            } else {
                                                span { class: "fs-5xl", "📖" }
                                            }
                                        }
                                        div { class: "fs-sm font-semibold nowrap overflow-hidden text-ellipsis", "{b.title}" }
                                        div { class: "fs-xs muted nowrap overflow-hidden text-ellipsis", "{b.author}" }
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
