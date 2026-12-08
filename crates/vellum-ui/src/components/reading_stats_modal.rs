use chrono::{Datelike, Duration, Utc};
use dioxus::prelude::*;
use vellum_core::{translate, translate_fmt, Locale};
use vellum_domain::{Book, ReadingStats};

#[component]
pub fn ReadingStatsModal(
    locale: Locale,
    stats: ReadingStats,
    on_close: EventHandler<()>,
    on_read_book: EventHandler<Book>,
) -> Element {
    // Generate dates for the last 52 weeks (364 days) up to today
    let today = Utc::now().date_naive();
    // 52 weeks * 7 days = 364 days
    let start_date = today - Duration::days(363);

    // Group dates by week: Vec of 52 weeks, each containing 7 days
    let mut weeks: Vec<Vec<(String, usize, u32)>> = Vec::with_capacity(52);
    let mut current_week = Vec::with_capacity(7);

    let mut cur = start_date;
    while cur <= today {
        let date_str = cur.format("%Y-%m-%d").to_string();
        let count = stats.activity_by_day.get(&date_str).copied().unwrap_or(0);
        let weekday = cur.weekday().number_from_monday(); // 1 = Mon .. 7 = Sun
        current_week.push((date_str, count, weekday));

        if weekday == 7 || cur == today {
            weeks.push(current_week);
            current_week = Vec::with_capacity(7);
        }
        cur += Duration::days(1);
    }
    if !current_week.is_empty() {
        weeks.push(current_week);
    }

    let completion_pct = if stats.total_books > 0 {
        ((stats.finished_books as f64 / stats.total_books as f64) * 100.0).round() as u32
    } else {
        0
    };

    rsx! {
        div {
            class: "drawer-backdrop",
            onclick: move |_| on_close.call(()),

            div {
                class: "drawer-panel stack w-860 max-w-95vw max-h-92vh",
                onclick: move |evt| evt.stop_propagation(),

                // Header
                div { class: "drawer-header border-b-line pb-12 mb-14",
                    div { class: "row gap-10",
                        span { class: "fs-3xl-plus", "📊" }
                        div {
                            h3 { class: "fs-lg-plus font-bold m-0", {translate(locale, "stats.title")} }
                            p { class: "fs-sm text-secondary m-0", {translate(locale, "stats.subtitle")} }
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Scrollable Content
                div { class: "stack flex-1 overflow-y-auto gap-16 pr-4",
                    // Key Metrics Grid
                    div { class: "grid cols-5 gap-10",
                        div { class: "stat-tile",
                            div { class: "fs-xs font-bold text-secondary uppercase", {translate(locale, "stats.total_books")} }
                            div { class: "fs-3xl font-extrabold text-primary mt-4", "{stats.total_books}" }
                        }
                        div { class: "stat-tile",
                            div { class: "fs-xs font-bold text-sky-fg uppercase", {translate(locale, "stats.est_time")} }
                            div { class: "fs-3xl font-extrabold text-sky-fg mt-4", "{stats.total_reading_hours} h" }
                        }
                        div { class: "stat-tile",
                            div { class: "fs-xs font-bold text-warning uppercase", {translate(locale, "stats.reading")} }
                            div { class: "fs-3xl font-extrabold text-warning mt-4", "{stats.in_progress_books}" }
                        }
                        div { class: "stat-tile",
                            div { class: "fs-xs font-bold text-success-fg uppercase", {translate(locale, "stats.finished")} }
                            div { class: "fs-3xl font-extrabold text-success-fg mt-4", "{stats.finished_books} ({completion_pct}%)" }
                        }
                        div { class: "stat-tile",
                            div { class: "fs-xs font-bold text-purple-fg uppercase", {translate(locale, "stats.favorites")} }
                            div { class: "fs-3xl font-extrabold text-purple-fg mt-4", "{stats.favorite_books}" }
                        }
                    }

                    // Annual Activity Heatmap (GitHub Style)
                    div { class: "stack bg-card border-line rounded-card gap-10 p-16",
                        div { class: "row justify-between",
                            div { class: "fs-md font-bold text-primary", {translate(locale, "stats.heatmap_title")} }
                            div { class: "fs-xs text-secondary", {translate(locale, "stats.heatmap_hint")} }
                        }

                        // Grid of weeks
                        div {
                            class: "flex gap-3 overflow-x-auto items-start pb-6",
                            for week in weeks.iter() {
                                div {
                                    class: "stack gap-3",
                                    for (day_str, count, _) in week.iter() {
                                        {
                                            let heat_class = if *count == 0 {
                                                "heat-0"
                                            } else if *count == 1 {
                                                "heat-1"
                                            } else if *count == 2 {
                                                "heat-2"
                                            } else {
                                                "heat-3"
                                            };
                                            let count_str = count.to_string();
                                            let tip = if *count == 0 {
                                                translate_fmt(locale, "stats.day_empty", &[("date", day_str)])
                                            } else {
                                                translate_fmt(locale, "stats.day_active", &[("date", day_str), ("count", &count_str)])
                                            };

                                            rsx! {
                                                div {
                                                    class: "w-11 h-11 rounded-xs pointer {heat_class}",
                                                    title: "{tip}",
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Heatmap Legend
                        div { class: "row justify-end gap-6 fs-xs text-secondary",
                            span { {translate(locale, "stats.less")} }
                            div { class: "w-10 h-10 rounded-xs bg-white-4" }
                            div { class: "w-10 h-10 rounded-xs bg-green-35" }
                            div { class: "w-10 h-10 rounded-xs bg-green-65" }
                            div { class: "w-10 h-10 rounded-xs bg-success-alt" }
                            span { {translate(locale, "stats.more")} }
                        }
                    }

                    // Lower Section: Top Genres / Tags + Recently Read
                    div { class: "grid cols-2 gap-14",
                        // Top Genres / Tags
                        div { class: "panel-card",
                            div { class: "fs-md font-bold text-primary", {translate(locale, "stats.genres_title")} }
                            if stats.tag_distribution.is_empty() {
                                div { class: "empty-note", {translate(locale, "stats.no_tags")} }
                            } else {
                                {
                                    let total_tagged: usize = stats.tag_distribution.values().sum();
                                    let mut sorted_tags: Vec<(&String, &usize)> = stats.tag_distribution.iter().collect();
                                    sorted_tags.sort_by(|a, b| b.1.cmp(a.1));
                                    rsx! {
                                        div { class: "stack gap-8",
                                            for (tag, count) in sorted_tags.iter().take(6) {
                                                {
                                                    let pct = if total_tagged > 0 {
                                                        ((**count as f64 / total_tagged as f64) * 100.0).round() as u32
                                                    } else {
                                                        0
                                                    };
                                                    let count_str = count.to_string();
                                                    let books_label = translate_fmt(locale, "status.books_count", &[("count", &count_str)]);
                                                    rsx! {
                                                        div { class: "stack gap-3",
                                                            div { class: "flex justify-between fs-sm",
                                                                span { class: "font-semibold text-primary", "{tag}" }
                                                                span { class: "text-secondary", "{books_label} ({pct}%)" }
                                                            }
                                                            div { class: "w-full h-6 bg-white-8 rounded-sm overflow-hidden",
                                                                div { class: "h-full bg-indigo rounded-sm", style: "width: {pct}%;" }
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

                        // Recently Read Books
                        div { class: "panel-card",
                            div { class: "fs-md font-bold text-primary", {translate(locale, "stats.recent_title")} }
                            if stats.recently_read.is_empty() {
                                div { class: "empty-note", {translate(locale, "stats.no_recent")} }
                            } else {
                                div { class: "stack gap-8",
                                    for b in stats.recently_read.iter() {
                                        {
                                            let book_c = b.clone();
                                            let on_r = on_read_book;
                                            let prog = (b.progress_percent as u32).to_string();
                                            let subtitle = translate_fmt(locale, "stats.read_pct", &[("author", &b.author), ("pct", &prog)]);
                                            rsx! {
                                                div {
                                                    class: "row justify-between bg-base rounded-md border-line py-8 px-10",
                                                    div { class: "flex-1 min-w-0 pr-8",
                                                        div { class: "fs-sm font-bold text-primary overflow-hidden text-ellipsis nowrap", "{b.title}" }
                                                        div { class: "fs-xs text-secondary", "{subtitle}" }
                                                    }
                                                    button {
                                                        class: "btn btn-secondary fs-xs nowrap py-3 px-8",
                                                        onclick: move |_| on_r.call(book_c.clone()),
                                                        {translate(locale, "stats.continue")}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Achievements / Succès de lecture (BookOrbit style)
                    div { class: "panel-card",
                        div { class: "fs-md font-bold text-primary", {translate(locale, "stats.achievements_title")} }
                        div { class: "grid cols-fill-170 gap-8",
                            for (emoji, title, desc, unlocked) in [
                                ("📖", "stats.ach_first_step", "stats.ach_first_step_desc", stats.finished_books >= 1),
                                ("🔥", "stats.ach_avid", "stats.ach_avid_desc", stats.finished_books >= 5),
                                ("📚", "stats.ach_bibliophile", "stats.ach_bibliophile_desc", stats.total_books >= 10),
                                ("⏱️", "stats.ach_marathon", "stats.ach_marathon_desc", stats.total_reading_hours >= 10.0),
                                ("🌟", "stats.ach_collector", "stats.ach_collector_desc", stats.total_books >= 25),
                            ].map(|(e, t, d, u)| (e, translate(locale, t), translate(locale, d), u)) {
                                div {
                                    class: if unlocked {
                                        "row rounded-lg bg-indigo-14 border-indigo-40 gap-8 p-10"
                                    } else {
                                        "row rounded-lg bg-white-2 border-line opacity-45 gap-8 p-10"
                                    },
                                    span { class: "fs-2xl", "{emoji}" }
                                    div {
                                        div { class: "fs-sm font-bold text-primary", "{title}" }
                                        div { class: "fs-2xs-plus muted", "{desc}" }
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
