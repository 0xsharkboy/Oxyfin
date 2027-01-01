//! The palettes: which one shows, their values against the design, and how readable they are.

use page::{Appearance, ColorsPage};
use slint::language::ColorScheme;
use slint::{Color, ComponentHandle, Model};

#[allow(missing_docs)]
mod page {
    slint::slint! {
        import { Palette } from "std-widgets.slint";
        import { Appearance, Theme } from "ui/theme.slint";

        export { Appearance }

        export component ColorsPage inherits Window {
            out property <bool> dark: Theme.dark;
            out property <color> artwork-accent: Theme.artwork.accent;
            out property <int> accents: Theme.accents.length;
            // In the order of `NAMES`.
            out property <[color]> colors: [
                Theme.bg-base, Theme.bg-elevated, Theme.bg-hover, Theme.border-default,
                Theme.text-primary, Theme.text-secondary, Theme.text-muted, Theme.text-on-accent,
                Theme.watched, Theme.warning, Theme.danger, Theme.progress-track, Theme.accent,
            ];

            // Plays the theme of the desktop.
            public function set-system(scheme: ColorScheme) {
                Palette.color-scheme = scheme;
            }
        }
    }
}

const NAMES: [&str; 13] = [
    "bg-base",
    "bg-elevated",
    "bg-hover",
    "border-default",
    "text-primary",
    "text-secondary",
    "text-muted",
    "text-on-accent",
    "watched",
    "warning",
    "danger",
    "progress-track",
    "accent",
];

const DARK: [u32; 13] = [
    0x0b0d12, 0x181c25, 0x1f2430, 0x2b3242, 0xe8ebf1, 0xa9b0bf, 0x6b7385, 0x0b0d12, 0x4ade80,
    0xfbbf24, 0xf87171, 0x6b7385, 0x4cc9f0,
];

const LIGHT: [u32; 13] = [
    0xf4f6fa, 0xffffff, 0xe2e7f0, 0xcfd6e2, 0x12151c, 0x434c5e, 0x5c6577, 0xffffff, 0x15803d,
    0xa15c07, 0xb91c1c, 0xcfd6e2, 0x0574ad,
];

/// Shades of each accent on dark and on light.
const ACCENTS: [(u32, u32); 6] = [
    (0x4cc9f0, 0x0574ad),
    (0x7cb2ff, 0x3b50e0),
    (0xb9a2ff, 0x7c3aed),
    (0xff9ecb, 0xbe185d),
    (0xffab85, 0xc2410c),
    (0x4fd8c4, 0x0f766e),
];

const DARK_CHOICE: i32 = 0;
const LIGHT_CHOICE: i32 = 1;

fn page(theme: i32) -> ColorsPage {
    let page = ColorsPage::new().unwrap_or_else(|err| panic!("cannot create the page: {err}"));
    page.global::<Appearance>().set_theme(theme);
    page
}

fn rgb(color: Color) -> u32 {
    u32::from_be_bytes([0, color.red(), color.green(), color.blue()])
}

fn colors(page: &ColorsPage) -> Vec<u32> {
    page.get_colors().iter().map(rgb).collect()
}

fn color(page: &ColorsPage, name: &str) -> u32 {
    let index = NAMES.iter().position(|other| *other == name);
    colors(page)[index.unwrap_or_else(|| panic!("no color {name}"))]
}

/// Contrast ratio of WCAG 2.
fn contrast(one: u32, other: u32) -> f64 {
    let luminance = |color: u32| {
        let [_, red, green, blue] = color.to_be_bytes().map(|channel| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    };
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

#[test]
fn dark_follows_the_choice_and_the_player_only() {
    i_slint_backend_testing::init_no_event_loop();
    for (theme, system, player, dark) in [
        (DARK_CHOICE, ColorScheme::Dark, false, true),
        (DARK_CHOICE, ColorScheme::Light, false, true),
        (LIGHT_CHOICE, ColorScheme::Dark, false, false),
        (LIGHT_CHOICE, ColorScheme::Light, false, false),
        (LIGHT_CHOICE, ColorScheme::Light, true, true),
    ] {
        let page = page(theme);
        page.invoke_set_system(system);
        page.global::<Appearance>().set_player_shown(player);
        assert_eq!(
            page.get_dark(),
            dark,
            "choice {theme}, system {system:?}, player {player}"
        );
    }
}

#[test]
fn the_dark_palette_is_unchanged() {
    i_slint_backend_testing::init_no_event_loop();
    assert_eq!(colors(&page(DARK_CHOICE)), DARK);
}

#[test]
fn the_light_palette_is_the_design() {
    i_slint_backend_testing::init_no_event_loop();
    assert_eq!(colors(&page(LIGHT_CHOICE)), LIGHT);
}

#[test]
fn each_accent_is_the_design() {
    i_slint_backend_testing::init_no_event_loop();
    let page = page(DARK_CHOICE);
    assert_eq!(page.get_accents(), 6);
    for (index, (on_dark, on_light)) in (0..).zip(ACCENTS) {
        page.global::<Appearance>().set_accent(index);
        for (theme, accent) in [(DARK_CHOICE, on_dark), (LIGHT_CHOICE, on_light)] {
            page.global::<Appearance>().set_theme(theme);
            assert_eq!(color(&page, "accent"), accent, "accent {index}");
            assert_eq!(rgb(page.get_artwork_accent()), on_dark, "accent {index}");
        }
    }
}

#[test]
fn each_accent_is_readable() {
    i_slint_backend_testing::init_no_event_loop();
    for theme in [DARK_CHOICE, LIGHT_CHOICE] {
        let page = page(theme);
        for index in 0..6 {
            page.global::<Appearance>().set_accent(index);
            let accent = color(&page, "accent");
            for other in ["bg-base", "bg-elevated", "text-on-accent"] {
                let ratio = contrast(accent, color(&page, other));
                assert!(
                    ratio >= 4.5,
                    "accent {index} and {other}, theme {theme}: {ratio:.2}"
                );
            }
            let ratio = contrast(accent, color(&page, "progress-track"));
            assert!(
                ratio >= 2.0,
                "accent {index} on its track, theme {theme}: {ratio:.2}"
            );
        }
    }
}

#[test]
fn text_is_readable() {
    i_slint_backend_testing::init_no_event_loop();
    for theme in [DARK_CHOICE, LIGHT_CHOICE] {
        let page = page(theme);
        let mut pairs = Vec::new();
        for background in ["bg-base", "bg-elevated", "bg-hover"] {
            pairs.extend([("text-primary", background), ("text-secondary", background)]);
            if theme == LIGHT_CHOICE {
                pairs.push(("text-muted", background));
            }
        }
        for text in ["accent", "watched", "warning", "danger"] {
            pairs.extend([(text, "bg-base"), (text, "bg-elevated")]);
        }
        pairs.extend([("text-on-accent", "accent"), ("text-on-accent", "danger")]);
        for (text, background) in pairs {
            let ratio = contrast(color(&page, text), color(&page, background));
            assert!(
                ratio >= 4.5,
                "{text} on {background}, theme {theme}: {ratio:.2}"
            );
        }
    }
}
