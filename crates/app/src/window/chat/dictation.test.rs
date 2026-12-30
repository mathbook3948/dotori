use std::cell::RefCell;
use std::rc::Rc;

use gpui::Entity;
use gpui::Focusable;
use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::dictation::Ears;
use crate::language::Language;
use crate::link::Update;
use crate::window::chat::tests::Wired;
use crate::window::chat::tests::open;
use crate::words::speak;

#[derive(Default)]
struct Spoken {
    level: f32,
    stopped: bool,
    dropped: bool,
    tell: Option<UnboundedSender<Heard>>,
}

struct Mouth(Rc<RefCell<Spoken>>);

impl Listening for Mouth {
    fn level(&self) -> f32 {
        self.0.borrow().level
    }

    fn stop(&self) {
        self.0.borrow_mut().stopped = true;
    }
}

impl Drop for Mouth {
    fn drop(&mut self) {
        self.0.borrow_mut().dropped = true;
    }
}

struct Stage<'a> {
    view: Entity<ChatView>,
    cx: &'a mut VisualTestContext,
    wired: Wired,
    spoken: Rc<RefCell<Spoken>>,
}

fn stage(cx: &mut TestAppContext) -> Stage<'_> {
    speak(Language::Korean);
    let (view, cx, wired) = open(cx);
    wired.updates.send(Update::Connected).expect("sent");
    let spoken = Rc::new(RefCell::new(Spoken {
        level: 0.3,
        ..Spoken::default()
    }));
    let mouth = Rc::clone(&spoken);
    view.update(cx, |view, cx| {
        view.ears = Some(Ears::made(move |_| {
            let (tell, told) = unbounded_channel();
            let level = mouth.borrow().level;
            *mouth.borrow_mut() = Spoken {
                level,
                tell: Some(tell),
                ..Spoken::default()
            };
            (Box::new(Mouth(Rc::clone(&mouth))), told)
        }));
        cx.notify();
    });
    cx.update(|window, cx| {
        let field = view.read(cx).input.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.run_until_parked();
    Stage {
        view,
        cx,
        wired,
        spoken,
    }
}

impl Stage<'_> {
    fn offers_microphone(&mut self) -> bool {
        self.view
            .read_with(self.cx, |view, cx| view.offers_microphone(cx))
    }

    fn press_microphone(&mut self) {
        assert!(
            self.offers_microphone(),
            "the microphone is where the send button goes"
        );
        let button = self
            .cx
            .debug_bounds("dictate")
            .expect("the microphone is drawn");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn hear(&mut self, heard: Heard) {
        let _ = self
            .spoken
            .borrow()
            .tell
            .as_ref()
            .expect("listening")
            .send(heard);
        self.cx.run_until_parked();
    }

    fn so_far(&mut self, text: &str) {
        self.hear(Heard::SoFar(String::from(text)));
    }

    fn text(&mut self) -> String {
        self.view
            .read_with(self.cx, |view, cx| view.input.read(cx).text().to_owned())
    }

    fn on(&mut self) -> bool {
        self.view.read_with(self.cx, |view, _| view.dictating.on())
    }

    fn status(&mut self) -> Option<String> {
        self.view.read_with(self.cx, |view, _| view.status())
    }

    fn sent(&mut self) -> bool {
        self.wired.said.try_recv().is_ok()
    }
}

#[gpui::test]
fn words_appear_while_they_are_said_and_only_pressing_send_sends_them(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.press_microphone();
    stage.so_far("내일 새");
    assert_eq!(stage.text(), "내일 새");
    stage.so_far("내일 세 시에");
    assert_eq!(stage.text(), "내일 세 시에");
    assert!(stage.offers_microphone(), "it stays while words come");

    stage.press_microphone();
    assert!(stage.spoken.borrow().stopped);
    assert!(stage.on(), "the last words are still heard");
    stage.hear(Heard::Whole(String::from("내일 세 시에 알려 줘.")));

    assert_eq!(stage.text(), "내일 세 시에 알려 줘.");
    assert!(!stage.on());
    assert!(!stage.sent(), "stopping never sends");
    assert!(!stage.offers_microphone(), "the words are there to send");

    let send = stage.cx.debug_bounds("send").expect("the send button");
    stage.cx.simulate_click(send.center(), Modifiers::none());
    assert!(stage.sent());
    assert_eq!(stage.text(), "");
}

#[gpui::test]
fn enter_while_dictating_stops_it_without_sending(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.press_microphone();
    stage.so_far("내일 세 시에");

    stage.cx.simulate_keystrokes("enter");

    assert!(stage.spoken.borrow().stopped);
    assert!(!stage.sent());
    assert_eq!(stage.text(), "내일 세 시에");
}

#[gpui::test]
fn typing_ends_dictation_and_keeps_the_words(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.press_microphone();
    stage.so_far("내일 세 시에");

    stage.cx.simulate_input("!");
    stage.so_far("내일 세 시에 알려");

    assert_eq!(stage.text(), "내일 세 시에!");
    assert!(!stage.on());
    assert!(stage.spoken.borrow().dropped);
}

#[gpui::test]
fn escape_takes_the_words_back_out(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.press_microphone();
    stage.so_far("내일 세 시에");

    stage.cx.simulate_keystrokes("escape");

    assert_eq!(stage.text(), "");
    assert!(!stage.on());
    assert!(stage.spoken.borrow().dropped);
}

#[gpui::test]
fn dictation_that_ends_by_itself_gives_the_microphone_back(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.press_microphone();
    stage.hear(Heard::Whole(String::new()));
    assert!(!stage.on());
    assert!(stage.offers_microphone(), "nothing was said");
}

#[gpui::test]
fn dictation_is_stopped_once_it_has_run_for_the_longest_time(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.press_microphone();
    for _ in 0..13 {
        stage.cx.executor().advance_clock(LONGEST / 12);
        stage.cx.run_until_parked();
    }
    assert!(stage.spoken.borrow().stopped);
}

#[gpui::test]
fn the_microphone_stands_in_for_sending_until_there_is_something_to_send(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    assert!(stage.offers_microphone());
    stage.cx.simulate_input("  ");
    assert!(stage.offers_microphone(), "spaces are nothing to send");
    stage.cx.simulate_input("내일");
    assert!(!stage.offers_microphone());
}

#[gpui::test]
fn a_failure_is_said_until_the_owner_types_or_a_moment_passes(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let microphone = || Heard::Failed(Trouble::Microphone(String::from("no microphone")));
    stage.press_microphone();
    stage.hear(microphone());
    assert_eq!(
        stage.status(),
        Some(String::from(words().chat.microphone_failed))
    );
    stage.cx.simulate_input(" ");
    assert_eq!(stage.status(), None);

    stage.press_microphone();
    stage.spoken.borrow_mut().tell = None;
    stage.cx.run_until_parked();
    assert_eq!(
        stage.status(),
        Some(String::from(words().chat.dictation_failed)),
        "a recognizer that ended without a word failed"
    );
    stage.cx.executor().advance_clock(FAILURE_SHOWN * 2);
    stage.cx.run_until_parked();
    assert_eq!(stage.status(), None);
}
