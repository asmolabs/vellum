use dioxus::prelude::*;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use vellum_core::{
    effective_book_language, language_flag_and_name, parse_bracket_series, translate,
    translate_fmt, ConnectedDevice, DeviceComparison, DeviceService, DeviceSortOption, Locale,
    TransferFilter,
};
use vellum_domain::{Book, BookFormat, DeviceBookInfo, DeviceKind};

use crate::components::{BookCard, IconKind, LucideIcon};
use crate::cover_cache::resolve_cover_src;

struct SyncViewEntry {
    book: Book,
    rel_path: Option<PathBuf>,
    device_filename: Option<String>,
    has_vellum_book: bool,
    on_device: bool,
}

fn device_entry_to_view(d: &DeviceBookInfo, matched: Option<&Book>) -> SyncViewEntry {
    if let Some(mb) = matched {
        let mut b = mb.clone();
        if let Some(dev_pct) = d.progress_percent {
            if dev_pct > b.progress_percent {
                b.progress_percent = dev_pct;
            }
            if dev_pct >= 99.0 {
                b.is_finished = true;
            }
        }
        SyncViewEntry {
            book: b,
            rel_path: Some(d.relative_path.clone()),
            device_filename: Some(d.filename.clone()),
            has_vellum_book: true,
            on_device: true,
        }
    } else {
        let mut b = Book::new(&d.title, &d.author);
        b.id = format!("dev:{}", d.relative_path.to_string_lossy());
        if let Some((s, idx, lang)) = parse_bracket_series(&d.title) {
            b.series = Some(s);
            b.series_index = idx;
            b.language = lang.and_then(|l| vellum_domain::normalize_language_code(&l));
        }
        if b.language.is_none() {
            b.language = vellum_domain::detect_language_from_text(&d.title);
        }
        let pct = d.progress_percent.unwrap_or(0.0);
        b.progress_percent = pct;
        b.is_finished = pct >= 99.0;
        b.add_format(BookFormat::new(
            d.format.clone(),
            d.filename.clone(),
            d.relative_path.to_string_lossy().to_string(),
            d.file_size,
        ));
        SyncViewEntry {
            book: b,
            rel_path: Some(d.relative_path.clone()),
            device_filename: Some(d.filename.clone()),
            has_vellum_book: false,
            on_device: true,
        }
    }
}

#[component]
pub fn DeviceManagerModal(
    locale: Locale,
    device_service: Arc<DeviceService>,
    connected_devices: Signal<Vec<ConnectedDevice>>,
    #[props(default = false)] embedded: bool,
    on_close: EventHandler<()>,
    on_updated: EventHandler<()>,
    #[props(default)] on_select_book: Option<EventHandler<Book>>,
    #[props(default)] on_read_book: Option<EventHandler<Book>>,
) -> Element {
    let devs = connected_devices.read().clone();
    let initial_kind = devs.first().map_or(DeviceKind::Generic, |d| d.kind);

    let mut selected_kind = use_signal(|| initial_kind);
    let mut user_picked_kind = use_signal(|| false);
    let mut target_format = use_signal(|| "auto".to_string());
    let mut naming_template = use_signal(|| {
        device_service
            .get_device_naming_template(initial_kind)
            .unwrap_or_else(|_| vellum_domain::DEFAULT_NAMING_TEMPLATE.to_string())
    });
    let mut custom_mount = use_signal(|| None::<PathBuf>);
    let mut comparison = use_signal(|| None::<DeviceComparison>);
    let mut is_loading = use_signal(|| false);
    let mut is_transferring = use_signal(|| false);
    let mut is_importing = use_signal(|| false);
    let mut is_ejecting = use_signal(|| false);
    let mut is_syncing_progress = use_signal(|| false);
    let mut is_deleting = use_signal(|| false);
    let mut is_replacing = use_signal(|| false);
    let mut pending_device_delete = use_signal(|| None::<Vec<PathBuf>>);
    let mut pending_device_replace = use_signal(|| None::<Vec<PathBuf>>);
    let mut error_msg = use_signal(|| None::<String>);
    let mut success_msg = use_signal(|| None::<String>);
    let mut active_tab = use_signal(|| 0_usize); // 0: To Transfer, 1: On Device, 2: Only On Device, 3: To Replace
    let mut search_query = use_signal(String::new);
    let mut filter_series = use_signal(String::new);
    let mut filter_author = use_signal(String::new);
    let mut filter_tag = use_signal(String::new);
    let mut filter_format = use_signal(String::new);
    let mut filter_language = use_signal(String::new);
    let mut filter_status = use_signal(|| "all".to_string());
    let mut filter_min_rating = use_signal(|| None::<i32>);
    let mut current_sort = use_signal(|| DeviceSortOption::RecentAdded);
    let mut is_grid_view = use_signal(|| false);
    let mut grid_card_size = use_signal(|| 154_u32);
    let mut grid_show_labels = use_signal(|| true);
    let mut filter_open = use_signal(|| false);
    let mut display_open = use_signal(|| false);
    let mut cols_open = use_signal(|| false);
    let show_author = use_signal(|| true);
    let show_series = use_signal(|| true);
    let show_formats = use_signal(|| true);
    let show_tags = use_signal(|| true);
    let show_progress = use_signal(|| true);
    let mut visible_limit = use_signal(|| 250_usize);
    let mut batch_size = use_signal(|| 1000_usize); // 0 = All
    let mut selected_transfer_ids = use_signal(HashSet::<String>::new);
    let mut selected_outdated_paths = use_signal(HashSet::<PathBuf>::new);
    let mut selected_on_device_paths = use_signal(HashSet::<PathBuf>::new);
    let mut selected_import_paths = use_signal(HashSet::<PathBuf>::new);

    let load_comparison = use_callback({
        let ds = device_service.clone();
        let mut connected_devices = connected_devices;
        move |()| {
            let ds_detect = ds.clone();
            let custom = custom_mount.peek().clone();
            is_loading.set(true);
            error_msg.set(None);
            let ds_task = ds.clone();
            spawn(async move {
                // Re-detect connected devices so hot-plugged eReaders are picked up
                if let Ok(devs) =
                    tokio::task::spawn_blocking(move || ds_detect.detect_connected_devices()).await
                {
                    if *connected_devices.peek() != devs {
                        connected_devices.set(devs.clone());
                    }
                    if custom.is_none() && !*user_picked_kind.peek() {
                        if let Some(first) = devs.first() {
                            if *selected_kind.peek() != first.kind {
                                selected_kind.set(first.kind);
                                if let Ok(tpl) = ds_task.get_device_naming_template(first.kind) {
                                    naming_template.set(tpl);
                                }
                            }
                        }
                    }
                }
                let kind = *selected_kind.peek();
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.compare_device(kind, custom.as_deref())
                })
                .await;
                is_loading.set(false);
                match res {
                    Ok(Ok(comp)) => {
                        let limit = *batch_size.peek();
                        let all_to_transfer: HashSet<String> = if limit == 0 {
                            comp.in_vellum_not_on_device
                                .iter()
                                .map(|b| b.id.clone())
                                .collect()
                        } else {
                            comp.in_vellum_not_on_device
                                .iter()
                                .take(limit)
                                .map(|b| b.id.clone())
                                .collect()
                        };
                        selected_transfer_ids.set(all_to_transfer);

                        let all_outdated: HashSet<PathBuf> = comp
                            .outdated_on_device
                            .iter()
                            .map(|d| d.relative_path.clone())
                            .collect();
                        selected_outdated_paths.set(all_outdated);

                        let all_to_import: HashSet<PathBuf> = comp
                            .on_device_not_in_vellum
                            .iter()
                            .map(|d| d.relative_path.clone())
                            .collect();
                        selected_import_paths.set(all_to_import);

                        if *active_tab.peek() == 0
                            && comp.in_vellum_not_on_device.is_empty()
                            && !comp.outdated_on_device.is_empty()
                        {
                            active_tab.set(3);
                        }

                        comparison.set(Some(comp));
                    }
                    Ok(Err(e)) => {
                        comparison.set(None);
                        error_msg.set(Some(e.to_string()));
                    }
                    Err(e) => {
                        comparison.set(None);
                        error_msg.set(Some(e.to_string()));
                    }
                }
            });
        }
    });

    // Chargement initial
    use_effect(move || {
        load_comparison.call(());
    });

    let do_transfer = use_callback({
        let ds = device_service.clone();
        move |()| {
            let kind = *selected_kind.peek();
            let custom = custom_mount.peek().clone();
            let fmt_sel = target_format.peek().clone();
            let fmt_opt = if fmt_sel == "auto" {
                None
            } else {
                Some(fmt_sel)
            };
            let ids: Vec<String> = selected_transfer_ids.peek().iter().cloned().collect();
            if ids.is_empty() {
                return;
            }
            is_transferring.set(true);
            error_msg.set(None);
            success_msg.set(None);
            let ds_task = ds.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.export_books_batch_with_format(
                        &ids,
                        kind,
                        custom.as_deref(),
                        fmt_opt.as_deref(),
                    )
                })
                .await;
                is_transferring.set(false);
                match res {
                    Ok(Ok(count)) => {
                        success_msg.set(Some(translate_fmt(
                            locale,
                            "device_manager.transfer_success",
                            &[("count", &count.to_string())],
                        )));
                        if kind != DeviceKind::Kindle {
                            load_comparison.call(());
                        }
                        on_updated.call(());
                    }
                    Ok(Err(e)) => {
                        error_msg.set(Some(e.to_string()));
                    }
                    Err(e) => {
                        error_msg.set(Some(e.to_string()));
                    }
                }
            });
        }
    });

    let do_import = use_callback({
        let ds = device_service.clone();
        move |()| {
            let kind = *selected_kind.peek();
            let custom = custom_mount.peek().clone();
            let paths: Vec<PathBuf> = selected_import_paths.peek().iter().cloned().collect();
            if paths.is_empty() {
                return;
            }
            is_importing.set(true);
            error_msg.set(None);
            success_msg.set(None);
            let ds_task = ds.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.import_device_books_batch(&paths, kind, custom.as_deref())
                })
                .await;
                is_importing.set(false);
                match res {
                    Ok(Ok(imported)) => {
                        success_msg.set(Some(translate_fmt(
                            locale,
                            "device_manager.import_success",
                            &[("count", &imported.len().to_string())],
                        )));
                        load_comparison.call(());
                        on_updated.call(());
                    }
                    Ok(Err(e)) => {
                        error_msg.set(Some(e.to_string()));
                    }
                    Err(e) => {
                        error_msg.set(Some(e.to_string()));
                    }
                }
            });
        }
    });

    let do_eject = use_callback({
        let ds = device_service.clone();
        let mut connected_devices = connected_devices;
        move |()| {
            let kind = *selected_kind.peek();
            let custom = custom_mount.peek().clone();
            is_ejecting.set(true);
            error_msg.set(None);
            success_msg.set(None);
            let ds_task = ds.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    let ej = ds_task.eject_device(kind, custom.as_deref());
                    let devs = ds_task.detect_connected_devices();
                    (ej, devs)
                })
                .await;
                is_ejecting.set(false);
                match res {
                    Ok((Ok(()), devs)) => {
                        connected_devices.set(devs);
                        comparison.set(None);
                        custom_mount.set(None);
                        success_msg.set(Some(
                            translate(locale, "device_manager.eject_success").to_string(),
                        ));
                    }
                    Ok((Err(e), _)) => error_msg.set(Some(e.to_string())),
                    Err(e) => error_msg.set(Some(e.to_string())),
                }
            });
        }
    });

    let do_sync_progress = use_callback({
        let ds = device_service.clone();
        move |()| {
            let kind = *selected_kind.peek();
            let custom = custom_mount.peek().clone();
            is_syncing_progress.set(true);
            error_msg.set(None);
            success_msg.set(None);
            let ds_task = ds.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.sync_reading_progress_with_count(kind, custom.as_deref())
                })
                .await;
                is_syncing_progress.set(false);
                match res {
                    Ok(Ok((states, updated))) => {
                        on_updated.call(());
                        success_msg.set(Some(translate_fmt(
                            locale,
                            "device_manager.sync_progress_success",
                            &[
                                ("updated", &updated.to_string()),
                                ("total", &states.len().to_string()),
                            ],
                        )));
                    }
                    Ok(Err(e)) => error_msg.set(Some(e.to_string())),
                    Err(e) => error_msg.set(Some(e.to_string())),
                }
            });
        }
    });

    let do_delete = use_callback({
        let ds = device_service.clone();
        move |paths: Vec<PathBuf>| {
            if paths.is_empty() {
                return;
            }
            let kind = *selected_kind.peek();
            let custom = custom_mount.peek().clone();
            is_deleting.set(true);
            error_msg.set(None);
            success_msg.set(None);
            let ds_task = ds.clone();
            let paths_for_filter = paths.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.delete_device_books_batch(&paths, kind, custom.as_deref())
                })
                .await;
                is_deleting.set(false);
                match res {
                    Ok(Ok(count)) => {
                        let requested = paths_for_filter.len();
                        let deleted_set: HashSet<PathBuf> = paths_for_filter.into_iter().collect();
                        let maybe_comp = comparison.read().clone();
                        if let Some(mut comp) = maybe_comp {
                            comp.present_on_device
                                .retain(|d| !deleted_set.contains(&d.relative_path));
                            comp.outdated_on_device
                                .retain(|d| !deleted_set.contains(&d.relative_path));
                            comp.on_device_not_in_vellum
                                .retain(|d| !deleted_set.contains(&d.relative_path));
                            comp.device.book_count =
                                comp.present_on_device.len() + comp.on_device_not_in_vellum.len();
                            comparison.set(Some(comp));
                        }
                        selected_on_device_paths.set(HashSet::new());
                        selected_outdated_paths.set(HashSet::new());
                        selected_import_paths.set(HashSet::new());
                        if count < requested {
                            error_msg.set(Some(translate_fmt(
                                locale,
                                "device_manager.delete_partial",
                                &[
                                    ("count", &count.to_string()),
                                    ("failed", &(requested - count).to_string()),
                                ],
                            )));
                        } else {
                            success_msg.set(Some(translate_fmt(
                                locale,
                                "device_manager.delete_success",
                                &[("count", &count.to_string())],
                            )));
                        }
                        on_updated.call(());
                    }
                    Ok(Err(e)) => error_msg.set(Some(e.to_string())),
                    Err(e) => error_msg.set(Some(e.to_string())),
                }
            });
        }
    });

    let do_replace = use_callback({
        let ds = device_service.clone();
        move |paths: Vec<PathBuf>| {
            if paths.is_empty() {
                return;
            }
            let kind = *selected_kind.peek();
            let custom = custom_mount.peek().clone();
            let fmt_sel = target_format.peek().clone();
            let fmt_opt = if fmt_sel == "auto" {
                None
            } else {
                Some(fmt_sel)
            };
            is_replacing.set(true);
            error_msg.set(None);
            success_msg.set(None);
            let ds_task = ds.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.replace_device_books_batch(
                        &paths,
                        kind,
                        custom.as_deref(),
                        fmt_opt.as_deref(),
                    )
                })
                .await;
                is_replacing.set(false);
                match res {
                    Ok(Ok(count)) => {
                        selected_on_device_paths.set(HashSet::new());
                        selected_outdated_paths.set(HashSet::new());
                        success_msg.set(Some(translate_fmt(
                            locale,
                            "device_manager.replace_success",
                            &[("count", &count.to_string())],
                        )));
                        if kind != DeviceKind::Kindle {
                            load_comparison.call(());
                        }
                        on_updated.call(());
                    }
                    Ok(Err(e)) => error_msg.set(Some(e.to_string())),
                    Err(e) => error_msg.set(Some(e.to_string())),
                }
            });
        }
    });

    let cur_comp = comparison.read().clone();

    let device_confirm = pending_device_delete
        .read()
        .clone()
        .map(|paths| {
            let count = paths.len().to_string();
            crate::components::ConfirmRequest {
                title: translate_fmt(locale, "confirm.device_delete_title", &[("count", &count)]),
                message: translate(locale, "confirm.device_delete_message").to_string(),
                confirm_label: translate(locale, "confirm.delete_action").to_string(),
                offer_delete_files: false,
                on_confirm: EventHandler::new(move |_| do_delete.call(paths.clone())),
            }
        })
        .or_else(|| {
            pending_device_replace.read().clone().map(|paths| {
                let count = paths.len().to_string();
                crate::components::ConfirmRequest {
                    title: translate_fmt(
                        locale,
                        "confirm.device_replace_title",
                        &[("count", &count)],
                    ),
                    message: translate(locale, "confirm.device_replace_message").to_string(),
                    confirm_label: translate(locale, "confirm.replace_action").to_string(),
                    offer_delete_files: false,
                    on_confirm: EventHandler::new(move |_| do_replace.call(paths.clone())),
                }
            })
        });

    rsx! {
        if let Some(request) = device_confirm {
            crate::components::ConfirmDialog {
                locale,
                request,
                on_close: move |_| {
                    pending_device_delete.set(None);
                    pending_device_replace.set(None);
                },
            }
        }
        div {
            class: if embedded { "" } else { "modal-backdrop" },
            class: if embedded { "stack flex-1 h-full min-h-0 w-full" } else { "" },
            onclick: move |_| {
                if !embedded {
                    on_close.call(());
                }
            },
            div {
                class: if embedded { "" } else { "modal-card" },
                class: if embedded {
                    "stack flex-1 w-full h-full min-h-0 overflow-hidden rounded-xl bg-surface border-line p-0"
                } else {
                    "stack max-w-980 w-94pct max-h-88vh overflow-hidden rounded-3xl bg-surface border-line shadow-20-40-35 p-0"
                },
                onclick: move |e| e.stop_propagation(),

                // Header
                div {
                    class: "row border-b-line justify-between bg-surface-elevated py-20 px-24",
                    div { class: "row gap-12",
                        span {
                            class: "w-40 h-40 rounded-card bg-accent-glow text-accent inline-flex items-center justify-center",
                            LucideIcon { kind: IconKind::BookOpen, size: 22 }
                        }
                        div {
                            h2 { class: "fs-lg-plus font-bold text-primary mx-0 mt-0 mb-3",
                                {translate(locale, "device_manager.title")}
                            }
                            p { class: "fs-sm muted m-0",
                                {translate(locale, "device_manager.subtitle")}
                            }
                        }
                    }
                    button {
                        class: "btn-icon row w-32 h-32 rounded-lg border-0 bg-transparent pointer muted justify-center",
                        onclick: move |_| on_close.call(()),
                        LucideIcon { kind: IconKind::X, size: 18 }
                    }
                }

                // Device selector & Controls bar
                div {
                    class: "row bg-sidebar border-b-line justify-between flex-wrap gap-12 py-12 px-24",
                    div { class: "row gap-10",
                        span { class: "fs-md font-semibold text-secondary",
                            {translate(locale, "device_manager.connected")}
                        }
                        select {
                            class: "input-field fs-md font-medium rounded-lg bg-surface text-primary border-line pointer py-5 px-12",
                            value: selected_kind.read().as_str(),
                            onchange: {
                                let ds_tpl = device_service.clone();
                                move |evt: FormEvent| {
                                    let v = evt.value();
                                    let k = match v.as_str() {
                                        "kobo" => DeviceKind::Kobo,
                                        "kindle" => DeviceKind::Kindle,
                                        _ => DeviceKind::Generic,
                                    };
                                    user_picked_kind.set(true);
                                    selected_kind.set(k);
                                    if let Ok(tpl) = ds_tpl.get_device_naming_template(k) {
                                        naming_template.set(tpl);
                                    }
                                    load_comparison.call(());
                                }
                            },
                            option { value: "generic", {translate(locale, "device_manager.kind_generic")} }
                            option { value: "kobo", "📖 Kobo eReader (KEPUB)" }
                            option { value: "kindle", "📱 Amazon Kindle (AZW3/MOBI)" }
                        }

                        if let Some(ref mount) = *custom_mount.read() {
                            span {
                                class: "fs-sm text-accent bg-accent-glow rounded-md font-mono py-4 px-10",
                                "{mount.display()}"
                            }
                        } else if let Some(ref comp) = cur_comp {
                            span {
                                class: "fs-sm muted bg-surface border-line rounded-md py-4 px-10",
                                "{comp.device.mount_point.display()}"
                            }
                        }
                    }

                    div { class: "row gap-8",
                        button {
                            class: "btn btn-secondary fs-sm rounded-lg inline-flex items-center gap-6 py-6 px-12",
                            onclick: move |_| {
                                if let Some(folder) = crate::platform::pick_folder(translate(locale, "device_manager.pick_mount_title")) {
                                    custom_mount.set(Some(folder));
                                    load_comparison.call(());
                                }
                            },
                            LucideIcon { kind: IconKind::FolderPlus, size: 14 }
                            span { {translate(locale, "device_manager.select_custom_mount")} }
                        }
                        button {
                            class: "btn btn-secondary fs-sm rounded-lg inline-flex items-center gap-6 py-6 px-12",
                            disabled: *is_loading.read(),
                            onclick: move |_| load_comparison.call(()),
                            LucideIcon { kind: IconKind::RefreshCw, size: 14 }
                            span { {translate(locale, "device_manager.refresh")} }
                        }
                        if cur_comp.is_some() || custom_mount.read().is_some() {
                            button {
                                class: "btn btn-secondary fs-sm rounded-lg inline-flex items-center gap-6 border-c-info-45 text-info-fg py-6 px-12",
                                disabled: *is_syncing_progress.read() || *is_loading.read(),
                                onclick: move |_| do_sync_progress.call(()),
                                span {
                                    {if *is_syncing_progress.read() {
                                        translate(locale, "device_manager.sync_progress_running")
                                    } else {
                                        translate(locale, "device_manager.sync_progress_btn")
                                    }}
                                }
                            }
                            button {
                                class: "btn btn-secondary fs-sm rounded-lg inline-flex items-center gap-6 border-c-warning-45 text-warning-fg py-6 px-12",
                                disabled: *is_ejecting.read() || *is_transferring.read() || *is_importing.read(),
                                onclick: move |_| do_eject.call(()),
                                span {
                                    {if *is_ejecting.read() {
                                        translate(locale, "device_manager.ejecting")
                                    } else {
                                        translate(locale, "device_manager.eject")
                                    }}
                                }
                            }
                        }
                    }
                }

                // Naming template bar (configurable per device kind)
                div {
                    class: "row bg-surface border-b-line gap-8 flex-wrap py-8 px-24",
                    span { class: "fs-sm font-semibold text-secondary",
                        {translate(locale, "device_manager.naming_template_label")}
                    }
                    select {
                        class: "input-field fs-sm rounded-md bg-sidebar text-primary border-line pointer py-4 px-8",
                        value: "{naming_template.read()}",
                        onchange: {
                            let ds_save = device_service.clone();
                            move |evt: FormEvent| {
                                let val = evt.value();
                                if !val.is_empty() {
                                    naming_template.set(val.clone());
                                    let kind = *selected_kind.peek();
                                    if ds_save.set_device_naming_template(kind, &val).is_ok() {
                                        success_msg.set(Some(
                                            translate(locale, "device_manager.naming_template_saved").to_string(),
                                        ));
                                    }
                                }
                            }
                        },
                        option { value: String::from("{author_initial}/{author}/{title}"), {translate(locale, "device_manager.tpl_kindle_scribe")} }
                        option { value: String::from("{author}/{bracket_title}"), {translate(locale, "device_manager.tpl_kobo_brackets")} }
                        option { value: String::from("{author}/{if_series:{series}/T.{series_index:02} - }{title}"), {translate(locale, "device_manager.tpl_classic_series")} }
                        option { value: String::from("{author}/{title}"), {translate(locale, "device_manager.tpl_by_author")} }
                        option { value: String::from("{title}"), {translate(locale, "device_manager.tpl_flat")} }
                    }
                    input {
                        r#type: "text",
                        class: "input-field flex-1 min-w-220 fs-sm font-mono rounded-md border-line bg-sidebar text-primary py-4 px-10",
                        value: "{naming_template.read()}",
                        oninput: move |evt: FormEvent| naming_template.set(evt.value()),
                    }
                    button {
                        class: "btn btn-secondary fs-sm rounded-md py-4 px-12",
                        onclick: {
                            let ds_save = device_service.clone();
                            move |_| {
                                let kind = *selected_kind.peek();
                                let tpl = naming_template.read().clone();
                                match ds_save.set_device_naming_template(kind, &tpl) {
                                    Ok(()) => success_msg.set(Some(
                                        translate(locale, "device_manager.naming_template_saved").to_string(),
                                    )),
                                    Err(e) => error_msg.set(Some(e.to_string())),
                                }
                            }
                        },
                        {translate(locale, "device_manager.naming_template_save")}
                    }
                }

                // Alert messages
                if *is_loading.read() || *is_transferring.read() || *is_importing.read() || *is_syncing_progress.read() || *is_deleting.read() || *is_replacing.read() {
                    div {
                        class: "row bg-info-12 border-info-35 rounded-lg text-info-fg fs-md gap-10 py-10 px-14 mx-24 mt-12 mb-0",
                        span { class: "spin-icon",
                            LucideIcon { kind: IconKind::RefreshCw, size: 15 }
                        }
                        span { {translate(locale, "device_manager.syncing_banner")} }
                    }
                }
                if let Some(ref msg) = *success_msg.read() {
                    div {
                        class: "bg-success-12 border-success-30 rounded-lg text-success fs-md py-10 px-14 mx-24 mt-12 mb-0",
                        "{msg}"
                    }
                }
                if let Some(ref msg) = *error_msg.read() {
                    div {
                        class: "bg-danger-12 border-danger-30 rounded-lg text-danger fs-md py-10 px-14 mx-24 mt-12 mb-0",
                        "{msg}"
                    }
                }

                // Body content
                if *is_loading.read() {
                    div {
                        class: "stack text-center muted items-center gap-12 p-60",
                        span { class: "spin-icon",
                            LucideIcon { kind: IconKind::RefreshCw, size: 28 }
                        }
                        span { class: "fs-base font-medium text-primary", {translate(locale, "device_manager.detecting")} }
                        span { class: "fs-sm max-w-460", {translate(locale, "device_manager.syncing_banner")} }
                    }
                } else if cur_comp.is_none() {
                    div {
                        class: "stack text-center muted items-center gap-16 py-60 px-32",
                        LucideIcon { kind: IconKind::BookOpen, size: 40 }
                        h3 { class: "fs-lg font-semibold text-primary m-0",
                            {translate(locale, "device_manager.no_device")}
                        }
                        p { class: "max-w-500 fs-md leading-1-5 m-0",
                            {translate(locale, "device_manager.no_device_desc")}
                        }
                        button {
                            class: "btn btn-primary rounded-lg fs-md py-8 px-18 mt-8",
                            onclick: move |_| {
                                if let Some(folder) = crate::platform::pick_folder(translate(locale, "device_manager.pick_mount_title")) {
                                    custom_mount.set(Some(folder));
                                    load_comparison.call(());
                                }
                            },
                            LucideIcon { kind: IconKind::FolderPlus, size: 16 }
                            span { class: "ml-6", {translate(locale, "device_manager.select_custom_mount")} }
                        }
                    }
                } else if let Some(ref comp) = cur_comp {
                    if !comp.outdated_on_device.is_empty() && *active_tab.read() != 3 {
                        {
                            let outdated_paths: Vec<PathBuf> = comp
                                .outdated_on_device
                                .iter()
                                .map(|d| d.relative_path.clone())
                                .collect();
                            let outdated_count = outdated_paths.len().to_string();
                            rsx! {
                                div {
                                    class: "row bg-warning-12 border-c-warning-45 rounded-lg text-warning-fg justify-between flex-wrap gap-10 py-10 px-16 mx-24 mt-12 mb-0",
                                    span { class: "fs-md font-medium",
                                        {translate_fmt(locale, "device_manager.outdated_banner", &[("count", &outdated_count)])}
                                    }
                                    div { class: "row gap-8",
                                        button {
                                            class: "btn btn-secondary fs-sm rounded-md py-4 px-12",
                                            onclick: move |_| active_tab.set(3),
                                            {translate(locale, "device_manager.outdated_view_btn")}
                                        }
                                        button {
                                            class: "btn btn-primary fs-sm rounded-md py-4 px-12",
                                            disabled: *is_replacing.read(),
                                            onclick: move |_| pending_device_replace.set(Some(outdated_paths.clone())),
                                            {translate_fmt(locale, "device_manager.replace_btn", &[("count", &outdated_count)])}
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Tabs + Library-style Command Bar + Grid/Table View
                    {
                        let cur_tab = *active_tab.read();
                        let cur_sort = *current_sort.read();
                        let cur_q = search_query.read().clone();
                        let f_series = filter_series.read().clone();
                        let f_author = filter_author.read().clone();
                        let f_tag = filter_tag.read().clone();
                        let f_format = filter_format.read().clone();
                        let f_lang = filter_language.read().clone();
                        let f_status = filter_status.read().clone();
                        let f_rating = *filter_min_rating.read();
                        let grid_mode = *is_grid_view.read();
                        let card_sz = *grid_card_size.read();
                        let show_lbl = *grid_show_labels.read();

                        let transfer_filter = TransferFilter {
                            query: cur_q.clone(),
                            series: f_series.clone(),
                            author: f_author.clone(),
                            tag: f_tag.clone(),
                            format: f_format.clone(),
                            language: f_lang.clone(),
                            status: f_status.clone(),
                            min_rating: f_rating,
                        };
                        let active_filter_count = transfer_filter.active_filter_count();

                        let (stats, total_tab_count) = match cur_tab {
                            0 => (
                                comp.missing_stats(),
                                comp.in_vellum_not_on_device.len(),
                            ),
                            3 => (
                                comp.stats_for_device_entries(&comp.outdated_on_device),
                                comp.outdated_on_device.len(),
                            ),
                            1 => (
                                comp.stats_for_device_entries(&comp.present_on_device),
                                comp.present_on_device.len(),
                            ),
                            _ => (
                                comp.stats_for_device_entries(&comp.on_device_not_in_vellum),
                                comp.on_device_not_in_vellum.len(),
                            ),
                        };

                        let entries: Vec<SyncViewEntry> = match cur_tab {
                            0 => comp
                                .books_to_transfer_sorted(&transfer_filter, cur_sort)
                                .into_iter()
                                .map(|book| SyncViewEntry {
                                    book,
                                    rel_path: None,
                                    device_filename: None,
                                    has_vellum_book: true,
                                    on_device: false,
                                })
                                .collect(),
                            3 => comp
                                .filter_and_sort_device_entries(
                                    &comp.outdated_on_device,
                                    &transfer_filter,
                                    cur_sort,
                                )
                                .into_iter()
                                .map(|d| {
                                    let mb = comp.matched_books_by_path.get(&d.relative_path);
                                    device_entry_to_view(&d, mb)
                                })
                                .collect(),
                            1 => comp
                                .filter_and_sort_device_entries(
                                    &comp.present_on_device,
                                    &transfer_filter,
                                    cur_sort,
                                )
                                .into_iter()
                                .map(|d| {
                                    let mb = comp.matched_books_by_path.get(&d.relative_path);
                                    device_entry_to_view(&d, mb)
                                })
                                .collect(),
                            _ => comp
                                .filter_and_sort_device_entries(
                                    &comp.on_device_not_in_vellum,
                                    &transfer_filter,
                                    cur_sort,
                                )
                                .into_iter()
                                .map(|d| device_entry_to_view(&d, None))
                                .collect(),
                        };

                        let filtered_len = entries.len();
                        let cur_limit = *visible_limit.read();
                        let shown_len = filtered_len.min(cur_limit);

                        let title_sort_arrow = match cur_sort {
                            DeviceSortOption::TitleAsc => " ↑",
                            DeviceSortOption::TitleDesc => " ↓",
                            _ => " ↕",
                        };
                        let author_sort_arrow = match cur_sort {
                            DeviceSortOption::AuthorAsc => " ↑",
                            DeviceSortOption::AuthorDesc => " ↓",
                            _ => " ↕",
                        };
                        let progress_sort_arrow = match cur_sort {
                            DeviceSortOption::ProgressDesc => " ↓",
                            _ => " ↕",
                        };

                        let selected_count = match cur_tab {
                            0 => selected_transfer_ids.read().len(),
                            3 => selected_outdated_paths.read().len(),
                            1 => selected_on_device_paths.read().len(),
                            _ => selected_import_paths.read().len(),
                        };

                        let all_transfer_ids: HashSet<String> = if cur_tab == 0 {
                            entries.iter().map(|e| e.book.id.clone()).collect()
                        } else {
                            HashSet::new()
                        };
                        let cur_batch = *batch_size.read();
                        let batch_transfer_ids: HashSet<String> = if cur_tab == 0 {
                            if cur_batch == 0 {
                                all_transfer_ids.clone()
                            } else {
                                entries
                                    .iter()
                                    .take(cur_batch)
                                    .map(|e| e.book.id.clone())
                                    .collect()
                            }
                        } else {
                            HashSet::new()
                        };
                        let batch_len = batch_transfer_ids.len();
                        let filtered_ids_for_batch: Vec<String> = if cur_tab == 0 {
                            entries.iter().map(|e| e.book.id.clone()).collect()
                        } else {
                            Vec::new()
                        };
                        let all_device_paths: HashSet<PathBuf> = if cur_tab != 0 {
                            entries.iter().filter_map(|e| e.rel_path.clone()).collect()
                        } else {
                            HashSet::new()
                        };

                        let empty_msg = match cur_tab {
                            0 => translate(locale, "device_manager.empty_to_transfer"),
                            3 => translate(locale, "device_manager.empty_to_replace"),
                            1 => translate(locale, "device_manager.empty_on_device"),
                            _ => translate(locale, "device_manager.empty_only_device"),
                        };

                        rsx! {
                            // Row 1: Tabs & Active Filter Chips (BookOrbit BrowseHeader style)
                            div {
                                class: "row border-b-line justify-between flex-wrap gap-10 py-10 px-24",
                                div { class: "flex gap-6 flex-wrap items-center",
                                    button {
                                        class: if cur_tab == 0 { "btn btn-primary" } else { "btn btn-ghost" },
                                        class: "fs-md rounded-lg py-6 px-14",
                                        onclick: move |_| {
                                            active_tab.set(0);
                                            visible_limit.set(250);
                                        },
                                        {translate_fmt(locale, "device_manager.tab_to_transfer", &[("count", &comp.in_vellum_not_on_device.len().to_string())])}
                                    }
                                    button {
                                        class: if cur_tab == 3 {
                                            "btn btn-primary"
                                        } else if !comp.outdated_on_device.is_empty() {
                                            "btn btn-secondary border-c-warning-45 text-warning-fg"
                                        } else {
                                            "btn btn-ghost"
                                        },
                                        class: "fs-md rounded-lg py-6 px-14",
                                        onclick: move |_| {
                                            active_tab.set(3);
                                            visible_limit.set(250);
                                        },
                                        {translate_fmt(locale, "device_manager.tab_to_replace", &[("count", &comp.outdated_on_device.len().to_string())])}
                                    }
                                    button {
                                        class: if cur_tab == 1 { "btn btn-primary" } else { "btn btn-ghost" },
                                        class: "fs-md rounded-lg py-6 px-14",
                                        onclick: move |_| {
                                            active_tab.set(1);
                                            visible_limit.set(250);
                                        },
                                        {translate_fmt(locale, "device_manager.tab_on_device", &[("count", &comp.present_on_device.len().to_string())])}
                                    }
                                    button {
                                        class: if cur_tab == 2 { "btn btn-primary" } else { "btn btn-ghost" },
                                        class: "fs-md rounded-lg py-6 px-14",
                                        onclick: move |_| {
                                            active_tab.set(2);
                                            visible_limit.set(250);
                                        },
                                        {translate_fmt(locale, "device_manager.tab_only_device", &[("count", &comp.on_device_not_in_vellum.len().to_string())])}
                                    }

                                    span { class: "library-count mt-0 ml-6",
                                        "{filtered_len} / {total_tab_count}"
                                    }

                                    if !f_series.is_empty() {
                                        div {
                                            class: "row gap-6 rounded-md bg-violet-20 border-violet-40 fs-sm text-violet-fg-soft py-2 px-8",
                                            span {
                                                if f_series == TransferFilter::NO_SERIES {
                                                    "📚 {translate(locale, \"device_manager.filter_no_series\")}"
                                                } else {
                                                    "📚 {f_series}"
                                                }
                                            }
                                            button {
                                                class: "bg-none border-0 text-inherit pointer py-0 px-2",
                                                onclick: move |_| filter_series.set(String::new()),
                                                "✕"
                                            }
                                        }
                                    }
                                    if !f_author.is_empty() {
                                        div {
                                            class: "row gap-6 rounded-md bg-indigo-20 border-indigo-40 fs-sm text-indigo-fg-soft py-2 px-8",
                                            span { "✍️ {f_author}" }
                                            button {
                                                class: "bg-none border-0 text-inherit pointer py-0 px-2",
                                                onclick: move |_| filter_author.set(String::new()),
                                                "✕"
                                            }
                                        }
                                    }
                                    if !f_tag.is_empty() {
                                        div {
                                            class: "row gap-6 rounded-md bg-indigo-20 border-indigo-40 fs-sm text-indigo-fg-soft py-2 px-8",
                                            span { "🏷️ {f_tag}" }
                                            button {
                                                class: "bg-none border-0 text-inherit pointer py-0 px-2",
                                                onclick: move |_| filter_tag.set(String::new()),
                                                "✕"
                                            }
                                        }
                                    }
                                    if !f_lang.is_empty() {
                                        {
                                            let lang_chip = if f_lang == TransferFilter::UNKNOWN_LANG {
                                                translate(locale, "device_manager.filter_unknown_lang").to_string()
                                            } else if let Some((flag, name)) = language_flag_and_name(&f_lang) {
                                                format!("{flag} {name}")
                                            } else {
                                                format!("🌐 {}", f_lang.to_uppercase())
                                            };
                                            rsx! {
                                                div {
                                                    class: "row gap-6 rounded-md bg-emerald-20 border-emerald-40 fs-sm text-success-fg py-2 px-8",
                                                    span { "{lang_chip}" }
                                                    button {
                                                        class: "bg-none border-0 text-inherit pointer py-0 px-2",
                                                        onclick: move |_| filter_language.set(String::new()),
                                                        "✕"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Row 2: LibraryToolbar Command Bar (Search + Sort + Filter Popover + Grid/Table Toggle + Display Options)
                            div { class: "library-header py-8 px-24",
                                div { class: "browse-command-bar relative",
                                    div {
                                        class: "row flex-1 min-w-180 gap-8 h-32 rounded-md bg-white-3 py-0 px-8",
                                        span { class: "row muted",
                                            LucideIcon { kind: IconKind::Search, size: 14 }
                                        }
                                        input {
                                            r#type: "text",
                                            value: "{cur_q}",
                                            placeholder: translate(locale, "action.search"),
                                            class: "flex-1 bg-transparent border-0 outline-none text-primary fs-md min-w-0",
                                            oninput: move |evt: FormEvent| {
                                                search_query.set(evt.value());
                                                visible_limit.set(250);
                                            },
                                        }
                                        if !cur_q.is_empty() {
                                            button {
                                                title: translate(locale, "header.clear_search"),
                                                class: "bg-none border-0 muted pointer fs-sm py-2 px-4",
                                                onclick: move |_| {
                                                    search_query.set(String::new());
                                                    visible_limit.set(250);
                                                },
                                                "✕"
                                            }
                                        }
                                    }

                                    span { class: "vsep" }

                                    // Sort control (identical to LibraryToolbar)
                                    select {
                                        class: "h-30 fs-sm rounded-md bg-surface text-primary border-subtle outline-none pointer py-0 px-10",
                                        value: match cur_sort {
                                            DeviceSortOption::RecentAdded => "recent",
                                            DeviceSortOption::TitleAsc => "title_asc",
                                            DeviceSortOption::TitleDesc => "title_desc",
                                            DeviceSortOption::AuthorAsc => "author_asc",
                                            DeviceSortOption::AuthorDesc => "author_desc",
                                            DeviceSortOption::ProgressDesc => "progress",
                                        },
                                        onchange: move |evt: FormEvent| {
                                            let next = match evt.value().as_str() {
                                                "title_asc" => DeviceSortOption::TitleAsc,
                                                "title_desc" => DeviceSortOption::TitleDesc,
                                                "author_asc" => DeviceSortOption::AuthorAsc,
                                                "author_desc" => DeviceSortOption::AuthorDesc,
                                                "progress" => DeviceSortOption::ProgressDesc,
                                                _ => DeviceSortOption::RecentAdded,
                                            };
                                            current_sort.set(next);
                                            visible_limit.set(250);
                                        },
                                        option { value: "recent", {translate(locale, "toolbar.sort_recent")} }
                                        option { value: "title_asc", {translate(locale, "toolbar.sort_title_asc")} }
                                        option { value: "title_desc", {translate(locale, "toolbar.sort_title_desc")} }
                                        option { value: "author_asc", {translate(locale, "toolbar.sort_author_asc")} }
                                        option { value: "author_desc", {translate(locale, "device_manager.sort_author_desc")} }
                                        option { value: "progress", {translate(locale, "toolbar.sort_progress")} }
                                    }

                                    // Filter Popover (identical to LibraryToolbar)
                                    div { class: "relative",
                                        button {
                                            class: if active_filter_count > 0 || *filter_open.read() {
                                                "h-30 fs-sm rounded-md bg-indigo-20 text-indigo-fg-light border-indigo-45 inline-flex items-center gap-6 pointer font-semibold py-0 px-10"
                                            } else {
                                                "h-30 fs-sm rounded-md bg-white-4 text-secondary border-subtle inline-flex items-center gap-6 pointer py-0 px-10"
                                            },
                                            onclick: move |_| {
                                                let next = !*filter_open.read();
                                                filter_open.set(next);
                                            },
                                            LucideIcon { kind: IconKind::Filter, size: 13 }
                                            span { {translate(locale, "toolbar.filters")} }
                                            if active_filter_count > 0 {
                                                span {
                                                    class: "min-w-17 h-17 rounded-pill bg-indigo text-white fs-2xs font-bold inline-flex items-center justify-center py-0 px-4",
                                                    "{active_filter_count}"
                                                }
                                            }
                                        }

                                        if *filter_open.read() {
                                            div {
                                                class: "backdrop-110",
                                                onclick: move |_| filter_open.set(false),
                                            }
                                            div {
                                                class: "stack absolute top-38 right-0 w-300 bg-surface border-active rounded-xl shadow-18-48-65 z-120 gap-12 p-14",
                                                // Statut de lecture
                                                div {
                                                    div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                                        {translate(locale, "nav.reading_zone")}
                                                    }
                                                    div { class: "grid cols-2 gap-5",
                                                        for (val, label_key) in [
                                                            ("all", "nav.all_books"),
                                                            ("reading", "nav.reading"),
                                                            ("finished", "nav.finished"),
                                                            ("to_read", "nav.to_read"),
                                                        ] {
                                                            button {
                                                                class: if f_status == val || (val == "all" && f_status.is_empty()) {
                                                                    "text-left rounded-md bg-accent text-on-accent border-accent fs-sm font-semibold pointer py-6 px-8"
                                                                } else {
                                                                    "text-left rounded-md bg-base text-secondary border-subtle fs-sm pointer py-6 px-8"
                                                                },
                                                                onclick: move |_| {
                                                                    filter_status.set(val.to_string());
                                                                    visible_limit.set(250);
                                                                },
                                                                {translate(locale, label_key)}
                                                            }
                                                        }
                                                    }
                                                }

                                                // Format
                                                div {
                                                    div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                                        {translate(locale, "toolbar.filter_format")}
                                                    }
                                                    div { class: "flex flex-wrap gap-5",
                                                        for (label, val) in [
                                                            (translate(locale, "toolbar.filter_all_formats"), ""),
                                                            ("KEPUB", "kepub"),
                                                            ("EPUB", "epub"),
                                                            ("PDF", "pdf"),
                                                            ("CBZ/CBR", "cbz"),
                                                            ("AZW3", "azw3"),
                                                        ] {
                                                            button {
                                                                class: if f_format.eq_ignore_ascii_case(val) {
                                                                    "rounded-md bg-accent text-on-accent border-accent fs-xs-plus font-semibold pointer py-5 px-8"
                                                                } else {
                                                                    "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-8"
                                                                },
                                                                onclick: move |_| {
                                                                    filter_format.set(val.to_string());
                                                                    visible_limit.set(250);
                                                                },
                                                                "{label}"
                                                            }
                                                        }
                                                    }
                                                }

                                                // Langue
                                                div {
                                                    div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                                        {translate(locale, "device_manager.filter_language")}
                                                    }
                                                    div { class: "flex flex-wrap gap-5",
                                                        button {
                                                            class: if f_lang.is_empty() { "toolbar-filter-chip active" } else { "toolbar-filter-chip" },
                                                            onclick: move |_| {
                                                                filter_language.set(String::new());
                                                                visible_limit.set(250);
                                                            },
                                                            {translate(locale, "toolbar.filter_all_ratings")}
                                                        }
                                                        for (code, _cnt) in stats.languages.iter() {
                                                            {
                                                                let is_on = f_lang == *code;
                                                                let code_click = code.clone();
                                                                let (flag, lang_name) = language_flag_and_name(code)
                                                                    .unwrap_or(("🌐", code.as_str()));
                                                                let short_code = code.to_uppercase();
                                                                rsx! {
                                                                    button {
                                                                        title: "{lang_name}",
                                                                        class: if is_on { "toolbar-filter-chip active" } else { "toolbar-filter-chip" },
                                                                        onclick: move |_| {
                                                                            filter_language.set(code_click.clone());
                                                                            visible_limit.set(250);
                                                                        },
                                                                        "{flag} {short_code}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        button {
                                                            class: if f_lang == TransferFilter::UNKNOWN_LANG { "toolbar-filter-chip active" } else { "toolbar-filter-chip" },
                                                            onclick: move |_| {
                                                                filter_language.set(TransferFilter::UNKNOWN_LANG.to_string());
                                                                visible_limit.set(250);
                                                            },
                                                            {translate(locale, "device_manager.filter_unknown_lang")}
                                                        }
                                                    }
                                                }

                                                // Note minimale
                                                div {
                                                    div { class: "fs-xs font-bold uppercase tracking-wider muted mb-4",
                                                        {translate(locale, "toolbar.filter_min_rating")}
                                                    }
                                                    div { class: "flex gap-5",
                                                        for (label, val) in [
                                                            (translate(locale, "toolbar.filter_all_ratings"), None),
                                                            ("3+ ★", Some(3_i32)),
                                                            ("4+ ★", Some(4_i32)),
                                                            ("5 ★", Some(5_i32)),
                                                        ] {
                                                            button {
                                                                class: if f_rating == val {
                                                                    "rounded-md bg-warning text-on-warning border-warning fs-xs-plus font-bold pointer py-5 px-8"
                                                                } else {
                                                                    "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-8"
                                                                },
                                                                onclick: move |_| {
                                                                    filter_min_rating.set(val);
                                                                    visible_limit.set(250);
                                                                },
                                                                "{label}"
                                                            }
                                                        }
                                                    }
                                                }

                                                // Série / Auteur / Étiquette
                                                div { class: "stack gap-6 border-t-subtle pt-8",
                                                    select {
                                                        class: "input-field w-full fs-sm rounded-md bg-base text-primary border-subtle py-5 px-8",
                                                        value: "{f_series}",
                                                        onchange: move |evt: FormEvent| {
                                                            filter_series.set(evt.value());
                                                            visible_limit.set(250);
                                                        },
                                                        option { value: "", {translate(locale, "device_manager.filter_all_series")} }
                                                        option { value: "__none__", {translate(locale, "device_manager.filter_no_series")} }
                                                        for (s_name, cnt) in stats.series.iter() {
                                                            option { value: "{s_name}", "📚 {s_name} ({cnt})" }
                                                        }
                                                    }
                                                    select {
                                                        class: "input-field w-full fs-sm rounded-md bg-base text-primary border-subtle py-5 px-8",
                                                        value: "{f_author}",
                                                        onchange: move |evt: FormEvent| {
                                                            filter_author.set(evt.value());
                                                            visible_limit.set(250);
                                                        },
                                                        option { value: "", {translate(locale, "device_manager.filter_all_authors")} }
                                                        for (a_name, cnt) in stats.authors.iter() {
                                                            option { value: "{a_name}", "✍️ {a_name} ({cnt})" }
                                                        }
                                                    }
                                                    if !stats.tags.is_empty() || !f_tag.is_empty() {
                                                        select {
                                                            class: "input-field w-full fs-sm rounded-md bg-base text-primary border-subtle py-5 px-8",
                                                            value: "{f_tag}",
                                                            onchange: move |evt: FormEvent| {
                                                                filter_tag.set(evt.value());
                                                                visible_limit.set(250);
                                                            },
                                                            option { value: "", {translate(locale, "device_manager.filter_all_tags")} }
                                                            for (t_name, cnt) in stats.tags.iter() {
                                                                option { value: "{t_name}", "🏷️ {t_name} ({cnt})" }
                                                            }
                                                        }
                                                    }
                                                }

                                                if active_filter_count > 0 {
                                                    div { class: "border-t-subtle pt-8",
                                                        button {
                                                            class: "w-full rounded-md bg-base text-primary border-subtle fs-sm font-semibold pointer py-6 px-8",
                                                            onclick: move |_| {
                                                                filter_series.set(String::new());
                                                                filter_author.set(String::new());
                                                                filter_tag.set(String::new());
                                                                filter_format.set(String::new());
                                                                filter_language.set(String::new());
                                                                filter_status.set("all".to_string());
                                                                filter_min_rating.set(None);
                                                                visible_limit.set(250);
                                                                filter_open.set(false);
                                                            },
                                                            {translate(locale, "device_manager.filter_reset")}
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    span { class: "vsep" }

                                    // Grid / Table switcher (identical to LibraryToolbar)
                                    div { class: "row bg-white-4 rounded-lg border-subtle p-2",
                                        button {
                                            title: translate(locale, "toolbar.view_grid"),
                                            class: if grid_mode {
                                                "w-28 h-26 inline-flex items-center justify-center rounded-md bg-accent text-on-accent border-0 pointer"
                                            } else {
                                                "w-28 h-26 inline-flex items-center justify-center rounded-md bg-transparent muted border-0 pointer"
                                            },
                                            onclick: move |_| is_grid_view.set(true),
                                            LucideIcon { kind: IconKind::Grid, size: 14 }
                                        }
                                        button {
                                            title: translate(locale, "toolbar.view_table"),
                                            class: if grid_mode {
                                                "w-28 h-26 inline-flex items-center justify-center rounded-md bg-transparent muted border-0 pointer"
                                            } else {
                                                "w-28 h-26 inline-flex items-center justify-center rounded-md bg-accent text-on-accent border-0 pointer"
                                            },
                                            onclick: move |_| is_grid_view.set(false),
                                            LucideIcon { kind: IconKind::List, size: 14 }
                                        }
                                    }

                                    // Display / Column options popover (identical to LibraryToolbar & BooksTable)
                                    div { class: "relative",
                                        button {
                                            title: translate(locale, "toolbar.display_options"),
                                            class: if *display_open.read() || *cols_open.read() {
                                                "w-30 h-30 inline-flex items-center justify-center rounded-md bg-accent text-on-accent border-0 pointer"
                                            } else {
                                                "w-30 h-30 inline-flex items-center justify-center rounded-md bg-base text-secondary border-subtle pointer"
                                            },
                                            onclick: move |_| {
                                                if grid_mode {
                                                    let next = !*display_open.read();
                                                    display_open.set(next);
                                                } else {
                                                    let next = !*cols_open.read();
                                                    cols_open.set(next);
                                                }
                                            },
                                            LucideIcon { kind: IconKind::Sliders, size: 14 }
                                        }

                                        if grid_mode && *display_open.read() {
                                            div {
                                                class: "backdrop-110",
                                                onclick: move |_| display_open.set(false),
                                            }
                                            div {
                                                class: "stack absolute top-38 right-0 w-230 bg-surface border-active rounded-xl shadow-18-48-65 z-120 gap-10 p-12",
                                                div {
                                                    div { class: "fs-xs font-bold uppercase tracking-wider muted mb-5",
                                                        {translate(locale, "toolbar.cover_size")}
                                                    }
                                                    div { class: "grid cols-3 gap-5",
                                                        for (label, sz) in [
                                                            (translate(locale, "toolbar.cover_compact"), 120_u32),
                                                            (translate(locale, "toolbar.cover_normal"), 154_u32),
                                                            (translate(locale, "toolbar.cover_large"), 195_u32),
                                                        ] {
                                                            button {
                                                                class: if card_sz == sz {
                                                                    "rounded-md bg-accent text-on-accent border-accent fs-xs-plus font-semibold pointer py-5 px-6"
                                                                } else {
                                                                    "rounded-md bg-base text-secondary border-subtle fs-xs-plus pointer py-5 px-6"
                                                                },
                                                                onclick: move |_| grid_card_size.set(sz),
                                                                "{label}"
                                                            }
                                                        }
                                                    }
                                                }
                                                div { class: "row border-t-subtle justify-between pt-8",
                                                    span { class: "fs-sm text-primary font-medium", {translate(locale, "toolbar.show_labels")} }
                                                    input {
                                                        r#type: "checkbox",
                                                        checked: show_lbl,
                                                        onchange: move |e| grid_show_labels.set(e.checked()),
                                                    }
                                                }
                                            }
                                        }

                                        if !grid_mode && *cols_open.read() {
                                            div {
                                                class: "backdrop-110",
                                                onclick: move |_| cols_open.set(false),
                                            }
                                            div {
                                                class: "stack absolute top-38 right-0 w-190 bg-surface border-active rounded-card shadow-16-40-60 z-120 gap-6 fs-sm p-10",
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
                                }
                            }

                            // Row 3: Selection & Sync Action Bar for current tab
                            div {
                                class: "row bg-surface-elevated border-b-line justify-between flex-wrap gap-10 py-10 px-24",
                                div { class: "row gap-8 flex-wrap",
                                    if cur_tab == 0 {
                                        select {
                                            class: "input-field fs-sm rounded-md bg-surface text-primary border-line pointer py-4 px-8",
                                            value: "{cur_batch}",
                                            onchange: move |evt: FormEvent| {
                                                if let Ok(n) = evt.value().parse::<usize>() {
                                                    batch_size.set(n);
                                                    let next: HashSet<String> = if n == 0 {
                                                        filtered_ids_for_batch.iter().cloned().collect()
                                                    } else {
                                                        filtered_ids_for_batch.iter().take(n).cloned().collect()
                                                    };
                                                    selected_transfer_ids.set(next);
                                                }
                                            },
                                            option { value: "100", {translate_fmt(locale, "device_manager.batch_option", &[("count", "100")])} }
                                            option { value: "250", {translate_fmt(locale, "device_manager.batch_option", &[("count", "250")])} }
                                            option { value: "500", {translate_fmt(locale, "device_manager.batch_option", &[("count", "500")])} }
                                            option { value: "1000", {translate_fmt(locale, "device_manager.batch_option", &[("count", "1000")])} }
                                            option { value: "2000", {translate_fmt(locale, "device_manager.batch_option", &[("count", "2000")])} }
                                            option { value: "5000", {translate_fmt(locale, "device_manager.batch_option", &[("count", "5000")])} }
                                            option { value: "0", {translate(locale, "device_manager.batch_all")} }
                                        }
                                        button {
                                            class: "btn btn-ghost fs-sm py-4 px-8",
                                            onclick: move |_| selected_transfer_ids.set(batch_transfer_ids.clone()),
                                            {translate_fmt(locale, "device_manager.select_batch", &[("count", &batch_len.to_string())])}
                                        }
                                        span { class: "text-line", "|" }
                                    }

                                    button {
                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                        onclick: move |_| match cur_tab {
                                            0 => selected_transfer_ids.set(all_transfer_ids.clone()),
                                            3 => selected_outdated_paths.set(all_device_paths.clone()),
                                            1 => selected_on_device_paths.set(all_device_paths.clone()),
                                            _ => selected_import_paths.set(all_device_paths.clone()),
                                        },
                                        {translate_fmt(locale, "device_manager.select_filtered", &[("count", &filtered_len.to_string())])}
                                    }
                                    span { class: "text-line", "|" }
                                    button {
                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                        onclick: move |_| match cur_tab {
                                            0 => selected_transfer_ids.set(HashSet::new()),
                                            3 => selected_outdated_paths.set(HashSet::new()),
                                            1 => selected_on_device_paths.set(HashSet::new()),
                                            _ => selected_import_paths.set(HashSet::new()),
                                        },
                                        {translate(locale, "device_manager.deselect_all")}
                                    }
                                    span { class: "fs-sm muted ml-8",
                                        {translate_fmt(locale, "device_manager.selected_count", &[("count", &selected_count.to_string())])}
                                    }
                                }

                                div { class: "row gap-10 flex-wrap",
                                    if cur_tab == 0 || cur_tab == 1 || cur_tab == 3 {
                                        select {
                                            class: "input-field fs-sm rounded-lg bg-surface text-primary border-line pointer py-5 px-10",
                                            value: "{target_format.read()}",
                                            onchange: move |evt: FormEvent| target_format.set(evt.value()),
                                            option { value: "auto", {translate(locale, "device_manager.target_format_auto")} }
                                            option { value: "kepub", "KEPUB (Kobo)" }
                                            option { value: "epub", "EPUB" }
                                            option { value: "pdf", "PDF" }
                                            option { value: "azw3", "AZW3 (Kindle)" }
                                            option { value: "mobi", "MOBI (Kindle)" }
                                        }
                                    }

                                    if cur_tab == 0 {
                                        button {
                                            class: "btn btn-primary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                            disabled: *is_transferring.read() || selected_count == 0,
                                            onclick: move |_| do_transfer.call(()),
                                            if *is_transferring.read() {
                                                LucideIcon { kind: IconKind::RefreshCw, size: 14 }
                                                span { {translate(locale, "device_manager.transferring")} }
                                            } else {
                                                LucideIcon { kind: IconKind::Upload, size: 14 }
                                                span { {translate_fmt(locale, "device_manager.transfer_btn", &[("count", &selected_count.to_string())])} }
                                            }
                                        }
                                    } else if cur_tab == 3 {
                                        button {
                                            class: "btn btn-primary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                            disabled: *is_replacing.read() || selected_count == 0,
                                            onclick: move |_| {
                                                let paths: Vec<PathBuf> = selected_outdated_paths.peek().iter().cloned().collect();
                                                pending_device_replace.set(Some(paths));
                                            },
                                            span {
                                                {if *is_replacing.read() {
                                                    translate(locale, "device_manager.replacing").to_string()
                                                } else {
                                                    translate_fmt(locale, "device_manager.replace_btn", &[("count", &selected_count.to_string())])
                                                }}
                                            }
                                        }
                                    } else if cur_tab == 1 {
                                        button {
                                            class: "btn btn-primary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                            disabled: *is_replacing.read() || *is_deleting.read() || selected_count == 0,
                                            onclick: move |_| {
                                                let paths: Vec<PathBuf> = selected_on_device_paths.peek().iter().cloned().collect();
                                                pending_device_replace.set(Some(paths));
                                            },
                                            span {
                                                {if *is_replacing.read() {
                                                    translate(locale, "device_manager.replacing").to_string()
                                                } else {
                                                    translate_fmt(locale, "device_manager.replace_btn", &[("count", &selected_count.to_string())])
                                                }}
                                            }
                                        }
                                        button {
                                            class: "btn btn-secondary fs-md rounded-lg inline-flex items-center gap-8 border-c-danger-45 text-danger-fg py-6 px-16",
                                            disabled: *is_deleting.read() || *is_replacing.read() || selected_count == 0,
                                            onclick: move |_| {
                                                let paths: Vec<PathBuf> = selected_on_device_paths.peek().iter().cloned().collect();
                                                pending_device_delete.set(Some(paths));
                                            },
                                            span {
                                                {if *is_deleting.read() {
                                                    translate(locale, "device_manager.deleting").to_string()
                                                } else {
                                                    translate_fmt(locale, "device_manager.delete_btn", &[("count", &selected_count.to_string())])
                                                }}
                                            }
                                        }
                                    } else {
                                        button {
                                            class: "btn btn-secondary fs-md rounded-lg inline-flex items-center gap-8 border-c-danger-45 text-danger-fg py-6 px-16",
                                            disabled: *is_deleting.read() || selected_count == 0,
                                            onclick: move |_| {
                                                let paths: Vec<PathBuf> = selected_import_paths.peek().iter().cloned().collect();
                                                pending_device_delete.set(Some(paths));
                                            },
                                            span {
                                                {if *is_deleting.read() {
                                                    translate(locale, "device_manager.deleting").to_string()
                                                } else {
                                                    translate_fmt(locale, "device_manager.delete_btn", &[("count", &selected_count.to_string())])
                                                }}
                                            }
                                        }
                                        button {
                                            class: "btn btn-secondary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                            disabled: *is_importing.read() || selected_count == 0,
                                            onclick: move |_| do_import.call(()),
                                            if *is_importing.read() {
                                                LucideIcon { kind: IconKind::RefreshCw, size: 14 }
                                                span { {translate(locale, "device_manager.importing")} }
                                            } else {
                                                LucideIcon { kind: IconKind::Download, size: 14 }
                                                span { {translate_fmt(locale, "device_manager.import_btn", &[("count", &selected_count.to_string())])} }
                                            }
                                        }
                                    }
                                }
                            }

                            // Row 4: Books Presentation (Grid of BookCards OR BooksTable with cover thumbnails)
                            if entries.is_empty() {
                                div { class: "text-center muted fs-md p-48", "{empty_msg}" }
                            } else if grid_mode {
                                div {
                                    class: if embedded { "content-area flex-1 min-h-0 overflow-y-auto" } else { "content-area flex-1 min-h-0 overflow-y-auto max-h-450" },
                                    div {
                                        class: "books-grid",
                                        style: format!("grid-template-columns: repeat(auto-fill, minmax({card_sz}px, 1fr));"),
                                        for item in entries.iter().take(cur_limit) {
                                            {
                                                let b = item.book.clone();
                                                let b_id = b.id.clone();
                                                let rel_opt = item.rel_path.clone();
                                                let has_vb = item.has_vellum_book;
                                                let is_on_dev = item.on_device;
                                                let is_sel = match cur_tab {
                                                    0 => selected_transfer_ids.read().contains(&b_id),
                                                    3 => rel_opt.as_ref().is_some_and(|p| selected_outdated_paths.read().contains(p)),
                                                    1 => rel_opt.as_ref().is_some_and(|p| selected_on_device_paths.read().contains(p)),
                                                    _ => rel_opt.as_ref().is_some_and(|p| selected_import_paths.read().contains(p)),
                                                };
                                                let rel_toggle = rel_opt.clone();
                                                let rel_select = rel_opt.clone();
                                                let id_select = b_id.clone();
                                                rsx! {
                                                    BookCard {
                                                        key: "{b_id}",
                                                        locale,
                                                        book: b.clone(),
                                                        is_selected: is_sel,
                                                        selection_mode: false,
                                                        on_device: is_on_dev,
                                                        show_label: show_lbl,
                                                        on_toggle_select: move |id: String| {
                                                            match cur_tab {
                                                                0 => {
                                                                    let mut set = selected_transfer_ids.read().clone();
                                                                    if !set.remove(&id) {
                                                                        set.insert(id);
                                                                    }
                                                                    selected_transfer_ids.set(set);
                                                                }
                                                                3 => {
                                                                    if let Some(ref p) = rel_toggle {
                                                                        let mut set = selected_outdated_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_outdated_paths.set(set);
                                                                    }
                                                                }
                                                                1 => {
                                                                    if let Some(ref p) = rel_toggle {
                                                                        let mut set = selected_on_device_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_on_device_paths.set(set);
                                                                    }
                                                                }
                                                                _ => {
                                                                    if let Some(ref p) = rel_toggle {
                                                                        let mut set = selected_import_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_import_paths.set(set);
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        on_select: move |selected_b: Book| {
                                                            if has_vb {
                                                                if let Some(cb) = on_select_book {
                                                                    cb.call(selected_b);
                                                                    return;
                                                                }
                                                            }
                                                            match cur_tab {
                                                                0 => {
                                                                    let mut set = selected_transfer_ids.read().clone();
                                                                    if !set.remove(&id_select) {
                                                                        set.insert(id_select.clone());
                                                                    }
                                                                    selected_transfer_ids.set(set);
                                                                }
                                                                3 => {
                                                                    if let Some(ref p) = rel_select {
                                                                        let mut set = selected_outdated_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_outdated_paths.set(set);
                                                                    }
                                                                }
                                                                1 => {
                                                                    if let Some(ref p) = rel_select {
                                                                        let mut set = selected_on_device_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_on_device_paths.set(set);
                                                                    }
                                                                }
                                                                _ => {
                                                                    if let Some(ref p) = rel_select {
                                                                        let mut set = selected_import_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_import_paths.set(set);
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        on_read: move |read_b: Book| {
                                                            if has_vb {
                                                                if let Some(cb) = on_read_book {
                                                                    cb.call(read_b);
                                                                }
                                                            }
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if filtered_len > shown_len {
                                        div { class: "row justify-center py-16 px-16",
                                            button {
                                                class: "btn btn-secondary fs-sm rounded-lg py-6 px-16",
                                                onclick: move |_| visible_limit.set(cur_limit + 250),
                                                {translate_fmt(locale, "device_manager.show_more", &[("shown", &shown_len.to_string()), ("total", &filtered_len.to_string())])}
                                            }
                                        }
                                    }
                                }
                            } else {
                                div {
                                    class: if embedded { "books-table-wrap flex-1 min-h-0 overflow-y-auto px-16" } else { "books-table-wrap flex-1 min-h-0 overflow-y-auto max-h-450 px-16" },
                                    table { class: "books-table",
                                        thead {
                                            tr {
                                                th { class: "w-34", "" }
                                                th { class: "w-44", "" }
                                                th {
                                                    class: "pointer",
                                                    onclick: move |_| {
                                                        let next = if cur_sort == DeviceSortOption::TitleAsc {
                                                            DeviceSortOption::TitleDesc
                                                        } else {
                                                            DeviceSortOption::TitleAsc
                                                        };
                                                        current_sort.set(next);
                                                    },
                                                    "{translate(locale, \"table.col_title\")}{title_sort_arrow}"
                                                }
                                                if *show_author.read() {
                                                    th {
                                                        class: "pointer",
                                                        onclick: move |_| {
                                                            let next = if cur_sort == DeviceSortOption::AuthorAsc {
                                                                DeviceSortOption::AuthorDesc
                                                            } else {
                                                                DeviceSortOption::AuthorAsc
                                                            };
                                                            current_sort.set(next);
                                                        },
                                                        "{translate(locale, \"table.col_author\")}{author_sort_arrow}"
                                                    }
                                                }
                                                if *show_series.read() {
                                                    th { {translate(locale, "table.col_series")} }
                                                }
                                                if *show_formats.read() {
                                                    th { {translate(locale, "table.col_formats")} }
                                                }
                                                if *show_tags.read() {
                                                    th { {translate(locale, "table.col_tags")} }
                                                }
                                                if *show_progress.read() {
                                                    th {
                                                        class: "w-90 pointer",
                                                        onclick: move |_| current_sort.set(DeviceSortOption::ProgressDesc),
                                                        "{translate(locale, \"table.col_progress\")}{progress_sort_arrow}"
                                                    }
                                                }
                                                if on_select_book.is_some() || on_read_book.is_some() {
                                                    th { class: "w-92 text-right", {translate(locale, "table.col_actions")} }
                                                }
                                            }
                                        }
                                        tbody {
                                            for item in entries.iter().take(cur_limit) {
                                                {
                                                    let b = &item.book;
                                                    let b_id = b.id.clone();
                                                    let rel_opt = item.rel_path.clone();
                                                    let has_vb = item.has_vellum_book;
                                                    let dev_fname = item.device_filename.clone();
                                                    let is_checked = match cur_tab {
                                                        0 => selected_transfer_ids.read().contains(&b_id),
                                                        3 => rel_opt.as_ref().is_some_and(|p| selected_outdated_paths.read().contains(p)),
                                                        1 => rel_opt.as_ref().is_some_and(|p| selected_on_device_paths.read().contains(p)),
                                                        _ => rel_opt.as_ref().is_some_and(|p| selected_import_paths.read().contains(p)),
                                                    };
                                                    let cover_src = if has_vb {
                                                        resolve_cover_src(&b.id, b.cover_path.as_deref(), true)
                                                    } else {
                                                        None
                                                    };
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
                                                    let pct = b.progress_percent;
                                                    let b_read = b.clone();
                                                    let b_detail = b.clone();
                                                    let id_row = b_id.clone();
                                                    let id_chk = b_id.clone();
                                                    let rel_row = rel_opt.clone();
                                                    let rel_chk = rel_opt.clone();

                                                    rsx! {
                                                        tr {
                                                            key: "sync-row-{b_id}",
                                                            class: "book-row pointer",
                                                            onclick: move |_| match cur_tab {
                                                                0 => {
                                                                    let mut set = selected_transfer_ids.read().clone();
                                                                    if !set.remove(&id_row) {
                                                                        set.insert(id_row.clone());
                                                                    }
                                                                    selected_transfer_ids.set(set);
                                                                }
                                                                3 => {
                                                                    if let Some(ref p) = rel_row {
                                                                        let mut set = selected_outdated_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_outdated_paths.set(set);
                                                                    }
                                                                }
                                                                1 => {
                                                                    if let Some(ref p) = rel_row {
                                                                        let mut set = selected_on_device_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_on_device_paths.set(set);
                                                                    }
                                                                }
                                                                _ => {
                                                                    if let Some(ref p) = rel_row {
                                                                        let mut set = selected_import_paths.read().clone();
                                                                        if !set.remove(p) {
                                                                            set.insert(p.clone());
                                                                        }
                                                                        selected_import_paths.set(set);
                                                                    }
                                                                }
                                                            },
                                                            td {
                                                                onclick: move |e| e.stop_propagation(),
                                                                input {
                                                                    r#type: "checkbox",
                                                                    checked: is_checked,
                                                                    onchange: move |_| match cur_tab {
                                                                        0 => {
                                                                            let mut set = selected_transfer_ids.read().clone();
                                                                            if !set.remove(&id_chk) {
                                                                                set.insert(id_chk.clone());
                                                                            }
                                                                            selected_transfer_ids.set(set);
                                                                        }
                                                                        3 => {
                                                                            if let Some(ref p) = rel_chk {
                                                                                let mut set = selected_outdated_paths.read().clone();
                                                                                if !set.remove(p) {
                                                                                    set.insert(p.clone());
                                                                                }
                                                                                selected_outdated_paths.set(set);
                                                                            }
                                                                        }
                                                                        1 => {
                                                                            if let Some(ref p) = rel_chk {
                                                                                let mut set = selected_on_device_paths.read().clone();
                                                                                if !set.remove(p) {
                                                                                    set.insert(p.clone());
                                                                                }
                                                                                selected_on_device_paths.set(set);
                                                                            }
                                                                        }
                                                                        _ => {
                                                                            if let Some(ref p) = rel_chk {
                                                                                let mut set = selected_import_paths.read().clone();
                                                                                if !set.remove(p) {
                                                                                    set.insert(p.clone());
                                                                                }
                                                                                selected_import_paths.set(set);
                                                                            }
                                                                        }
                                                                    },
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
                                                                div {
                                                                    if let Some((flag, lang_name)) = effective_book_language(b)
                                                                        .as_deref()
                                                                        .and_then(language_flag_and_name)
                                                                    {
                                                                        span { class: "mr-6 fs-md", title: "{lang_name}", "{flag}" }
                                                                    }
                                                                    "{b.title}"
                                                                }
                                                                if let Some(fname) = dev_fname {
                                                                    div { class: "muted fs-xs font-mono mt-2", "{fname}" }
                                                                }
                                                            }
                                                            if *show_author.read() {
                                                                td { class: "text-secondary", "{b.author}" }
                                                            }
                                                            if *show_series.read() {
                                                                td { class: "muted", "{series_label}" }
                                                            }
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
                                                                            div { class: "h-full bg-accent", style: "width: {pct}%;" }
                                                                        }
                                                                        span { class: "fs-xs muted", "{pct:.0}%" }
                                                                    }
                                                                }
                                                            }
                                                            if on_select_book.is_some() || on_read_book.is_some() {
                                                                td {
                                                                    class: "text-right",
                                                                    onclick: move |e| e.stop_propagation(),
                                                                    if has_vb {
                                                                        div { class: "inline-flex gap-6",
                                                                            if let Some(read_cb) = on_read_book {
                                                                                button {
                                                                                    class: "btn btn-secondary fs-xs py-4 px-8",
                                                                                    title: translate(locale, "table.read_short"),
                                                                                    onclick: move |_| read_cb.call(b_read.clone()),
                                                                                    "📖"
                                                                                }
                                                                            }
                                                                            if let Some(sel_cb) = on_select_book {
                                                                                button {
                                                                                    class: "btn btn-secondary fs-xs py-4 px-8",
                                                                                    title: translate(locale, "table.details_short"),
                                                                                    onclick: move |_| sel_cb.call(b_detail.clone()),
                                                                                    "ℹ️"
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
                                    if filtered_len > shown_len {
                                        div { class: "row justify-center py-12 px-16",
                                            button {
                                                class: "btn btn-secondary fs-sm rounded-lg py-6 px-16",
                                                onclick: move |_| visible_limit.set(cur_limit + 250),
                                                {translate_fmt(locale, "device_manager.show_more", &[("shown", &shown_len.to_string()), ("total", &filtered_len.to_string())])}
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
