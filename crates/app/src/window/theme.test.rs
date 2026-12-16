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
            assert!(ratio >= 4.5, "{name} {look}: {ratio}");
            let mark = theme.on_primary_selection();
            let blend = |base: f32, over: f32| base * (1. - mark.a) + over * mark.a;
            let marked = Rgba {
                r: blend(theme.primary.r, mark.r),
                g: blend(theme.primary.g, mark.g),
                b: blend(theme.primary.b, mark.b),
                a: 1.,
            };
            let selected = contrast(theme.on_primary(), marked);
            assert!(selected >= 4.5, "{name} {look} selected: {selected}");
            let shows = contrast(marked, theme.primary);
            assert!(shows >= 1.2, "{name} {look} mark shows: {shows}");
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
