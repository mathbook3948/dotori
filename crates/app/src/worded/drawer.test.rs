use super::*;
use crate::words::words;

#[test]
fn a_phone_reads_the_drawer_worded_as_the_pc_draws_it() {
    let today = jiff::civil::date(2026, 12, 7);
    let held = Held {
        today,
        routines: vec![
            Coming {
                stem: String::from("morning"),
                name: String::from("Morning brief"),
                at: today.at(8, 5, 0, 0),
            },
            Coming {
                stem: String::from("plants"),
                name: String::from("Plants"),
                at: jiff::civil::date(2026, 12, 8).at(19, 30, 0, 0),
            },
        ],
        remembered: vec![
            Learned {
                id: String::from("tea"),
                text: String::from("Mina likes tea"),
                on: today,
            },
            Learned {
                id: String::from("dentist"),
                text: String::from("The dentist is on Friday"),
                on: jiff::civil::date(2026, 12, 6),
            },
        ],
        skills: vec![
            Changed {
                name: String::from("receipts"),
                on: Some(today),
            },
            Changed {
                name: String::from("notes"),
                on: None,
            },
        ],
    };
    let glance = worded(&held);
    assert_eq!(
        glance.coming,
        [
            Glimpse {
                id: String::from("morning"),
                title: String::from("Morning brief"),
                under: Some(coming_at(today.at(8, 5, 0, 0), today)),
            },
            Glimpse {
                id: String::from("plants"),
                title: String::from("Plants"),
                under: Some(coming_at(
                    jiff::civil::date(2026, 12, 8).at(19, 30, 0, 0),
                    today
                )),
            },
        ]
    );
    assert!(
        glance.coming[1]
            .under
            .as_deref()
            .is_some_and(|under| under.starts_with(words().routines.tomorrow))
    );
    assert_eq!(
        glance.learned,
        [
            Glimpse {
                id: String::from("tea"),
                title: String::from("Mina likes tea"),
                under: Some(String::from(words().routines.today)),
            },
            Glimpse {
                id: String::from("dentist"),
                title: String::from("The dentist is on Friday"),
                under: Some(String::from(words().routines.yesterday)),
            },
        ]
    );
    assert_eq!(
        glance.changed,
        [
            Glimpse {
                id: String::from("receipts"),
                title: String::from("receipts"),
                under: Some(String::from(words().routines.today)),
            },
            Glimpse {
                id: String::from("notes"),
                title: String::from("notes"),
                under: None,
            },
        ]
    );
}
