//! The words of a message as JSON blocks, for an app that draws them outside Rust, such as the
//! phone app and the page a browser opens.

use dotori_core::markdown;
use dotori_core::markdown::Align;
use dotori_core::markdown::Block;
use dotori_core::markdown::Cell;
use dotori_core::markdown::Word;
use serde_json::Value;
use serde_json::json;

/// The blocks of a reply as JSON, read by the same rules a chat window on a PC draws it by.
pub fn blocks(text: &str) -> String {
    Value::Array(markdown::blocks(text).iter().map(block).collect()).to_string()
}

/// The lines of a message a person typed as JSON blocks, every mark as typed and only its
/// addresses links, read by the same rules a chat window on a PC draws it by.
pub fn typed(text: &str) -> String {
    let lines = markdown::typed(text);
    Value::Array(
        lines
            .iter()
            .map(|line| json!({ "kind": "line", "words": words(line) }))
            .collect(),
    )
    .to_string()
}

fn block(block: &Block) -> Value {
    match block {
        Block::Gap => json!({ "kind": "gap" }),
        Block::Line(said) => json!({ "kind": "line", "words": words(said) }),
        Block::Heading(said) => json!({ "kind": "heading", "words": words(said) }),
        Block::Item {
            depth,
            mark,
            words: said,
        } => {
            json!({ "kind": "item", "depth": depth, "mark": mark, "words": words(said) })
        }
        Block::Code(lines) => json!({ "kind": "code", "lines": lines }),
        Block::Table {
            columns,
            head,
            rows,
        } => json!({
            "kind": "table",
            "columns": columns.iter().map(|align| match align {
                Align::Start => "start",
                Align::Center => "center",
                Align::End => "end",
            }).collect::<Vec<_>>(),
            "head": cells(head),
            "rows": rows.iter().map(|row| cells(row)).collect::<Vec<_>>(),
        }),
    }
}

fn cells(cells: &[Cell]) -> Value {
    Value::Array(cells.iter().map(|cell| words(cell)).collect())
}

fn words(words: &[Word]) -> Value {
    Value::Array(
        words
            .iter()
            .map(|word| {
                Value::Array(
                    word.iter()
                        .map(|run| {
                            json!({
                                "text": run.text,
                                "bold": run.bold,
                                "italic": run.italic,
                                "strike": run.strike,
                                "code": run.code,
                                "link": run.link,
                            })
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}
