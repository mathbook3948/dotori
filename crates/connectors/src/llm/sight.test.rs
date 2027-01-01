use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::llm::files::Now;
use crate::llm::files::Picture;

fn files(paths: &[&'static str]) -> Files {
    Files::with(
        paths
            .iter()
            .map(|path| {
                let picture = Picture {
                    path: PathBuf::from(path),
                    media_type: "image/png",
                    data: String::from("AAAA"),
                };
                (*path, Now::Same(Some(Arc::new(picture))))
            })
            .collect(),
    )
}

fn turned_down(failure: Failure, detail: &str) -> ModelError {
    ModelError {
        failure,
        detail: detail.to_owned(),
    }
}

fn asked(sight: &Sight, paths: &[&'static str], why: &ModelError) -> (Vec<usize>, bool) {
    let mut showing = sight.showing(&files(paths));
    let mut shown = Vec::new();
    loop {
        let count = showing.files.shown().len();
        shown.push(count);
        let answer = match count {
            0 => Ok(String::new()),
            _ => Err(why.clone()),
        };
        if !showing.again(&answer) {
            return (shown, answer.is_ok());
        }
    }
}

#[test]
fn a_picture_the_model_does_not_take_is_left_out_from_then_on() {
    for (failure, detail) in [
        (
            Failure::Other,
            "unknown variant `image_url`, expected `text`",
        ),
        (
            Failure::Missing,
            "No endpoints found that support image input",
        ),
        (
            Failure::Busy,
            "the server answered 500 Internal Server Error: no multimodal projector after 3 attempts",
        ),
    ] {
        let sight = Sight::of("example/vision-9b:free");
        let why = turned_down(failure, detail);

        assert_eq!(asked(&sight, &["/a.png"], &why), (vec![1, 0], true));
        assert_eq!(asked(&sight, &["/a.png"], &why), (vec![0], true));
        assert_eq!(
            asked(&sight, &["/a.png", "/b.png"], &why),
            (vec![1, 0], true),
            "a new picture is tried"
        );
    }
}

#[test]
fn another_failure_hides_no_picture() {
    let sight = Sight::of("example/vision-9b:free");
    for (failure, detail) in [
        (Failure::Other, "the prompt is too long"),
        (Failure::Key, "no key for the image model"),
        (Failure::Other, "example/vision-9b:free takes no such tool"),
        (
            Failure::Busy,
            "the server answered 500 Internal Server Error: Vision-9B crashed",
        ),
        (
            Failure::Busy,
            "the server answered 503 Service Unavailable: vision models are overloaded",
        ),
        (
            Failure::Busy,
            "the server answered 429 Too Many Requests: too many images per minute",
        ),
    ] {
        let why = turned_down(failure, detail);
        assert_eq!(asked(&sight, &["/a.png"], &why), (vec![1], false));
    }
}
