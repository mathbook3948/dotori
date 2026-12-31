use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_secret::Secret;

use crate::pc_store::PcStore;
use crate::pc_store::Web;
use crate::peers;
use crate::peers::Reach;

use super::*;

fn home(name: &str) -> Home {
    Home {
        root: dotori_testing::folder(&format!("pcs-{name}")),
    }
}

struct Card {
    width: f32,
    pcs: Entity<PcsView>,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(self.width)).child(self.pcs.clone())
    }
}

fn invite_drawn_at(
    width: f32,
    cx: &mut gpui::TestAppContext,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    let home = home(&format!("qr-{width}"));
    let settings = Settings::load(&home.settings()).expect("settings");
    let (_card, cx) = cx.add_window_view(|_, cx| {
        let pcs = cx.new(|cx| {
            let mut pcs = PcsView::new(home.clone(), settings, cx);
            pcs.devices.reaches = vec![
                Reach {
                    route: Route::Tailscale,
                    address: String::from("100.101.102.103:47820"),
                },
                Reach {
                    route: Route::Local,
                    address: String::from("192.168.0.5:47820"),
                },
            ];
            pcs.devices.invite = Some((
                Secret::from(format!("dotori://100.101.102.103:47820#{}", "a".repeat(80))),
                now() + 600,
            ));
            pcs
        });
        Card { width, pcs }
    });
    cx.run_until_parked();
    let qr = cx.debug_bounds("invite-qr").expect("the QR code is drawn");
    let copy = cx.debug_bounds("invite-copy").expect("the code is drawn");
    (qr, copy)
}

#[gpui::test]
fn the_link_code_stands_beside_its_qr_code_until_the_card_is_too_narrow(
    cx: &mut gpui::TestAppContext,
) {
    let (qr, copy) = invite_drawn_at(760., cx);
    assert!(
        copy.origin.x > qr.origin.x + qr.size.width,
        "beside: {qr:?} {copy:?}"
    );
    assert!(
        copy.origin.y < qr.origin.y + qr.size.height,
        "beside: {qr:?} {copy:?}"
    );

    let (qr, copy) = invite_drawn_at(400., cx);
    assert!(
        copy.origin.y > qr.origin.y + qr.size.height,
        "under: {qr:?} {copy:?}"
    );
    assert!(
        copy.origin.x + copy.size.width <= px(400.),
        "fits: {copy:?}"
    );
}

fn opened_with<'a>(
    name: &str,
    cx: &'a mut gpui::TestAppContext,
) -> (Home, Entity<PcsView>, &'a mut gpui::VisualTestContext) {
    let home = home(name);
    let settings = Settings::load(&home.settings()).expect("settings");
    let mut made = None;
    let (_card, cx) = {
        let home = home.clone();
        let made = &mut made;
        cx.add_window_view(|_, cx| {
            let pcs = cx.new(|cx| {
                let mut pcs = PcsView::new(home, settings, cx);
                pcs.devices.has_page = || true;
                pcs
            });
            *made = Some(pcs.clone());
            Card { width: 760., pcs }
        })
    };
    cx.run_until_parked();
    (home, made.expect("made"), cx)
}

fn press(cx: &mut gpui::VisualTestContext, id: &'static str) {
    let at = cx.debug_bounds(id).expect("drawn").center();
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
}

fn found(web: Web, cx: &mut gpui::VisualTestContext, pcs: &Entity<PcsView>) {
    pcs.update(cx, |pcs, cx| {
        PcStore::new(&pcs.devices.home).keep_web(web).expect("kept");
        pcs.reload(cx);
    });
    cx.run_until_parked();
}

fn has_address(cx: &mut gpui::VisualTestContext, pcs: &Entity<PcsView>) {
    found(Web::Open, cx, pcs);
    pcs.update(cx, |pcs, cx| {
        pcs.devices.reaches = vec![Reach {
            route: Route::Tailscale,
            address: String::from("100.101.102.103:47820"),
        }];
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_browser_switch_shows_the_address_and_leaves_the_other_pcs_as_they_were(
    cx: &mut gpui::TestAppContext,
) {
    let (home, pcs, cx) = opened_with("web-switch", cx);
    assert!(cx.debug_bounds("web-address-copy").is_none());

    press(cx, "web-switch");
    has_address(cx, &pcs);

    let settings = Settings::load(&home.settings()).expect("settings");
    assert!(settings.opens_to_browsers());
    assert!(settings.reachable().is_none());
    assert!(cx.debug_bounds("web-address-copy").is_some());

    press(cx, "reach-switch");
    press(cx, "web-switch");

    let settings = Settings::load(&home.settings()).expect("settings");
    assert!(!settings.opens_to_browsers());
    assert!(settings.reachable().is_some());
}

#[gpui::test]
fn the_warning_goes_by_the_way_the_link_takes(cx: &mut gpui::TestAppContext) {
    let (_home, pcs, cx) = opened_with("web-warning", cx);
    press(cx, "web-switch");
    found(Web::Open, cx, &pcs);
    pcs.update(cx, |pcs, cx| {
        pcs.devices.reaches = vec![
            Reach {
                route: Route::Tailscale,
                address: String::from("100.101.102.103:47820"),
            },
            Reach {
                route: Route::Local,
                address: String::from("192.168.0.12:47820"),
            },
        ];
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("web-unsafe").is_none());

    pcs.update(cx, |pcs, cx| pcs.choose_via(Route::Local, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("web-unsafe").is_some());

    pcs.update(cx, |pcs, cx| pcs.choose_via(Route::Tailscale, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("web-unsafe").is_none());
}

#[gpui::test]
fn a_link_for_a_browser_opens_nothing_to_the_other_pcs_but_a_code_for_one_does(
    cx: &mut gpui::TestAppContext,
) {
    let (home, pcs, cx) = opened_with("web-link", cx);
    let reachable = |home: &Home| {
        Settings::load(&home.settings())
            .expect("settings")
            .reachable()
            .is_some()
    };
    press(cx, "web-switch");
    has_address(cx, &pcs);
    if peers::reaches().is_empty() {
        return;
    }

    press(cx, "invite");
    let link = pcs.read_with(cx, |pcs, _| pcs.shown_code()).expect("link");
    assert!(link.starts_with("http://"), "{link}");
    assert!(Code::read(&link).is_some());
    assert!(!reachable(&home));

    press(cx, "guest-app");
    let code = pcs.read_with(cx, |pcs, _| pcs.shown_code()).expect("code");
    assert!(code.starts_with("dotori://"), "{code}");
    assert!(reachable(&home));

    press(cx, "guest-browser");
    assert!(!reachable(&home), "the code that opened this PC is gone");

    press(cx, "web-switch");
    assert_eq!(pcs.read_with(cx, |pcs, _| pcs.shown_code()), None);
    assert!(PcStore::new(&home).invite().is_none());
}

#[gpui::test]
fn no_address_is_shown_until_the_page_opens_there(cx: &mut gpui::TestAppContext) {
    let (_home, pcs, cx) = opened_with("web-honest", cx);
    assert!(cx.debug_bounds("web-waiting").is_none());
    press(cx, "web-switch");
    has_address(cx, &pcs);
    assert!(cx.debug_bounds("web-address-copy").is_some());

    for (web, note) in [(Web::Waiting, "web-waiting"), (Web::Failed, "web-failed")] {
        found(web, cx, &pcs);
        assert!(cx.debug_bounds(note).is_some(), "{note}");
        assert!(cx.debug_bounds("web-address-copy").is_none(), "{note}");
        assert!(
            !pcs.read_with(cx, |pcs, _| pcs.devices.picks_guest()),
            "{note}"
        );
    }
}

#[gpui::test]
fn a_build_without_a_page_offers_no_switch_for_browsers(cx: &mut gpui::TestAppContext) {
    let (_home, pcs, cx) = opened_with("web-never", cx);
    assert!(cx.debug_bounds("web-switch").is_some());

    pcs.update(cx, |pcs, cx| {
        pcs.devices.has_page = || false;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("web-switch").is_none());
}
