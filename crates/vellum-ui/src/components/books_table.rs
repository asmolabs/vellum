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
    let mut cols_open = use_signal(|| false);
    let show_author = use_signal(|| true);
    let show_series = use_signal(|| true);
    let show_formats = use_signal(|| true);
    let show_tags = use_signal(|| true);
    let show_progress = use_signal(|| true);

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
                    let cur = *visible_table_count.peek();
                    if cur < total_books {
                        visible_table_count.set((cur + 100).min(total_books));
                    }
                }
            }
        });
    });

    let active_idx =
        crate::library_logic::resolve_active_index(&books, focused_book_id.read().as_deref())
            .unwrap_or(0);
    let active_id = books.get(active_idx).map(|b| b.id.clone());
    let cur_visible = (*visible_table_count.read()).min(total_books);

    rsx! {
        div { style: "display: flex; flex-direction: column; flex: 1; min-height: 0;",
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
                                                        style: "width: 100%; height: 100%; object-fit: cover; pointer-events: none;",
                                                    }
                                                } else {
                                                    div { style: "padding: 10px; text-align: center; font-size: 11px; color: var(--text-secondary);",
                                                        div { style: "font-size: 26px; margin-bottom: 6px;", "📖" }
                                                        div { style: "font-weight: 600;", "{b.title}" }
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
                                span { style: "font-weight: 700;", "{active_book.title}" }
                                span { style: "color: var(--text-muted);", "— {active_book.author}" }
                                button {
                                    class: "btn btn-primary",
                                    style: "padding: 3px 10px; font-size: 11px; border-radius: 6px;",
                                    onclick: move |_| on_read.call(active_read.clone()),
                                    {translate(locale, "table.read_btn")}
                                }
                                button {
                                    class: "btn btn-secondary",
                                    style: "padding: 3px 10px; font-size: 11px; border-radius: 6px;",
                                    onclick: move |_| on_select.call(active_detail.clone()),
                                    {translate(locale, "table.details_btn")}
                                }
                            }
                        }
                    }
                }
            }

            div { style: "display: flex; justify-content: flex-end; padding: 0 4px 6px; position: relative;",
                button {
                    class: "btn btn-secondary",
                    style: "padding: 4px 10px; font-size: 11.5px; border-radius: 7px; cursor: pointer;",
                    onclick: move |_| {
                        let next = !*cols_open.read();
                        cols_open.set(next);
                    },
                    "⚙ Colonnes"
                }
                if *cols_open.read() {
                    div {
                        style: "position: fixed; inset: 0; z-index: 110;",
                        onclick: move |_| cols_open.set(false),
                    }
                    div {
                        style: "position: absolute; top: 32px; right: 4px; width: 190px; background: var(--bg-surface); border: 1px solid var(--border-active); border-radius: 10px; padding: 10px; box-shadow: 0 16px 40px rgba(0,0,0,0.6); z-index: 120; display: flex; flex-direction: column; gap: 6px; font-size: 12px;",
                        for (label, mut sig) in [
                            (translate(locale, "table.col_author"), show_author),
                            (translate(locale, "table.col_series"), show_series),
                            (translate(locale, "table.col_formats"), show_formats),
                            (translate(locale, "table.col_tags"), show_tags),
                            (translate(locale, "table.col_progress"), show_progress),
                        ] {
                            label {
                                style: "display: flex; align-items: center; gap: 8px; cursor: pointer; color: var(--text-primary);",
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
                            th { style: "width: 34px;", "" }
                            th { style: "width: 44px;", "" }
                            th { {translate(locale, "table.col_title")} }
                            if *show_author.read() { th { {translate(locale, "table.col_author")} } }
                            if *show_series.read() { th { {translate(locale, "table.col_series")} } }
                            if *show_formats.read() { th { {translate(locale, "table.col_formats")} } }
                            if *show_tags.read() { th { {translate(locale, "table.col_tags")} } }
                            if *show_progress.read() { th { style: "width: 90px;", {translate(locale, "table.col_progress")} } }
                            if has_connected_device { th { style: "width: 95px; text-align: center;", "Liseuse" } }
                            th { style: "width: 92px; text-align: right;", {translate(locale, "table.col_actions")} }
                        }
                    }
                    tbody {
                        for b in books[..cur_visible].iter() {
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
                                            div { style: "width: 28px; height: 40px; border-radius: 4px; overflow: hidden; background: #181b2c; display: flex; align-items: center; justify-content: center;",
                                                if let Some(src) = cover_src {
                                                    img {
                                                        src: "{src}",
                                                        style: "width: 100%; height: 100%; object-fit: cover;",
                                                    }
                                                } else {
                                                    span { style: "font-size: 13px;", "📘" }
                                                }
                                            }
                                        }
                                        td { style: "font-weight: 600;",
                                            if let Some((flag, lang_name)) = vellum_core::effective_book_language(b)
                                                .as_deref()
                                                .and_then(vellum_core::language_flag_and_name)
                                            {
                                                span {
                                                    title: "{lang_name}",
                                                    style: "margin-right: 6px; font-size: 13px;",
                                                    "{flag}"
                                                }
                                            }
                                            "{b.title}"
                                        }
                                        if *show_author.read() { td { style: "color: var(--text-secondary);", "{b.author}" } }
                                        if *show_series.read() { td { style: "color: var(--text-muted);", "{series_label}" } }
                                        if *show_formats.read() {
                                            td {
                                                span { class: "format-pill", "{fmts_label}" }
                                            }
                                        }
                                        if *show_tags.read() {
                                            td { style: "color: var(--text-muted); max-width: 180px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;", "{tags_label}" }
                                        }
                                        if *show_progress.read() {
                                            td {
                                                div { style: "display: flex; align-items: center; gap: 6px;",
                                                    div { style: "flex: 1; height: 5px; background: rgba(255,255,255,0.08); border-radius: 99px; overflow: hidden;",
                                                        div { style: "width: {b.progress_percent}%; height: 100%; background: var(--accent-primary);" }
                                                    }
                                                    span { style: "font-size: 11px; color: var(--text-muted);", "{b.progress_percent}%" }
                                                }
                                            }
                                        }
                                        if has_connected_device {
                                            td { style: "text-align: center;",
                                                if on_device_book_ids.contains(&b.id) {
                                                    span {
                                                        class: "format-pill",
                                                        style: "background: rgba(16, 185, 129, 0.2); color: #34d399; border: 1px solid rgba(16, 185, 129, 0.4);",
                                                        "📱 Oui"
                                                    }
                                                } else {
                                                    span { style: "color: var(--text-muted); font-size: 12px;", "—" }
                                                }
                                            }
                                        }
                                        td {
                                            style: "text-align: right;",
                                            onclick: move |e| e.stop_propagation(),
                                            div { style: "display: inline-flex; gap: 6px;",
                                                button {
                                                    class: "btn btn-secondary",
                                                    style: "padding: 4px 8px; font-size: 11px;",
                                                    title: translate(locale, "table.read_short"),
                                                    onclick: move |_| on_read.call(b_read.clone()),
                                                    "📖"
                                                }
                                                button {
                                                    class: "btn btn-secondary",
                                                    style: "padding: 4px 8px; font-size: 11px;",
                                                    title: translate(locale, "table.details_short"),
                                                    onclick: move |_| on_select.call(b_detail.clone()),
                                                    "ℹ️"
                                                }
                                                if let Some(dl_cb) = on_download {
                                                    button {
                                                        class: "btn btn-secondary",
                                                        style: "padding: 4px 8px; font-size: 11px; display: inline-flex; align-items: center;",
                                                        title: "Télécharger",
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
                    }
                }
                if cur_visible < total_books {
                    div {
                        style: "display: flex; justify-content: center; padding: 14px 0;",
                        button {
                            class: "btn btn-secondary",
                            style: "font-size: 12px;",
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
