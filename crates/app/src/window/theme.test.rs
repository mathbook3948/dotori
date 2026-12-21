use super::*;

#[test]
fn hex_values_become_colors() {
    let color = hex(0x2F6F_EB40);

    assert!((color.r - 47.0 / 255.0).abs() < f32::EPSILON);
    assert!((color.g - 111.0 / 255.0).abs() < f32::EPSILON);
    assert!((color.b - 235.0 / 255.0).abs() < f32::EPSILON);
    assert!((color.a - 64.0 / 255.0).abs() < f32::EPSILON);
}

#[test]
fn every_theme_of_the_design_is_known_by_name() {
    assert_eq!(
        names().collect::<Vec<_>>(),
        ["acorn", "graphite", "paper", "forest", "indigo"],
        "acorn comes first, so it is the default"
    );
    assert!(named("forest").is_some());
    assert!(named("purple").is_none());
}

#[test]
fn looks_read_back_as_they_are_written() {
    for look in [Look::System, Look::Light, Look::Dark] {
        assert_eq!(Look::named(look.name()), look);
    }
    assert_eq!(Look::named("sepia"), Look::System);
}

#[test]
fn the_owner_message_words_read_on_primary_selected_or_not_in_every_theme_and_look() {
    for (name, light, dark) in THEMES {
        for (look, theme) in [("light", light), ("dark", dark)] {
            let contrast = crate::window::figure::contrast;
            let ratio = contrast(theme.on_primary(), theme.primary);
            assert!(ratio >= OWNER_WORDS, "{name} {look}: {ratio}");
            let mark = theme.on_primary_selection();
            let blend = |base: f32, over: f32| base * (1. - mark.a) + over * mark.a;
            let marked = Rgba {
                r: blend(theme.primary.r, mark.r),
                g: blend(theme.primary.g, mark.g),
                b: blend(theme.primary.b, mark.b),
                a: 1.,
            };
            let selected = contrast(theme.on_primary(), marked);
            assert!(
                selected >= OWNER_WORDS,
                "{name} {look} selected: {selected}"
            );
            let shows = contrast(marked, theme.primary);
            assert!(shows >= 1.2, "{name} {look} mark shows: {shows}");
        }
    }
}

#[test]
fn the_owner_message_words_are_white_outside_the_paper_theme() {
    let contrast = crate::window::figure::contrast;
    let lightness = |color: Rgba| contrast(color, hex(0x0000_00FF));
    for (name, light, dark) in THEMES {
        if name == "paper" {
            continue;
        }
        for (look, theme) in [("light", light), ("dark", dark)] {
            let lighter = if lightness(theme.text) > lightness(theme.surface) {
                theme.text
            } else {
                theme.surface
            };
            assert_eq!(theme.on_primary(), lighter, "{name} {look}");
        }
    }
}

#[test]
fn a_primary_mark_shows_on_the_canvas_and_on_a_card_in_every_theme_and_look() {
    let contrast = crate::window::figure::contrast;
    for (name, light, dark) in THEMES {
        for (look, theme) in [("light", light), ("dark", dark)] {
            for (under, ground) in [("surface", theme.surface), ("canvas", theme.canvas)] {
                let shows = contrast(theme.primary, ground);
                assert!(shows >= 3., "{name} {look} primary on {under}: {shows}");
            }
        }
    }
}

#[test]
fn code_in_dotoris_words_shows_on_its_bubble_and_reads_in_every_theme_and_look() {
    for (name, light, dark) in THEMES {
        for (look, theme) in [("light", light), ("dark", dark)] {
            let contrast = crate::window::figure::contrast;
            for (under, ground) in [("surface", theme.surface), ("canvas", theme.canvas)] {
                let shows = contrast(theme.bubble, ground);
                assert!(shows >= 1.1, "{name} {look} code fill on {under}: {shows}");
            }
            let reads = contrast(theme.text, theme.bubble);
            assert!(reads >= 4.5, "{name} {look} code reads: {reads}");
        }
    }
}
