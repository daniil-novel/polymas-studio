use crate::{ApiError, AppState, team_study};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, Method, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use polymas_core::{
    error::{Error, Result, require},
    secrets::Secret,
    team_study::{Mode, Record, RecordKind, Source},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use subtle::ConstantTimeEq;

const BINDINGS: &str = "team_study_participants";
type Bindings = BTreeMap<String, String>;

pub struct Relay {
    origin: String,
    credential: Secret,
}

impl Relay {
    pub fn new(origin: String, credential: String) -> Result<Self> {
        Self::configure(origin, credential, false)
    }

    pub fn loopback_demo(origin: String, credential: String) -> Result<Self> {
        Self::configure(origin, credential, true)
    }

    fn configure(origin: String, credential: String, demo: bool) -> Result<Self> {
        let url = reqwest::Url::parse(&origin)
            .map_err(|_| Error::Validation("Неверный HTTPS-адрес участников".into()))?;
        require(
            ((url.scheme() == "https" && !demo)
                || (demo && url.scheme() == "http" && url.host_str() == Some("127.0.0.1")))
                && url.origin().ascii_serialization() == origin
                && url.host_str().is_some()
                && credential.len() >= 48
                && credential.bytes().all(|byte| byte.is_ascii_alphanumeric()),
            "Проверьте origin участников и случайный ключ реле длиной от 48 символов",
        )?;
        Ok(Self {
            origin,
            credential: Secret::new(credential)?,
        })
    }

    fn authenticate(&self, headers: &HeaderMap, mutation: bool) -> Result<String> {
        let key = headers
            .get("x-polymas-relay")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        let same_origin = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|origin| origin == self.origin);
        if !bool::from(key.as_bytes().ct_eq(self.credential.expose().as_bytes()))
            || (mutation && !same_origin)
        {
            return Err(Error::Denied(
                "Требуется защищённый корпоративный вход".into(),
            ));
        }
        let subject = headers
            .get("x-polymas-subject")
            .and_then(|value| value.to_str().ok())
            .filter(|value| valid_subject(value))
            .ok_or_else(|| Error::Denied("Не получен идентификатор участника".into()))?;
        Ok(subject_key(subject))
    }
}

fn valid_subject(subject: &str) -> bool {
    !subject.is_empty()
        && subject.len() <= 255
        && subject.bytes().all(|byte| byte.is_ascii_graphic())
}

fn subject_key(subject: &str) -> String {
    format!("{:x}", Sha256::digest(subject.as_bytes()))
}

pub fn owner_routes() -> Router<AppState> {
    Router::new().route("/api/team-studies/{id}/participants", post(bind))
}

pub fn participant_routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/participate/{id}", get(page))
        .route("/participate.js", get(script))
        .route("/api/study-participant/{id}", get(view).post(message))
        .route("/api/study-participant/{id}/export", get(export))
        .layer(DefaultBodyLimit::max(32 * 1024))
        .route_layer(middleware::from_fn_with_state(state, authorize))
}

async fn authorize(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> std::result::Result<Response, ApiError> {
    let relay = state
        .participant_relay
        .as_ref()
        .ok_or_else(|| Error::NotFound("Подключение сотрудников не настроено".into()))?;
    let subject = relay.authenticate(request.headers(), request.method() == Method::POST)?;
    request.extensions_mut().insert(Participant(subject));
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        "content-security-policy",
        header::HeaderValue::from_static(
            "default-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; style-src 'unsafe-inline'",
        ),
    );
    response.headers_mut().insert(
        "x-content-type-options",
        header::HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

#[derive(Clone)]
struct Participant(String);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Binding {
    revision: i64,
    member_id: String,
    subject: Option<String>,
    grade: String,
    display_name: Option<String>,
}

async fn bind(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<Binding>,
) -> std::result::Result<Json<Value>, ApiError> {
    let relay = state.participant_relay.as_ref().ok_or_else(|| {
        Error::Conflict("Настройте HTTPS origin и корпоративный OIDC-шлюз".into())
    })?;
    let mut saved = team_study::read(&state, &id).await?;
    require(
        saved.value.mode == Mode::Hybrid
            && !saved.value.completed
            && saved.revision == input.revision,
        "Связать участника можно с актуальным гибридным прогоном",
    )?;
    let mut engine = state.engine.lock().await;
    let revision = engine.workspace.db.transaction(|tx| {
        let existing = tx.get::<Bindings>(BINDINGS, &id)?;
        let (version, mut bindings) = existing.map_or_else(
            || (0, Bindings::new()),
            |record| (record.revision, record.value),
        );
        let member = saved
            .value
            .members
            .iter_mut()
            .find(|member| member.id == input.member_id)
            .ok_or_else(|| Error::NotFound("Место в команде не найдено".into()))?;
        if let Some(subject) = &input.subject {
            require(
                valid_subject(subject),
                "Введите точный идентификатор sub из корпоративного OIDC",
            )?;
            require(
                !input.grade.trim().is_empty() && input.grade.len() <= 80,
                "Укажите грейд",
            )?;
            let key = subject_key(subject);
            require(
                bindings.get(&key).is_none_or(|seat| seat == &member.id),
                "Этот аккаунт уже занимает другое место в прогоне",
            )?;
            bindings.retain(|_, seat| seat != &member.id);
            bindings.insert(key, member.id.clone());
            if let Some(name) = &input.display_name {
                require(
                    !name.trim().is_empty()
                        && name.chars().count() <= 120
                        && !name.chars().any(char::is_control),
                    "Введите отображаемое имя до 120 символов",
                )?;
            }
            member.source = Source::Human;
            member.grade = input.grade;
            member.participant_name = input.display_name;
        } else {
            bindings.retain(|_, seat| seat != &member.id);
            member.source = Source::Agent;
            member.participant_name = None;
            if saved.value.waiting_for.as_deref() == Some(member.id.as_str()) {
                saved.value.waiting_for = None;
            }
        }
        tx.put(BINDINGS, &id, version, &bindings)?;
        tx.put(team_study::RUNS, &id, saved.revision, &saved.value)
    })?;
    Ok(Json(json!({
        "revision":revision,
        "value":saved.value,
        "url":format!("{}/participate/{}", relay.origin, id)
    })))
}

async fn page() -> Html<&'static str> {
    Html(include_str!("../assets/study-participant.html"))
}

async fn script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../assets/study-participant.js"),
    )
}

async fn membership(
    state: &AppState,
    id: &str,
    subject: &Participant,
) -> Result<(
    i64,
    String,
    polymas_core::storage::Stored<polymas_core::team_study::Study>,
)> {
    let engine = state.engine.lock().await;
    let saved = engine
        .workspace
        .db
        .get::<Bindings>(BINDINGS, id)?
        .ok_or_else(|| Error::Denied("Место для аккаунта не назначено".into()))?;
    let member = saved
        .value
        .get(&subject.0)
        .ok_or_else(|| Error::Denied("Место для аккаунта не назначено".into()))?;
    let mut study = engine
        .workspace
        .db
        .get::<polymas_core::team_study::Study>(team_study::RUNS, id)?
        .ok_or_else(|| Error::NotFound("Прогон не найден".into()))?;
    study.value.restore_assignment_defaults();
    Ok((saved.revision, member.clone(), study))
}

async fn view(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::Extension(subject): axum::Extension<Participant>,
) -> std::result::Result<Json<Value>, ApiError> {
    let (_, member_id, saved) = membership(&state, &id, &subject).await?;
    let member = saved.value.member(&member_id)?;
    let records: Vec<_> = saved
        .value
        .records
        .iter()
        .filter(|record| record.channel == member.channel)
        .collect();
    let turn = team_study::turn_for(&saved.value, &member_id);
    Ok(Json(json!({
        "revision":saved.revision,
        "case":saved.value.case,
        "member":{"name":member.participant_name.as_ref().unwrap_or(&member.name),"seat":member.name,
            "role":member.role,"grade":member.grade,
            "team":saved.value.channels.get(&member.channel)},
        "records":records,
        "waiting":turn.map(|turn| json!({"topic":turn.topic,"mode":turn.kind,
            "csvDecision":saved.value.case.kind.is_csv() && turn.kind == RecordKind::Approved})),
        "completed":saved.value.completed,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Message {
    revision: i64,
    text: String,
    respond: bool,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    criterion: String,
    #[serde(default)]
    requirements: Vec<String>,
}

async fn message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::Extension(subject): axum::Extension<Participant>,
    Json(input): Json<Message>,
) -> std::result::Result<Json<Value>, ApiError> {
    let (binding_version, member_id, mut saved) = membership(&state, &id, &subject).await?;
    require(
        !saved.value.completed && saved.revision == input.revision,
        "Обновите чат перед отправкой",
    )?;
    team_study::validate_message(&input.text, &input.criterion)?;
    let member = saved.value.member(&member_id)?.clone();
    let mut reply = team_study::Reply {
        message: input.text,
        confirmed: input.confirmed,
        criterion: input.criterion,
        requirements: input.requirements,
        context_version: None,
    };
    let (kind, related) = if input.respond {
        let turn = team_study::turn_for(&saved.value, &member_id)
            .ok_or_else(|| Error::Conflict("Для вашей роли нет ожидающего задания".into()))?;
        saved.value.waiting_for = None;
        saved.value.step += 1;
        team_study::assess_reply(&mut saved.value, turn, &mut reply)
    } else {
        (RecordKind::Message, None)
    };
    let event_id = saved.value.append(Record {
        id: 0,
        at: String::new(),
        channel: member.channel,
        actor: member.participant_name.unwrap_or(member.name),
        source: Source::Human,
        kind,
        text: reply.message,
        related,
        criterion: reply.criterion,
    });
    if input.respond {
        team_study::apply_member_event(&mut saved.value, &member_id, kind, event_id);
    }
    let changed = team_study::refresh_warnings(&mut saved.value);
    saved.value.review_pending |= changed;
    let mut engine = state.engine.lock().await;
    engine.workspace.db.transaction(|tx| {
        let current = tx.get::<Bindings>(BINDINGS, &id)?;
        require(
            current.is_some_and(|entry| {
                entry.revision == binding_version && entry.value.get(&subject.0) == Some(&member_id)
            }),
            "Права участника изменились",
        )?;
        tx.put(team_study::RUNS, &id, saved.revision, &saved.value)
    })?;
    Ok(Json(json!({"ok":true})))
}

async fn export(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::Extension(subject): axum::Extension<Participant>,
) -> std::result::Result<impl IntoResponse, ApiError> {
    let (_, member_id, saved) = membership(&state, &id, &subject).await?;
    let member = saved.value.member(&member_id)?;
    let mut rows = Vec::new();
    for record in saved
        .value
        .records
        .iter()
        .filter(|row| row.channel == member.channel)
    {
        rows.push(serde_json::to_string(record)?);
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=team-chat.log",
            ),
        ],
        rows.join("\n"),
    ))
}
