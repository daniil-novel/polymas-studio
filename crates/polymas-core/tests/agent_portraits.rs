use polymas_core::{
    engine::Engine,
    registry::{BatchRequest, RoleDraft},
    scheduler::TaskInput,
    topology::Target,
    workspace::ConfigCommand,
};
use serde_json::{Value, json};

fn agents(engine: &mut Engine) -> [String; 2] {
    let role = engine
        .configure(
            engine.workspace.config().revision,
            ConfigCommand::CreateRole {
                draft: RoleDraft {
                    name: "QA".into(),
                    instruction: "Проверьте результат".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    let batch = engine
        .configure(
            engine.workspace.config().revision,
            ConfigCommand::CreateAgents {
                key: "qa-batch".into(),
                request: BatchRequest {
                    role_id: role["id"].as_str().unwrap().into(),
                    role_version: 1,
                    count: 2,
                    name_pattern: "QA {n}".into(),
                },
            },
        )
        .unwrap();
    serde_json::from_value(batch["ids"].clone()).unwrap()
}

fn save(engine: &mut Engine, agent: &str, version: u32, fields: Value) -> Value {
    let command = serde_json::from_value(json!({
        "type": "set_agent_portrait",
        "agentId": agent,
        "expectedVersion": version,
        "fields": fields
    }))
    .expect("portrait is a normal workspace configuration command");
    engine
        .configure(engine.workspace.config().revision, command)
        .unwrap()
}

#[test]
fn portraits_are_versioned_per_agent_and_pinned_to_a_saved_run() {
    let root = tempfile::tempdir().unwrap();
    let mut engine = Engine::open(root.path()).unwrap();
    let [first, second] = agents(&mut engine);
    let note = "Сначала уточнить критерий.\nФраза \"Нужен тест\"";
    let saved = save(
        &mut engine,
        &first,
        0,
        json!({"age":"около 30", "notes":note}),
    );
    assert_eq!(saved["version"], 1);
    let run = engine
        .submit(
            "portrait-run",
            TaskInput {
                title: "Контроль".into(),
                prompt: "Проверьте вывод".into(),
                target: Target::Agent { id: first.clone() },
                ..Default::default()
            },
            1,
        )
        .unwrap();
    save(&mut engine, &first, 1, json!({"age":"32"}));
    save(&mut engine, &second, 0, json!({"education":"Математика"}));
    drop(engine);

    let engine = Engine::open(root.path()).unwrap();
    let pinned = serde_json::to_value(engine.run_configuration(&run.id).unwrap()).unwrap();
    assert_eq!(
        pinned["registry"]["portraits"][&first]["fields"]["notes"],
        note
    );
    assert!(pinned["registry"]["portraits"].get(&second).is_none());
    let live = serde_json::to_value(&engine.workspace.config().value.registry).unwrap();
    assert_eq!(live["portraits"][&first]["version"], 2);
    assert_eq!(
        live["portraits"][&second]["fields"]["education"],
        "Математика"
    );
}
