//! Mini-lecteur audio persistant en bas de fenêtre (inspiré de `BookOrbit` Audiobook Player).

use crate::components::{IconKind, LucideIcon};
use crate::cover_cache::resolve_cover_src;
use dioxus::prelude::*;
use vellum_core::{translate, Locale};
use vellum_domain::Book;

#[component]
pub fn AudioMiniPlayer(
    book: Book,
    locale: Locale,
    on_close: EventHandler<()>,
    on_open_reader: EventHandler<Book>,
) -> Element {
    let mut is_playing = use_signal(|| true);
    let mut speed = use_signal(|| 1.0_f32);
    let mut sleep_minutes = use_signal(|| 0_u32);
    let cover_src = resolve_cover_src(&book.id, book.cover_path.as_deref(), true);

    let audio_src = book
        .formats
        .iter()
        .find(|f| {
            matches!(
                f.format.to_ascii_lowercase().as_str(),
                "m4b" | "m4a" | "mp3" | "opus" | "ogg" | "flac" | "aac" | "wav"
            )
        })
        .map(|f| format!("file://{}", f.filepath));

    rsx! {
        div {
            class: "row fixed bottom-14 left-50pct translate-x-center w-min-720-94vw bg-navy-96 backdrop-blur border-indigo-45 rounded-2xl shadow-18-48-60 z-60 gap-12 py-10 px-14",

            // Cover
            div {
                class: "w-42 h-42 rounded-lg overflow-hidden bg-surface-indigo shrink-0 pointer",
                onclick: {
                    let b = book.clone();
                    move |_| on_open_reader.call(b.clone())
                },
                if let Some(src) = cover_src {
                    img { src: "{src}", class: "cover-fill" }
                } else {
                    div { class: "row w-full h-full justify-center text-indigo-fg-soft",
                        LucideIcon { kind: IconKind::Headphones, size: 18 }
                    }
                }
            }

            // Title & Author
            div { class: "flex-1 min-w-0",
                div { class: "fs-md font-bold text-text-light nowrap overflow-hidden text-ellipsis",
                    "{book.title}"
                }
                div { class: "fs-xs text-slate-fg nowrap overflow-hidden text-ellipsis",
                    "{book.author}"
                }
            }

            // Controls: Play/Pause + Speed + Sleep Timer
            div { class: "row gap-8",
                button {
                    class: "w-34 h-34 rounded-pill bg-indigo text-white border-0 inline-flex items-center justify-center pointer",
                    onclick: move |_| {
                        let next = !*is_playing.read();
                        is_playing.set(next);
                        let js = if next {
                            "document.getElementById('vellum-mini-audio')?.play().catch(()=>{});"
                        } else {
                            "document.getElementById('vellum-mini-audio')?.pause();"
                        };
                        let _ = document::eval(js);
                    },
                    if *is_playing.read() {
                        LucideIcon { kind: IconKind::Pause, size: 15 }
                    } else {
                        LucideIcon { kind: IconKind::Play, size: 15 }
                    }
                }

                // Speed cycle
                button {
                    title: translate(locale, "audio.speed"),
                    class: "rounded-md bg-white-7 text-slate-fg-light border-white-12 fs-xs font-bold pointer py-4 px-8",
                    onclick: move |_| {
                        let next = match *speed.read() {
                            s if s < 1.1 => 1.25,
                            s if s < 1.3 => 1.5,
                            s if s < 1.6 => 2.0,
                            _ => 1.0,
                        };
                        speed.set(next);
                        let js = format!(
                            "const a = document.getElementById('vellum-mini-audio'); if(a) a.playbackRate = {next};"
                        );
                        let _ = document::eval(&js);
                    },
                    "{*speed.read():.2}x"
                }

                // Sleep timer cycle
                button {
                    title: translate(locale, "audio.sleep_timer"),
                    class: if *sleep_minutes.read() > 0 {
                        "rounded-md bg-indigo-25 text-indigo-fg-light border-indigo-45 fs-xs font-semibold pointer py-4 px-8"
                    } else {
                        "rounded-md bg-white-7 text-slate-fg border-white-12 fs-xs pointer py-4 px-8"
                    },
                    onclick: move |_| {
                        let next = match *sleep_minutes.read() {
                            0 => 15,
                            15 => 30,
                            30 => 60,
                            _ => 0,
                        };
                        sleep_minutes.set(next);
                    },
                    if *sleep_minutes.read() > 0 {
                        "🌙 {*sleep_minutes.read()}m"
                    } else {
                        {translate(locale, "audio.sleep_off")}
                    }
                }

                if let Some(src) = audio_src {
                    audio {
                        id: "vellum-mini-audio",
                        src: "{src}",
                        autoplay: true,
                        class: "hidden",
                    }
                }

                button {
                    title: translate(locale, "audio.close_player"),
                    class: "bg-none border-0 text-slate-fg pointer fs-base p-4",
                    onclick: move |_| on_close.call(()),
                    "✕"
                }
            }
        }
    }
}
