use dotori_memory::MapFact;
use dotori_memory::MapGroup;
use dotori_memory::MapLink;

use super::*;

const DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Default)]
struct Told(MemoryMap);

impl Told {
    fn entity(mut self, name: &str, kind: &str) -> Self {
        self.0.entities.push(MapEntity {
            id: format!("id-{name}"),
            kind: kind.to_owned(),
            name: name.to_owned(),
            pc: false,
            aliases: Vec::new(),
            groups: Vec::new(),
            part_of: Vec::new(),
        });
        self
    }

    fn of(&mut self, name: &str) -> &mut MapEntity {
        self.0
            .entities
            .iter_mut()
            .find(|entity| entity.name == name)
            .expect("a known entity")
    }

    fn also(mut self, name: &str, alias: &str) -> Self {
        self.of(name)
            .aliases
            .push((format!("alias-{alias}"), alias.to_owned()));
        self
    }

    fn grouped(mut self, name: &str, group: &str) -> Self {
        self.of(name).groups.push(group.to_owned());
        if !self.0.groups.iter().any(|known| known.name == group) {
            self.0.groups.push(MapGroup {
                id: format!("group-{group}"),
                name: group.to_owned(),
                names: Vec::new(),
                part_of: Vec::new(),
            });
        }
        self
    }

    fn part(mut self, name: &str, whole: &str) -> Self {
        self.of(name).part_of.push(format!("id-{whole}"));
        self
    }

    fn fact(mut self, text: &str, area: Option<Area>, named: &[(&str, Naming)]) -> Self {
        let id = format!("fact-{}", self.0.facts.len());
        self.0.facts.push(MapFact {
            id: id.clone(),
            text: text.to_owned(),
            area,
            created_ms: 100 * DAY - self.0.facts.len() as i64 * DAY / 2,
        });
        for (name, naming) in named {
            self.0.links.push(MapLink {
                fact: id.clone(),
                entity: format!("id-{name}"),
                naming: *naming,
            });
        }
        self
    }

    fn work(self, text: &str, about: &str) -> Self {
        self.fact(text, Some(Area::Work), &[(about, Naming::About)])
    }

    fn read(&self) -> Vec<(Option<String>, Vec<String>)> {
        let book = Book::of(&self.0);
        book.chapters[0]
            .sections
            .iter()
            .map(|section| {
                (
                    section.heading.as_ref().map(|heading| heading.name.clone()),
                    section.facts.iter().map(|fact| fact.text.clone()).collect(),
                )
            })
            .collect()
    }
}

fn under(name: &str, facts: &[&str]) -> (Option<String>, Vec<String>) {
    let name = (!name.is_empty()).then(|| name.to_owned());
    (name, facts.iter().map(|fact| (*fact).to_owned()).collect())
}

#[test]
fn a_chapter_holds_each_part_of_the_owners_life_and_the_unsorted_come_last() {
    let told = Told::default()
        .fact("등산을 좋아한다", Some(Area::Life), &[])
        .fact("아직 고르지 않은 말", None, &[])
        .fact("누리상사에서 일한다", Some(Area::Work), &[]);

    let book = Book::of(&told.0);

    let areas: Vec<(Area, usize)> = book
        .chapters
        .iter()
        .map(|chapter| (chapter.area, chapter.count()))
        .collect();
    assert_eq!(areas, [(Area::Work, 1), (Area::Life, 1), (Area::Other, 1)]);
    assert_eq!(book.area_of("fact-1"), Some(Area::Other));
    assert_eq!(book.area_of("fact-9"), None);
}

#[test]
fn facts_gather_under_what_they_are_about_and_lone_ones_come_last() {
    let told = Told::default()
        .entity("누리상사", "organization")
        .entity("프린터", "thing")
        .work("프린터는 3층에 있다", "프린터")
        .work("수요일은 재택근무를 한다", "누리상사")
        .work("연차는 한 달 전에 적는다", "누리상사");

    assert_eq!(
        told.read(),
        [
            under(
                "누리상사",
                &["수요일은 재택근무를 한다", "연차는 한 달 전에 적는다"]
            ),
            under("", &["프린터는 3층에 있다"]),
        ]
    );
}

#[test]
fn a_lone_fact_of_a_part_goes_under_its_whole() {
    let told = Told::default()
        .entity("누리상사", "organization")
        .entity("프린터", "thing")
        .part("프린터", "누리상사")
        .work("프린터는 3층에 있다", "프린터")
        .work("수요일은 재택근무를 한다", "누리상사")
        .work("연차는 한 달 전에 적는다", "누리상사");

    assert_eq!(told.read().len(), 1);
    assert_eq!(told.read()[0].1[0], "프린터는 3층에 있다");
}

#[test]
fn lone_facts_of_one_group_go_under_the_group_with_its_members() {
    let told = Told::default()
        .entity("민아", "person")
        .entity("준호", "person")
        .grouped("민아", "가족")
        .grouped("준호", "가족")
        .work("민아는 부산에서 일한다", "민아")
        .work("준호는 제주에 산다", "준호");

    let book = Book::of(&told.0);
    let sections = &book.chapters[0].sections;

    assert_eq!(sections.len(), 1);
    let heading = sections[0].heading.as_ref().expect("a heading");
    assert_eq!((heading.kind, heading.name.as_str()), (Kind::Group, "가족"));
    let members: Vec<&str> = heading
        .members
        .iter()
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(members, ["민아", "준호"]);
}

#[test]
fn a_thing_with_another_name_or_in_a_group_has_its_own_heading_even_for_one_fact() {
    let told = Told::default()
        .entity("윤서진", "person")
        .also("윤서진", "윤 과장")
        .entity("민아", "person")
        .grouped("민아", "가족")
        .work("윤서진은 메일로 연락한다", "윤서진")
        .work("민아는 부산에서 일한다", "민아");

    let book = Book::of(&told.0);
    let headings: Vec<&Heading> = book.chapters[0]
        .sections
        .iter()
        .filter_map(|section| section.heading.as_ref())
        .collect();

    assert_eq!(headings.len(), 2);
    assert_eq!(headings[0].names[0].1, "윤 과장");
    assert_eq!(headings[1].groups[0].0, "가족");
    assert_eq!(headings[1].caption.as_deref(), Some("가족"));
    assert!(headings.iter().all(|heading| heading.holds_more()));
}

#[test]
fn a_fact_about_two_goes_under_the_one_more_facts_name_and_about_wins_over_mentions() {
    let told = Told::default()
        .entity("검색팀", "organization")
        .entity("누리상사", "organization")
        .fact(
            "검색팀은 누리상사 3층에 있다",
            Some(Area::Work),
            &[("검색팀", Naming::About), ("누리상사", Naming::About)],
        )
        .work("수요일은 재택근무를 한다", "누리상사")
        .fact(
            "검색팀 회의는 월요일에 한다",
            Some(Area::Work),
            &[("누리상사", Naming::Mentions), ("검색팀", Naming::About)],
        );

    let book = Book::of(&told.0);

    let subjects: Vec<Option<&str>> = book
        .recent
        .iter()
        .map(|fact| fact.subject.as_deref())
        .collect();
    assert_eq!(
        subjects,
        [Some("누리상사"), Some("누리상사"), Some("검색팀")]
    );
}

#[test]
fn the_newest_facts_are_read_by_day() {
    let mut told = Told::default();
    for n in 0..RECENT + 5 {
        told = told.fact(&format!("사실 {n}"), None, &[]);
    }
    let book = Book::of(&told.0);
    let today = Timestamp::from_millisecond(100 * DAY)
        .expect("a time")
        .to_zoned_datetime(TimeZone::UTC)
        .date();

    let days = by_day(&book.recent, &TimeZone::UTC, today);

    assert_eq!(book.recent.len(), RECENT);
    assert_eq!(days[0].1.len(), 1);
    assert_eq!(days[1].1.len(), 2);
    assert_eq!(days[0].0, near_day(today, today));
}

#[test]
fn a_fact_put_in_later_goes_to_the_day_it_was_learned() {
    let noted = |id: &str, day: i64| Noted {
        id: id.to_owned(),
        text: id.to_owned(),
        learned_ms: day * DAY,
        subject: None,
    };
    let listed = [noted("a", 100), noted("b", 99), noted("c", 97)];
    let held = [
        noted("d", 101),
        noted("e", 99),
        noted("f", 98),
        noted("g", 1),
    ];
    let mut facts: Vec<&Noted> = listed.iter().collect();
    for fact in &held {
        put_in(&mut facts, fact);
    }
    let today = Timestamp::from_millisecond(100 * DAY)
        .expect("a time")
        .to_zoned_datetime(TimeZone::UTC)
        .date();

    let days: Vec<Vec<&str>> = by_day(facts, &TimeZone::UTC, today)
        .into_iter()
        .map(|(_, facts)| facts.into_iter().map(|fact| fact.id.as_str()).collect())
        .collect();

    assert_eq!(
        days,
        [
            vec!["d"],
            vec!["a"],
            vec!["e", "b"],
            vec!["f"],
            vec!["c"],
            vec!["g"]
        ]
    );
}
