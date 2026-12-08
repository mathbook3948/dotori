use super::*;

const SPACE: f32 = 4.;

fn wrapped(words: &[f32], width: f32) -> Vec<Vec<f32>> {
    let mut lines: Vec<Vec<f32>> = Vec::new();
    for word in words {
        match lines.last_mut() {
            Some(line) if line.iter().sum::<f32>() + SPACE * line.len() as f32 + word <= width => {
                line.push(*word);
            }
            _ => lines.push(vec![*word]),
        }
    }
    lines
}

fn longest(words: &[f32], width: f32) -> f32 {
    wrapped(words, width)
        .iter()
        .map(|line| line.iter().sum::<f32>() + SPACE * (line.len() - 1) as f32)
        .fold(0., f32::max)
}

fn hugged(words: &[f32], room: f32) -> f32 {
    let wide = wrapped(words, room);
    narrowest(room, |width| wrapped(words, width) == wide)
}

#[test]
fn wrapped_words_hug_their_longest_line() {
    let words = [52., 31., 77., 64., 45., 58., 90., 33., 41., 70., 28., 66.];
    for room in [120., 200., 263.5, 300., 451.25] {
        assert_eq!(hugged(&words, room), longest(&words, room), "room {room}");
    }
}

#[test]
fn a_shorter_last_line_is_not_evened_out_with_the_first() {
    let words = [60., 70., 80., 90., 30.];
    let room = 320.;
    assert_eq!(wrapped(&words, room).len(), 2);
    assert_eq!(hugged(&words, room), 312.);
}

#[test]
fn one_line_keeps_the_width_it_was_given() {
    let words = [30., 42.5, 18.];
    let room = 98.5;
    let mut asked = 0;
    let wide = wrapped(&words, room);
    let width = narrowest(room, |width| {
        asked += 1;
        wrapped(&words, width) == wide
    });
    assert_eq!(width, room);
    assert_eq!(asked, 1);
}

#[test]
fn the_width_is_found_in_a_few_layouts() {
    let words = [52.; 200];
    let wide = wrapped(&words, 1200.);
    let mut asked = 0;
    narrowest(1200., |width| {
        asked += 1;
        wrapped(&words, width) == wide
    });
    assert!(asked <= 12, "{asked} layouts");
}

#[test]
fn nothing_to_wrap_is_never_wider_than_its_room() {
    assert_eq!(narrowest(0.5, |_| true), 0.5);
    assert_eq!(narrowest(0., |_| true), 0.);
}

#[test]
fn layouts_differ_when_any_piece_moves_or_resizes() {
    let at = [[0., 0., 40., 20.], [44., 0., 30., 20.]];
    assert!(same(&at, &at));
    assert!(!same(&at, &[[0., 0., 40., 20.], [0., 20., 30., 20.]]));
    assert!(!same(&at, &[[0., 0., 40., 20.], [44., 0., 30., 40.]]));
    assert!(!same(&at, &at[..1]));
}
