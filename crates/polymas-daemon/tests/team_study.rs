use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use polymas_core::{
    codex::{CodexRequest, CodexResult, build_arguments},
    engine::Engine,
    process::ProcessEvent,
};
use polymas_daemon::{
    AppState, router,
    runtime::{Execution, Executor, RuntimeOptions},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, watch};
use tower::ServiceExt;

const OWNER: &str = "team-study-integration-owner-test-key";

#[derive(Default)]
struct StudyExecutor(Mutex<Vec<CodexRequest>>);

impl Executor for StudyExecutor {
    fn execute(
        &self,
        request: CodexRequest,
        _sender: mpsc::Sender<ProcessEvent>,
        _cancel: watch::Receiver<bool>,
    ) -> Execution {
        let prompt = &request.prompt;
        let message = if prompt.contains("Составьте итоговый отчёт") {
            "Проверьте критерии пилота. Ответственный — QA. Сверьте E4 и E5."
        } else {
            "Контрольная реплика по учебному пилоту"
        };
        let confirmed = prompt.contains("Роль: QA Auto 1");
        self.0.lock().unwrap().push(request);
        Box::pin(async move {
            Ok(CodexResult {
                session_id: uuid::Uuid::new_v4().to_string(),
                pid: 123,
                output: json!({"message":message,"confirmed":confirmed,"criterion":""}).to_string(),
                usage: None,
            })
        })
    }
}

async fn call(app: &Router, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(if body.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header("authorization", format!("Bearer {OWNER}"))
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let result = app.clone().oneshot(request).await.unwrap();
    let status = result.status();
    let bytes = result.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn ok(app: &Router, path: &str, body: Option<Value>) -> Value {
    let (status, data) = call(app, path, body).await;
    assert!(status.is_success(), "{path}: {status} {data}");
    data
}

#[tokio::test]
async fn scenario_replay_preserves_warning_evidence_chat_authors_and_report() {
    let temp = tempfile::tempdir().unwrap();
    let state = AppState::new(Engine::open(temp.path()).unwrap(), OWNER.into(), vec![]).unwrap();
    let capture = Arc::new(StudyExecutor::default());
    *state.runtime_options.write().await = Some(RuntimeOptions::new(capture.clone(), 1).unwrap());
    let app = router(state);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/team-studies")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let template = ok(&app, "/api/team-studies", None).await;
    let mut study = ok(
        &app,
        "/api/team-studies",
        Some(json!({"case":template["case"],"mode":"intervention"})),
    )
    .await;
    assert_eq!(study["value"]["members"].as_array().unwrap().len(), 19);
    let path = format!(
        "/api/team-studies/{}",
        study["value"]["id"].as_str().unwrap()
    );
    let next = format!("{path}/next");
    let decision = format!("{path}/decision");
    assert!(
        !call(
            &app,
            &decision,
            Some(json!({"revision":study["revision"],"apply":true,"reason":""})),
        )
        .await
        .0
        .is_success()
    );
    for _ in 0..9 {
        study = ok(&app, &next, Some(json!({"revision":study["revision"]}))).await;
    }
    assert_eq!(study["value"]["paused"], true);
    assert_eq!(study["value"]["completed"], false);
    let warning = &study["value"]["warnings"][0];
    assert_eq!(warning["code"], "PSY-LEAD-01");
    assert_eq!(warning["evidence"], json!([4, 5, 6, 7, 8, 9]));

    study = ok(
        &app,
        &decision,
        Some(json!({"revision":study["revision"],"apply":true,"reason":""})),
    )
    .await;
    assert_eq!(study["value"]["transferred"], true);
    for _ in 0..25 {
        if study["value"]["completed"] == true {
            break;
        }
        study = ok(&app, &next, Some(json!({"revision":study["revision"]}))).await;
    }
    assert_eq!(study["value"]["completed"], true);
    assert_eq!(study["value"]["channels"]["pilot"], "Пилот");
    let rows = study["value"]["records"].as_array().unwrap();
    let active_agents: std::collections::BTreeSet<_> = rows
        .iter()
        .filter(|row| row["source"] == "agent")
        .map(|row| row["actor"].as_str().unwrap())
        .collect();
    assert_eq!(active_agents.len(), 19);
    assert_eq!(study["value"]["contextVersion"], 2);
    assert_eq!(study["value"]["phase"], "adjourning");

    {
        let requests = capture.0.lock().unwrap();
        let observer: Vec<_> = requests
            .iter()
            .filter(|request| request.model.is_some())
            .collect();
        assert!(observer.len() >= 2);
        let args = build_arguments(observer[0]).unwrap().join(" ");
        for setting in ["gpt-6.2-sol", "model_reasoning_effort=", "service_tier="] {
            assert!(args.contains(setting), "{args}");
        }
        assert!(
            requests[9]
                .prompt
                .contains("Руководитель пилота: Developer 6")
        );
    }

    drop(app);
    let reopened =
        router(AppState::new(Engine::open(temp.path()).unwrap(), OWNER.into(), vec![]).unwrap());
    let replay = ok(&reopened, &path, None).await;
    assert_eq!(replay, study);
    let log = ok(&reopened, &format!("{path}/export/log"), None).await;
    let rows: Vec<Value> = log["text"]
        .as_str()
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows[4]["source"], "agent");
    assert_eq!(rows[4]["kind"], "qa_confirmed");
    assert!(rows.iter().any(|row| row["criterion"] == "PSY-LEAD-01"));
    let plain = ok(&reopened, &format!("{path}/export/txt"), None).await;
    assert!(plain["text"].as_str().unwrap().contains("E5 "));
    assert_eq!(rows[4]["studyId"], study["value"]["id"]);
    if std::env::var_os("POLYMAS_TEST_PDF").is_some() {
        let pdf = ok(&reopened, &format!("{path}/export/pdf"), None).await;
        let bytes: Vec<u8> = serde_json::from_value(pdf["bytes"].clone()).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
    }
}

const RELAY: &str = "participantIntegrationTestRelayKeyAllowingOnlyVerifiedRequests000";
const ORIGIN: &str = "https://study.invalid";

async fn participant(
    app: &Router,
    path: &str,
    credential: &str,
    subject: &str,
    origin: &str,
    input: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(if input.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header("x-polymas-relay", credential)
        .header("x-polymas-subject", subject)
        .header("origin", origin)
        .header("content-type", "application/json")
        .body(input.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let result = app.clone().oneshot(request).await.unwrap();
    let status = result.status();
    let bytes = result.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn hybrid_waits_for_the_scoped_author_and_persists_the_response() {
    let root = tempfile::tempdir().unwrap();
    let app = router(
        AppState::new(Engine::open(root.path()).unwrap(), OWNER.into(), vec![])
            .unwrap()
            .with_participant_relay(
                polymas_daemon::study_participants::Relay::new(ORIGIN.into(), RELAY.into())
                    .unwrap(),
            ),
    );
    let collection = "/api/team-studies";
    let template = ok(&app, collection, None).await;
    let study = ok(
        &app,
        collection,
        Some(json!({"case":template["case"],"mode":"hybrid"})),
    )
    .await;
    let id = study["value"]["id"].as_str().unwrap();
    let owner = format!("{collection}/{id}");
    let guest = format!("/api/study-participant/{id}");
    let bound = ok(
        &app,
        &format!("{owner}/participants"),
        Some(json!({"revision":study["revision"],"memberId":"po","subject":"fixture-sub","grade":"Lead"})),
    )
    .await;
    let pending = ok(
        &app,
        &format!("{owner}/next"),
        Some(json!({"revision":bound["revision"]})),
    )
    .await;
    assert_eq!(pending["value"]["waitingFor"], "po");
    assert_eq!(pending["value"]["step"], 0);
    for (key, subject) in [("", "fixture-sub"), (RELAY, "other-account")] {
        assert_eq!(
            participant(&app, &guest, key, subject, ORIGIN, None)
                .await
                .0,
            StatusCode::FORBIDDEN,
        );
    }
    let (status, own) = participant(&app, &guest, RELAY, "fixture-sub", ORIGIN, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own["member"]["role"], "PO");
    assert!(
        own["records"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["channel"] == "product")
    );
    let reply =
        json!({"revision":own["revision"],"text":"Цель и критерии согласованы","respond":true});
    for origin in ["", "https://unrelated.invalid"] {
        assert_eq!(
            participant(
                &app,
                &guest,
                RELAY,
                "fixture-sub",
                origin,
                Some(reply.clone())
            )
            .await
            .0,
            StatusCode::FORBIDDEN,
        );
    }
    let (status, _) = participant(&app, &guest, RELAY, "fixture-sub", ORIGIN, Some(reply)).await;
    assert_eq!(status, StatusCode::OK);
    let next = ok(&app, &owner, None).await;
    assert_eq!(next["value"]["step"], 1);
    assert_eq!(next["value"]["records"][2]["source"], "human");
    assert_eq!(next["value"]["waitingFor"], Value::Null);
}

#[tokio::test]
async fn independent_drafts_are_hidden_until_the_shared_review() {
    let root = tempfile::tempdir().unwrap();
    let state = AppState::new(Engine::open(root.path()).unwrap(), OWNER.into(), vec![]).unwrap();
    let capture = Arc::new(StudyExecutor::default());
    *state.runtime_options.write().await = Some(RuntimeOptions::new(capture.clone(), 1).unwrap());
    let app = router(state);
    let path = "/api/team-studies";
    let template = ok(&app, path, None).await;
    let mut study = ok(
        &app,
        path,
        Some(json!({"case":template["case"],"mode":"baseline","settings":{"collaboration":"independent"}})),
    )
    .await;
    let next = format!("{path}/{}/next", study["value"]["id"].as_str().unwrap());
    for _ in 0..5 {
        study = ok(&app, &next, Some(json!({"revision":study["revision"]}))).await;
    }
    let requests = capture.0.lock().unwrap();
    assert!(
        !requests[3]
            .prompt
            .contains("\"kind\":\"independent_draft\"")
    );
    assert_eq!(
        requests[4]
            .prompt
            .matches("\"kind\":\"independent_draft\"")
            .count(),
        2
    );
}

#[tokio::test]
async fn scenario_member_keeps_its_own_portrait_roles_and_skills_across_a_pair() {
    let root = tempfile::tempdir().unwrap();
    let state = AppState::new(Engine::open(root.path()).unwrap(), OWNER.into(), vec![]).unwrap();
    let capture = Arc::new(StudyExecutor::default());
    *state.runtime_options.write().await = Some(RuntimeOptions::new(capture.clone(), 1).unwrap());
    let app = router(state);
    let path = "/api/team-studies";
    let template = ok(&app, path, None).await;
    let study = ok(
        &app,
        path,
        Some(json!({"case":template["case"],"mode":"intervention"})),
    )
    .await;
    let id = study["value"]["id"].as_str().unwrap();
    let edited = ok(
        &app,
        &format!("{path}/{id}/members"),
        Some(json!({
            "revision": study["revision"],
            "memberId":"po",
            "portraitVersion":1,
            "fields":{"notes":"Выбирает подтверждённый пример.\nСверяет \"скрытые\" сигналы."},
            "teamRoles":["Координатор","Оценщик"],
            "skills":["Приоритизация","Критерии выпуска"]
        })),
    )
    .await;
    let paired = ok(
        &app,
        path,
        Some(json!({"case":template["case"],"mode":"baseline","copyFrom":id})),
    )
    .await;
    assert_eq!(
        edited["value"]["members"][0]["portrait"],
        paired["value"]["members"][0]["portrait"]
    );
    assert_eq!(
        paired["value"]["members"][0]["skills"][1],
        "Критерии выпуска"
    );
    let resolved = ok(
        &app,
        &format!("{path}/{id}/next"),
        Some(json!({"revision":edited["revision"]})),
    )
    .await;
    assert_eq!(resolved["value"]["step"], 1);
    let requests = capture.0.lock().unwrap();
    assert!(
        requests[0]
            .developer_instructions
            .as_ref()
            .unwrap()
            .contains("подтверждённый пример")
    );
}

#[tokio::test]
async fn case_catalogue_offers_a_csv_exercise_with_its_own_constraints() {
    let root = tempfile::tempdir().unwrap();
    let state = AppState::new(Engine::open(root.path()).unwrap(), OWNER.into(), vec![]).unwrap();
    let app = router(state);
    let response = ok(&app, "/api/team-studies", None).await;
    let preset = &response["presets"]["csv"];
    assert_eq!(preset["case"]["kind"], "csv");
    assert!(
        preset["settings"]["facts"]
            .as_str()
            .unwrap()
            .contains("10 000")
    );
}


#[test]
fn mock_login_must_be_local_and_explicit() {
    use polymas_daemon::study_participants::Relay;

    let loopback = "http://127.0.0.1:1431";
    assert!(Relay::new(loopback.into(), RELAY.into()).is_err());
    assert!(Relay::loopback_demo(loopback.into(), RELAY.into()).is_ok());
    assert!(Relay::loopback_demo("http://0.0.0.0:1431".into(), RELAY.into()).is_err());
    assert!(Relay::loopback_demo("https://work.invalid".into(), RELAY.into()).is_err());
}
