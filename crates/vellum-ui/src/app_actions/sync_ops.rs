//! Gestionnaires de synchronisation cloud, liseuses connectées et envoi SMTP/Kindle.

use std::sync::Arc;

use dioxus::prelude::*;
use vellum_core::book_service::BookService;
use vellum_core::{translate, translate_fmt, FolderSyncBackend, SyncService};
use vellum_domain::{Book, CloudSyncMode, DeviceKind, SmtpConfig};

use super::{show_toast, AppActionContext};

pub(super) struct SyncAndDeviceHandlers {
    pub on_export_to_device: EventHandler<(String, DeviceKind)>,
    pub on_sync_device: EventHandler<DeviceKind>,
    pub on_sync_now: EventHandler<()>,
    pub on_sync_full_catalog: EventHandler<()>,
    pub on_pick_sync_folder: EventHandler<()>,
    pub on_auto_detect_folder: EventHandler<()>,
    pub on_toggle_auto_download: EventHandler<bool>,
    pub on_toggle_sync_enabled: EventHandler<bool>,
    pub on_set_sync_mode: EventHandler<CloudSyncMode>,
    pub on_save_gdrive_creds: EventHandler<(String, String, String)>,
    pub on_connect_gdrive: EventHandler<()>,
    pub on_disconnect_gdrive: EventHandler<()>,
    pub on_save_smtp: EventHandler<SmtpConfig>,
    pub on_test_smtp: EventHandler<SmtpConfig>,
    pub on_send_to_kindle: EventHandler<Book>,
}

fn persist_sync_config(
    ss: &SyncService,
    bs: &BookService,
    mut sync_config: Signal<vellum_domain::CloudSyncConfig>,
) {
    let cfg = ss.config();
    crate::platform::warn_on_err(
        bs.settings().save_cloud_sync_config(&cfg),
        "Enregistrement de la configuration de synchronisation impossible",
    );
    sync_config.set(cfg);
}

fn trigger_cloud_sync(
    mut ctx: AppActionContext,
    ss: Arc<SyncService>,
    pr: Arc<BookService>,
    on_refresh: EventHandler<()>,
    seed_full_catalog: bool,
) {
    if *ctx.is_syncing.read() {
        return;
    }
    let locale = *ctx.ui_locale.read();
    ctx.is_syncing.set(true);
    ctx.sync_progress.set(None);
    let initial_key = if seed_full_catalog {
        "actions.sync_seeding"
    } else {
        "actions.sync_running"
    };
    ctx.sync_message
        .set(Some(translate(locale, initial_key).to_string()));

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<vellum_core::SyncProgress>();
    let mut progress_msg = ctx.sync_message;
    let mut progress_state = ctx.sync_progress;
    spawn(async move {
        let mut last_refresh = std::time::Instant::now();
        let mut last_downloaded = 0usize;
        let mut last_pull_done = 0usize;
        while let Some(mut latest) = rx.recv().await {
            while let Ok(next) = rx.try_recv() {
                latest = next;
            }
            if latest.total > 0 {
                let text = match latest.phase {
                    vellum_core::SyncPhase::Push => translate_fmt(
                        locale,
                        "actions.sync_progress",
                        &[
                            ("done", &latest.done.to_string()),
                            ("total", &latest.total.to_string()),
                            ("uploaded", &latest.uploaded.to_string()),
                        ],
                    ),
                    vellum_core::SyncPhase::Pull => translate_fmt(
                        locale,
                        "actions.sync_pull_progress",
                        &[
                            ("done", &latest.done.to_string()),
                            ("total", &latest.total.to_string()),
                            ("downloaded", &latest.downloaded.to_string()),
                        ],
                    ),
                };
                progress_msg.set(Some(text));
            }
            if latest.phase == vellum_core::SyncPhase::Pull {
                let downloaded_grew = latest.downloaded > last_downloaded;
                let pull_advanced = latest.done > last_pull_done;
                let elapsed = last_refresh.elapsed() >= std::time::Duration::from_millis(1500);
                if downloaded_grew || (pull_advanced && elapsed) {
                    last_downloaded = latest.downloaded;
                    last_pull_done = latest.done;
                    last_refresh = std::time::Instant::now();
                    on_refresh.call(());
                }
            }
            progress_state.set(Some(latest));
        }
    });

    spawn(async move {
        let res = tokio::task::spawn_blocking(move || {
            let r = (|| {
                if seed_full_catalog {
                    ss.enqueue_full_catalog()?;
                }
                ss.sync_now_with_details(|progress| {
                    let _ = tx.send(progress);
                })
            })();
            drop(tx);
            let _ = pr.repair_missing_covers();
            let cfg = ss.config();
            crate::platform::warn_on_err(
                pr.settings().save_cloud_sync_config(&cfg),
                "Enregistrement de la configuration de synchronisation impossible",
            );
            (r, cfg)
        })
        .await;

        ctx.is_syncing.set(false);
        ctx.sync_progress.set(None);
        match res {
            Ok((Ok(report), updated_cfg)) => {
                ctx.sync_config.set(updated_cfg);
                let msg = translate_fmt(
                    locale,
                    "actions.sync_ok",
                    &[
                        ("uploaded", &report.uploaded_books.to_string()),
                        ("downloaded", &report.downloaded_books.to_string()),
                        ("events", &report.pulled_events.to_string()),
                    ],
                );
                tracing::info!("{msg}");
                ctx.sync_message.set(Some(msg.clone()));
                show_toast(ctx.toast_msg, msg, true);
                on_refresh.call(());
            }
            Ok((Err(e), _)) => {
                let err_msg =
                    translate_fmt(locale, "actions.sync_err", &[("error", &e.to_string())]);
                tracing::error!("{err_msg}");
                ctx.sync_message.set(Some(err_msg.clone()));
                show_toast(ctx.toast_msg, err_msg, false);
            }
            Err(e) => {
                tracing::error!("Async sync task error: {e}");
                let msg = translate(locale, "actions.sync_unexpected").to_string();
                ctx.sync_message.set(Some(msg.clone()));
                show_toast(ctx.toast_msg, msg, false);
            }
        }
    });
}

pub(super) fn build_sync_handlers(
    mut ctx: AppActionContext,
    on_refresh: EventHandler<()>,
) -> SyncAndDeviceHandlers {
    let on_export_to_device = EventHandler::new({
        let ds = ctx.device_service.clone();
        move |(b_id, kind): (String, DeviceKind)| {
            let locale = *ctx.ui_locale.read();
            show_toast(
                ctx.toast_msg,
                translate_fmt(
                    locale,
                    "actions.device_exporting",
                    &[("device", &format!("{kind:?}"))],
                ),
                true,
            );
            let ds_task = ds.clone();
            let toast_msg = ctx.toast_msg;
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    ds_task.replace_book_on_device(&b_id, kind, None, None)
                })
                .await;
                match res {
                    Ok(Ok(_)) => show_toast(
                        toast_msg,
                        translate_fmt(
                            locale,
                            "actions.device_exported",
                            &[("device", &format!("{kind:?}"))],
                        ),
                        true,
                    ),
                    Ok(Err(e)) => {
                        tracing::error!("Device export error ({kind:?}): {e}");
                        show_toast(toast_msg, vellum_core::localized_error(locale, &e), false);
                    }
                    Err(e) => {
                        tracing::error!("Device export join error ({kind:?}): {e}");
                        show_toast(
                            toast_msg,
                            translate_fmt(
                                locale,
                                "common.task_interrupted",
                                &[("error", &e.to_string())],
                            ),
                            false,
                        );
                    }
                }
            });
        }
    });

    let on_sync_device = EventHandler::new({
        let ds = ctx.device_service.clone();
        move |kind: DeviceKind| {
            if *ctx.is_syncing.read() {
                return;
            }
            let locale = *ctx.ui_locale.read();
            ctx.is_syncing.set(true);
            show_toast(
                ctx.toast_msg,
                translate_fmt(
                    locale,
                    "actions.device_syncing",
                    &[("device", &format!("{kind:?}"))],
                ),
                true,
            );
            let ds_task = ds.clone();
            let mut is_syncing = ctx.is_syncing;
            let mut connected_devices = ctx.connected_devices;
            let toast_msg = ctx.toast_msg;
            spawn(async move {
                let devs = tokio::task::spawn_blocking(move || {
                    let _ = ds_task.sync_reading_progress(kind, None);
                    let _ = ds_task.import_books_from_device(kind, None);
                    ds_task.detect_connected_devices()
                })
                .await;
                is_syncing.set(false);
                if let Ok(list) = devs {
                    connected_devices.set(list);
                }
                on_refresh.call(());
                show_toast(
                    toast_msg,
                    translate_fmt(
                        locale,
                        "actions.device_synced",
                        &[("device", &format!("{kind:?}"))],
                    ),
                    true,
                );
            });
        }
    });

    let on_sync_now = EventHandler::new({
        let ctx_sync = ctx.clone();
        let ss = ctx.sync_service.clone();
        let pr = ctx.book_service.clone();
        move |()| {
            trigger_cloud_sync(ctx_sync.clone(), ss.clone(), pr.clone(), on_refresh, false);
        }
    });

    let on_sync_full_catalog = EventHandler::new({
        let ctx_sync = ctx.clone();
        let ss = ctx.sync_service.clone();
        let pr = ctx.book_service.clone();
        move |()| {
            trigger_cloud_sync(ctx_sync.clone(), ss.clone(), pr.clone(), on_refresh, true);
        }
    });

    let on_pick_sync_folder = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |()| {
            let locale = *ctx.ui_locale.read();
            if let Some(folder) =
                crate::platform::pick_folder(translate(locale, "actions.sync_folder_title"))
            {
                if ss.set_sync_folder(folder).is_ok() {
                    persist_sync_config(&ss, &bs, ctx.sync_config);
                    ctx.sync_message.set(Some(
                        translate(locale, "actions.sync_folder_ok").to_string(),
                    ));
                }
            }
        }
    });

    let on_auto_detect_folder = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |()| {
            let locale = *ctx.ui_locale.read();
            if let Some(folder) = FolderSyncBackend::auto_detect_google_drive() {
                if ss.set_sync_folder(folder).is_ok() {
                    persist_sync_config(&ss, &bs, ctx.sync_config);
                    ctx.sync_message.set(Some(
                        translate(locale, "actions.sync_folder_detected").to_string(),
                    ));
                }
            } else {
                ctx.sync_message.set(Some(
                    translate(locale, "actions.sync_folder_not_found").to_string(),
                ));
            }
        }
    });

    let on_toggle_auto_download = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |auto_dl: bool| {
            ss.set_auto_download_books(auto_dl);
            persist_sync_config(&ss, &bs, ctx.sync_config);
        }
    });

    let on_toggle_sync_enabled = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |enabled: bool| {
            ss.set_enabled(enabled);
            persist_sync_config(&ss, &bs, ctx.sync_config);
        }
    });

    let on_set_sync_mode = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |mode: CloudSyncMode| {
            ss.set_sync_mode(mode);
            persist_sync_config(&ss, &bs, ctx.sync_config);
        }
    });

    let on_save_gdrive_creds = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |(client_id, client_secret, folder_name): (String, String, String)| {
            let locale = *ctx.ui_locale.read();
            let secret_opt = if client_secret.trim().is_empty() {
                None
            } else {
                Some(client_secret)
            };
            ss.set_google_drive_credentials(client_id, secret_opt, folder_name);
            persist_sync_config(&ss, &bs, ctx.sync_config);
            ctx.sync_message.set(Some(
                translate(locale, "actions.gdrive_creds_saved").to_string(),
            ));
        }
    });

    let on_connect_gdrive = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let pr = ctx.book_service.clone();
        move |()| {
            let locale = *ctx.ui_locale.read();
            ctx.sync_message.set(Some(
                translate(locale, "settings.gdrive_connecting").to_string(),
            ));
            let ss_cloned = ss.clone();
            let pr_cloned = pr.clone();
            spawn(async move {
                let res = tokio::task::spawn_blocking(move || {
                    let r = ss_cloned.connect_google_drive();
                    let cfg = ss_cloned.config();
                    crate::platform::warn_on_err(
                        pr_cloned.settings().save_cloud_sync_config(&cfg),
                        "Enregistrement de la configuration de synchronisation impossible",
                    );
                    (r, cfg)
                })
                .await;

                match res {
                    Ok((Ok(_email), updated_cfg)) => {
                        ctx.sync_config.set(updated_cfg);
                        let msg = translate(locale, "actions.gdrive_connected").to_string();
                        ctx.sync_message.set(Some(msg.clone()));
                        show_toast(ctx.toast_msg, msg, true);
                    }
                    Ok((Err(e), _)) => {
                        let msg = translate_fmt(
                            locale,
                            "actions.gdrive_connect_err",
                            &[("error", &e.to_string())],
                        );
                        ctx.sync_message.set(Some(msg.clone()));
                        show_toast(ctx.toast_msg, msg, false);
                    }
                    Err(e) => {
                        let msg = translate_fmt(
                            locale,
                            "actions.gdrive_connect_err",
                            &[("error", &e.to_string())],
                        );
                        ctx.sync_message.set(Some(msg.clone()));
                        show_toast(ctx.toast_msg, msg, false);
                    }
                }
            });
        }
    });

    let on_disconnect_gdrive = EventHandler::new({
        let ss = ctx.sync_service.clone();
        let bs = ctx.book_service.clone();
        move |()| {
            let locale = *ctx.ui_locale.read();
            if ss.disconnect_google_drive().is_ok() {
                persist_sync_config(&ss, &bs, ctx.sync_config);
                let msg = translate(locale, "actions.gdrive_disconnected").to_string();
                ctx.sync_message.set(Some(msg.clone()));
                show_toast(ctx.toast_msg, msg, true);
            }
        }
    });

    let on_save_smtp = EventHandler::new({
        let bs = ctx.book_service.clone();
        move |cfg: SmtpConfig| {
            ctx.smtp_config.set(cfg.clone());
            crate::platform::warn_on_err(
                bs.settings().save_smtp_config(&cfg),
                "Enregistrement de la configuration SMTP impossible",
            );
        }
    });

    let on_test_smtp = EventHandler::new({
        let ms = ctx.mail_service.clone();
        move |cfg: SmtpConfig| {
            let locale = *ctx.ui_locale.read();
            ctx.is_testing_smtp.set(true);
            ctx.smtp_test_message.set(None);
            let ms_cloned = ms.clone();
            spawn(async move {
                let res = ms_cloned.test_connection(&cfg).await;
                ctx.is_testing_smtp.set(false);
                match res {
                    Ok(()) => ctx.smtp_test_message.set(Some((
                        true,
                        translate(locale, "actions.smtp_ok").to_string(),
                    ))),
                    Err(e) => {
                        ctx.smtp_test_message.set(Some((
                            false,
                            translate_fmt(locale, "actions.smtp_err", &[("error", &e.to_string())]),
                        )));
                    }
                }
            });
        }
    });

    let on_send_to_kindle = EventHandler::new({
        let ms = ctx.mail_service.clone();
        move |b: Book| {
            let locale = *ctx.ui_locale.read();
            let cfg = ctx.smtp_config.read().clone();
            ctx.is_sending_kindle.set(true);
            let ms_cloned = ms.clone();
            spawn(async move {
                let res = ms_cloned.send_to_kindle(&b, &cfg, None).await;
                ctx.is_sending_kindle.set(false);
                match res {
                    Ok(()) => show_toast(
                        ctx.toast_msg,
                        translate_fmt(locale, "actions.kindle_sent", &[("title", &b.title)]),
                        true,
                    ),
                    Err(e) => {
                        tracing::error!("Kindle send error: {e}");
                        show_toast(
                            ctx.toast_msg,
                            vellum_core::localized_error(locale, &e),
                            false,
                        );
                    }
                }
            });
        }
    });

    SyncAndDeviceHandlers {
        on_export_to_device,
        on_sync_device,
        on_sync_now,
        on_sync_full_catalog,
        on_pick_sync_folder,
        on_auto_detect_folder,
        on_toggle_auto_download,
        on_toggle_sync_enabled,
        on_set_sync_mode,
        on_save_gdrive_creds,
        on_connect_gdrive,
        on_disconnect_gdrive,
        on_save_smtp,
        on_test_smtp,
        on_send_to_kindle,
    }
}
