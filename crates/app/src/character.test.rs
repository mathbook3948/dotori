use super::*;

#[test]
fn dotori_wears_the_first_preset_until_the_owner_dresses_it() {
    let worn = Character::default();

    assert_eq!(worn, PRESETS[0]);
    assert_eq!(worn.kind, Kind::Acorn);
    assert_eq!(worn.texture, Texture::Plain);
}

#[test]
fn every_kind_comes_as_one_of_the_presets() {
    for kind in Kind::ALL {
        assert!(
            PRESETS.iter().any(|preset| preset.kind == kind),
            "{kind:?} has a preset"
        );
    }
}

#[test]
fn a_character_is_kept_by_the_names_of_its_parts() {
    let dressed = Character {
        kind: Kind::PineCone,
        texture: Texture::Speckle,
        body: Paint::Sky,
        top: Paint::Navy,
    };

    let kept = serde_json::to_value(dressed).expect("kept");

    assert_eq!(
        kept,
        serde_json::json!({"kind": "pine-cone", "texture": "speckle", "body": "sky", "top": "navy"})
    );
    assert_eq!(
        serde_json::from_value::<Character>(kept).expect("read"),
        dressed
    );
    for kind in Kind::ALL {
        assert_eq!(serde_json::to_value(kind).expect("kept"), kind.name());
    }
    for texture in Texture::ALL {
        assert_eq!(serde_json::to_value(texture).expect("kept"), texture.name());
    }
    for paint in Paint::BODIES.into_iter().chain(Paint::TOPS) {
        assert_eq!(serde_json::to_value(paint).expect("kept"), paint.name());
    }
}

#[test]
fn a_part_left_out_is_dotoris_own_and_an_unknown_one_is_refused() {
    let partial: Character =
        serde_json::from_value(serde_json::json!({"kind": "bean"})).expect("read");

    assert_eq!(
        partial,
        Character {
            kind: Kind::Bean,
            ..Character::default()
        }
    );
    assert!(serde_json::from_value::<Character>(serde_json::json!({"hat": "red"})).is_err());
    assert!(serde_json::from_value::<Character>(serde_json::json!({"kind": "apple"})).is_err());
}
