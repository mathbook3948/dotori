use serde_json::json;

use super::*;
use crate::routines::Meta;
use crate::routines::Run;

fn routine(meta: serde_json::Value, checks: bool) -> Routine {
    Routine {
        stem: String::from("가격"),
        meta: Meta::parse(&meta).expect("meta"),
        checks,
        run: Run::default(),
    }
}

#[test]
fn the_model_reads_the_routine_as_material() {
    let routine = routine(
        json!({
            "name": "가격 <알림>",
            "schedule": { "every_minutes": 5 },
            "task": "가격이 내려가면 알려줘",
            "deliver_to": "telegram",
        }),
        true,
    );

    let input = input(&routine);

    assert!(input.contains("<name>가격 &lt;알림&gt;</name>"), "{input}");
    assert!(input.contains("<task>가격이 내려가면 알려줘</task>"));
    assert!(input.contains("<also_sent_to>telegram</also_sent_to>"));
    assert!(input.contains("<check>"));
    assert!(instructions(Language::Korean).contains("Write in Korean"));
    assert!(instructions(Language::English).contains("Write in English"));
}

#[test]
fn the_answer_gives_the_description() {
    assert_eq!(
        read(&json!({ "description": "가격이 내려가면 알려 줘요" }).to_string()),
        Ok(String::from("가격이 내려가면 알려 줘요"))
    );
    assert!(read("{}").is_err());
}
