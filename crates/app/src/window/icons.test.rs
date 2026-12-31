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

const SHARED_WITH_THE_PAGE: [&str; 50] = [
    ARROW_DOWN_ICON,
    BACK_ICON,
    BAG_ICON,
    BARS_ICON,
    BOX_ICON,
    BUBBLE_ICON,
    BUILDING_ICON,
    CARD_ICON,
    CHECK_ICON,
    CHEVRON_ICON,
    CHEVRON_RIGHT_ICON,
    CHEVRON_UP_ICON,
    CHIP_ICON,
    CLOCK_ICON,
    CLOSE_ICON,
    CODE_ICON,
    COPY_ICON,
    DISCORD_ICON,
    DOTS_ICON,
    ERROR_ICON,
    FILE_ICON,
    FOLDER_ICON,
    GLOBE_ICON,
    HOUSE_ICON,
    INFO_ICON,
    LOCK_ICON,
    MENU_ICON,
    MORE_ICON,
    NOTEBOOK_ICON,
    OPEN_ICON,
    PENCIL_ICON,
    PEOPLE_ICON,
    PERSON_ICON,
    PIN_ICON,
    PLUG_ICON,
    PLUS_ICON,
    REFRESH_ICON,
    REPLY_ICON,
    RUNNER_ICON,
    SCREEN_ICON,
    SEARCH_ICON,
    SETTINGS_ICON,
    SKILL_ICON,
    SLACK_ICON,
    SLIDERS_ICON,
    SPINNER_ICON,
    STOP_ICON,
    TELEGRAM_ICON,
    TRASH_ICON,
    UNDO_ICON,
];

fn page_module() -> String {
    let shared = SHARED_WITH_THE_PAGE.into_iter().map(|path| {
        (
            path.trim_start_matches("icons/").trim_end_matches(".svg"),
            path,
        )
    });
    let presets = crate::words::connectors::PRESETS
        .iter()
        .map(|preset| (preset.name, preset_icon(preset.name)));
    let agents = crate::settings::RunnerKind::ALL
        .into_iter()
        .map(|kind| (kind.code(), agent_icon(kind)));
    format!(
        "export const icons = {{\n{}}} as const;\n\nexport const presets: Readonly<Record<string, string>> = {{\n{}}};\n\nexport const agents: Readonly<Record<string, string>> = {{\n{}}};\n",
        page_icons(shared),
        page_icons(presets),
        page_icons(agents)
    )
}

fn page_icons<'a>(icons: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    icons
        .map(|(name, path)| {
            let key = if name.contains('-') {
                format!("\"{name}\"")
            } else {
                name.to_owned()
            };
            let svg = Assets.load(path).unwrap().unwrap();
            let svg = std::str::from_utf8(&svg)
                .unwrap()
                .replace("\"black\"", "\"currentColor\"");
            let svg = match svg.split_once('>') {
                Some((root, rest)) if !svg.contains("currentColor") => {
                    format!("{root} fill=\"currentColor\">{rest}")
                }
                _ => svg,
            };
            format!("  {key}: '{svg}',\n")
        })
        .collect()
}

#[test]
fn a_wide_page_in_a_browser_draws_the_same_icons() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mobile/src/icons.gen.ts");
    let fresh = page_module();
    if std::env::var_os("DOTORI_WRITE_PAGE_ICONS").is_some() {
        std::fs::write(&path, &fresh).expect("the page's icon file is written");
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == fresh,
        "mobile/src/icons.gen.ts is stale: run this test with DOTORI_WRITE_PAGE_ICONS=1"
    );
}
