use super::*;

#[test]
fn the_page_is_found_where_each_package_puts_it() {
    let root = dotori_testing::folder("page-beside");
    let carried = |at: &str| {
        let folder = root.join(at);
        std::fs::create_dir_all(&folder).expect("made");
        std::fs::write(folder.join("index.html"), "page").expect("written");
        folder
    };
    for (program, page) in [
        ("windows/dotori.exe", "windows/web"),
        (
            "Dotori.app/Contents/MacOS/dotori",
            "Dotori.app/Contents/Resources/web",
        ),
        ("usr/bin/dotori", "usr/share/dotori/web"),
    ] {
        assert_eq!(beside(&root.join(program)), None);
        let page = carried(page);
        assert_eq!(beside(&root.join(program)), Some(page));
    }
}

fn finished(maker: &Maker) {
    while maker
        .making
        .as_ref()
        .is_some_and(|making| !making.is_finished())
    {
        std::thread::yield_now();
    }
}

#[test]
fn the_page_is_made_each_time_browsers_are_let_in_and_a_failure_is_told_once() {
    let mut maker = Maker::default();
    let mut started = 0;
    let mut look = |maker: &mut Maker, let_in: bool| {
        maker.look_with(let_in, || {
            started += 1;
            Some(std::thread::spawn(|| Err(String::from("no bun"))))
        })
    };

    assert_eq!(look(&mut maker, false), None);
    assert!(maker.making.is_none());

    assert_eq!(look(&mut maker, true), None);
    finished(&maker);
    assert_eq!(look(&mut maker, true), Some(String::from("no bun")));
    assert_eq!(look(&mut maker, true), None);
    assert!(maker.making.is_none(), "it is not made again by itself");

    assert_eq!(look(&mut maker, false), None);
    assert_eq!(look(&mut maker, true), None);
    finished(&maker);
    assert_eq!(started, 2);
}
