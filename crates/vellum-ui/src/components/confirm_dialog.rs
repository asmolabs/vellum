//! Boîte de confirmation des actions destructrices (suppression de livres, de fichiers sur liseuse).

use dioxus::prelude::*;
use vellum_core::{translate, Locale};

/// Demande de confirmation en attente. `on_confirm` reçoit le choix « supprimer aussi les fichiers »
/// (toujours `false` quand `offer_delete_files` est faux).
#[derive(Clone, PartialEq)]
pub struct ConfirmRequest {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub offer_delete_files: bool,
    pub on_confirm: EventHandler<bool>,
}

#[component]
pub fn ConfirmDialog(
    locale: Locale,
    request: ConfirmRequest,
    on_close: EventHandler<()>,
) -> Element {
    let mut delete_files = use_signal(|| true);
    let on_confirm = request.on_confirm;
    rsx! {
        div {
            class: "modal-backdrop confirm-backdrop",
            onclick: move |_| on_close.call(()),
            div {
                class: "modal-card confirm-card",
                role: "alertdialog",
                "aria-modal": "true",
                "aria-labelledby": "confirm-title",
                "aria-describedby": "confirm-message",
                // Escape is handled by the global overlay stack (app_effects::close_top_overlay)
                onclick: move |evt| evt.stop_propagation(),
                h2 { id: "confirm-title", class: "confirm-title", "{request.title}" }
                p { id: "confirm-message", class: "confirm-message", "{request.message}" }
                if request.offer_delete_files {
                    label { class: "confirm-option",
                        input {
                            r#type: "checkbox",
                            checked: *delete_files.read(),
                            onchange: move |evt| delete_files.set(evt.value() == "true"),
                        }
                        span { {translate(locale, "confirm.delete_files")} }
                    }
                }
                div { class: "confirm-actions",
                    button {
                        class: "btn btn-secondary",
                        autofocus: true,
                        onclick: move |_| on_close.call(()),
                        {translate(locale, "common.cancel")}
                    }
                    button {
                        class: "btn btn-danger",
                        onclick: move |_| {
                            let files = request.offer_delete_files && *delete_files.read();
                            on_close.call(());
                            on_confirm.call(files);
                        },
                        "{request.confirm_label}"
                    }
                }
            }
        }
    }
}
