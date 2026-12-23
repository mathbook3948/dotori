use super::*;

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
        skills: vec![Changed {
            name: String::from("receipts"),
            on: Some(today),
        }],
    };
    let glance = worded(&held);
    let morning = (words().routines.clock_apart)(8, 5);
    assert_eq!(
        glance.routines[0],
        link::Coming {
            name: String::from("Morning brief"),
            before: String::from(morning.before),
            time: morning.face,
            after: String::from(morning.after),
            day: None,
        }
    );
    assert_eq!(
        glance.routines[1].day.as_deref(),
        Some(words().routines.tomorrow)
    );
    assert_eq!(glance.facts[0].day, None);
    assert_eq!(
        glance.facts[1].day,
        Some(String::from(words().routines.yesterday))
    );
    assert_eq!(glance.skills, ["receipts"]);
}
