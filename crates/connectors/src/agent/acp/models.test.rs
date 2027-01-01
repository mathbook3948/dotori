use super::*;

fn antigravity() -> Value {
    json!({
        "sessionId": "s1",
        "models": {
            "currentModelId": "gemini-4-neon-high",
            "availableModels": [
                { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" },
                { "modelId": "gemini-4-neon-low", "name": "Gemini 4 Neon (Low)" },
            ],
        },
        "configOptions": [
            {
                "id": "model",
                "category": "model",
                "type": "select",
                "currentValue": "gemini-4-neon",
                "options": [{ "value": "gemini-4-neon", "name": "Gemini 4 Neon" }],
            },
            {
                "id": "thought_level",
                "category": "thought_level",
                "type": "select",
                "currentValue": "high",
                "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }],
            },
        ],
    })
}

fn grouped() -> Value {
    json!({
        "configOptions": [
            { "id": "mode", "category": "mode", "options": [{ "value": "default" }] },
            {
                "id": "llm",
                "category": "model",
                "options": [
                    { "value": "flash", "name": "Flash" },
                    { "value": "flash", "name": "Duplicate" },
                    { "value": "   ", "name": "Blank" },
                    { "value": "pro", "name": "  " },
                    {
                        "name": "Grouped",
                        "options": [{ "value": "sonnet", "name": "Sonnet" }, { "value": "oss" }],
                    },
                ],
            },
        ],
    })
}

fn shown(opened: &Value) -> Vec<(String, String)> {
    offered_models(opened)
        .into_iter()
        .map(|model| (model.id, model.name))
        .collect()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
        .collect()
}

#[test]
fn every_model_the_owner_can_choose_can_be_picked() {
    let only_listed = json!({ "models": { "availableModels": [{ "modelId": "auto" }] } });
    for opened in [antigravity(), grouped(), only_listed] {
        let offered = offered_models(&opened);
        assert!(!offered.is_empty(), "{opened}");
        for model in offered {
            assert!(picking(&opened, "s1", &model.id).is_ok(), "{model:?}");
        }
    }
}

#[test]
fn an_id_goes_back_by_the_request_of_the_list_it_came_from() {
    let opened = antigravity();
    assert_eq!(
        shown(&opened),
        pairs(&[
            ("gemini-4-neon-high", "Gemini 4 Neon (High)"),
            ("gemini-4-neon-low", "Gemini 4 Neon (Low)"),
        ])
    );
    assert_eq!(
        picking(&opened, "s1", "gemini-4-neon-high"),
        Ok((
            "session/set_model",
            json!({ "sessionId": "s1", "modelId": "gemini-4-neon-high" })
        ))
    );
    assert_eq!(
        picking(&opened, "s1", "gemini-4-neon"),
        Ok((
            "session/set_config_option",
            json!({ "sessionId": "s1", "configId": "model", "value": "gemini-4-neon" })
        ))
    );
    assert_eq!(picking(&opened, "s1", "gemini-3"), Err(Unpicked::Missing));
}

#[test]
fn a_model_option_is_read_with_its_groups() {
    assert_eq!(
        shown(&grouped()),
        pairs(&[
            ("flash", "Flash"),
            ("pro", "pro"),
            ("sonnet", "Sonnet"),
            ("oss", "oss"),
        ])
    );
    let (_, asked) = picking(&grouped(), "s1", "oss").expect("offered");
    assert_eq!(asked["configId"], "llm");
}

#[test]
fn an_agent_that_offers_no_model_lets_none_be_picked() {
    for opened in [
        json!({}),
        json!({ "configOptions": [{ "id": "mode", "category": "mode", "options": [] }] }),
    ] {
        assert!(offered_models(&opened).is_empty());
        assert_eq!(picking(&opened, "s1", "any"), Err(Unpicked::Fixed));
    }
}
