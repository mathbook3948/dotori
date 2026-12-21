use std::collections::BTreeMap;

use super::super::front;
use super::*;

type Read = (
    String,
    String,
    Option<String>,
    Option<String>,
    BTreeMap<String, String>,
    Option<String>,
);

fn read(yaml: &str) -> Result<Read, String> {
    front(&format!("---\n{yaml}---\n")).map(|(front, _)| {
        (
            front.name,
            front.description,
            front.license,
            front.compatibility,
            front.metadata,
            front.allowed_tools,
        )
    })
}

fn description(yaml: &str) -> String {
    read(&format!("name: a\ndescription: {yaml}"))
        .expect("read")
        .1
}

fn metadata(yaml: &str) -> BTreeMap<String, String> {
    read(&format!("name: a\ndescription: d\nmetadata:\n{yaml}"))
        .expect("read")
        .4
}

fn refused(yaml: &str) -> String {
    read(yaml).expect_err("refused")
}

#[test]
fn scalars_read_as_the_yaml_parser_dotori_used_before_read_them() {
    for (yaml, text) in [
        ("123\n", "123"),
        ("true\n", "true"),
        ("null\n", "null"),
        ("~\n", "~"),
        ("1.50\n", "1.50"),
        ("0x1F\n", "0x1F"),
        ("-x\n", "-x"),
        (":x\n", ":x"),
        ("d#x\n", "d#x"),
        ("d #\n", "d"),
        ("d # a comment\n", "d"),
        ("\"\"\n", ""),
        ("\n  some text\n  more here\n", "some text more here"),
        ("first\n  second\n\n  third\n", "first second\nthird"),
        ("'it''s\n  folded'\n", "it's folded"),
        ("'- x'\n", "- x"),
        ("\"tab\\there\\n \\u00e9 \\x41\"\n", "tab\there\n é A"),
        ("\"multi\n  line\n\n  x\"\n", "multi line\nx"),
        ("\"glued \\\n  on\"\n", "glued on"),
        ("|\n  line1\n  line2\n", "line1\nline2\n"),
        ("|-\n  line1\n  line2\n", "line1\nline2"),
        (">-\n  a\n  b\n\n  c\n", "a b\nc"),
        (">\n  Order food\n  on A.\n", "Order food on A.\n"),
        ("|+\n  a\n\n", "a\n\n"),
        ("|2\n   indented\n", " indented\n"),
    ] {
        assert_eq!(description(yaml), text, "{yaml:?}");
    }
}

#[test]
fn fields_read_as_the_yaml_parser_dotori_used_before_read_them() {
    assert_eq!(
        read(
            "# top\nname: a  # comment\n\ndescription: d\nlicense: Complete terms in LICENSE.txt\nallowed-tools: Bash(git:*) Read\ncompatibility: 2\n"
        ),
        Ok((
            String::from("a"),
            String::from("d"),
            Some(String::from("Complete terms in LICENSE.txt")),
            Some(String::from("2")),
            BTreeMap::new(),
            Some(String::from("Bash(git:*) Read")),
        ))
    );
    let empty = read(
        "name: a\ndescription: d\nlicense:\ncompatibility: null\nallowed-tools: ''\nmetadata:\n",
    )
    .expect("read");
    assert_eq!(
        (empty.2, empty.3, empty.4, empty.5),
        (None, None, BTreeMap::new(), Some(String::new()))
    );
    assert_eq!(
        metadata("  k: 1\n  b: yes\n  n: null\n  e:\n  q: 'true'\n"),
        BTreeMap::from([
            (String::from("b"), String::from("yes")),
            (String::from("e"), String::new()),
            (String::from("k"), String::from("1")),
            (String::from("n"), String::from("null")),
            (String::from("q"), String::from("true")),
        ])
    );
    assert_eq!(
        metadata("    deep: x\n    block: |\n      v1\n      v2\n"),
        BTreeMap::from([
            (String::from("block"), String::from("v1\nv2\n")),
            (String::from("deep"), String::from("x")),
        ])
    );
}

#[test]
fn what_the_old_parser_refused_stays_refused() {
    for yaml in [
        "name: a\ndescription: d\nname: b\n",
        "name: a\ndescription: a: b\n",
        "name: a\ndescription: [1,2]\n",
        "name: a\ndescription: d\nmetadata:\n  k:\n    nested: v\n",
        "name: a\n description: d\n",
        "name: a\ndescription: d\nmood: calm\n",
        "name: a\n",
    ] {
        refused(yaml);
    }
}

#[test]
fn written_values_read_back_as_they_were() {
    for text in [
        "plain words",
        "a\nb",
        "  lead",
        "trail ",
        "it's",
        "say \"hi\"",
        "a: b",
        "x #y",
        "- dash",
        "null",
        "~",
        "123",
        "true",
        "tab\there",
        "line\n\nbreak",
        "ends\n",
        "\u{1}ctl\u{7f}",
        "é unicode \u{2028} \u{feff}",
        "",
        "#hash",
        "Steps:\n- one\n- two",
        "back\\slash",
        "---\nname: forged",
        "\nmetadata:\n  dotori-unconfirmed: 'false'",
    ] {
        let yaml = emit(&[
            (String::from("name"), Value::text("a")),
            (String::from("description"), Value::text(text)),
            (
                String::from("metadata"),
                Value::Map(vec![(String::from("k"), Value::text(text))]),
            ),
        ])
        .expect("written");
        let back = read(&yaml).expect("read");
        assert_eq!(back.1, text, "{yaml}");
        assert_eq!(
            back.4,
            BTreeMap::from([(String::from("k"), String::from(text))]),
            "{yaml}"
        );
    }
    assert!(emit(&[(String::from("bad key"), Value::text("x"))]).is_err());
}

#[test]
fn anchors_aliases_and_tags_are_refused_not_expanded() {
    let mut bomb = String::from("a0: &a0 lol\n");
    for n in 1..10 {
        bomb.push_str(&format!("a{n}: &a{n} [*a{m}, *a{m}, *a{m}]\n", m = n - 1));
    }
    bomb.push_str("name: a\ndescription: *a9\n");
    refused(&bomb);
    refused("name: &x a\ndescription: *x\n");
    refused("name: !!str a\ndescription: d\n");
    refused("name: a\ndescription: !<tag:yaml.org,2002:str> d\n");
}

#[test]
fn deep_nesting_a_huge_value_and_repeated_keys_are_refused() {
    let mut deep = String::from("name: a\ndescription: d\nmetadata:\n");
    for depth in 1..200 {
        deep.push_str(&format!("{}k{depth}:\n", "  ".repeat(depth)));
    }
    refused(&deep);
    refused(&format!(
        "name: a\ndescription: {}\n",
        "x".repeat(70 * 1024)
    ));
    refused(&format!(
        "name: a\ndescription: \"{}\n",
        "x\n".repeat(40 * 1024)
    ));
    refused("name: a\ndescription: d\nmetadata:\n  k: x\n  k: y\n");
    refused("name: a\ndescription: d\nmetadata:\n  k: x\nmetadata:\n  k: y\n");
    refused("name: a\ndescription: [[[[[[[[[[[[[[[[[[[[x]]]]]]]]]]]]]]]]]]]]\n");
}

#[test]
fn the_unconfirmed_mark_cannot_be_smuggled_by_odd_quoting() {
    for yaml in [
        "metadata:\n  \"dotori-unconfirmed\": x\n",
        "metadata:\n  'dotori-unconfirmed': x\n",
        "metadata:\n  ? dotori-unconfirmed\n  : x\n",
        "metadata: {dotori-unconfirmed: x}\n",
        "metadata:\n  dotori-unconfirmed: x\n  dotori-unconfirmed: y\n",
        "metadata:\n\tdotori-unconfirmed: x\n",
        "metadata:\n  dotori-unconfirmed : x\n",
        "metadata:\n  dotori\u{2011}unconfirmed: x\n",
        "\"metadata\":\n  dotori-unconfirmed: x\n",
    ] {
        refused(&format!("name: a\ndescription: d\n{yaml}"));
    }
    assert_eq!(
        metadata("  dotori-unconfirmed: 'true'\n").get("dotori-unconfirmed"),
        Some(&String::from("true"))
    );
}
