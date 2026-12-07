use dioxus::prelude::*;
use std::sync::Arc;
use vellum_core::{translate, translate_fmt, Locale, NewsService};
use vellum_domain::{NewsFeedConfig, NewsRecipe};

#[component]
pub fn NewsRecipesModal(
    locale: Locale,
    news_service: Arc<NewsService>,
    on_close: EventHandler<()>,
    on_imported: EventHandler<()>,
) -> Element {
    let recipes = use_signal(|| news_service.get_recipes());
    let mut selected_recipe_id = use_signal(|| {
        news_service
            .get_recipes()
            .first()
            .map(|r| r.id.clone())
            .unwrap_or_default()
    });
    let is_generating = use_signal(|| false);
    let notification = use_signal(|| None::<(String, bool)>); // (message, is_success)

    // New feed form inputs
    let mut new_feed_name = use_signal(String::new);
    let mut new_feed_url = use_signal(String::new);

    let ns = news_service.clone();

    // Find currently active recipe
    let current_recipe = recipes
        .read()
        .iter()
        .find(|r| r.id == *selected_recipe_id.read())
        .cloned();

    // Action: Generate and import recipe
    let run_generate = {
        let ns = ns.clone();
        move |recipe_id: String| {
            let ns = ns.clone();
            let mut is_gen = is_generating;
            let mut notif = notification;
            is_gen.set(true);
            notif.set(None);

            spawn(async move {
                let res = ns.run_recipe_and_import(&recipe_id).await;
                is_gen.set(false);
                match res {
                    Ok(book) => {
                        notif.set(Some((
                            translate_fmt(locale, "news.generated", &[("title", &book.title)]),
                            true,
                        )));
                        on_imported.call(());
                    }
                    Err(e) => {
                        notif.set(Some((
                            translate_fmt(locale, "common.error", &[("error", &e.to_string())]),
                            false,
                        )));
                    }
                }
            });
        }
    };

    rsx! {
        div {
            class: "drawer-backdrop",
            onclick: move |_| on_close.call(()),

            div {
                class: "drawer-panel stack w-780 max-w-95vw max-h-90vh",
                onclick: move |evt| evt.stop_propagation(),

                // Header
                div { class: "drawer-header border-b-line pb-12 mb-12",
                    div { class: "row gap-10",
                        span { class: "fs-3xl", "📰" }
                        div {
                            h3 { class: "fs-lg font-bold m-0", {translate(locale, "news.title")} }
                            p { class: "fs-sm text-secondary m-0", {translate(locale, "news.subtitle")} }
                        }
                    }
                    button {
                        class: "btn btn-icon",
                        onclick: move |_| on_close.call(()),
                        "✕"
                    }
                }

                // Notification Banner
                if let Some((msg, is_success)) = notification.read().as_ref() {
                    div {
                        class: if *is_success {
                            "rounded-md fs-md bg-success-15 text-success-fg border-success-30 py-10 px-14 mb-12"
                        } else {
                            "rounded-md fs-md bg-danger-15 text-danger-fg border-danger-30 py-10 px-14 mb-12"
                        },
                        "{msg}"
                    }
                }

                // Content Layout: Left Recipe List, Right Recipe Details
                div { class: "flex gap-16 flex-1 overflow-hidden min-h-380",
                    // Left Column: Recipe Selector & Add
                    div { class: "stack w-240 border-r-line gap-8 pr-12",
                        div { class: "fs-xs font-bold text-secondary uppercase", {translate(locale, "news.available")} }
                        div { class: "stack flex-1 overflow-y-auto gap-6",
                            for recipe in recipes.read().iter() {
                                {
                                    let r_id = recipe.id.clone();
                                    let is_active = *selected_recipe_id.read() == r_id;
                                    let feed_count = recipe.feeds.len().to_string();
                                    let title = recipe.title.clone();
                                    rsx! {
                                        div {
                                            class: if is_active {
                                                "rounded-lg bg-indigo-15 border-indigo-30 text-indigo-fg font-semibold pointer py-10 px-12"
                                            } else {
                                                "rounded-lg bg-card border-line text-primary pointer py-10 px-12"
                                            },
                                            onclick: move |_| selected_recipe_id.set(r_id.clone()),
                                            div { class: "fs-md", "{title}" }
                                            div { class: "fs-xs text-secondary font-normal mt-2",
                                                {translate_fmt(locale, "news.feeds_count", &[("count", &feed_count)])}
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Add new recipe button
                        button {
                            class: "btn btn-secondary w-full fs-sm p-7 mt-auto",
                            onclick: {
                                let mut r_sig = recipes;
                                let ns = ns.clone();
                                move |_| {
                                    let mut list = r_sig.read().clone();
                                    let idx = (list.len() + 1).to_string();
                                    let r_title = translate_fmt(locale, "news.new_recipe_name", &[("idx", &idx)]);
                                    let new_r = NewsRecipe::new(format!("recipe-custom-{idx}"), r_title);
                                    list.push(new_r);
                                    crate::platform::warn_on_err(ns.save_recipes(&list), "Enregistrement des recettes impossible");
                                    r_sig.set(list);
                                }
                            },
                            {translate(locale, "news.new_recipe_btn")}
                        }
                    }

                    // Right Column: Recipe Settings and Feeds
                    div { class: "stack flex-1 overflow-y-auto gap-14 pl-4",
                        if let Some(recipe) = current_recipe {
                            // Recipe title & Action header
                            div { class: "flex justify-between items-start gap-12",
                                div { class: "flex-1",
                                    input {
                                        class: "drawer-input fs-lg font-bold w-full py-6 px-10",
                                        value: "{recipe.title}",
                                        oninput: {
                                            let r_id = recipe.id.clone();
                                            let mut r_sig = recipes;
                                            let ns = ns.clone();
                                            move |e: Event<FormData>| {
                                                let mut list = r_sig.read().clone();
                                                if let Some(r) = list.iter_mut().find(|r| r.id == r_id) {
                                                    r.title = e.value();
                                                    crate::platform::warn_on_err(ns.save_recipes(&list), "Enregistrement des recettes impossible");
                                                    r_sig.set(list);
                                                }
                                            }
                                        },
                                    }
                                    if let Some(desc) = &recipe.description {
                                        p { class: "fs-sm text-secondary mt-4", "{desc}" }
                                    }
                                }

                                // Compile button
                                button {
                                    class: "btn btn-primary fs-md font-semibold nowrap py-8 px-16",
                                    disabled: *is_generating.read() || recipe.feeds.is_empty(),
                                    onclick: {
                                        let r_id = recipe.id.clone();
                                        let r_gen = run_generate.clone();
                                        move |_| r_gen(r_id.clone())
                                    },
                                    {if *is_generating.read() { translate(locale, "news.compiling") } else { translate(locale, "news.compile_btn") }}
                                }
                            }

                            // Feeds List
                            div { class: "stack gap-8 mt-6",
                                div { class: "fs-sm font-bold text-secondary uppercase",
                                    {
                                        let f_len = recipe.feeds.len().to_string();
                                        translate_fmt(locale, "news.included_feeds", &[("count", &f_len)])
                                    }
                                }

                                for (f_idx, feed) in recipe.feeds.iter().enumerate() {
                                    {
                                        let feed_idx = f_idx;
                                        let feed_name = feed.name.clone();
                                        let feed_url = feed.url.clone();
                                        let r_id = recipe.id.clone();

                                        rsx! {
                                            div {
                                                key: "{feed_idx}",
                                                class: "row justify-between gap-8 bg-card border-line rounded-md py-8 px-12",
                                                div { class: "flex-1 overflow-hidden",
                                                    div { class: "fs-md font-semibold", "{feed_name}" }
                                                    div { class: "fs-xs font-mono text-secondary text-ellipsis overflow-hidden nowrap",
                                                        "{feed_url}"
                                                    }
                                                }
                                                button {
                                                    class: "btn btn-icon w-28 h-28 text-danger-fg",
                                                    onclick: {
                                                        let r_id = r_id.clone();
                                                        let mut r_sig = recipes;
                                                        let ns = ns.clone();
                                                        move |_| {
                                                            let mut list = r_sig.read().clone();
                                                            if let Some(r) = list.iter_mut().find(|r| r.id == r_id) {
                                                                if feed_idx < r.feeds.len() {
                                                                    r.feeds.remove(feed_idx);
                                                                    crate::platform::warn_on_err(ns.save_recipes(&list), "Enregistrement des recettes impossible");
                                                                    r_sig.set(list);
                                                                }
                                                            }
                                                        }
                                                    },
                                                    "🗑️"
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Form to add a feed to this recipe
                            div { class: "stack bg-white-3 border-dashed-line rounded-lg gap-8 p-12",
                                div { class: "fs-sm font-semibold", {translate(locale, "news.add_feed_title")} }
                                div { class: "flex gap-8",
                                    input {
                                        class: "drawer-input w-140 fs-sm py-6 px-10",
                                        placeholder: translate(locale, "news.feed_name_ph"),
                                        value: "{new_feed_name}",
                                        oninput: move |e| new_feed_name.set(e.value()),
                                    }
                                    input {
                                        class: "drawer-input flex-1 fs-sm py-6 px-10",
                                        placeholder: "https://example.com/rss...",
                                        value: "{new_feed_url}",
                                        oninput: move |e| new_feed_url.set(e.value()),
                                    }
                                    button {
                                        class: "btn btn-secondary fs-sm nowrap py-6 px-12",
                                        disabled: new_feed_name.read().trim().is_empty() || new_feed_url.read().trim().is_empty(),
                                        onclick: {
                                            let r_id = recipe.id.clone();
                                            let mut r_sig = recipes;
                                            let ns = ns.clone();
                                            let mut name_sig = new_feed_name;
                                            let mut url_sig = new_feed_url;
                                            move |_| {
                                                let name = name_sig.read().trim().to_string();
                                                let url = url_sig.read().trim().to_string();
                                                if !name.is_empty() && !url.is_empty() {
                                                    let mut list = r_sig.read().clone();
                                                    if let Some(r) = list.iter_mut().find(|r| r.id == r_id) {
                                                        let f_id = format!("feed-{}", r.feeds.len() + 1);
                                                        r.feeds.push(NewsFeedConfig::new(f_id, name, url));
                                                        crate::platform::warn_on_err(ns.save_recipes(&list), "Enregistrement des recettes impossible");
                                                        r_sig.set(list);
                                                        name_sig.set(String::new());
                                                        url_sig.set(String::new());
                                                    }
                                                }
                                            }
                                        },
                                        {translate(locale, "news.add_btn")}
                                    }
                                }
                            }

                            // Options (max articles, auto-send to Kindle)
                            div { class: "row gap-16 border-t-line pt-10",
                                div { class: "row gap-8",
                                    label { class: "fs-sm text-secondary", {translate(locale, "news.max_articles")} }
                                    input {
                                        class: "drawer-input w-70 fs-sm text-center py-4 px-8",
                                        r#type: "number",
                                        value: "{recipe.max_articles_per_feed}",
                                        oninput: {
                                            let r_id = recipe.id.clone();
                                            let mut r_sig = recipes;
                                            let ns = ns.clone();
                                            move |e: Event<FormData>| {
                                                if let Ok(val) = e.value().parse::<usize>() {
                                                    let mut list = r_sig.read().clone();
                                                    if let Some(r) = list.iter_mut().find(|r| r.id == r_id) {
                                                        r.max_articles_per_feed = val;
                                                        crate::platform::warn_on_err(ns.save_recipes(&list), "Enregistrement des recettes impossible");
                                                        r_sig.set(list);
                                                    }
                                                }
                                            }
                                        },
                                    }
                                }

                                label { class: "row gap-6 fs-sm pointer",
                                    input {
                                        r#type: "checkbox",
                                        checked: recipe.auto_send_kindle,
                                        onchange: {
                                            let r_id = recipe.id.clone();
                                            let mut r_sig = recipes;
                                            let ns = ns.clone();
                                            move |e: Event<FormData>| {
                                                let checked = e.value() == "true";
                                                let mut list = r_sig.read().clone();
                                                if let Some(r) = list.iter_mut().find(|r| r.id == r_id) {
                                                    r.auto_send_kindle = checked;
                                                    crate::platform::warn_on_err(ns.save_recipes(&list), "Enregistrement des recettes impossible");
                                                    r_sig.set(list);
                                                }
                                            }
                                        },
                                    }
                                    span { {translate(locale, "news.auto_kindle")} }
                                }
                            }
                        } else {
                            div { class: "empty-state",
                                {translate(locale, "news.select_hint")}
                            }
                        }
                    }
                }
            }
        }
    }
}
