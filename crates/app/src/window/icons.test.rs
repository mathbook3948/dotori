use super::*;

#[test]
fn the_characters_pieces_are_served_in_one_color() {
    for piece in [
        "character/acorn/top.svg",
        "character/bean/body.svg",
        "character/peanut/eyes.svg",
        "character/pine-cone/scale.svg",
    ] {
        let svg = Assets.load(piece).unwrap().unwrap();
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(
            svg.starts_with("<svg") && svg.ends_with("</svg>"),
            "{piece}"
        );
        assert!(!svg.contains("fill=\"#"), "{piece}");
    }
    assert!(Assets.load("character/acorn/hat.svg").unwrap().is_none());
}

#[test]
fn every_coding_agent_has_its_own_mark() {
    for name in [CLAUDE_ICON, CODEX_ICON, OPENCODE_ICON, PI_ICON] {
        let svg = Assets.load(name).unwrap().unwrap();
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(svg.contains("<svg"), "{name}");
    }
}

#[test]
fn the_phone_draws_the_same_mark_for_every_coding_agent() {
    let phone = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../mobile/src/chat/AgentMark.tsx");
    let phone = std::fs::read_to_string(phone).unwrap();
    for kind in RunnerKind::ALL {
        let svg = Assets.load(agent_icon(kind)).unwrap().unwrap();
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(phone.contains(&format!("\"{}\"", kind.code())), "{kind:?}");
        for path in svg.split(" d=\"").skip(1) {
            let path = path.split('"').next().unwrap();
            assert!(phone.contains(path), "{kind:?}");
        }
    }
}

#[test]
fn every_connector_offered_ready_made_has_its_own_mark() {
    let marks: std::collections::HashSet<_> = crate::words::connectors::PRESETS
        .iter()
        .map(|preset| preset_icon(preset.name))
        .collect();
    assert_eq!(marks.len(), crate::words::connectors::PRESETS.len());
    assert!(!marks.contains(PLUG_ICON));
}
