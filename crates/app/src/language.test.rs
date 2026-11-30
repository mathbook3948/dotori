use super::*;

#[test]
fn korean_locales_speak_korean_and_the_rest_english() {
    assert_eq!(Language::of_locale("ko-KR"), Language::Korean);
    assert_eq!(Language::of_locale("ko_KR.UTF-8"), Language::Korean);
    assert_eq!(Language::of_locale("en-US"), Language::English);
    assert_eq!(Language::of_locale("ja-JP"), Language::English);
    assert_eq!(Language::of_locale("kok-IN"), Language::English);
}

#[test]
fn a_tag_is_read_by_its_primary_subtag_in_any_case() {
    for korean in ["ko", "KO", "Ko", "ko_KR", "ko-KR", "ko_KR.UTF-8"] {
        assert_eq!(Language::of_tag(korean), Some(Language::Korean), "{korean}");
    }
    for english in ["en", "EN", "en-US", "en_GB.UTF-8"] {
        assert_eq!(
            Language::of_tag(english),
            Some(Language::English),
            "{english}"
        );
    }
    for other in ["kok", "kor", "eng", "fr", "", "-ko"] {
        assert_eq!(Language::of_tag(other), None, "{other}");
    }
}

fn home(name: &str) -> std::path::PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-language-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    folder
}

#[test]
fn settling_saves_a_language_where_none_is_kept_and_leaves_a_kept_one() {
    let folder = home("settle");
    let path = folder.join("settings.sqlite3");
    crate::settings::kept_at(&path, serde_json::json!({"memory": {}}));

    let settled = settle(&path).expect("settled").expect("one was saved");

    assert_eq!(saved(&path), settled);
    let now = Settings::load(&path).expect("loaded");
    assert_eq!(now.language, Some(settled));
    assert!(now.memory.is_some(), "the other parts stay");
    assert_eq!(settle(&path).expect("settled"), None, "it settles once");

    let kept = home("kept").join("settings.sqlite3");
    crate::settings::kept_at(&kept, serde_json::json!({"language": "en"}));
    let before = crate::settings::changes(&kept);
    assert_eq!(settle(&kept).expect("settled"), None);
    assert_eq!(saved(&kept), Language::English);
    assert_eq!(
        crate::settings::changes(&kept),
        before,
        "nothing is written"
    );
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(kept.parent().expect("folder"));
}

#[test]
fn a_language_is_read_and_written_as_its_code() {
    for language in Language::ALL {
        let parts = serde_json::to_value(Settings {
            language: Some(language),
            ..Settings::default()
        })
        .expect("written");
        assert_eq!(parts["language"], language.code());
    }
    assert!(serde_json::from_str::<Language>("\"fr\"").is_err());
    assert_eq!(
        serde_json::from_str::<Language>("\"en\"").expect("read"),
        Language::English
    );
}
