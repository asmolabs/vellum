use dioxus::prelude::*;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use vellum_core::{
    translate, translate_fmt, ConnectedDevice, DeviceComparison, DeviceService, Locale,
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
    let initial_kind = devs
        .first()
        .map(|d| d.kind)
        .unwrap_or(DeviceKind::Generic);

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
    let mut error_msg = use_signal(|| None::<String>);
    let mut success_msg = use_signal(|| None::<String>);
    let mut active_tab = use_signal(|| 0_usize); // 0: To Transfer, 1: On Device, 2: Only On Device
    let mut search_query = use_signal(String::new);
    let mut filter_series = use_signal(String::new);
    let mut filter_author = use_signal(String::new);
    let mut filter_format = use_signal(String::new);
    let mut filter_status = use_signal(|| "all".to_string());
    let mut batch_size = use_signal(|| 1000_usize); // 0 = All
    let mut selected_transfer_ids = use_signal(HashSet::<String>::new);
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
                if let Ok(devs) = tokio::task::spawn_blocking(move || ds_detect.detect_connected_devices()).await {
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

                        let all_to_import: HashSet<PathBuf> = comp
                            .on_device_not_in_vellum
                            .iter()
                            .map(|d| d.relative_path.clone())
                            .collect();
                        selected_import_paths.set(all_to_import);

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
            let fmt_opt = if fmt_sel == "auto" { None } else { Some(fmt_sel) };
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
                        let deleted_set: HashSet<PathBuf> = paths_for_filter.into_iter().collect();
                        let maybe_comp = comparison.read().clone();
                        if let Some(mut comp) = maybe_comp {
                            comp.present_on_device
                                .retain(|d| !deleted_set.contains(&d.relative_path));
                            comp.on_device_not_in_vellum
                                .retain(|d| !deleted_set.contains(&d.relative_path));
                            comp.device.book_count =
                                comp.present_on_device.len() + comp.on_device_not_in_vellum.len();
                            comparison.set(Some(comp));
                        }
                        selected_on_device_paths.set(HashSet::new());
                        selected_import_paths.set(HashSet::new());
                        success_msg.set(Some(translate_fmt(
                            locale,
                            "device_manager.delete_success",
                            &[("count", &count.to_string())],
                        )));
                        on_updated.call(());
                    }
                    Ok(Err(e)) => error_msg.set(Some(e.to_string())),
                    Err(e) => error_msg.set(Some(e.to_string())),
                }
            });
        }
    });

    let cur_comp = comparison.read().clone();
    let q = search_query.read().trim().to_lowercase();

    rsx! {
        div {
            class: if embedded { "" } else { "modal-backdrop" },
            style: if embedded { "flex: 1; display: flex; flex-direction: column; height: 100%; min-height: 0; width: 100%;" } else { "" },
            onclick: move |_| {
                if !embedded {
                    on_close.call(());
                }
            },
            div {
                class: if embedded { "" } else { "modal-card" },
                style: if embedded {
                    "flex: 1; width: 100%; height: 100%; min-height: 0; display: flex; flex-direction: column; padding: 0; overflow: hidden; border-radius: 12px; background: var(--bg-surface); border: 1px solid var(--border-color);"
                } else {
                    "max-width: 980px; width: 94%; max-height: 88vh; display: flex; flex-direction: column; padding: 0; overflow: hidden; border-radius: 16px; background: var(--bg-surface); border: 1px solid var(--border-color); box-shadow: 0 20px 40px rgba(0,0,0,0.35);"
                },
                onclick: move |e| e.stop_propagation(),

                // Header
                div {
                    style: "padding: 20px 24px; border-bottom: 1px solid var(--border-color); display: flex; justify-content: space-between; align-items: center; background: var(--bg-surface-elevated, var(--bg-surface));",
                    div { style: "display: flex; align-items: center; gap: 12px;",
                        span {
                            style: "width: 40px; height: 40px; border-radius: 10px; background: var(--accent-glow); color: var(--accent-primary); display: inline-flex; align-items: center; justify-content: center;",
                            LucideIcon { kind: IconKind::BookOpen, size: 22 }
                        }
                        div {
                            h2 { style: "font-size: 17px; font-weight: 700; margin: 0 0 3px 0; color: var(--text-primary);",
                                {translate(locale, "device_manager.title")}
                            }
                            p { style: "font-size: 12px; margin: 0; color: var(--text-muted);",
                                {translate(locale, "device_manager.subtitle")}
                            }
                        }
                    }
                    button {
                        class: "btn-icon",
                        style: "width: 32px; height: 32px; border-radius: 8px; border: none; background: transparent; cursor: pointer; color: var(--text-muted); display: flex; align-items: center; justify-content: center;",
                        onclick: move |_| on_close.call(()),
                        LucideIcon { kind: IconKind::X, size: 18 }
                    }
                }

                // Device selector & Controls bar
                div {
                    style: "padding: 12px 24px; background: var(--bg-sidebar); border-bottom: 1px solid var(--border-color); display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px;",
                    div { style: "display: flex; align-items: center; gap: 10px;",
                        span { style: "font-size: 13px; font-weight: 600; color: var(--text-secondary);",
                            {translate(locale, "device_manager.connected")}
                        }
                        select {
                            class: "input-field",
                            style: "padding: 5px 12px; font-size: 13px; font-weight: 500; border-radius: 8px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color); cursor: pointer;",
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
                            option { value: "generic", "📱 Xteink / Liseuse USB Générique / SD" }
                            option { value: "kobo", "📖 Kobo eReader (KEPUB)" }
                            option { value: "kindle", "📱 Amazon Kindle (AZW3/MOBI)" }
                        }

                        if let Some(ref mount) = *custom_mount.read() {
                            span {
                                style: "font-size: 12px; color: var(--accent-primary); background: var(--accent-glow); padding: 4px 10px; border-radius: 6px; font-family: monospace;",
                                "{mount.display()}"
                            }
                        } else if let Some(ref comp) = cur_comp {
                            span {
                                style: "font-size: 12px; color: var(--text-muted); background: var(--bg-surface); border: 1px solid var(--border-color); padding: 4px 10px; border-radius: 6px;",
                                "{comp.device.mount_point.display()}"
                            }
                        }
                    }

                    div { style: "display: flex; align-items: center; gap: 8px;",
                        button {
                            class: "btn btn-secondary",
                            style: "font-size: 12px; padding: 6px 12px; border-radius: 8px; display: inline-flex; align-items: center; gap: 6px;",
                            onclick: move |_| {
                                if let Some(folder) = crate::platform::pick_folder("Sélectionnez la liseuse ou le dossier monté") {
                                    custom_mount.set(Some(folder));
                                    load_comparison.call(());
                                }
                            },
                            LucideIcon { kind: IconKind::FolderPlus, size: 14 }
                            span { {translate(locale, "device_manager.select_custom_mount")} }
                        }
                        button {
                            class: "btn btn-secondary",
                            style: "font-size: 12px; padding: 6px 12px; border-radius: 8px; display: inline-flex; align-items: center; gap: 6px;",
                            disabled: *is_loading.read(),
                            onclick: move |_| load_comparison.call(()),
                            LucideIcon { kind: IconKind::RefreshCw, size: 14 }
                            span { {translate(locale, "device_manager.refresh")} }
                        }
                        if cur_comp.is_some() || custom_mount.read().is_some() {
                            button {
                                class: "btn btn-secondary",
                                style: "font-size: 12px; padding: 6px 12px; border-radius: 8px; display: inline-flex; align-items: center; gap: 6px; border-color: rgba(59, 130, 246, 0.45); color: #60a5fa;",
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
                                class: "btn btn-secondary",
                                style: "font-size: 12px; padding: 6px 12px; border-radius: 8px; display: inline-flex; align-items: center; gap: 6px; border-color: rgba(245, 158, 11, 0.45); color: #fbbf24;",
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
                    style: "padding: 8px 24px; background: var(--bg-surface); border-bottom: 1px solid var(--border-color); display: flex; align-items: center; gap: 8px; flex-wrap: wrap;",
                    span { style: "font-size: 12px; font-weight: 600; color: var(--text-secondary);",
                        {translate(locale, "device_manager.naming_template_label")}
                    }
                    select {
                        class: "input-field",
                        style: "padding: 4px 8px; font-size: 12px; border-radius: 6px; background: var(--bg-sidebar); color: var(--text-primary); border: 1px solid var(--border-color); cursor: pointer;",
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
                        option { value: String::from("{author_initial}/{author}/{title}"), { "Kindle Scribe ({author_initial}/{author}/{title})" } }
                        option { value: String::from("{author}/{bracket_title}"), { "Kobo Crochets ({author}/{bracket_title})" } }
                        option { value: String::from("{author}/{if_series:{series}/T.{series_index:02} - }{title}"), { "Classique série ({author}/{series}/T.02 - {title})" } }
                        option { value: String::from("{author}/{title}"), { "Par auteur ({author}/{title})" } }
                        option { value: String::from("{title}"), { "Plat ({title})" } }
                    }
                    input {
                        r#type: "text",
                        class: "input-field",
                        style: "flex: 1; min-width: 220px; padding: 4px 10px; font-size: 12px; font-family: monospace; border-radius: 6px; border: 1px solid var(--border-color); background: var(--bg-sidebar); color: var(--text-primary);",
                        value: "{naming_template.read()}",
                        oninput: move |evt: FormEvent| naming_template.set(evt.value()),
                    }
                    button {
                        class: "btn btn-secondary",
                        style: "font-size: 12px; padding: 4px 12px; border-radius: 6px;",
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
                if *is_loading.read() || *is_transferring.read() || *is_importing.read() || *is_syncing_progress.read() || *is_deleting.read() {
                    div {
                        style: "margin: 12px 24px 0; padding: 10px 14px; background: rgba(59, 130, 246, 0.12); border: 1px solid rgba(59, 130, 246, 0.35); border-radius: 8px; color: #60a5fa; font-size: 13px; display: flex; align-items: center; gap: 10px;",
                        span { class: "spin-icon",
                            LucideIcon { kind: IconKind::RefreshCw, size: 15 }
                        }
                        span { {translate(locale, "device_manager.syncing_banner")} }
                    }
                }
                if let Some(ref msg) = *success_msg.read() {
                    div {
                        style: "margin: 12px 24px 0; padding: 10px 14px; background: rgba(16, 185, 129, 0.12); border: 1px solid rgba(16, 185, 129, 0.3); border-radius: 8px; color: #10b981; font-size: 13px;",
                        "{msg}"
                    }
                }
                if let Some(ref msg) = *error_msg.read() {
                    div {
                        style: "margin: 12px 24px 0; padding: 10px 14px; background: rgba(239, 68, 68, 0.12); border: 1px solid rgba(239, 68, 68, 0.3); border-radius: 8px; color: #ef4444; font-size: 13px;",
                        "{msg}"
                    }
                }

                // Body content
                if *is_loading.read() {
                    div {
                        style: "padding: 60px; text-align: center; color: var(--text-muted); display: flex; flex-direction: column; align-items: center; gap: 12px;",
                        span { class: "spin-icon",
                            LucideIcon { kind: IconKind::RefreshCw, size: 28 }
                        }
                        span { style: "font-size: 14px; font-weight: 500; color: var(--text-primary);", {translate(locale, "device_manager.detecting")} }
                        span { style: "font-size: 12px; max-width: 460px;", {translate(locale, "device_manager.syncing_banner")} }
                    }
                } else if cur_comp.is_none() {
                    div {
                        style: "padding: 60px 32px; text-align: center; color: var(--text-muted); display: flex; flex-direction: column; align-items: center; gap: 16px;",
                        LucideIcon { kind: IconKind::BookOpen, size: 40 }
                        h3 { style: "margin: 0; font-size: 16px; font-weight: 600; color: var(--text-primary);",
                            {translate(locale, "device_manager.no_device")}
                        }
                        p { style: "margin: 0; max-width: 500px; font-size: 13px; line-height: 1.5;",
                            {translate(locale, "device_manager.no_device_desc")}
                        }
                        button {
                            class: "btn btn-primary",
                            style: "margin-top: 8px; padding: 8px 18px; border-radius: 8px; font-size: 13px;",
                            onclick: move |_| {
                                if let Some(folder) = crate::platform::pick_folder("Sélectionnez la liseuse ou le dossier monté") {
                                    custom_mount.set(Some(folder));
                                    load_comparison.call(());
                                }
                            },
                            LucideIcon { kind: IconKind::FolderPlus, size: 16 }
                            span { style: "margin-left: 6px;", {translate(locale, "device_manager.select_custom_mount")} }
                        }
                    }
                } else if let Some(ref comp) = cur_comp {
                    // Tabs Header & Search
                    div {
                        style: "padding: 12px 24px; border-bottom: 1px solid var(--border-color); display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px;",
                        div { style: "display: flex; gap: 6px;",
                            button {
                                class: if *active_tab.read() == 0 { "btn btn-primary" } else { "btn btn-ghost" },
                                style: "font-size: 13px; padding: 6px 14px; border-radius: 8px;",
                                onclick: move |_| active_tab.set(0),
                                {translate_fmt(locale, "device_manager.tab_to_transfer", &[("count", &comp.in_vellum_not_on_device.len().to_string())])}
                            }
                            button {
                                class: if *active_tab.read() == 1 { "btn btn-primary" } else { "btn btn-ghost" },
                                style: "font-size: 13px; padding: 6px 14px; border-radius: 8px;",
                                onclick: move |_| active_tab.set(1),
                                {translate_fmt(locale, "device_manager.tab_on_device", &[("count", &comp.present_on_device.len().to_string())])}
                            }
                            button {
                                class: if *active_tab.read() == 2 { "btn btn-primary" } else { "btn btn-ghost" },
                                style: "font-size: 13px; padding: 6px 14px; border-radius: 8px;",
                                onclick: move |_| active_tab.set(2),
                                {translate_fmt(locale, "device_manager.tab_only_device", &[("count", &comp.on_device_not_in_vellum.len().to_string())])}
                            }
                        }

                        div { style: "position: relative; width: 260px;",
                            input {
                                r#type: "text",
                                class: "input-field",
                                style: "width: 100%; font-size: 12px; padding: 6px 12px; border-radius: 8px; border: 1px solid var(--border-color); background: var(--bg-surface); color: var(--text-primary);",
                                placeholder: translate(locale, "device_manager.search_placeholder"),
                                value: "{search_query.read()}",
                                oninput: move |evt: FormEvent| search_query.set(evt.value()),
                            }
                        }
                    }

                    // Tab 0: To Transfer
                    if *active_tab.read() == 0 {
                        {
                            let f_series = filter_series.read().clone();
                            let f_author = filter_author.read().clone();
                            let f_format = filter_format.read().clone();
                            let f_status = filter_status.read().clone();

                            // Collect unique series, authors, formats with counts from `in_vellum_not_on_device`
                            let mut series_counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
                            let mut author_counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
                            let mut format_counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
                            for b in &comp.in_vellum_not_on_device {
                                if let Some(s) = b.series.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                    *series_counts.entry(s.to_string()).or_insert(0) += 1;
                                }
                                let a = b.author.trim();
                                if !a.is_empty() {
                                    *author_counts.entry(a.to_string()).or_insert(0) += 1;
                                }
                                for fmt in &b.formats {
                                    *format_counts.entry(fmt.format.to_uppercase()).or_insert(0) += 1;
                                }
                            }

                            let to_transfer: Vec<_> = comp.in_vellum_not_on_device
                                .iter()
                                .filter(|b| {
                                    let text_ok = q.is_empty()
                                        || b.title.to_lowercase().contains(&q)
                                        || b.author.to_lowercase().contains(&q)
                                        || b.series.as_deref().unwrap_or("").to_lowercase().contains(&q);
                                    let series_ok = f_series.is_empty()
                                        || (f_series == "__none__" && b.series.as_deref().map(str::trim).unwrap_or("").is_empty())
                                        || b.series.as_deref().map(str::trim) == Some(f_series.as_str());
                                    let author_ok = f_author.is_empty()
                                        || b.author.trim() == f_author.as_str();
                                    let format_ok = f_format.is_empty()
                                        || b.formats.iter().any(|f| f.format.eq_ignore_ascii_case(&f_format));
                                    let status_ok = match f_status.as_str() {
                                        "reading" => b.progress_percent > 0.0 && !b.is_finished,
                                        "to_read" => b.progress_percent == 0.0 && !b.is_finished,
                                        "finished" => b.is_finished,
                                        _ => true,
                                    };
                                    text_ok && series_ok && author_ok && format_ok && status_ok
                                })
                                .cloned()
                                .collect();

                            let has_active_filters = !q.is_empty()
                                || !f_series.is_empty()
                                || !f_author.is_empty()
                                || !f_format.is_empty()
                                || f_status != "all";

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

                            rsx! {
                                div { style: "display: flex; flex-direction: column; flex: 1; min-height: 0; overflow: hidden;",
                                    // Filter bar (Series, Author, Format, Status)
                                    div {
                                        style: "padding: 8px 24px; background: var(--bg-sidebar); border-bottom: 1px solid var(--border-color); display: flex; align-items: center; gap: 8px; flex-wrap: wrap;",
                                        select {
                                            class: "input-field",
                                            style: "padding: 4px 8px; font-size: 12px; border-radius: 6px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color); max-width: 220px;",
                                            value: "{f_series}",
                                            onchange: move |evt: FormEvent| filter_series.set(evt.value()),
                                            option { value: "", {translate(locale, "device_manager.filter_all_series")} }
                                            option { value: "__none__", {translate(locale, "device_manager.filter_no_series")} }
                                            for (s_name, cnt) in series_counts.iter() {
                                                option { value: "{s_name}", "{s_name} ({cnt})" }
                                            }
                                        }
                                        select {
                                            class: "input-field",
                                            style: "padding: 4px 8px; font-size: 12px; border-radius: 6px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color); max-width: 200px;",
                                            value: "{f_author}",
                                            onchange: move |evt: FormEvent| filter_author.set(evt.value()),
                                            option { value: "", {translate(locale, "device_manager.filter_all_authors")} }
                                            for (a_name, cnt) in author_counts.iter() {
                                                option { value: "{a_name}", "{a_name} ({cnt})" }
                                            }
                                        }
                                        select {
                                            class: "input-field",
                                            style: "padding: 4px 8px; font-size: 12px; border-radius: 6px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color);",
                                            value: "{f_format}",
                                            onchange: move |evt: FormEvent| filter_format.set(evt.value()),
                                            option { value: "", {translate(locale, "device_manager.filter_all_formats")} }
                                            for (fmt_name, cnt) in format_counts.iter() {
                                                option { value: "{fmt_name}", "{fmt_name} ({cnt})" }
                                            }
                                        }
                                        select {
                                            class: "input-field",
                                            style: "padding: 4px 8px; font-size: 12px; border-radius: 6px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color);",
                                            value: "{f_status}",
                                            onchange: move |evt: FormEvent| filter_status.set(evt.value()),
                                            option { value: "all", {translate(locale, "device_manager.filter_all_statuses")} }
                                            option { value: "reading", {translate(locale, "nav.reading")} }
                                            option { value: "to_read", {translate(locale, "nav.to_read")} }
                                            option { value: "finished", {translate(locale, "nav.finished")} }
                                        }
                                        if has_active_filters {
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 11px; padding: 4px 8px; color: var(--text-muted);",
                                                onclick: move |_| {
                                                    search_query.set(String::new());
                                                    filter_series.set(String::new());
                                                    filter_author.set(String::new());
                                                    filter_format.set(String::new());
                                                    filter_status.set("all".to_string());
                                                },
                                                {translate(locale, "device_manager.filter_reset")}
                                            }
                                        }
                                        span { style: "margin-left: auto; font-size: 11px; color: var(--text-muted);",
                                            "{filtered_len} / {comp.in_vellum_not_on_device.len()}"
                                        }
                                    }

                                    div {
                                        style: "padding: 10px 24px; background: var(--bg-surface-elevated, var(--bg-surface)); border-bottom: 1px solid var(--border-color); display: flex; align-items: center; justify-content: space-between;",
                                        div { style: "display: flex; align-items: center; gap: 8px; flex-wrap: wrap;",
                                            select {
                                                class: "input-field",
                                                style: "padding: 4px 8px; font-size: 12px; border-radius: 6px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color); cursor: pointer;",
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
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_transfer_ids.set(batch_ids.clone()),
                                                {translate_fmt(locale, "device_manager.select_batch", &[("count", &batch_len.to_string())])}
                                            }
                                            span { style: "color: var(--border-color);", "|" }
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_transfer_ids.set(ids_for_select.clone()),
                                                {translate_fmt(locale, "device_manager.select_filtered", &[("count", &filtered_len.to_string())])}
                                            }
                                            span { style: "color: var(--border-color);", "|" }
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_transfer_ids.set(HashSet::new()),
                                                {translate(locale, "device_manager.deselect_all")}
                                            }
                                            span { style: "font-size: 12px; color: var(--text-muted); margin-left: 8px;",
                                                "({selected_transfer_ids.read().len()} sélectionnés)"
                                            }
                                        }

                                        div { style: "display: flex; align-items: center; gap: 10px;",
                                            select {
                                                class: "input-field",
                                                style: "padding: 5px 10px; font-size: 12px; border-radius: 8px; background: var(--bg-surface); color: var(--text-primary); border: 1px solid var(--border-color); cursor: pointer;",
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
                                                class: "btn btn-primary",
                                                style: "font-size: 13px; padding: 6px 16px; border-radius: 8px; display: inline-flex; align-items: center; gap: 8px;",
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
                                        div { style: "padding: 48px; text-align: center; color: var(--text-muted); font-size: 13px;",
                                            {translate(locale, "device_manager.empty_to_transfer")}
                                        }
                                    } else {
                                        div { style: if embedded { "flex: 1; overflow-y: auto; min-height: 0;" } else { "flex: 1; overflow-y: auto; max-height: 400px;" },
                                            table { style: "width: 100%; border-collapse: collapse; font-size: 13px; text-align: left;",
                                                thead {
                                                    tr { style: "border-bottom: 1px solid var(--border-color); color: var(--text-muted); font-size: 12px;",
                                                        th { style: "width: 44px; padding: 10px 16px;", "" }
                                                        th { style: "padding: 10px 16px;", "Titre" }
                                                        th { style: "padding: 10px 16px;", "Auteur" }
                                                        th { style: "padding: 10px 16px; width: 120px;", "Format" }
                                                    }
                                                }
                                                tbody {
                                                    for b in to_transfer {
                                                        {
                                                            let b_id = b.id.clone();
                                                            let is_chk = selected_transfer_ids.read().contains(&b_id);
                                                            let fmt_str = b.formats.iter().map(|f| f.format.to_uppercase()).collect::<Vec<_>>().join(", ");
                                                            rsx! {
                                                                tr {
                                                                    key: "{b_id}",
                                                                    style: "border-bottom: 1px solid var(--border-color); cursor: pointer; transition: background 0.15s;",
                                                                    class: "book-row",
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
                                                                    td { style: "padding: 10px 16px; text-align: center;",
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
                                                                    td { style: "padding: 10px 16px; font-weight: 500; color: var(--text-primary);",
                                                                        "{b.title}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--text-secondary);",
                                                                        "{b.author}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--text-muted); font-size: 12px;",
                                                                        "{fmt_str}"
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

                    // Tab 1: On Device
                    if *active_tab.read() == 1 {
                        {
                            let on_dev: Vec<_> = comp.present_on_device
                                .iter()
                                .filter(|d| q.is_empty() || d.title.to_lowercase().contains(&q) || d.author.to_lowercase().contains(&q))
                                .cloned()
                                .collect();

                            let all_on_dev_paths: HashSet<PathBuf> = on_dev.iter().map(|d| d.relative_path.clone()).collect();
                            let paths_for_select = all_on_dev_paths.clone();

                            rsx! {
                                div { style: "display: flex; flex-direction: column; flex: 1; min-height: 0; overflow: hidden;",
                                    div {
                                        style: "padding: 10px 24px; background: var(--bg-surface-elevated, var(--bg-surface)); border-bottom: 1px solid var(--border-color); display: flex; align-items: center; justify-content: space-between;",
                                        div { style: "display: flex; align-items: center; gap: 10px;",
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_on_device_paths.set(paths_for_select.clone()),
                                                {translate(locale, "device_manager.select_all")}
                                            }
                                            span { style: "color: var(--border-color);", "|" }
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_on_device_paths.set(HashSet::new()),
                                                {translate(locale, "device_manager.deselect_all")}
                                            }
                                            span { style: "font-size: 12px; color: var(--text-muted); margin-left: 8px;",
                                                "({selected_on_device_paths.read().len()} sélectionnés)"
                                            }
                                        }

                                        button {
                                            class: "btn btn-secondary",
                                            style: "font-size: 13px; padding: 6px 16px; border-radius: 8px; display: inline-flex; align-items: center; gap: 8px; border-color: rgba(239, 68, 68, 0.45); color: #f87171;",
                                            disabled: *is_deleting.read() || selected_on_device_paths.read().is_empty(),
                                            onclick: move |_| {
                                                let paths: Vec<PathBuf> = selected_on_device_paths.peek().iter().cloned().collect();
                                                do_delete.call(paths);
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

                                    div { style: if embedded { "flex: 1; min-height: 0; overflow-y: auto;" } else { "flex: 1; min-height: 0; overflow-y: auto; max-height: 450px;" },
                                        if on_dev.is_empty() {
                                            div { style: "padding: 48px; text-align: center; color: var(--text-muted); font-size: 13px;",
                                                {translate(locale, "device_manager.empty_on_device")}
                                            }
                                        } else {
                                            table { style: "width: 100%; border-collapse: collapse; font-size: 13px; text-align: left;",
                                                thead {
                                                    tr { style: "border-bottom: 1px solid var(--border-color); color: var(--text-muted); font-size: 12px;",
                                                        th { style: "width: 44px; padding: 10px 16px;", "" }
                                                        th { style: "padding: 10px 16px;", "Titre" }
                                                        th { style: "padding: 10px 16px;", "Auteur" }
                                                        th { style: "padding: 10px 16px; width: 140px;", "Fichier" }
                                                        th { style: "padding: 10px 16px; width: 120px;", "Avancement" }
                                                    }
                                                }
                                                tbody {
                                                    for d in on_dev {
                                                        {
                                                            let rel_p = d.relative_path.clone();
                                                            let is_chk = selected_on_device_paths.read().contains(&rel_p);
                                                            rsx! {
                                                                tr {
                                                                    key: "{d.filename}",
                                                                    style: "border-bottom: 1px solid var(--border-color); cursor: pointer;",
                                                                    class: "book-row",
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
                                                                    td { style: "padding: 10px 16px; text-align: center;",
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
                                                                    td { style: "padding: 10px 16px; font-weight: 500; color: var(--text-primary);",
                                                                        "{d.title}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--text-secondary);",
                                                                        "{d.author}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--text-muted); font-size: 11px; font-family: monospace;",
                                                                        "{d.filename}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--accent-primary); font-size: 12px;",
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
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Tab 2: Only on Device
                    if *active_tab.read() == 2 {
                        {
                            let only_dev: Vec<_> = comp.on_device_not_in_vellum
                                .iter()
                                .filter(|d| q.is_empty() || d.title.to_lowercase().contains(&q) || d.author.to_lowercase().contains(&q))
                                .cloned()
                                .collect();

                            let all_paths: HashSet<PathBuf> = only_dev.iter().map(|d| d.relative_path.clone()).collect();
                            let paths_for_select = all_paths.clone();

                            rsx! {
                                div { style: "display: flex; flex-direction: column; flex: 1; min-height: 0; overflow: hidden;",
                                    div {
                                        style: "padding: 10px 24px; background: var(--bg-surface-elevated, var(--bg-surface)); border-bottom: 1px solid var(--border-color); display: flex; align-items: center; justify-content: space-between;",
                                        div { style: "display: flex; align-items: center; gap: 10px;",
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_import_paths.set(paths_for_select.clone()),
                                                {translate(locale, "device_manager.select_all")}
                                            }
                                            span { style: "color: var(--border-color);", "|" }
                                            button {
                                                class: "btn btn-ghost",
                                                style: "font-size: 12px; padding: 4px 8px;",
                                                onclick: move |_| selected_import_paths.set(HashSet::new()),
                                                {translate(locale, "device_manager.deselect_all")}
                                            }
                                            span { style: "font-size: 12px; color: var(--text-muted); margin-left: 8px;",
                                                "({selected_import_paths.read().len()} sélectionnés)"
                                            }
                                        }

                                        div { style: "display: flex; align-items: center; gap: 8px;",
                                            button {
                                                class: "btn btn-secondary",
                                                style: "font-size: 13px; padding: 6px 16px; border-radius: 8px; display: inline-flex; align-items: center; gap: 8px; border-color: rgba(239, 68, 68, 0.45); color: #f87171;",
                                                disabled: *is_deleting.read() || selected_import_paths.read().is_empty(),
                                                onclick: move |_| {
                                                    let paths: Vec<PathBuf> = selected_import_paths.peek().iter().cloned().collect();
                                                    do_delete.call(paths);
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
                                                class: "btn btn-secondary",
                                                style: "font-size: 13px; padding: 6px 16px; border-radius: 8px; display: inline-flex; align-items: center; gap: 8px;",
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
                                        div { style: "padding: 48px; text-align: center; color: var(--text-muted); font-size: 13px;",
                                            {translate(locale, "device_manager.empty_only_device")}
                                        }
                                    } else {
                                        div { style: if embedded { "flex: 1; overflow-y: auto; min-height: 0;" } else { "flex: 1; overflow-y: auto; max-height: 400px;" },
                                            table { style: "width: 100%; border-collapse: collapse; font-size: 13px; text-align: left;",
                                                thead {
                                                    tr { style: "border-bottom: 1px solid var(--border-color); color: var(--text-muted); font-size: 12px;",
                                                        th { style: "width: 44px; padding: 10px 16px;", "" }
                                                        th { style: "padding: 10px 16px;", "Titre" }
                                                        th { style: "padding: 10px 16px;", "Auteur" }
                                                        th { style: "padding: 10px 16px; width: 140px;", "Fichier" }
                                                    }
                                                }
                                                tbody {
                                                    for d in only_dev {
                                                        {
                                                            let rel_p = d.relative_path.clone();
                                                            let is_chk = selected_import_paths.read().contains(&rel_p);
                                                            rsx! {
                                                                tr {
                                                                    key: "{d.filename}",
                                                                    style: "border-bottom: 1px solid var(--border-color); cursor: pointer;",
                                                                    class: "book-row",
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
                                                                    td { style: "padding: 10px 16px; text-align: center;",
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
                                                                    td { style: "padding: 10px 16px; font-weight: 500; color: var(--text-primary);",
                                                                        "{d.title}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--text-secondary);",
                                                                        "{d.author}"
                                                                    }
                                                                    td { style: "padding: 10px 16px; color: var(--text-muted); font-size: 11px; font-family: monospace;",
                                                                        "{d.filename}"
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
    }
}
