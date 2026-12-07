use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use gpui::AppContext as _;
use gpui::TestAppContext;

use super::*;

static RUNS: AtomicBool = AtomicBool::new(false);

fn home() -> Home {
    Home {
        root: std::env::temp_dir().join(format!("dotori-sandbox-step-{}", std::process::id())),
    }
}

#[gpui::test]
fn a_refused_admin_prompt_can_be_tried_again_until_it_turns_on(cx: &mut TestAppContext) {
    RUNS.store(false, Ordering::SeqCst);
    let work = Work {
        works: |_| Ok(RUNS.load(Ordering::SeqCst)),
        set_up: || Err(Failure::Refused),
    };
    let setup = cx.new(|cx| SandboxSetup::with(home(), work, cx));
    cx.run_until_parked();
    setup.read_with(cx, |setup, _| {
        assert_eq!(setup.state, State::Off);
        assert_eq!(setup.needed, Some(true));
    });

    setup.update(cx, |setup, cx| setup.install(cx));
    cx.run_until_parked();
    setup.read_with(cx, |setup, _| {
        assert_eq!(setup.state, State::Failed(Failure::Refused));
    });
    setup.update(cx, |setup, cx| setup.copy(cx));
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(sandbox::by_hand())
    );

    setup.update(cx, |setup, cx| {
        setup.work.set_up = || {
            RUNS.store(true, Ordering::SeqCst);
            Ok(())
        };
        setup.install(cx);
    });
    cx.run_until_parked();

    setup.read_with(cx, |setup, _| {
        assert_eq!(setup.state, State::On);
        assert_eq!(
            setup.needed,
            Some(true),
            "the step stays once the owner saw it"
        );
    });
}

#[gpui::test]
fn an_install_that_leaves_the_sandbox_off_says_so(cx: &mut TestAppContext) {
    let work = Work {
        works: |_| Ok(false),
        set_up: || Ok(()),
    };
    let setup = cx.new(|cx| SandboxSetup::with(home(), work, cx));
    cx.run_until_parked();

    setup.update(cx, |setup, cx| setup.install(cx));
    cx.run_until_parked();

    setup.read_with(cx, |setup, _| {
        assert_eq!(setup.state, State::Failed(Failure::StillOff));
    });
}

#[gpui::test]
fn a_sandbox_already_on_offers_no_step(cx: &mut TestAppContext) {
    let work = Work {
        works: |_| Ok(true),
        set_up: || Err(Failure::Other),
    };
    let setup = cx.new(|cx| SandboxSetup::with(home(), work, cx));
    cx.run_until_parked();

    setup.read_with(cx, |setup, _| {
        assert_eq!(setup.state, State::On);
        assert_eq!(setup.needed, Some(false));
    });
}

#[gpui::test]
fn a_sandbox_that_refuses_commands_needs_the_step(cx: &mut TestAppContext) {
    let work = Work {
        works: |_| Err(Blocked::WorkNotPlain),
        set_up: || Err(Failure::Other),
    };
    let setup = cx.new(|cx| SandboxSetup::with(home(), work, cx));
    cx.run_until_parked();

    setup.read_with(cx, |setup, _| {
        assert_eq!(setup.state, State::Blocked(Blocked::WorkNotPlain));
        assert_eq!(setup.needed, Some(true));
    });
}
