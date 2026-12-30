use super::*;

fn words(texts: &[&str]) -> Vec<Word> {
    texts
        .iter()
        .map(|text| Word {
            text: String::from(*text),
            start: 0.,
            end: 0.,
            join: false,
        })
        .collect()
}

#[test]
fn open_words_are_replaced_and_settled_ones_stay() {
    let mut text = Text::default();
    text.take(Event::Partial {
        open: words(&["내일"]),
        tail: words(&["새"]),
    });
    assert_eq!(text.shown(), "내일 새");
    text.take(Event::Partial {
        open: words(&["내일", "세"]),
        tail: words(&["시에"]),
    });
    assert_eq!(text.shown(), "내일 세 시에");
    text.take(Event::Commit(words(&["내일", "세", "시에", "봐."])));
    assert_eq!(text.shown(), "내일 세 시에 봐.");
    text.take(Event::Partial {
        open: Vec::new(),
        tail: words(&["우산도"]),
    });
    assert_eq!(text.shown(), "내일 세 시에 봐. 우산도");
}

#[test]
fn the_dots_of_a_pause_are_not_written() {
    let mut text = Text::default();
    text.take(Event::Partial {
        open: words(&["그러니까..."]),
        tail: Vec::new(),
    });
    assert_eq!(text.shown(), "그러니까");
}

#[test]
#[ignore = "downloads the speech model into DOTORI_SPEECH_MODELS and hears ko.f32 there"]
fn the_model_on_this_pc_hears_korean_while_it_is_said() {
    let folder = std::path::PathBuf::from(std::env::var("DOTORI_SPEECH_MODELS").expect("a folder"));
    let samples: Vec<f32> = std::fs::read(folder.join("ko.f32"))
        .expect("a recording")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    let model = Models::new(&folder).ready(Language::Korean).expect("ready");
    let mut hearing = Hearing::new(&model, Language::Korean).expect("Korean");
    let told = samples
        .chunks(1600)
        .filter_map(|piece| hearing.push(piece))
        .count();
    assert!(told > 3, "the text grows while it is said: {told}");
    let whole = hearing.finish();
    assert!(whole.contains("영국은 독일에 대한 해상"), "{whole}");
}

#[test]
fn a_minute_without_a_new_word_is_long_enough_to_stop() {
    let second = SAMPLE_RATE as usize;
    let mut pause = Pause::default();
    assert!(!pause.long_enough_after(59 * second, false));
    assert!(
        !pause.long_enough_after(second, true),
        "a new word begins it again"
    );
    assert!(!pause.long_enough_after(59 * second, false));
    assert!(pause.long_enough_after(second, false));
}
