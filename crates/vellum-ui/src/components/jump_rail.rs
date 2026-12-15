//! Barre verticale alphabétique à droite (#, A–Z), inspirée de `JumpRail` dans `BookOrbit`.

use std::collections::HashSet;

use dioxus::prelude::*;
use vellum_core::{translate, Locale};

/// Extrait le bucket alphabétique ('A'..='Z' ou '#') d'un libellé.
pub fn letter_bucket(text: &str) -> char {
    let first = text
        .trim()
        .chars()
        .next()
        .unwrap_or('#')
        .to_ascii_uppercase();
    if first.is_ascii_alphabetic() {
        first
    } else {
        '#'
    }
}

#[component]
pub fn JumpRail(
    available_letters: HashSet<char>,
    locale: Locale,
    mut active_letter: Signal<Option<char>>,
) -> Element {
    let cur = *active_letter.read();
    let mut slots: Vec<char> = Vec::with_capacity(27);
    if available_letters.contains(&'#') {
        slots.push('#');
    }
    for ch in 'A'..='Z' {
        slots.push(ch);
    }

    rsx! {
        nav {
            class: "jump-rail stack sticky top-12 self-start w-30 shrink-0 items-center gap-1 rounded-pill bg-surface border-subtle shadow-6-20-20 select-none py-6 px-3",
            aria_label: translate(locale, "jump_rail.aria_label"),
            if cur.is_some() {
                button {
                    title: translate(locale, "jump_rail.show_all"),
                    class: "row w-22 h-20 rounded-pill border-0 bg-accent-glow text-accent fs-2xs font-bold pointer justify-center mb-2",
                    onclick: move |_| active_letter.set(None),
                    "✕"
                }
            }
            for ch in slots {
                {
                    let has_items = available_letters.contains(&ch);
                    let is_active = cur == Some(ch);
                    let ch_str = ch.to_string();
                    let label = if has_items || is_active {
                        ch_str.clone()
                    } else {
                        "•".to_string()
                    };
                    let btn_class: &'static str = if is_active {
                        "row w-22 h-19 rounded-pill border-0 bg-accent text-on-accent fs-2xs-plus font-bold pointer justify-center"
                    } else if has_items {
                        "row w-22 h-19 rounded-pill border-0 bg-transparent text-primary fs-2xs-plus font-semibold pointer justify-center"
                    } else {
                        "row w-22 h-15 rounded-pill border-0 bg-transparent muted opacity-35 fs-3xs cursor-default justify-center"
                    };
                    rsx! {
                        button {
                            key: "jr-{ch}",
                            disabled: !has_items && !is_active,
                            title: "{ch_str}",
                            class: btn_class,
                            onclick: move |_| {
                                if is_active {
                                    active_letter.set(None);
                                } else if has_items {
                                    active_letter.set(Some(ch));
                                }
                            },
                            "{label}"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::letter_bucket;

    #[test]
    fn test_letter_bucket_groups_ascii_and_symbols() {
        assert_eq!(letter_bucket("Dune"), 'D');
        assert_eq!(letter_bucket("  asimov"), 'A');
        assert_eq!(letter_bucket("1984"), '#');
        assert_eq!(letter_bucket("[Dune-01] Dune"), '#');
        assert_eq!(letter_bucket(""), '#');
    }
}
