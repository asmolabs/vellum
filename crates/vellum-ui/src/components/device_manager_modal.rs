use dioxus::prelude::*;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use vellum_core::{
    language_flag, language_flag_and_name, translate, translate_fmt, ConnectedDevice,
    DeviceComparison, DeviceService, DeviceSortOption, Locale, TransferFilter,
};
use vellum_domain::DeviceKind;

use crate::components::{IconKind, LucideIcon};

#[component]
pub fn DeviceManagerModal(
    locale: Locale,
    device_service: Arc<DeviceService>,
    connected_devices: Signal<Vec<ConnectedDevice>>,
    #[props(default = false)] embedded: bool,
    on_close: EventHandler<()>,
    on_updated: EventHandler<()>,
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

                    // Tabs Header, Search & Sort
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
                        let has_active_filters = transfer_filter.is_active();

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

                        let to_transfer = if cur_tab == 0 {
                            comp.books_to_transfer_sorted(&transfer_filter, cur_sort)
                        } else {
                            Vec::new()
                        };
                        let outdated_list = if cur_tab == 3 {
                            comp.filter_and_sort_device_entries(
                                &comp.outdated_on_device,
                                &transfer_filter,
                                cur_sort,
                            )
                        } else {
                            Vec::new()
                        };
                        let on_dev = if cur_tab == 1 {
                            comp.filter_and_sort_device_entries(
                                &comp.present_on_device,
                                &transfer_filter,
                                cur_sort,
                            )
                        } else {
                            Vec::new()
                        };
                        let only_dev = if cur_tab == 2 {
                            comp.filter_and_sort_device_entries(
                                &comp.on_device_not_in_vellum,
                                &transfer_filter,
                                cur_sort,
                            )
                        } else {
                            Vec::new()
                        };

                        let filtered_tab_count = match cur_tab {
                            0 => to_transfer.len(),
                            3 => outdated_list.len(),
                            1 => on_dev.len(),
                            _ => only_dev.len(),
                        };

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

                        let cur_limit = *visible_limit.read();

                        rsx! {
                            div {
                                class: "row border-b-line justify-between flex-wrap gap-12 py-12 px-24",
                                div { class: "flex gap-6 flex-wrap",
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
                                }

                                div { class: "row gap-8 flex-wrap",
                                    div { class: "row w-260 gap-6 rounded-lg border-line bg-surface py-4 px-10",
                                        LucideIcon { kind: IconKind::Search, size: 14 }
                                        input {
                                            r#type: "text",
                                            class: "flex-1 bg-transparent border-0 outline-none text-primary fs-sm min-w-0",
                                            placeholder: translate(locale, "device_manager.search_placeholder"),
                                            value: "{cur_q}",
                                            oninput: move |evt: FormEvent| {
                                                search_query.set(evt.value());
                                                visible_limit.set(250);
                                            },
                                        }
                                        if !cur_q.is_empty() {
                                            button {
                                                class: "bg-none border-0 muted pointer fs-xs py-0 px-4",
                                                onclick: move |_| {
                                                    search_query.set(String::new());
                                                    visible_limit.set(250);
                                                },
                                                "✕"
                                            }
                                        }
                                    }

                                    select {
                                        class: "input-field fs-sm rounded-lg bg-surface text-primary border-line pointer py-6 px-10",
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
                                }
                            }

                            // Unified Library-parity Filter Bar (Series, Author, Tag, Format, Language, Status, Min Rating)
                            div {
                                class: "row bg-sidebar border-b-line gap-8 flex-wrap py-8 px-24",
                                select {
                                    class: "input-field fs-sm rounded-md bg-surface text-primary border-line max-w-200 py-4 px-8",
                                    value: "{f_series}",
                                    onchange: move |evt: FormEvent| {
                                        filter_series.set(evt.value());
                                        visible_limit.set(250);
                                    },
                                    option { value: "", {translate(locale, "device_manager.filter_all_series")} }
                                    option { value: "__none__", {translate(locale, "device_manager.filter_no_series")} }
                                    for (s_name, cnt) in stats.series.iter() {
                                        option { value: "{s_name}", "{s_name} ({cnt})" }
                                    }
                                }
                                select {
                                    class: "input-field fs-sm rounded-md bg-surface text-primary border-line max-w-180 py-4 px-8",
                                    value: "{f_author}",
                                    onchange: move |evt: FormEvent| {
                                        filter_author.set(evt.value());
                                        visible_limit.set(250);
                                    },
                                    option { value: "", {translate(locale, "device_manager.filter_all_authors")} }
                                    for (a_name, cnt) in stats.authors.iter() {
                                        option { value: "{a_name}", "{a_name} ({cnt})" }
                                    }
                                }
                                if !stats.tags.is_empty() || !f_tag.is_empty() {
                                    select {
                                        class: "input-field fs-sm rounded-md bg-surface text-primary border-line max-w-180 py-4 px-8",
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
                                select {
                                    class: "input-field fs-sm rounded-md bg-surface text-primary border-line py-4 px-8",
                                    value: "{f_format}",
                                    onchange: move |evt: FormEvent| {
                                        filter_format.set(evt.value());
                                        visible_limit.set(250);
                                    },
                                    option { value: "", {translate(locale, "device_manager.filter_all_formats")} }
                                    for (fmt_name, cnt) in stats.formats.iter() {
                                        option { value: "{fmt_name}", "{fmt_name} ({cnt})" }
                                    }
                                }
                                select {
                                    class: "input-field fs-sm rounded-md bg-surface text-primary border-line py-4 px-8",
                                    value: "{f_lang}",
                                    onchange: move |evt: FormEvent| {
                                        filter_language.set(evt.value());
                                        visible_limit.set(250);
                                    },
                                    option { value: "", {translate(locale, "device_manager.filter_all_languages")} }
                                    for (lang_code, cnt) in stats.languages.iter() {
                                        {
                                            let label = match language_flag_and_name(lang_code) {
                                                Some((flag, name)) => format!("{flag} {name} ({cnt})"),
                                                None => format!("🌐 {} ({cnt})", lang_code.to_uppercase()),
                                            };
                                            rsx! {
                                                option { value: "{lang_code}", "{label}" }
                                            }
                                        }
                                    }
                                    option { value: "unknown", {translate(locale, "device_manager.filter_unknown_lang")} }
                                }
                                select {
                                    class: "input-field fs-sm rounded-md bg-surface text-primary border-line py-4 px-8",
                                    value: "{f_status}",
                                    onchange: move |evt: FormEvent| {
                                        filter_status.set(evt.value());
                                        visible_limit.set(250);
                                    },
                                    option { value: "all", {translate(locale, "device_manager.filter_all_statuses")} }
                                    option { value: "reading", {translate(locale, "nav.reading")} }
                                    option { value: "to_read", {translate(locale, "nav.to_read")} }
                                    option { value: "finished", {translate(locale, "nav.finished")} }
                                }
                                select {
                                    class: "input-field fs-sm rounded-md bg-surface text-primary border-line py-4 px-8",
                                    value: match f_rating {
                                        Some(r) => r.to_string(),
                                        None => String::new(),
                                    },
                                    onchange: move |evt: FormEvent| {
                                        filter_min_rating.set(evt.value().parse::<i32>().ok());
                                        visible_limit.set(250);
                                    },
                                    option { value: "", {translate(locale, "device_manager.filter_all_ratings")} }
                                    option { value: "3", "3+ ★" }
                                    option { value: "4", "4+ ★" }
                                    option { value: "5", "5 ★" }
                                }
                                if has_active_filters {
                                    button {
                                        class: "btn btn-ghost fs-xs muted py-4 px-8",
                                        onclick: move |_| {
                                            search_query.set(String::new());
                                            filter_series.set(String::new());
                                            filter_author.set(String::new());
                                            filter_tag.set(String::new());
                                            filter_format.set(String::new());
                                            filter_language.set(String::new());
                                            filter_status.set("all".to_string());
                                            filter_min_rating.set(None);
                                            visible_limit.set(250);
                                        },
                                        {translate(locale, "device_manager.filter_reset")}
                                    }
                                }
                                span { class: "fs-xs muted ml-auto",
                                    "{filtered_tab_count} / {total_tab_count}"
                                }
                            }

                            // Tab 0: To Transfer
                            if cur_tab == 0 {
                                {
                                    let all_ids: HashSet<String> = to_transfer.iter().map(|b| b.id.clone()).collect();
                                    let ids_for_select = all_ids.clone();
                                    let cur_batch = *batch_size.read();
                                    let batch_ids: HashSet<String> = if cur_batch == 0 {
                                        all_ids.clone()
                                    } else {
                                        to_transfer.iter().take(cur_batch).map(|b| b.id.clone()).collect()
                                    };
                                    let batch_len = batch_ids.len();
                                    let filtered_ids_for_batch: Vec<String> =
                                        to_transfer.iter().map(|b| b.id.clone()).collect();
                                    let filtered_len = to_transfer.len();
                                    let shown_len = filtered_len.min(cur_limit);

                                    rsx! {
                                        div { class: "stack flex-1 min-h-0 overflow-hidden",
                                            div {
                                                class: "row bg-surface-elevated border-b-line justify-between py-10 px-24",
                                                div { class: "row gap-8 flex-wrap",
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
                                                        onclick: move |_| selected_transfer_ids.set(batch_ids.clone()),
                                                        {translate_fmt(locale, "device_manager.select_batch", &[("count", &batch_len.to_string())])}
                                                    }
                                                    span { class: "text-line", "|" }
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_transfer_ids.set(ids_for_select.clone()),
                                                        {translate_fmt(locale, "device_manager.select_filtered", &[("count", &filtered_len.to_string())])}
                                                    }
                                                    span { class: "text-line", "|" }
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_transfer_ids.set(HashSet::new()),
                                                        {translate(locale, "device_manager.deselect_all")}
                                                    }
                                                    span { class: "fs-sm muted ml-8",
                                                        {translate_fmt(locale, "device_manager.selected_count", &[("count", &selected_transfer_ids.read().len().to_string())])}
                                                    }
                                                }

                                                div { class: "row gap-10",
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
                                                    button {
                                                        class: "btn btn-primary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                                        disabled: *is_transferring.read() || selected_transfer_ids.read().is_empty(),
                                                        onclick: move |_| do_transfer.call(()),
                                                        if *is_transferring.read() {
                                                            LucideIcon { kind: IconKind::RefreshCw, size: 14 }
                                                            span { {translate(locale, "device_manager.transferring")} }
                                                        } else {
                                                            LucideIcon { kind: IconKind::Upload, size: 14 }
                                                            span { {translate_fmt(locale, "device_manager.transfer_btn", &[("count", &selected_transfer_ids.read().len().to_string())])} }
                                                        }
                                                    }
                                                }
                                            }

                                            if to_transfer.is_empty() {
                                                div { class: "text-center muted fs-md p-48",
                                                    {translate(locale, "device_manager.empty_to_transfer")}
                                                }
                                            } else {
                                                div { class: if embedded { "flex-1 overflow-y-auto min-h-0" } else { "flex-1 overflow-y-auto max-h-400" },
                                                    table { class: "w-full border-collapse fs-md text-left",
                                                        thead {
                                                            tr { class: "border-b-line muted fs-sm",
                                                                th { class: "w-44 py-10 px-16", "" }
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th { class: "w-120 py-10 px-16", {translate(locale, "toolbar.filter_format")} }
                                                            }
                                                        }
                                                        tbody {
                                                            for b in to_transfer.iter().take(cur_limit) {
                                                                {
                                                                    let b_id = b.id.clone();
                                                                    let is_chk = selected_transfer_ids.read().contains(&b_id);
                                                                    let fmt_str = b.formats.iter().map(|f| f.format.to_uppercase()).collect::<Vec<_>>().join(", ");
                                                                    let flag_str = b.language.as_deref().and_then(language_flag).unwrap_or("");
                                                                    rsx! {
                                                                        tr {
                                                                            key: "{b_id}",
                                                                            class: "book-row border-b-line pointer transition-bg",
                                                                            onclick: {
                                                                                let id_toggle = b_id.clone();
                                                                                move |_| {
                                                                                    let mut set = selected_transfer_ids.read().clone();
                                                                                    if set.contains(&id_toggle) {
                                                                                        set.remove(&id_toggle);
                                                                                    } else {
                                                                                        set.insert(id_toggle.clone());
                                                                                    }
                                                                                    selected_transfer_ids.set(set);
                                                                                }
                                                                            },
                                                                            td { class: "text-center py-10 px-16",
                                                                                input {
                                                                                    r#type: "checkbox",
                                                                                    checked: is_chk,
                                                                                    onclick: move |e| e.stop_propagation(),
                                                                                    onchange: {
                                                                                        let id_c = b_id.clone();
                                                                                        move |_| {
                                                                                            let mut set = selected_transfer_ids.read().clone();
                                                                                            if set.contains(&id_c) {
                                                                                                set.remove(&id_c);
                                                                                            } else {
                                                                                                set.insert(id_c.clone());
                                                                                            }
                                                                                            selected_transfer_ids.set(set);
                                                                                        }
                                                                                    }
                                                                                }
                                                                            }
                                                                            td { class: "font-medium text-primary py-10 px-16",
                                                                                if !flag_str.is_empty() {
                                                                                    span { class: "mr-6", "{flag_str}" }
                                                                                }
                                                                                "{b.title}"
                                                                            }
                                                                            td { class: "text-secondary py-10 px-16",
                                                                                "{b.author}"
                                                                            }
                                                                            td { class: "muted fs-sm py-10 px-16",
                                                                                "{fmt_str}"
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

                            // Tab 3: Outdated / Re-imported books to replace on device
                            if cur_tab == 3 {
                                {
                                    let filtered_len = outdated_list.len();
                                    let shown_len = filtered_len.min(cur_limit);
                                    let all_outdated_paths: HashSet<PathBuf> =
                                        outdated_list.iter().map(|d| d.relative_path.clone()).collect();
                                    let paths_for_select = all_outdated_paths.clone();

                                    rsx! {
                                        div { class: "stack flex-1 min-h-0 overflow-hidden",
                                            div {
                                                class: "row bg-surface-elevated border-b-line justify-between py-10 px-24",
                                                div { class: "row gap-10",
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_outdated_paths.set(paths_for_select.clone()),
                                                        {translate_fmt(locale, "device_manager.select_filtered", &[("count", &filtered_len.to_string())])}
                                                    }
                                                    span { class: "text-line", "|" }
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_outdated_paths.set(HashSet::new()),
                                                        {translate(locale, "device_manager.deselect_all")}
                                                    }
                                                    span { class: "fs-sm muted ml-8",
                                                        {translate_fmt(locale, "device_manager.selected_count", &[("count", &selected_outdated_paths.read().len().to_string())])}
                                                    }
                                                }

                                                button {
                                                    class: "btn btn-primary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                                    disabled: *is_replacing.read() || selected_outdated_paths.read().is_empty(),
                                                    onclick: move |_| {
                                                        let paths: Vec<PathBuf> = selected_outdated_paths.peek().iter().cloned().collect();
                                                        pending_device_replace.set(Some(paths));
                                                    },
                                                    span {
                                                        {if *is_replacing.read() {
                                                            translate(locale, "device_manager.replacing").to_string()
                                                        } else {
                                                            translate_fmt(locale, "device_manager.replace_btn", &[("count", &selected_outdated_paths.read().len().to_string())])
                                                        }}
                                                    }
                                                }
                                            }

                                            div { class: if embedded { "flex-1 min-h-0 overflow-y-auto" } else { "flex-1 min-h-0 overflow-y-auto max-h-450" },
                                                if outdated_list.is_empty() {
                                                    div { class: "text-center muted fs-md p-48",
                                                        {translate(locale, "device_manager.empty_to_replace")}
                                                    }
                                                } else {
                                                    table { class: "w-full border-collapse fs-md text-left",
                                                        thead {
                                                            tr { class: "border-b-line muted fs-sm",
                                                                th { class: "w-44 py-10 px-16", "" }
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th { class: "w-140 py-10 px-16", {translate(locale, "device_manager.col_file")} }
                                                            }
                                                        }
                                                        tbody {
                                                            for d in outdated_list.iter().take(cur_limit) {
                                                                {
                                                                    let rel_p = d.relative_path.clone();
                                                                    let is_chk = selected_outdated_paths.read().contains(&rel_p);
                                                                    let flag_str = comp
                                                                        .matched_books_by_path
                                                                        .get(&rel_p)
                                                                        .and_then(|mb| mb.language.as_deref())
                                                                        .and_then(language_flag)
                                                                        .unwrap_or("");
                                                                    rsx! {
                                                                        tr {
                                                                            key: "{d.filename}",
                                                                            class: "book-row border-b-line pointer",
                                                                            onclick: {
                                                                                let p_toggle = rel_p.clone();
                                                                                move |_| {
                                                                                    let mut set = selected_outdated_paths.read().clone();
                                                                                    if set.contains(&p_toggle) {
                                                                                        set.remove(&p_toggle);
                                                                                    } else {
                                                                                        set.insert(p_toggle.clone());
                                                                                    }
                                                                                    selected_outdated_paths.set(set);
                                                                                }
                                                                            },
                                                                            td { class: "text-center py-10 px-16",
                                                                                input {
                                                                                    r#type: "checkbox",
                                                                                    checked: is_chk,
                                                                                    onclick: move |e| e.stop_propagation(),
                                                                                    onchange: {
                                                                                        let p_c = rel_p.clone();
                                                                                        move |_| {
                                                                                            let mut set = selected_outdated_paths.read().clone();
                                                                                            if set.contains(&p_c) {
                                                                                                set.remove(&p_c);
                                                                                            } else {
                                                                                                set.insert(p_c.clone());
                                                                                            }
                                                                                            selected_outdated_paths.set(set);
                                                                                        }
                                                                                    }
                                                                                }
                                                                            }
                                                                            td { class: "font-medium text-primary py-10 px-16",
                                                                                if !flag_str.is_empty() {
                                                                                    span { class: "mr-6", "{flag_str}" }
                                                                                }
                                                                                "{d.title}"
                                                                            }
                                                                            td { class: "text-secondary py-10 px-16",
                                                                                "{d.author}"
                                                                            }
                                                                            td { class: "muted fs-xs font-mono py-10 px-16",
                                                                                "{d.filename}"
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

                            // Tab 1: On Device
                            if cur_tab == 1 {
                                {
                                    let filtered_len = on_dev.len();
                                    let shown_len = filtered_len.min(cur_limit);
                                    let all_on_dev_paths: HashSet<PathBuf> = on_dev.iter().map(|d| d.relative_path.clone()).collect();
                                    let paths_for_select = all_on_dev_paths.clone();

                                    rsx! {
                                        div { class: "stack flex-1 min-h-0 overflow-hidden",
                                            div {
                                                class: "row bg-surface-elevated border-b-line justify-between py-10 px-24",
                                                div { class: "row gap-10",
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_on_device_paths.set(paths_for_select.clone()),
                                                        {translate_fmt(locale, "device_manager.select_filtered", &[("count", &filtered_len.to_string())])}
                                                    }
                                                    span { class: "text-line", "|" }
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_on_device_paths.set(HashSet::new()),
                                                        {translate(locale, "device_manager.deselect_all")}
                                                    }
                                                    span { class: "fs-sm muted ml-8",
                                                        {translate_fmt(locale, "device_manager.selected_count", &[("count", &selected_on_device_paths.read().len().to_string())])}
                                                    }
                                                }

                                                div { class: "row gap-10",
                                                    button {
                                                        class: "btn btn-primary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                                        disabled: *is_replacing.read() || *is_deleting.read() || selected_on_device_paths.read().is_empty(),
                                                        onclick: move |_| {
                                                            let paths: Vec<PathBuf> = selected_on_device_paths.peek().iter().cloned().collect();
                                                            pending_device_replace.set(Some(paths));
                                                        },
                                                        span {
                                                            {if *is_replacing.read() {
                                                                translate(locale, "device_manager.replacing").to_string()
                                                            } else {
                                                                translate_fmt(locale, "device_manager.replace_btn", &[("count", &selected_on_device_paths.read().len().to_string())])
                                                            }}
                                                        }
                                                    }

                                                    button {
                                                        class: "btn btn-secondary fs-md rounded-lg inline-flex items-center gap-8 border-c-danger-45 text-danger-fg py-6 px-16",
                                                        disabled: *is_deleting.read() || *is_replacing.read() || selected_on_device_paths.read().is_empty(),
                                                        onclick: move |_| {
                                                            let paths: Vec<PathBuf> = selected_on_device_paths.peek().iter().cloned().collect();
                                                            pending_device_delete.set(Some(paths));
                                                        },
                                                        span {
                                                            {if *is_deleting.read() {
                                                                translate(locale, "device_manager.deleting").to_string()
                                                            } else {
                                                                translate_fmt(locale, "device_manager.delete_btn", &[("count", &selected_on_device_paths.read().len().to_string())])
                                                            }}
                                                        }
                                                    }
                                                }
                                            }

                                            div { class: if embedded { "flex-1 min-h-0 overflow-y-auto" } else { "flex-1 min-h-0 overflow-y-auto max-h-450" },
                                                if on_dev.is_empty() {
                                                    div { class: "text-center muted fs-md p-48",
                                                        {translate(locale, "device_manager.empty_on_device")}
                                                    }
                                                } else {
                                                    table { class: "w-full border-collapse fs-md text-left",
                                                        thead {
                                                            tr { class: "border-b-line muted fs-sm",
                                                                th { class: "w-44 py-10 px-16", "" }
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th { class: "w-140 py-10 px-16", {translate(locale, "device_manager.col_file")} }
                                                                th {
                                                                    class: "w-120 py-10 px-16 pointer",
                                                                    onclick: move |_| current_sort.set(DeviceSortOption::ProgressDesc),
                                                                    "{translate(locale, \"device_manager.col_progress\")}{progress_sort_arrow}"
                                                                }
                                                            }
                                                        }
                                                        tbody {
                                                            for d in on_dev.iter().take(cur_limit) {
                                                                {
                                                                    let rel_p = d.relative_path.clone();
                                                                    let is_chk = selected_on_device_paths.read().contains(&rel_p);
                                                                    let flag_str = comp
                                                                        .matched_books_by_path
                                                                        .get(&rel_p)
                                                                        .and_then(|mb| mb.language.as_deref())
                                                                        .and_then(language_flag)
                                                                        .unwrap_or("");
                                                                    rsx! {
                                                                        tr {
                                                                            key: "{d.filename}",
                                                                            class: "book-row border-b-line pointer",
                                                                            onclick: {
                                                                                let p_toggle = rel_p.clone();
                                                                                move |_| {
                                                                                    let mut set = selected_on_device_paths.read().clone();
                                                                                    if set.contains(&p_toggle) {
                                                                                        set.remove(&p_toggle);
                                                                                    } else {
                                                                                        set.insert(p_toggle.clone());
                                                                                    }
                                                                                    selected_on_device_paths.set(set);
                                                                                }
                                                                            },
                                                                            td { class: "text-center py-10 px-16",
                                                                                input {
                                                                                    r#type: "checkbox",
                                                                                    checked: is_chk,
                                                                                    onclick: move |e| e.stop_propagation(),
                                                                                    onchange: {
                                                                                        let p_c = rel_p.clone();
                                                                                        move |_| {
                                                                                            let mut set = selected_on_device_paths.read().clone();
                                                                                            if set.contains(&p_c) {
                                                                                                set.remove(&p_c);
                                                                                            } else {
                                                                                                set.insert(p_c.clone());
                                                                                            }
                                                                                            selected_on_device_paths.set(set);
                                                                                        }
                                                                                    }
                                                                                }
                                                                            }
                                                                            td { class: "font-medium text-primary py-10 px-16",
                                                                                if !flag_str.is_empty() {
                                                                                    span { class: "mr-6", "{flag_str}" }
                                                                                }
                                                                                "{d.title}"
                                                                            }
                                                                            td { class: "text-secondary py-10 px-16",
                                                                                "{d.author}"
                                                                            }
                                                                            td { class: "muted fs-xs font-mono py-10 px-16",
                                                                                "{d.filename}"
                                                                            }
                                                                            td { class: "text-accent fs-sm py-10 px-16",
                                                                                if let Some(pct) = d.progress_percent {
                                                                                    "{pct:.0}%"
                                                                                } else {
                                                                                    "—"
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

                            // Tab 2: Only on Device
                            if cur_tab == 2 {
                                {
                                    let filtered_len = only_dev.len();
                                    let shown_len = filtered_len.min(cur_limit);
                                    let all_paths: HashSet<PathBuf> = only_dev.iter().map(|d| d.relative_path.clone()).collect();
                                    let paths_for_select = all_paths.clone();

                                    rsx! {
                                        div { class: "stack flex-1 min-h-0 overflow-hidden",
                                            div {
                                                class: "row bg-surface-elevated border-b-line justify-between py-10 px-24",
                                                div { class: "row gap-10",
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_import_paths.set(paths_for_select.clone()),
                                                        {translate_fmt(locale, "device_manager.select_filtered", &[("count", &filtered_len.to_string())])}
                                                    }
                                                    span { class: "text-line", "|" }
                                                    button {
                                                        class: "btn btn-ghost fs-sm py-4 px-8",
                                                        onclick: move |_| selected_import_paths.set(HashSet::new()),
                                                        {translate(locale, "device_manager.deselect_all")}
                                                    }
                                                    span { class: "fs-sm muted ml-8",
                                                        {translate_fmt(locale, "device_manager.selected_count", &[("count", &selected_import_paths.read().len().to_string())])}
                                                    }
                                                }

                                                div { class: "row gap-8",
                                                    button {
                                                        class: "btn btn-secondary fs-md rounded-lg inline-flex items-center gap-8 border-c-danger-45 text-danger-fg py-6 px-16",
                                                        disabled: *is_deleting.read() || selected_import_paths.read().is_empty(),
                                                        onclick: move |_| {
                                                            let paths: Vec<PathBuf> = selected_import_paths.peek().iter().cloned().collect();
                                                            pending_device_delete.set(Some(paths));
                                                        },
                                                        span {
                                                            {if *is_deleting.read() {
                                                                translate(locale, "device_manager.deleting").to_string()
                                                            } else {
                                                                translate_fmt(locale, "device_manager.delete_btn", &[("count", &selected_import_paths.read().len().to_string())])
                                                            }}
                                                        }
                                                    }
                                                    button {
                                                        class: "btn btn-secondary fs-md rounded-lg inline-flex items-center gap-8 py-6 px-16",
                                                        disabled: *is_importing.read() || selected_import_paths.read().is_empty(),
                                                        onclick: move |_| do_import.call(()),
                                                        if *is_importing.read() {
                                                            LucideIcon { kind: IconKind::RefreshCw, size: 14 }
                                                            span { {translate(locale, "device_manager.importing")} }
                                                        } else {
                                                            LucideIcon { kind: IconKind::Download, size: 14 }
                                                            span { {translate_fmt(locale, "device_manager.import_btn", &[("count", &selected_import_paths.read().len().to_string())])} }
                                                        }
                                                    }
                                                }
                                            }

                                            if only_dev.is_empty() {
                                                div { class: "text-center muted fs-md p-48",
                                                    {translate(locale, "device_manager.empty_only_device")}
                                                }
                                            } else {
                                                div { class: if embedded { "flex-1 overflow-y-auto min-h-0" } else { "flex-1 overflow-y-auto max-h-400" },
                                                    table { class: "w-full border-collapse fs-md text-left",
                                                        thead {
                                                            tr { class: "border-b-line muted fs-sm",
                                                                th { class: "w-44 py-10 px-16", "" }
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th {
                                                                    class: "py-10 px-16 pointer",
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
                                                                th { class: "w-140 py-10 px-16", {translate(locale, "device_manager.col_file")} }
                                                            }
                                                        }
                                                        tbody {
                                                            for d in only_dev.iter().take(cur_limit) {
                                                                {
                                                                    let rel_p = d.relative_path.clone();
                                                                    let is_chk = selected_import_paths.read().contains(&rel_p);
                                                                    rsx! {
                                                                        tr {
                                                                            key: "{d.filename}",
                                                                            class: "book-row border-b-line pointer",
                                                                            onclick: {
                                                                                let p_toggle = rel_p.clone();
                                                                                move |_| {
                                                                                    let mut set = selected_import_paths.read().clone();
                                                                                    if set.contains(&p_toggle) {
                                                                                        set.remove(&p_toggle);
                                                                                    } else {
                                                                                        set.insert(p_toggle.clone());
                                                                                    }
                                                                                    selected_import_paths.set(set);
                                                                                }
                                                                            },
                                                                            td { class: "text-center py-10 px-16",
                                                                                input {
                                                                                    r#type: "checkbox",
                                                                                    checked: is_chk,
                                                                                    onclick: move |e| e.stop_propagation(),
                                                                                    onchange: {
                                                                                        let p_c = rel_p.clone();
                                                                                        move |_| {
                                                                                            let mut set = selected_import_paths.read().clone();
                                                                                            if set.contains(&p_c) {
                                                                                                set.remove(&p_c);
                                                                                            } else {
                                                                                                set.insert(p_c.clone());
                                                                                            }
                                                                                            selected_import_paths.set(set);
                                                                                        }
                                                                                    }
                                                                                }
                                                                            }
                                                                            td { class: "font-medium text-primary py-10 px-16",
                                                                                "{d.title}"
                                                                            }
                                                                            td { class: "text-secondary py-10 px-16",
                                                                                "{d.author}"
                                                                            }
                                                                            td { class: "muted fs-xs font-mono py-10 px-16",
                                                                                "{d.filename}"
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
            }
        }
    }
}
