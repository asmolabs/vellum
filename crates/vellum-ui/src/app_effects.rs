//! Effets réactifs globaux, raccourcis clavier, drag & drop et actions complémentaires du tiroir de détail.

use std::path::PathBuf;
use std::sync::Arc;

use dioxus::html::HasFileData;
use dioxus::prelude::*;
use vellum_core::book_service::BookService;
use vellum_core::litestream_service::LitestreamStatus;
use vellum_core::{
    translate, translate_fmt, CustomColumnService, Locale, PolishOptions, SeriesSuggestion,
};
use vellum_domain::{Book, VirtualLibrary};

use crate::app_actions;
use crate::library_logic;
use crate::state::{FilterStatus, ReaderSession, SortOption, ViewMode};

#[derive(Clone)]
pub(crate) struct KeyboardNavContext {
    pub books: Signal<Vec<Book>>,
    pub virtual_libraries: Signal<Vec<VirtualLibrary>>,
    pub active_virtual_library_id: Signal<Option<String>>,
    pub current_filter: Signal<FilterStatus>,
    pub current_sort: Signal<SortOption>,
    pub selected_tag: Signal<Option<String>>,
    pub selected_series: Signal<Option<String>>,
    pub search_query: Signal<String>,
    pub active_reader: Signal<Option<ReaderSession>>,
    pub focused_book_id: Signal<Option<String>>,
    pub selected_book: Signal<Option<Book>>,
    pub quick_view_book: Signal<Option<Book>>,
    pub palette_open: Signal<bool>,
    pub upload_open: Signal<bool>,
    pub shortcuts_open: Signal<bool>,
    pub settings_open: Signal<bool>,
    pub bulk_edit_open: Signal<bool>,
    pub bulk_convert_open: Signal<bool>,
    pub bulk_regex_open: Signal<bool>,
    pub bracket_series_open: Signal<bool>,
    pub bracket_titles_open: Signal<bool>,
    pub content_search_open: Signal<bool>,
    pub import_rules_open: Signal<bool>,
    pub news_recipes_open: Signal<bool>,
    pub audit_open: Signal<bool>,
    pub stats_open: Signal<bool>,
    pub translating_book: Signal<Option<Book>>,
    pub epub_editing_book: Signal<Option<Book>>,
    pub pending_series_suggestion: Signal<Option<SeriesSuggestion>>,
    pub pending_confirm: Signal<Option<crate::components::ConfirmRequest>>,
    pub calibre_import_path: Signal<Option<PathBuf>>,
    pub on_read: EventHandler<Book>,
}

pub(crate) struct DetailExtraHandlers {
    pub on_export_notes_md: EventHandler<String>,
    pub on_polish_epub: EventHandler<String>,
    pub on_save_custom_value: EventHandler<(String, String, String)>,
}

/// Observe l'arrivée près du bas de la liste pour charger les lots suivants de façon fluide, sans à-coups ni re-rendus intempestifs.
pub(crate) fn use_infinite_scroll_observer(
    mut visible_count: Signal<usize>,
    filtered_books: Memo<Vec<Book>>,
    collapse_series: Signal<bool>,
) {
    use_effect(move || {
        let mut eval = document::eval(
            r"
            const scroller = document.getElementById('vellum-library-scroll');
            if (!scroller) return;
            let loading = false;
            const check = () => {
                if (loading) return;
                const distanceToBottom = scroller.scrollHeight - (scroller.scrollTop + scroller.clientHeight);
                if (distanceToBottom < 800) {
                    loading = true;
                    dioxus.send('load_more');
                    setTimeout(() => { loading = false; }, 150);
                }
            };
            scroller.addEventListener('scroll', check, { passive: true });
            check();
        ",
        );
        spawn(async move {
            while let Ok(msg) = eval.recv::<String>().await {
                if msg == "load_more" {
                    let total_count = filtered_books.peek().len();
                    let is_virtualized = !*collapse_series.peek()
                        && total_count > library_logic::GRID_VIRTUALIZE_THRESHOLD;
                    if !is_virtualized {
                        let cur = *visible_count.peek();
                        if cur < total_count {
                            visible_count.set((cur + 80).min(total_count));
                        }
                    }
                }
            }
        });
    });
}

/// Mesure en continu la grille de couvertures (colonnes réelles, pas d'une rangée, défilement)
/// pour n'afficher que les rangées visibles, sans boucle de rétroaction DOM ni re-rendu à chaque pixel.
pub(crate) fn use_grid_metrics(
    mut metrics: Signal<Option<library_logic::GridMetrics>>,
    view_mode: Signal<ViewMode>,
    grid_card_size: Signal<u32>,
    grid_show_labels: Signal<bool>,
    collapse_series: Signal<bool>,
    filtered_books: Memo<Vec<Book>>,
) {
    use_effect(move || {
        let mut eval = document::eval(
            r"
            let pending = false;
            let lastGeomKey = '';
            let cachedRowPx = 0;
            let lastSentKey = '';
            const measure = () => {
                pending = false;
                const scroller = document.getElementById('vellum-library-scroll');
                const grid = document.getElementById('vellum-books-grid');
                if (!scroller || !grid) return;
                const card = grid.querySelector(':scope > .book-card');
                if (!card) return;
                const style = getComputedStyle(grid);
                const cols = Math.max(1, style.gridTemplateColumns.split(' ').filter(Boolean).length);
                const gap = parseFloat(style.rowGap) || 0;
                const cardW = Math.round(card.offsetWidth);
                const hasMeta = !!card.querySelector('.book-card-meta');
                const geomKey = `${cols}:${cardW}:${hasMeta ? 1 : 0}:${Math.round(gap)}`;
                if (geomKey !== lastGeomKey || cachedRowPx <= 0) {
                    const cardH = Math.round(card.getBoundingClientRect().height);
                    if (cardH <= 0) return;
                    cachedRowPx = Math.round(cardH + gap);
                    lastGeomKey = geomKey;
                }
                const gridTop = grid.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
                const scrollPx = scroller.scrollTop - gridTop;
                const viewportPx = scroller.clientHeight;
                const firstRow = Math.max(0, Math.floor(scrollPx / cachedRowPx));
                const visRows = Math.ceil(Math.max(viewportPx, cachedRowPx) / cachedRowPx) + 1;
                const sendKey = `${cols}:${cachedRowPx}:${firstRow}:${visRows}`;
                if (sendKey === lastSentKey) return;
                lastSentKey = sendKey;
                dioxus.send(JSON.stringify({
                    cols,
                    row_px: cachedRowPx,
                    scroll_px: scrollPx,
                    viewport_px: viewportPx,
                }));
            };
            const schedule = () => { if (!pending) { pending = true; requestAnimationFrame(measure); } };
            window.__vellumScheduleGridMeasure = () => {
                lastGeomKey = '';
                lastSentKey = '';
                schedule();
            };
            const attach = () => {
                const scroller = document.getElementById('vellum-library-scroll');
                if (!scroller) { setTimeout(attach, 300); return; }
                scroller.addEventListener('scroll', schedule, { passive: true });
                window.addEventListener('resize', () => { lastGeomKey = ''; lastSentKey = ''; schedule(); });
                if (typeof ResizeObserver !== 'undefined') {
                    new ResizeObserver(() => { lastGeomKey = ''; lastSentKey = ''; schedule(); }).observe(scroller);
                }
                schedule();
            };
            attach();
        ",
        );
        spawn(async move {
            while let Ok(raw) = eval.recv::<String>().await {
                if let Ok(m) = serde_json::from_str::<library_logic::GridMetrics>(&raw) {
                    let unchanged = metrics
                        .peek()
                        .as_ref()
                        .is_some_and(|prev| library_logic::same_grid_window(prev, &m));
                    if !unchanged {
                        metrics.set(Some(m));
                    }
                }
            }
        });
    });

    use_effect(move || {
        let _vm = *view_mode.read();
        let _sz = *grid_card_size.read();
        let _lbl = *grid_show_labels.read();
        let _col = *collapse_series.read();
        let _len = filtered_books.read().len();
        let _ = document::eval(
            "if (window.__vellumScheduleGridMeasure) window.__vellumScheduleGridMeasure();",
        );
    });
}

fn current_filtered(ctx: &KeyboardNavContext) -> Vec<Book> {
    let active_vl_query = ctx
        .active_virtual_library_id
        .peek()
        .as_ref()
        .and_then(|id| {
            ctx.virtual_libraries
                .peek()
                .iter()
                .find(|vl| &vl.id == id)
                .map(|vl| vl.query.clone())
        });
    library_logic::filter_and_sort_books(
        &ctx.books.peek(),
        *ctx.current_filter.peek(),
        *ctx.current_sort.peek(),
        ctx.selected_tag.peek().as_deref(),
        ctx.selected_series.peek().as_deref(),
        &ctx.search_query.peek(),
        active_vl_query.as_deref(),
    )
}

fn active_book(ctx: &KeyboardNavContext, list: &[Book]) -> Option<Book> {
    let cur_focused = ctx.focused_book_id.peek();
    let sel_book = ctx.selected_book.peek();
    let target_id = cur_focused
        .as_deref()
        .or_else(|| sel_book.as_ref().map(|b| b.id.as_str()));
    library_logic::resolve_active_index(list, target_id).and_then(|i| list.get(i).cloned())
}

/// Single Escape stack: closes only the topmost overlay (confirmation dialogs first).
fn close_top_overlay(ctx: &mut KeyboardNavContext) {
    if ctx.pending_confirm.peek().is_some() {
        ctx.pending_confirm.set(None);
    } else if ctx.calibre_import_path.peek().is_some() {
        ctx.calibre_import_path.set(None);
    } else if ctx.pending_series_suggestion.peek().is_some() {
        ctx.pending_series_suggestion.set(None);
    } else if *ctx.shortcuts_open.peek() {
        ctx.shortcuts_open.set(false);
    } else if *ctx.upload_open.peek() {
        ctx.upload_open.set(false);
    } else if ctx.quick_view_book.peek().is_some() {
        ctx.quick_view_book.set(None);
    } else if *ctx.palette_open.peek() {
        ctx.palette_open.set(false);
    } else if *ctx.bulk_convert_open.peek() {
        ctx.bulk_convert_open.set(false);
    } else if *ctx.bulk_edit_open.peek() {
        ctx.bulk_edit_open.set(false);
    } else if *ctx.bulk_regex_open.peek() {
        ctx.bulk_regex_open.set(false);
    } else if *ctx.bracket_series_open.peek() {
        ctx.bracket_series_open.set(false);
    } else if *ctx.bracket_titles_open.peek() {
        ctx.bracket_titles_open.set(false);
    } else if *ctx.settings_open.peek() {
        ctx.settings_open.set(false);
    } else if *ctx.audit_open.peek() {
        ctx.audit_open.set(false);
    } else if *ctx.stats_open.peek() {
        ctx.stats_open.set(false);
    } else if *ctx.content_search_open.peek() {
        ctx.content_search_open.set(false);
    } else if *ctx.import_rules_open.peek() {
        ctx.import_rules_open.set(false);
    } else if *ctx.news_recipes_open.peek() {
        ctx.news_recipes_open.set(false);
    } else if ctx.epub_editing_book.peek().is_some() {
        ctx.epub_editing_book.set(None);
    } else if ctx.translating_book.peek().is_some() {
        ctx.translating_book.set(None);
    } else if ctx.selected_book.peek().is_some() {
        ctx.selected_book.set(None);
    }
}

/// Accessibilité commune à toutes les fenêtres, sans dupliquer de code dans chaque composant :
/// - chaque panneau modal reçoit `role="dialog"` + `aria-modal`, le focus y entre à l'ouverture,
///   reste piégé (Tab / Maj+Tab) et revient à l'élément d'origine à la fermeture ;
/// - un bouton sans texte (icône seule) reçoit son `title` comme `aria-label`.
pub(crate) fn use_accessibility_enhancements() {
    use_effect(move || {
        document::eval(
            r#"
            if (window.__vellumA11y) return;
            window.__vellumA11y = true;
            const DIALOG = '.modal-card, .modal-content, .drawer-panel, .confirm-card, .palette-panel';
            const BACKDROP = '.drawer-backdrop, .modal-overlay, .modal-backdrop, .palette-overlay';
            const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
            const stack = [];
            let lastDownTarget = null;

            document.addEventListener('mousedown', (e) => {
              lastDownTarget = e.target;
            }, true);
            document.addEventListener('click', (e) => {
              if (e.target && e.target.matches && e.target.matches(BACKDROP) && lastDownTarget !== e.target) {
                e.stopImmediatePropagation();
                e.stopPropagation();
                e.preventDefault();
              }
              lastDownTarget = null;
            }, true);

            function labelIconButtons(root) {
              root.querySelectorAll('button:not([aria-label])').forEach((b) => {
                if (!b.textContent.trim() && b.title) b.setAttribute('aria-label', b.title);
              });
            }
            function openDialog(el) {
              if (el.dataset.a11yDialog) return;
              el.dataset.a11yDialog = '1';
              if (!el.getAttribute('role')) el.setAttribute('role', 'dialog');
              el.setAttribute('aria-modal', 'true');
              if (!el.hasAttribute('tabindex')) el.setAttribute('tabindex', '-1');
              const heading = el.querySelector('h1, h2, h3, .drawer-header');
              if (heading && !el.hasAttribute('aria-labelledby') && !el.hasAttribute('aria-label')) {
                heading.id = heading.id || 'dlg-' + Math.random().toString(36).slice(2);
                el.setAttribute('aria-labelledby', heading.id);
              }
              stack.push({ el, opener: document.activeElement });
              requestAnimationFrame(() => {
                if (el.contains(document.activeElement)) return;
                const target = el.querySelector('[autofocus]') || el.querySelector(FOCUSABLE) || el;
                target.focus({ preventScroll: true });
              });
            }
            function closeDialogs() {
              for (let i = stack.length - 1; i >= 0; i--) {
                if (!document.body.contains(stack[i].el)) {
                  const { opener } = stack.splice(i, 1)[0];
                  if (opener && document.body.contains(opener)) opener.focus({ preventScroll: true });
                }
              }
            }
            new MutationObserver(() => {
              document.querySelectorAll(DIALOG).forEach(openDialog);
              closeDialogs();
              labelIconButtons(document);
            }).observe(document.body, { childList: true, subtree: true });

            document.addEventListener('keydown', (e) => {
              if (e.key !== 'Tab' || stack.length === 0) return;
              const top = stack[stack.length - 1].el;
              const items = [...top.querySelectorAll(FOCUSABLE)].filter((n) => n.offsetParent !== null);
              if (items.length === 0) { e.preventDefault(); top.focus(); return; }
              const first = items[0], last = items[items.length - 1];
              if (!top.contains(document.activeElement)) { e.preventDefault(); first.focus(); }
              else if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
              else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
            }, true);
            labelIconButtons(document);
            "#,
        );
    });
}

/// Enregistre les raccourcis clavier globaux (`Cmd/Ctrl+K`, `Escape`, flèches, `Enter`, `Space`).
pub(crate) fn use_keyboard_shortcuts(ctx: KeyboardNavContext) {
    use_effect(move || {
        let mut ctx_spawn = ctx.clone();
        let mut eval = document::eval(
            r"
            window.addEventListener('keydown', (e) => {
                if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
                    e.preventDefault();
                    dioxus.send('toggle_palette');
                    return;
                }
                const tag = e.target?.tagName;
                const isEditable = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || e.target?.isContentEditable;
                if (e.key === 'Escape') {
                    dioxus.send('escape');
                    return;
                }
                if (isEditable) return;
                if (e.metaKey || e.ctrlKey || e.altKey) return;
                if (e.key === '?') {
                    e.preventDefault();
                    dioxus.send('toggle_shortcuts');
                    return;
                }
                if (e.shiftKey) return;
                if (window.getSelection && window.getSelection().toString().length > 0) return;
                if (document.querySelector('.reader-modal, .modal-backdrop, .modal-overlay, .palette-overlay')) return;
                if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
                    e.preventDefault();
                    dioxus.send('prev');
                } else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
                    e.preventDefault();
                    dioxus.send('next');
                } else if (e.key === 'Enter' && tag !== 'BUTTON' && tag !== 'A') {
                    e.preventDefault();
                    dioxus.send('open_reader');
                } else if (e.key === ' ' && tag !== 'BUTTON' && tag !== 'A') {
                    e.preventDefault();
                    dioxus.send('toggle_quick_view');
                } else if ((e.key === 'e' || e.key === 'E') && tag !== 'BUTTON' && tag !== 'A') {
                    e.preventDefault();
                    dioxus.send('toggle_detail');
                } else if ((e.key === 'i' || e.key === 'I') && tag !== 'BUTTON' && tag !== 'A') {
                    e.preventDefault();
                    dioxus.send('open_upload');
                }
            });
        ",
        );
        spawn(async move {
            while let Ok(cmd) = eval.recv::<String>().await {
                if ctx_spawn.active_reader.peek().is_some() {
                    continue;
                }
                match cmd.as_str() {
                    "toggle_palette" => {
                        let cur = *ctx_spawn.palette_open.peek();
                        ctx_spawn.palette_open.set(!cur);
                    }
                    "escape" => close_top_overlay(&mut ctx_spawn),
                    "prev" | "next" => {
                        let delta = if cmd == "prev" { -1 } else { 1 };
                        let list = current_filtered(&ctx_spawn);
                        let next_id = {
                            let cur_focused = ctx_spawn.focused_book_id.peek();
                            let sel_book = ctx_spawn.selected_book.peek();
                            let fallback_id = cur_focused
                                .as_deref()
                                .or_else(|| sel_book.as_ref().map(|b| b.id.as_str()));
                            library_logic::next_focused_book_id(&list, fallback_id, delta)
                        };
                        if let Some(ref id) = next_id {
                            ctx_spawn.focused_book_id.set(Some(id.clone()));
                            if ctx_spawn.selected_book.peek().is_some() {
                                if let Some(b) = list.iter().find(|b| &b.id == id).cloned() {
                                    ctx_spawn.selected_book.set(Some(b));
                                }
                            }
                        }
                    }
                    "open_reader" => {
                        let list = current_filtered(&ctx_spawn);
                        if let Some(book) = active_book(&ctx_spawn, &list) {
                            ctx_spawn.focused_book_id.set(Some(book.id.clone()));
                            ctx_spawn.on_read.call(book);
                        }
                    }
                    "toggle_shortcuts" => {
                        let cur = *ctx_spawn.shortcuts_open.peek();
                        ctx_spawn.shortcuts_open.set(!cur);
                    }
                    "open_upload" => {
                        ctx_spawn.upload_open.set(true);
                    }
                    "toggle_quick_view" => {
                        let list = current_filtered(&ctx_spawn);
                        if let Some(book) = active_book(&ctx_spawn, &list) {
                            ctx_spawn.focused_book_id.set(Some(book.id.clone()));
                            let already_open = ctx_spawn
                                .quick_view_book
                                .peek()
                                .as_ref()
                                .is_some_and(|b| b.id == book.id);
                            if already_open {
                                ctx_spawn.quick_view_book.set(None);
                            } else {
                                ctx_spawn.quick_view_book.set(Some(book));
                            }
                        }
                    }
                    "toggle_detail" => {
                        let list = current_filtered(&ctx_spawn);
                        if let Some(book) = active_book(&ctx_spawn, &list) {
                            ctx_spawn.focused_book_id.set(Some(book.id.clone()));
                            let already_open = ctx_spawn
                                .selected_book
                                .peek()
                                .as_ref()
                                .is_some_and(|b| b.id == book.id);
                            if already_open {
                                ctx_spawn.selected_book.set(None);
                            } else {
                                ctx_spawn.selected_book.set(Some(book));
                            }
                        }
                    }
                    _ => {}
                }
            }
        });
    });
}

/// Gère l'événement `keydown` sur le conteneur principal. `Escape` et `Cmd/Ctrl+K` sont traités
/// une seule fois par l'écouteur global (`use_keyboard_shortcuts`, pile d'Échap) : ici on se contente
/// d'empêcher le comportement par défaut du navigateur pour `Cmd/Ctrl+K`.
pub(crate) fn handle_container_keydown(evt: KeyboardEvent, _ctx: KeyboardNavContext) {
    if (evt.modifiers().meta() || evt.modifiers().ctrl())
        && matches!(evt.key(), Key::Character(ref c) if c.eq_ignore_ascii_case("k"))
    {
        evt.prevent_default();
    }
}

pub(crate) struct DropHandlerContext {
    pub book_service: Arc<BookService>,
    pub is_dragging_files: Signal<bool>,
    pub ui_locale: Signal<Locale>,
    pub import_activity: Signal<Option<String>>,
    pub toast_msg: Signal<Option<(String, bool)>>,
    pub pending_duplicate_imports: Signal<Vec<crate::state::PendingDuplicateImport>>,
    pub pending_series_suggestion: Signal<Option<SeriesSuggestion>>,
    pub on_refresh: EventHandler<()>,
}

/// Construit le gestionnaire d'import par glisser-déposer.
pub(crate) fn build_drop_handler(mut ctx: DropHandlerContext) -> EventHandler<DragEvent> {
    EventHandler::new(move |evt: DragEvent| {
        evt.prevent_default();
        ctx.is_dragging_files.set(false);
        let paths: Vec<PathBuf> = evt.files().into_iter().map(|f| f.path()).collect();
        if !paths.is_empty() {
            let bs_task = ctx.book_service.clone();
            let loc = *ctx.ui_locale.read();
            let first_name = paths
                .first()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("ebook")
                .to_string();
            let total = paths.len();
            let mut activity = ctx.import_activity;
            let mut pending_dups = ctx.pending_duplicate_imports;
            let mut pending_sugg = ctx.pending_series_suggestion;
            let toast_msg = ctx.toast_msg;
            let on_refresh = ctx.on_refresh;
            let ui_locale = ctx.ui_locale;
            activity.set(Some(app_actions::format_import_step(
                loc,
                &app_actions::ImportProgressStep::ImportingFile {
                    done: 1,
                    total,
                    filename: first_name,
                },
            )));
            spawn(async move {
                let (progress_tx, mut progress_rx) =
                    tokio::sync::mpsc::unbounded_channel::<app_actions::ImportProgressStep>();
                let mut activity_rx = activity;
                spawn(async move {
                    while let Some(step) = progress_rx.recv().await {
                        activity_rx.set(Some(app_actions::format_import_step(loc, &step)));
                    }
                });
                let (ok_count, err_count, _, _, dups, suggestion) =
                    tokio::task::spawn_blocking(move || {
                        app_actions::import_paths_with_duplicate_check(
                            &bs_task,
                            paths,
                            Some(&progress_tx),
                        )
                    })
                    .await
                    .unwrap_or((
                        0,
                        1,
                        String::new(),
                        String::new(),
                        Vec::new(),
                        None,
                    ));
                activity.set(None);
                if ok_count > 0 {
                    on_refresh.call(());
                }
                if let Some(s) = suggestion {
                    pending_sugg.set(Some(s));
                }
                if !dups.is_empty() {
                    let mut cur = pending_dups.read().clone();
                    cur.extend(dups);
                    pending_dups.set(cur);
                }
                let loc = *ui_locale.read();
                if err_count == 0 && ok_count > 0 {
                    app_actions::show_toast(
                        toast_msg,
                        translate_fmt(loc, "toolbar.drop_ok", &[("count", &ok_count.to_string())]),
                        true,
                    );
                } else {
                    app_actions::show_toast(
                        toast_msg,
                        translate_fmt(
                            loc,
                            "toolbar.drop_partial",
                            &[
                                ("ok", &ok_count.to_string()),
                                ("err", &err_count.to_string()),
                            ],
                        ),
                        false,
                    );
                }
            });
        }
    })
}

/// Retourne le libellé localisé du statut Litestream.
pub(crate) fn litestream_status_label(locale: Locale, status: LitestreamStatus) -> String {
    translate(
        locale,
        match status {
            LitestreamStatus::Running => "litestream.running",
            LitestreamStatus::Stopped => "litestream.stopped",
            LitestreamStatus::Disabled => "litestream.disabled",
            LitestreamStatus::BinaryNotFound => "litestream.binary_not_found",
            LitestreamStatus::Error => "litestream.error",
        },
    )
    .to_string()
}

/// Construit les actions secondaires du tiroir de détail (export notes Markdown, polish EPUB, colonnes custom).
pub(crate) fn build_detail_extra_handlers(
    book_service: Arc<BookService>,
    custom_column_service: Arc<CustomColumnService>,
    ui_locale: Signal<Locale>,
    toast_msg: Signal<Option<(String, bool)>>,
) -> DetailExtraHandlers {
    let bs_notes = book_service.clone();
    let on_export_notes_md = EventHandler::new(move |b_id: String| {
        let locale = *ui_locale.read();
        if let Some(dest) = crate::platform::save_file(
            translate(locale, "actions.export_notes_title"),
            "notes.md",
            &[("Markdown", &["md"])],
        ) {
            match bs_notes.export_book_notes_markdown(&b_id, Some(&dest)) {
                Ok(_) => app_actions::show_toast(
                    toast_msg,
                    translate_fmt(
                        locale,
                        "actions.notes_exported",
                        &[("path", &dest.display().to_string())],
                    ),
                    true,
                ),
                Err(e) => app_actions::show_toast(
                    toast_msg,
                    translate_fmt(
                        locale,
                        "actions.notes_export_err",
                        &[("error", &e.to_string())],
                    ),
                    false,
                ),
            }
        }
    });

    let bs_polish = book_service;
    let on_polish_epub = EventHandler::new(move |b_id: String| {
        let locale = *ui_locale.read();
        match bs_polish.polish_book(&b_id, PolishOptions::default()) {
            Ok(report) => app_actions::show_toast(
                toast_msg,
                translate_fmt(
                    locale,
                    "actions.polish_ok",
                    &[
                        ("meta", &report.metadata_updated.to_string()),
                        ("cover", &report.cover_embedded.to_string()),
                        ("chapters", &report.chapters_smartened.to_string()),
                        ("toc", &report.toc_rebuilt.to_string()),
                    ],
                ),
                true,
            ),
            Err(e) => app_actions::show_toast(
                toast_msg,
                translate_fmt(locale, "actions.polish_err", &[("error", &e.to_string())]),
                false,
            ),
        }
    });

    let on_save_custom_value =
        EventHandler::new(move |(b_id, key, val): (String, String, String)| {
            let locale = *ui_locale.read();
            if let Err(e) = custom_column_service.set_book_value(&b_id, &key, &val) {
                app_actions::show_toast(
                    toast_msg,
                    translate_fmt(
                        locale,
                        "actions.custom_column_err",
                        &[("key", &key), ("error", &e.to_string())],
                    ),
                    false,
                );
            }
        });

    DetailExtraHandlers {
        on_export_notes_md,
        on_polish_epub,
        on_save_custom_value,
    }
}
