use crate::cover_cache::resolve_cover_src;
use dioxus::prelude::*;
use std::collections::HashSet;
use vellum_core::{translate, Locale};
use vellum_domain::Book;

#[component]
pub fn BooksTable(
    locale: Locale,
    books: Vec<Book>,
    show_carousel: bool,
    selected_ids: HashSet<String>,
    mut focused_book_id: Signal<Option<String>>,
    on_toggle_select: EventHandler<String>,
    on_select: EventHandler<Book>,
    on_read: EventHandler<Book>,
    #[props(default)] on_download: Option<EventHandler<Book>>,
    #[props(default)] has_connected_device: bool,
    #[props(default)] on_device_book_ids: HashSet<String>,
) -> Element {
    let total_books = books.len();
    let mut visible_table_count = use_signal(|| 150_usize);
    // (scroll relative to the first row, viewport height, measured row height)
    let mut table_metrics = use_signal(|| None::<(f64, f64, f64)>);
    let mut cols_open = use_signal(|| false);
    let show_author = use_signal(|| true);
    let show_series = use_signal(|| true);
    let show_formats = use_signal(|| true);
    let show_tags = use_signal(|| true);
    let show_progress = use_signal(|| true);

    let mut total_books_sig = use_signal(|| total_books);
    if *total_books_sig.peek() != total_books {
        total_books_sig.set(total_books);
    }

    use_effect(move || {
        let mut eval = document::eval(
            r"
            const el = document.getElementById('vellum-books-table-wrap');
            if (!el) return;
            let loading = false;
            const check = () => {
                if (loading) return;
                const distanceToBottom = el.scrollHeight - (el.scrollTop + el.clientHeight);
                if (distanceToBottom < 800) {
                    loading = true;
                    dioxus.send('load_more');
                    setTimeout(() => { loading = false; }, 150);
                }
            };
            el.addEventListener('scroll', check, { passive: true });
            check();
        ",
        );
        spawn(async move {
            while let Ok(msg) = eval.recv::<String>().await {
                if msg == "load_more" {
                    let tot = *total_books_sig.peek();
                    if tot <= crate::library_logic::GRID_VIRTUALIZE_THRESHOLD {
                        let cur = *visible_table_count.peek();
                        if cur < tot {
                            visible_table_count.set((cur + 100).min(tot));
                        }
                    }
                }
            }
        });
    });

    // Measures the real row height and scroll position so large tables render only the
    // rows in view (spacer rows stand for the others), without DOM MutationObserver feedback loops.
    use_effect(move || {
        let mut eval = document::eval(
            r#"
            let pending = false;
            let cachedRowPx = 0;
            let lastSentKey = '';
            const measure = () => {
                pending = false;
                const wrap = document.getElementById('vellum-books-table-wrap');
                const row = wrap && wrap.querySelector('tbody tr[data-book-row]');
                if (!wrap || !row) return;
                if (cachedRowPx <= 0) {
                    const h = Math.round(row.getBoundingClientRect().height);
                    if (h <= 0) return;
                    cachedRowPx = h;
                }
                const firstRowTop = row.getBoundingClientRect().top - wrap.getBoundingClientRect().top + wrap.scrollTop
                    - (parseFloat(row.dataset.offsetPx) || 0);
                const scrollPx = wrap.scrollTop - firstRowTop;
                const viewportPx = wrap.clientHeight;
                const firstRow = Math.max(0, Math.floor(scrollPx / cachedRowPx));
                const visRows = Math.ceil(Math.max(viewportPx, cachedRowPx) / cachedRowPx) + 1;
                const sendKey = `${cachedRowPx}:${firstRow}:${visRows}`;
                if (sendKey === lastSentKey) return;
                lastSentKey = sendKey;
                dioxus.send([scrollPx, viewportPx, cachedRowPx]);
            };
            const schedule = () => { if (!pending) { pending = true; requestAnimationFrame(measure); } };
            window.__vellumScheduleTableMeasure = () => {
                cachedRowPx = 0;
                lastSentKey = '';
                schedule();
            };
            const attach = () => {
                const wrap = document.getElementById('vellum-books-table-wrap');
                if (!wrap) { setTimeout(attach, 300); return; }
                wrap.addEventListener('scroll', schedule, { passive: true });
                if (typeof ResizeObserver !== 'undefined') {
                    new ResizeObserver(() => { cachedRowPx = 0; lastSentKey = ''; schedule(); }).observe(wrap);
                }
                schedule();
            };
            attach();
        "#,
        );
        spawn(async move {
            while let Ok(m) = eval.recv::<(f64, f64, f64)>().await {
                let unchanged = table_metrics
                    .peek()
                    .is_some_and(|prev| crate::library_logic::same_table_window(prev, m));
                if !unchanged {
                    table_metrics.set(Some(m));
                }
            }
        });
    });

    use_effect(move || {
        let _tot = *total_books_sig.read();
        let _ = document::eval(
            "if (window.__vellumScheduleTableMeasure) window.__vellumScheduleTableMeasure();",
        );
    });

    let active_idx =
        crate::library_logic::resolve_active_index(&books, focused_book_id.read().as_deref())
            .unwrap_or(0);
    let active_id = books.get(active_idx).map(|b| b.id.clone());
    let cur_visible = (*visible_table_count.read()).min(total_books);
    let table_window = (total_books > crate::library_logic::GRID_VIRTUALIZE_THRESHOLD)
        .then(|| *table_metrics.read())
        .flatten()
        .filter(|(_, _, row_px)| *row_px > 0.0)
        .map(|(scroll, viewport, row_px)| {
            crate::library_logic::compute_table_window(total_books, scroll, viewport, row_px)
        });
    let (row_start, row_end, spacer_top, spacer_bottom) = match table_window {
        Some(w) => (w.start_idx, w.end_idx, w.top_spacer_px, w.bottom_spacer_px),
        None => (0, cur_visible, 0.0, 0.0),
    };

    rsx! {
        div { class: "stack flex-1 min-h-0",
            if show_carousel && !books.is_empty() {
                {
                    let total = books.len();
                    let prev_id = if active_idx > 0 { Some(books[active_idx - 1].id.clone()) } else { None };
                    let next_id = if active_idx + 1 < total { Some(books[active_idx + 1].id.clone()) } else { None };
                    let prev_id_wheel = prev_id.clone();
                    let next_id_wheel = next_id.clone();
                    let active_book = books[active_idx].clone();
                    let active_read = active_book.clone();
                    let active_detail = active_book.clone();
                    let start_cf = active_idx.saturating_sub(5);
                    let end_cf = (active_idx + 6).min(total);

                    rsx! {
                        div {
                            class: "coverflow-stage",
                            onwheel: move |evt: WheelEvent| {
                                let delta = evt.delta().strip_units();
                                let dy = if delta.x.abs() > delta.y.abs() { delta.x } else { delta.y };
                                if dy > 4.0 {
                                    if let Some(ref nid) = next_id_wheel {
                                        focused_book_id.set(Some(nid.clone()));
                                    }
                                } else if dy < -4.0 {
                                    if let Some(ref pid) = prev_id_wheel {
                                        focused_book_id.set(Some(pid.clone()));
                                    }
                                }
                            },

                            button {
                                class: "coverflow-nav prev",
                                title: translate(locale, "table.prev"),
                                disabled: active_idx == 0,
                                onclick: move |_| {
                                    if let Some(ref pid) = prev_id {
                                        focused_book_id.set(Some(pid.clone()));
                                    }
                                },
                                "‹"
                            }

                            div { class: "coverflow-track",
                                for (rel_idx, b) in books[start_cf..end_cf].iter().enumerate() {
                                    {
                                        let idx = start_cf + rel_idx;
                                        let offset = idx as isize - active_idx as isize;
                                        let is_center = offset == 0;
                                        let abs_off = offset.abs();
                                        let z_index = 20 - abs_off;
                                        let opacity = if is_center { 1.0 } else { (1.0 - (abs_off as f32) * 0.13).max(0.35) };
                                        let transform = if is_center {
                                            "translateX(-50%) translateZ(90px) scale(1.1) rotateY(0deg)".to_string()
                                        } else if offset < 0 {
                                            let tx = offset * 82 - 44;
                                            let tz = -(abs_off * 48);
                                            format!("translateX(calc(-50% + {tx}px)) translateZ({tz}px) rotateY(48deg) scale(0.92)")
                                        } else {
                                            let tx = offset * 82 + 44;
                                            let tz = -(abs_off * 48);
                                            format!("translateX(calc(-50% + {tx}px)) translateZ({tz}px) rotateY(-48deg) scale(0.92)")
                                        };
                                        let cover_src = resolve_cover_src(&b.id, b.cover_path.as_deref(), true);
                                        let id_click = b.id.clone();
                                        let b_click = b.clone();
                                        let b_dbl = b.clone();
                                        rsx! {
                                            div {
                                                key: "cf-{b.id}",
                                                class: if is_center { "coverflow-card is-center" } else { "coverflow-card" },
                                                style: "transform: {transform}; z-index: {z_index}; opacity: {opacity};",
                                                title: "{b.title} — {b.author}",
                                                onclick: move |_| {
                                                    if is_center {
                                                        on_select.call(b_click.clone());
                                                    } else {
                                                        focused_book_id.set(Some(id_click.clone()));
                                                    }
                                                },
                                                ondoubleclick: move |_| on_read.call(b_dbl.clone()),
                                                if let Some(src) = cover_src {
                                                    img {
                                                        src: "{src}",
                                                        class: "w-full h-full object-cover pointer-events-none",
                                                    }
                                                } else {
                                                    div { class: "text-center fs-xs text-secondary p-10",
                                                        div { class: "fs-3xl-plus mb-6", "📖" }
                                                        div { class: "font-semibold", "{b.title}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            button {
                                class: "coverflow-nav next",
                                title: translate(locale, "table.next"),
                                disabled: active_idx + 1 >= total,
                                onclick: move |_| {
                                    if let Some(ref nid) = next_id {
                                        focused_book_id.set(Some(nid.clone()));
                                    }
                                },
                                "›"
                            }

                            div { class: "coverflow-info",
                                span { class: "font-bold", "{active_book.title}" }
                                span { class: "muted", "— {active_book.author}" }
                                button {
                                    class: "btn btn-primary fs-xs rounded-md py-3 px-10",
                                    onclick: move |_| on_read.call(active_read.clone()),
                                    {translate(locale, "table.read_btn")}
                                }
                                button {
                                    class: "btn btn-secondary fs-xs rounded-md py-3 px-10",
                                    onclick: move |_| on_select.call(active_detail.clone()),
                                    {translate(locale, "table.details_btn")}
                                }
                            }
                        }
                    }
                }
            }

            div { class: "flex justify-end relative px-4 pt-0 pb-6",
                button {
                    class: "btn btn-secondary fs-xs-plus rounded-md pointer py-4 px-10",
                    onclick: move |_| {
                        let next = !*cols_open.read();
                        cols_open.set(next);
                    },
                    {translate(locale, "table.columns_btn")}
                }
                if *cols_open.read() {
                    div {
                        class: "backdrop-110",
                        onclick: move |_| cols_open.set(false),
                    }
                    div {
                        class: "stack absolute top-32 right-4 w-190 bg-surface border-active rounded-card shadow-16-40-60 z-120 gap-6 fs-sm p-10",
                        for (label, mut sig) in [
                            (translate(locale, "table.col_author"), show_author),
                            (translate(locale, "table.col_series"), show_series),
                            (translate(locale, "table.col_formats"), show_formats),
                            (translate(locale, "table.col_tags"), show_tags),
                            (translate(locale, "table.col_progress"), show_progress),
                        ] {
                            label {
                                class: "row gap-8 pointer text-primary",
                                input {
                                    r#type: "checkbox",
                                    checked: *sig.read(),
                                    onchange: move |e| sig.set(e.checked()),
                                }
                                span { "{label}" }
                            }
                        }
                    }
                }
            }

            div {
                id: "vellum-books-table-wrap",
                class: "books-table-wrap",
                table { class: "books-table",
                    thead {
                        tr {
                            th { class: "w-34", "" }
                            th { class: "w-44", "" }
                            th { {translate(locale, "table.col_title")} }
                            if *show_author.read() { th { {translate(locale, "table.col_author")} } }
                            if *show_series.read() { th { {translate(locale, "table.col_series")} } }
                            if *show_formats.read() { th { {translate(locale, "table.col_formats")} } }
                            if *show_tags.read() { th { {translate(locale, "table.col_tags")} } }
                            if *show_progress.read() { th { class: "w-90", {translate(locale, "table.col_progress")} } }
                            if has_connected_device { th { class: "w-95 text-center", {translate(locale, "table.col_device")} } }
                            th { class: "w-92 text-right", {translate(locale, "table.col_actions")} }
                        }
                    }
                    tbody {
                        if spacer_top > 0.0 {
                            tr { "aria-hidden": "true", style: "height: {spacer_top}px;" }
                        }
                        for b in books[row_start..row_end].iter() {
                            {
                                let is_active = active_id.as_deref() == Some(b.id.as_str());
                                let is_checked = selected_ids.contains(&b.id);
                                let cover_src = resolve_cover_src(&b.id, b.cover_path.as_deref(), true);
                                let series_label = match (&b.series, b.series_index) {
                                    (Some(s), Some(idx)) if !s.is_empty() => format!("{s} #{idx}"),
                                    (Some(s), None) if !s.is_empty() => s.clone(),
                                    _ => "—".to_string(),
                                };
                                let fmts: Vec<String> = b.formats.iter().map(|f| f.format.to_uppercase()).collect();
                                let fmts_label = if fmts.is_empty() { "—".to_string() } else { fmts.join(", ") };
                                let tags_label = if b.tags.is_empty() {
                                    "—".to_string()
                                } else {
                                    b.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")
                                };
                                let id_focus = b.id.clone();
                                let id_toggle = b.id.clone();
                                let b_row = b.clone();
                                let b_row_select = b.clone();
                                let b_read = b.clone();
                                let b_detail = b.clone();
                                let b_dl = b.clone();
                                rsx! {
                                    tr {
                                        key: "row-{b.id}",
                                        "data-book-row": "1",
                                        "data-offset-px": "{spacer_top}",
                                        class: if is_active { "book-row active-row" } else { "book-row" },
                                        onclick: move |_| {
                                            focused_book_id.set(Some(id_focus.clone()));
                                            on_select.call(b_row_select.clone());
                                        },
                                        ondoubleclick: move |_| on_read.call(b_row.clone()),
                                        td {
                                            onclick: move |e| e.stop_propagation(),
                                            input {
                                                r#type: "checkbox",
                                                checked: is_checked,
                                                onchange: move |_| on_toggle_select.call(id_toggle.clone()),
                                            }
                                        }
                                        td {
                                            div { class: "row w-28 h-40 rounded-sm overflow-hidden bg-surface-raised justify-center",
                                                if let Some(src) = cover_src {
                                                    img {
                                                        src: "{src}",
                                                        class: "cover-fill",
                                                    }
                                                } else {
                                                    span { class: "fs-md", "📘" }
                                                }
                                            }
                                        }
                                        td { class: "font-semibold",
                                            if let Some((flag, lang_name)) = vellum_core::effective_book_language(b)
                                                .as_deref()
                                                .and_then(vellum_core::language_flag_and_name)
                                            {
                                                span { class: "mr-6 fs-md", title: "{lang_name}", "{flag}" }
                                            }
                                            "{b.title}"
                                        }
                                        if *show_author.read() { td { class: "text-secondary", "{b.author}" } }
                                        if *show_series.read() { td { class: "muted", "{series_label}" } }
                                        if *show_formats.read() {
                                            td {
                                                span { class: "format-pill", "{fmts_label}" }
                                            }
                                        }
                                        if *show_tags.read() {
                                            td { class: "muted max-w-180 overflow-hidden text-ellipsis nowrap", "{tags_label}" }
                                        }
                                        if *show_progress.read() {
                                            td {
                                                div { class: "row gap-6",
                                                    div { class: "flex-1 h-5 bg-white-8 rounded-pill overflow-hidden",
                                                        div { class: "h-full bg-accent", style: "width: {b.progress_percent}%;" }
                                                    }
                                                    span { class: "fs-xs muted", "{b.progress_percent}%" }
                                                }
                                            }
                                        }
                                        if has_connected_device {
                                            td { class: "text-center",
                                                if on_device_book_ids.contains(&b.id) {
                                                    span { class: "format-pill bg-emerald-20 text-success-fg border-emerald-40",
                                                        {translate(locale, "table.on_device_yes")}
                                                    }
                                                } else {
                                                    span { class: "muted fs-sm", "—" }
                                                }
                                            }
                                        }
                                        td {
                                            class: "text-right",
                                            onclick: move |e| e.stop_propagation(),
                                            div { class: "inline-flex gap-6",
                                                button {
                                                    class: "btn btn-secondary fs-xs py-4 px-8",
                                                    title: translate(locale, "table.read_short"),
                                                    onclick: move |_| on_read.call(b_read.clone()),
                                                    "📖"
                                                }
                                                button {
                                                    class: "btn btn-secondary fs-xs py-4 px-8",
                                                    title: translate(locale, "table.details_short"),
                                                    onclick: move |_| on_select.call(b_detail.clone()),
                                                    "ℹ️"
                                                }
                                                if let Some(dl_cb) = on_download {
                                                    button {
                                                        class: "btn btn-secondary fs-xs inline-flex items-center py-4 px-8",
                                                        title: translate(locale, "common.download"),
                                                        onclick: move |_| dl_cb.call(b_dl.clone()),
                                                        crate::components::LucideIcon { kind: crate::components::IconKind::Download, size: 13 }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if spacer_bottom > 0.0 {
                            tr { "aria-hidden": "true", style: "height: {spacer_bottom}px;" }
                        }
                    }
                }
                if table_window.is_none() && cur_visible < total_books {
                    div {
                        class: "flex justify-center py-14 px-0",
                        button {
                            class: "btn btn-secondary fs-sm",
                            onclick: move |_| {
                                let cur = *visible_table_count.peek();
                                visible_table_count.set((cur + 100).min(total_books));
                            },
                            "{translate(locale, \"common.load_more\")} ({cur_visible} / {total_books})"
                        }
                    }
                }
            }
        }
    }
}
