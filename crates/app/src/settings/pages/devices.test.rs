use dotori_connectors::peer::hub::Keep as _;
use dotori_link::window::SettingsPage;

use crate::pc_store::PcStore;

use super::super::Pages;
use super::*;

fn pages(name: &str) -> (Home, Pages) {
    let home = Home {
        root: dotori_testing::folder(&format!("devices-part-{name}")),
    };
    let pages = Pages::new(&home);
    (home, pages)
}

fn set(pages: &Pages, row: &str, value: &str) -> SettingsPage {
    pages.set(SettingsPart::Devices, row, value, None)
}

fn value_of(page: &SettingsPage, id: &str) -> SettingsValue {
    page.rows
        .iter()
        .find(|row| row.id == id)
        .map(|row| row.value.clone())
        .expect("the row is there")
}

fn devices(page: &SettingsPage) -> (Vec<LinkedDevice>, Option<DeviceInvite>) {
    match value_of(page, DEVICES) {
        SettingsValue::Devices { items, invite, .. } => (items, invite.map(|invite| *invite)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_name_and_the_switches_change_this_pc() {
    let (home, pages) = pages("switches");

    set(&pages, PC, "Study");
    let page = set(&pages, REACH, ON);

    assert_eq!(page.note, None);
    assert_eq!(value_of(&page, REACH), SettingsValue::Switch { on: true });
    let settings = Settings::load(&home.settings()).expect("settings");
    assert!(settings.reachable().is_some());
    assert_eq!(settings.pc.and_then(|pc| pc.name).as_deref(), Some("Study"));
}

#[test]
fn an_invite_is_shown_as_the_code_and_its_picture_until_it_is_taken_back() {
    let (home, pages) = pages("invite");

    let (_, invite) = devices(&set(&pages, "invite", ""));
    let invite = invite.expect("an invite is open");

    assert!(invite.code.starts_with("dotori://"));
    let qr = invite.qr.as_ref().expect("a picture");
    assert!(qr.side > 0 && qr.path.starts_with('M'));
    assert!(!format!("{invite:?}").contains(&invite.code));
    assert!(PcStore::new(&home).invite().is_some());

    let (_, invite) = devices(&set(&pages, "revoke", ""));
    assert!(invite.is_none());
    assert!(PcStore::new(&home).invite().is_none());
}

#[test]
fn a_linked_device_is_listed_and_can_be_unlinked() {
    let (home, pages) = pages("unlink");
    let key = "c".repeat(64);
    PcStore::new(&home)
        .edit_book(&mut |book| {
            book.approve(dotori_connectors::peer::Peer {
                device: String::from("web-c9d8e7f6"),
                name: String::from("Kitchen"),
                public_key: key.clone(),
                address: None,
                since: 1,
                heard: 1,
                window: true,
            })
        })
        .expect("saved");

    let (items, _) = devices(&pages.page(SettingsPart::Devices));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Kitchen");
    assert!(items[0].browser);
    assert_eq!(items[0].link, DeviceLink::Away);

    let own = PcStore::new(&home).identity().expect("an identity");
    set(&pages, "remove", &dotori_link::hex(&own.public));
    let (items, _) = devices(&set(&pages, "remove", &key));
    assert_eq!(items, Vec::new());
    let book = PcStore::new(&home).book().expect("the book");
    assert!(book.removed.contains(&key));
    assert_eq!(book.removed.len(), 1, "only a listed device is unlinked");
}

#[test]
fn a_row_the_part_does_not_have_changes_nothing() {
    let (_home, pages) = pages("unknown");

    assert!(set(&pages, "door", "open").note.is_some());
}
