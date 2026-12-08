use polymas_core::{
    codex::{CodexRequest, CodexResult, build_arguments},
    engine::Engine,
    process::ProcessEvent,
    registry::{BatchRequest, RoleDraft},
    scheduler::TaskInput,
    topology::Target,
    workspace::ConfigCommand,
};
use polymas_daemon::{
    AppState,
    runtime::{Execution, Executor, RuntimeOptions, drive_once},
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, watch};

#[derive(Default)]
struct Capture(Mutex<Vec<CodexRequest>>);

impl Executor for Capture {
    fn execute(
        &self,
        request: CodexRequest,
        _sender: mpsc::Sender<ProcessEvent>,
        _cancel: watch::Receiver<bool>,
    ) -> Execution {
        let session_id = request
            .session_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        self.0.lock().unwrap().push(request);
        Box::pin(async move {
            Ok(CodexResult {
                session_id,
                pid: 1234,
                output: "Контрольный результат".into(),
                usage: None,
            })
        })
    }
}

fn save(engine: &mut Engine, agent: &str, version: u32, note: &str) {
    engine
        .configure(
            engine.workspace.config().revision,
            serde_json::from_value(json!({
                "type":"set_agent_portrait","agentId":agent,
                "expectedVersion":version,"fields":{"notes":note}
            }))
            .unwrap(),
        )
        .unwrap();
}

fn task(agent: &str) -> TaskInput {
    TaskInput {
        title: "Тест".into(),
        prompt: "Оцените результат".into(),
        target: Target::Agent { id: agent.into() },
        ..Default::default()
    }
}

#[tokio::test]
async fn adapter_receives_only_the_pinned_agent_portrait_and_starts_a_new_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = Engine::open(dir.path()).unwrap();
    let role = engine
        .configure(
            engine.workspace.config().revision,
            ConfigCommand::CreateRole {
                draft: RoleDraft {
                    name: "QA".into(),
                    instruction: "Найдите пробелы".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    let batch = engine
        .configure(
            engine.workspace.config().revision,
            ConfigCommand::CreateAgents {
                key: "qa".into(),
                request: BatchRequest {
                    role_id: role["id"].as_str().unwrap().into(),
                    role_version: 1,
                    count: 2,
                    name_pattern: "QA {n}".into(),
                },
            },
        )
        .unwrap();
    let [a, b]: [String; 2] = serde_json::from_value(batch["ids"].clone()).unwrap();
    save(&mut engine, &a, 0, "Портрет-первый\n\"Доказательство\"");
    save(&mut engine, &b, 0, "Портрет-другой");
    let run = engine.submit("first", task(&a), 1).unwrap();
    save(&mut engine, &a, 1, "Портрет-новый");
    let state = AppState::new(engine, "portrait-runtime-test-control-key".into(), vec![]).unwrap();
    let capture = Arc::new(Capture::default());
    let runtime = RuntimeOptions::new(capture.clone(), 1).unwrap();
    for handle in drive_once(&state, &runtime).await.unwrap() {
        handle.await.unwrap().unwrap();
    }
    {
        let mut engine = state.engine.lock().await;
        engine.accept(&run.task_ids[0]).unwrap();
        engine.submit("next", task(&a), 1).unwrap();
        engine.submit("peer", task(&b), 1).unwrap();
    }
    for _ in 0..2 {
        for handle in drive_once(&state, &runtime).await.unwrap() {
            handle.await.unwrap().unwrap();
        }
    }

    let requests = capture.0.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let mut applied = Vec::new();
    for request in &*requests {
        let args = build_arguments(request).unwrap();
        let initial = args
            .iter()
            .find(|arg| arg.starts_with("developer_instructions="))
            .unwrap()
            .strip_prefix("developer_instructions=")
            .unwrap();
        assert!(!request.prompt.contains("Портрет-"));
        assert!(request.session_id.is_none());
        applied.push(initial.to_owned());
    }
    assert!(applied[0].contains("Портрет-первый"));
    assert!(applied[1].contains("Портрет-новый"));
    assert!(applied[2].contains("Портрет-другой"));
}
