use std::sync::Arc;

use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_link::Identity;

use super::*;

fn home(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-pcs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    Home { root }
}

fn reachable(home: &Home) -> bool {
    Settings::load(&home.settings())
        .expect("settings")
        .reachable()
        .is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_joins_lets_the_others_reach_it_so_they_can_link_without_the_pc_it_joined() {
    let keep = Arc::new(KeptInMemory::default());
    let identity = Identity::generate().expect("a key pair");
    let (other, _heard) = Hub::start(HubConfig {
        identity: identity.clone(),
        device: String::from("desktop"),
        name: String::from("desktop"),
        address: None,
        listen: Some("127.0.0.1:0".parse().expect("an address")),
        keep: Arc::clone(&keep) as Arc<dyn Keep>,
    })
    .await
    .expect("started");
    let address = other.listening().expect("listening").to_string();
    let code = Code {
        public_key: identity.public,
        secret: keep.open_invite(now() + 600).expect("an invite"),
        addresses: vec![address.clone()],
    };
    let joining = home("joins");
    assert!(!reachable(&joining));

    join_in_background(&joining, code, vec![address])
        .await
        .expect("answered")
        .expect("joined");

    assert!(reachable(&joining));
    let _ = std::fs::remove_dir_all(&joining.root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_fails_to_join_goes_back_to_not_being_reached() {
    let identity = Identity::generate().expect("a key pair");
    let (_, secret) = dotori_connectors::peer::Invite::new(now() + 600).expect("an invite");
    let code = Code {
        public_key: identity.public,
        secret,
        addresses: Vec::new(),
    };
    let joining = home("fails");

    let joined = join_in_background(&joining, code, vec![String::from("127.0.0.1:1")])
        .await
        .expect("answered");

    assert!(joined.is_err());
    assert!(!reachable(&joining));
    let _ = std::fs::remove_dir_all(&joining.root);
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
