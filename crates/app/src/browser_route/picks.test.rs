use serde_json::json;

use super::*;

#[test]
fn a_call_wishes_for_the_site_it_opens_first_and_the_pc_it_names() {
    let wish = |input: Value| Wish::of(&input.to_string());
    let place = |name: &str, host: &str| {
        Some(Site {
            name: name.to_owned(),
            host: host.to_owned(),
        })
    };
    let site = |site: &str| Wish {
        pc: None,
        site: place(site, site),
        on_a_pc: false,
    };

    assert_eq!(wish(json!({})), Wish::default());
    assert_eq!(
        wish(json!({ "url": "https://mail.example.com/in", "pc": " Laptop " })),
        Wish {
            pc: Some(String::from("Laptop")),
            site: place("example.com", "mail.example.com"),
            on_a_pc: false,
        }
    );
    for on_a_pc in [
        "http://localhost:3000/a",
        "http://127.0.0.1:3000/",
        "http://[::1]/",
    ] {
        assert_eq!(
            wish(json!({ "url": on_a_pc })),
            Wish {
                on_a_pc: true,
                ..site(ON_A_PC)
            },
            "{on_a_pc}"
        );
    }
    for (code, first) in [
        ("await page.goto('https://a.example/')", "a.example"),
        ("await page.goto(\n  \"http://wiki/x\", {})", "wiki"),
        (
            "await page.goto(`https://a.example/${id}`); await page.goto('https://b.example')",
            "b.example",
        ),
        (
            "await page.goto(address); await page.goto(`https://c.example`)",
            "c.example",
        ),
    ] {
        assert_eq!(wish(json!({ "code": code })), site(first), "{code}");
    }
    for code in [
        "await page.goto(address)",
        "return 1",
        "await page.goto(",
        "await page.goto('about:blank')",
    ] {
        assert_eq!(wish(json!({ "code": code })), Wish::default(), "{code}");
    }
}
