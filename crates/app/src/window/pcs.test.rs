use super::*;

fn home(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-pcs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    Home { root }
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
            pcs.reaches = vec![
                Reach {
                    route: Route::Tailscale,
                    address: String::from("100.101.102.103:47820"),
                },
                Reach {
                    route: Route::Local,
                    address: String::from("192.168.0.5:47820"),
                },
            ];
            pcs.invite = Some((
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
    let _ = std::fs::remove_dir_all(&home.root);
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
