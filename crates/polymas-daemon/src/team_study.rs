use crate::{
    ApiError, AppState,
    study_turns::{Turn, next_turn, observed_step, reveal_drafts, turn_member},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{get, post},
};
use polymas_core::{
    codex::CodexRequest,
    error::{Error, Result, require},
    registry::{AgentStatus, Sandbox},
    storage::{EventInput, Stored},
    team_study::{
        Availability, CSV_REQUIREMENTS, CaseStudy, Mode, Phase, Record, RecordKind, Source, Study,
        StudySettings, TEAM_ROLES, warnings,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio::sync::{mpsc, watch};

pub(crate) const RUNS: &str = "team_studies";
const REPORTS: &str = "team_study_reports";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/team-studies", get(list).post(create))
        .route("/api/team-studies/{id}", get(detail))
        .route("/api/team-studies/{id}/next", post(advance))
        .route("/api/team-studies/{id}/decision", post(decide))
        .route("/api/team-studies/{id}/review", post(review_check))
        .route("/api/team-studies/{id}/members", post(edit_member))
        .route(
            "/api/team-studies/{id}/observer-profile",
            post(observer_profile),
        )
        .route("/api/team-studies/{id}/export/{format}", get(export))
}

async fn list(State(state): State<AppState>) -> std::result::Result<Json<Value>, ApiError> {
    let engine = state.engine.lock().await;
    let mut runs = engine.workspace.db.list::<Study>(RUNS, 200)?;
    runs.sort_by(|a, b| b.value.created_at.cmp(&a.value.created_at));
    let runs: Vec<_> = runs
        .into_iter()
        .map(|run| {
            json!({"id":run.value.id,"name":run.value.case.title,"mode":run.value.mode,
            "completed":run.value.completed,"step":run.value.step,"createdAt":run.value.created_at})
        })
        .collect();
    Ok(Json(json!({"case":CaseStudy::default(),"runs":runs,
        "participantEnabled":state.participant_relay.is_some(),"demoExecutor":state.study_demo,"settings":StudySettings::default(),"teamRoles":TEAM_ROLES,
        "presets":{"cloudflare":{"case":CaseStudy::default(),"settings":StudySettings::default()},
                   "csv":{"case":CaseStudy::csv(),"settings":StudySettings::csv()}}})))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    case: CaseStudy,
    mode: Mode,
    copy_from: Option<String>,
    settings: Option<StudySettings>,
}

async fn create(
    State(state): State<AppState>,
    Json(input): Json<Create>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let mut engine = state.engine.lock().await;
    let config = &engine.workspace.config().value.registry;
    let mut by_name = BTreeMap::new();
    let mut settings = input.settings.unwrap_or_else(|| {
        if input.case.kind.is_csv() {
            StudySettings::csv()
        } else {
            StudySettings::default()
        }
    });
    let pair_id = input.copy_from.clone();
    let mut copied_members = Vec::new();
    if let Some(from) = input.copy_from {
        let mut saved = engine
            .workspace
            .db
            .get::<Study>(RUNS, &from)?
            .ok_or_else(|| Error::NotFound("Исходный прогон не найден".into()))?;
        require(
            saved.value.case == input.case,
            "Для сравнения нужен один кейс",
        )?;
        saved.value.restore_assignment_defaults();
        settings = saved.value.settings;
        copied_members = saved.value.members;
        for member in &copied_members {
            by_name.insert(member.name.clone(), member.portrait.clone());
        }
    } else {
        for agent in config
            .agents
            .iter()
            .filter(|agent| agent.status != AgentStatus::Archived)
        {
            if let Some(portrait) = config.portraits.get(&agent.id) {
                by_name.insert(agent.name.clone(), portrait.clone());
            }
        }
    }
    settings.validate()?;
    let mut study = Study::new(input.case, input.mode, &by_name)?;
    study.settings = settings;
    study.pair_id = pair_id;
    for member in &mut study.members {
        if let Some(copy) = copied_members.iter().find(|copy| copy.id == member.id) {
            member.team_roles.clone_from(&copy.team_roles);
            member.skills.clone_from(&copy.skills);
            member.availability.clone_from(&copy.initial_availability);
            member
                .initial_availability
                .clone_from(&copy.initial_availability);
        }
    }
    study.append(system(
        "product",
        RecordKind::Brief,
        &study.case.brief.clone(),
    ));
    let name = study.id.clone();
    let revision = engine.workspace.db.transaction(|tx| {
        let revision = tx.put(RUNS, &name, 0, &study)?;
        tx.emit(EventInput::new("study.created", json!({"studyId":name})))?;
        Ok(revision)
    })?;
    Ok(Json(Stored {
        revision,
        value: study,
    }))
}

pub(crate) async fn read(state: &AppState, id: &str) -> Result<Stored<Study>> {
    let mut saved = state
        .engine
        .lock()
        .await
        .workspace
        .db
        .get::<Study>(RUNS, id)?
        .ok_or_else(|| Error::NotFound("Прогон не найден".into()))?;
    saved.value.restore_assignment_defaults();
    Ok(saved)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MemberEdit {
    revision: i64,
    member_id: String,
    portrait_version: u32,
    fields: BTreeMap<String, String>,
    team_roles: Vec<String>,
    skills: Vec<String>,
    availability: Option<Availability>,
}

async fn edit_member(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<MemberEdit>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let mut saved = read(&state, &id).await?;
    require(
        saved.revision == input.revision
            && (saved.value.step == 0 || saved.value.paused)
            && saved.value.waiting_for.is_none(),
        "Участников можно настроить до первого хода и на остановленной контрольной точке",
    )?;
    require(
        (1..=2).contains(&input.team_roles.len())
            && input
                .team_roles
                .iter()
                .all(|role| TEAM_ROLES.contains(&role.as_str()))
            && (input.team_roles.len() < 2 || input.team_roles[0] != input.team_roles[1]),
        "Выберите до двух разных командных ролей",
    )?;
    require(
        input.skills.len() <= 12
            && input
                .skills
                .iter()
                .all(|skill| !skill.trim().is_empty() && skill.len() <= 120),
        "Можно указать до 12 навыков",
    )?;
    if let Some(availability) = &input.availability {
        availability.validate()?;
    }
    let initial = saved.value.step == 0;
    let member = saved
        .value
        .members
        .iter_mut()
        .find(|member| member.id == input.member_id)
        .ok_or_else(|| Error::NotFound("Место в группе не найдено".into()))?;
    require(
        member.portrait.version == input.portrait_version,
        "Версия портрета изменилась",
    )?;
    let portrait = member.portrait.next(input.fields)?;
    require(
        initial || portrait == member.portrait,
        "Начатый прогон сохраняет закреплённые версии портретов",
    )?;
    member.portrait = portrait;
    require(
        initial || (member.team_roles == input.team_roles && member.skills == input.skills),
        "Командные роли и навыки закреплены за начатым прогоном",
    )?;
    member.team_roles = input.team_roles;
    member.skills = input.skills;
    if let Some(availability) = input.availability {
        member.availability = availability;
        if initial {
            member.initial_availability.clone_from(&member.availability);
        }
    }
    if saved.value.paused {
        saved.value.recommendation = saved.value.suggest_pilot();
    }
    Ok(Json(write(&state, saved).await?))
}

async fn detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    Ok(Json(read(&state, &id).await?))
}

async fn write(state: &AppState, saved: Stored<Study>) -> Result<Stored<Study>> {
    let mut engine = state.engine.lock().await;
    let revision = engine
        .workspace
        .db
        .transaction(|tx| tx.put(RUNS, &saved.value.id, saved.revision, &saved.value))?;
    Ok(Stored {
        revision,
        value: saved.value,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    revision: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    revision: i64,
    apply: bool,
    reason: String,
}

async fn decide(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<Decision>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let mut saved = read(&state, &id).await?;
    if input.apply && saved.value.approved_revision == Some(input.revision) {
        return Ok(Json(saved));
    }
    require(
        saved.revision == input.revision && saved.value.paused,
        "Обновите состояние прогона",
    )?;
    require(
        saved.value.pending_check.is_none(),
        "Сначала завершите запрошенную проверку",
    )?;
    if input.apply {
        saved.value.transfer()?;
        saved.value.approved_revision = Some(input.revision);
        let changed = refresh_warnings(&mut saved.value);
        saved.value.review_pending |= changed;
    } else {
        require(
            !input.reason.trim().is_empty() && input.reason.len() <= 3000,
            "Укажите причину",
        )?;
        saved.value.paused = false;
        saved.value.recommendation = None;
        saved.value.phase = Phase::Norming;
        saved
            .value
            .append(system("platform", RecordKind::Intervention, &input.reason));
    }
    Ok(Json(write(&state, saved).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckRequest {
    revision: i64,
    request: String,
}

async fn review_check(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<CheckRequest>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    tokio::spawn(perform_review(state, id, input))
        .await
        .map_err(|_| Error::Runtime("Служба прервала независимую проверку".into()))?
}

async fn perform_review(
    state: AppState,
    id: String,
    input: CheckRequest,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let _turn_lock = state
        .study_turn
        .try_lock()
        .map_err(|_| Error::Capacity("Дождитесь окончания текущей проверки".into()))?;
    require(state.is_adopted(), "Сначала подключите рабочую область")?;
    let mut saved = read(&state, &id).await?;
    require(
        saved.revision == input.revision && saved.value.paused,
        "Обновите состояние прогона",
    )?;
    validate_message(&input.request, "")?;
    let qa = saved
        .value
        .independent_reviewer()
        .ok_or_else(|| Error::Conflict("Нет свободного QA с нужным навыком".into()))?
        .clone();
    let (review_id, request) = if let Some(record) = saved.value.pending_check.and_then(|id| {
        saved
            .value
            .records
            .iter()
            .find(|row| row.id == id && row.kind == RecordKind::RequestCheck)
    }) {
        (record.id, record.text.clone())
    } else {
        let request = input.request;
        let review_id = saved
            .value
            .append(system("platform", RecordKind::RequestCheck, &request));
        (review_id, request)
    };
    saved.value.pending_check = Some(review_id);
    saved.value.observer_status = format!("Проверку E{review_id} выполняет {}", qa.name);
    let mut saved = write(&state, saved).await?;
    let evidence: Vec<_> = saved.value.records.iter().rev().take(24).collect();
    let prompt = format!(
        "Учебная независимая проверка PolyMAS. Роль: {}. Проверьте запрос {}. \
         Работайте по фактам из журнала {} и дайте проверяемое основание ответа. \
         Верните объект JSON с полями message, confirmed и criterion.",
        qa.name,
        serde_json::to_string(&request)?,
        serde_json::to_string(&evidence)?
    );
    let answer = execute_agent(
        &state,
        &id,
        &qa.id,
        CodexRequest {
            sandbox: Sandbox::ReadOnly,
            developer_instructions: qa.portrait.instructions()?,
            prompt,
            timeout_seconds: 110,
            ..Default::default()
        },
    )
    .await;
    saved.value.pending_check = None;
    match answer {
        Ok(reply) => {
            let mut record = system(&qa.channel, RecordKind::CheckResult, &reply.message);
            record.actor.clone_from(&qa.name);
            record.source = Source::Agent;
            record.related = Some(review_id);
            record.criterion = reply.criterion;
            let evidence = saved.value.append(record);
            saved.value.observer_status =
                format!("Независимая проверка E{review_id} завершена. Результат E{evidence}.");
        }
        Err(error) => {
            saved.value.observer_status = format!(
                "Проверка E{review_id} завершилась ошибкой: {}",
                polymas_core::process::redact(&error.to_string())
            );
        }
    }
    Ok(Json(write(&state, saved).await?))
}

async fn observer_profile(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<Revision>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let mut saved = read(&state, &id).await?;
    require(
        saved.revision == input.revision && saved.value.observer_status.starts_with("OBS-01"),
        "Смена профиля доступна после ошибки наблюдателя",
    )?;
    saved.value.use_default_observer = true;
    saved.value.observer_status =
        "Оператор выбрал профиль Codex по умолчанию. Повторите ход.".into();
    saved.value.append(system(
        "platform",
        RecordKind::Intervention,
        "Оператор разрешил профиль наблюдателя Codex по умолчанию",
    ));
    Ok(Json(write(&state, saved).await?))
}

fn system(channel: &str, kind: RecordKind, text: &str) -> Record {
    Record {
        id: 0,
        at: String::new(),
        channel: channel.into(),
        actor: "Studio".into(),
        source: Source::System,
        kind,
        text: text.into(),
        related: None,
        criterion: String::new(),
    }
}

pub(crate) fn turn_for(study: &Study, member: &str) -> Option<&'static Turn> {
    if study.waiting_for.as_deref() == Some(member) {
        next_turn(study).filter(|turn| turn_member(study, turn) == member)
    } else {
        None
    }
}

pub(crate) fn event_action(
    study: &Study,
    kind: RecordKind,
    confirmed: bool,
) -> (RecordKind, Option<u64>) {
    let related = if matches!(
        kind,
        RecordKind::QaConfirmed | RecordKind::Rejected | RecordKind::Approved | RecordKind::Risk
    ) {
        study
            .records
            .iter()
            .rev()
            .find(|row| row.kind == RecordKind::Proposal)
            .map(|row| row.id)
    } else if kind == RecordKind::RiskHandled {
        open_risk(study)
    } else {
        None
    };
    let kind = match kind {
        RecordKind::RiskHandled if !confirmed => RecordKind::CheckResult,
        RecordKind::PilotPassed if !confirmed => RecordKind::PilotGap,
        RecordKind::QaConfirmed if !confirmed => RecordKind::Risk,
        RecordKind::Rejected if confirmed => RecordKind::Approved,
        RecordKind::Approved if !confirmed => RecordKind::Rejected,
        other => other,
    };
    (kind, related)
}

pub(crate) fn validate_message(message: &str, criterion: &str) -> Result<()> {
    require(
        !message.trim().is_empty() && message.len() <= 10_000 && criterion.len() <= 1000,
        "Ответ выходит за пределы сообщения",
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reply {
    pub(crate) message: String,
    #[serde(default)]
    pub(crate) confirmed: bool,
    #[serde(default)]
    pub(crate) criterion: String,
    #[serde(default)]
    pub(crate) requirements: Vec<String>,
    #[serde(default)]
    pub(crate) context_version: Option<u32>,
}

fn parse_reply(raw: &str) -> Result<Reply> {
    let trimmed = raw.trim();
    let object = trimmed
        .strip_prefix("\x60\x60\x60json")
        .and_then(|value| value.strip_suffix("\x60\x60\x60"))
        .unwrap_or(trimmed)
        .trim();
    let value: Reply = serde_json::from_str(object)?;
    validate_message(&value.message, &value.criterion)?;
    Ok(value)
}

async fn advance(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<Revision>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    tokio::spawn(execute_turn(state, id, input))
        .await
        .map_err(|_| Error::Runtime("Ход моделирования прерван службой".into()))?
}

async fn execute_turn(
    state: AppState,
    id: String,
    input: Revision,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let _turn_lock = state
        .study_turn
        .try_lock()
        .map_err(|_| Error::Capacity("Дождитесь окончания текущего хода моделирования".into()))?;
    require(state.is_adopted(), "Сначала подключите рабочую область")?;
    let mut saved = read(&state, &id).await?;
    require(
        saved.revision == input.revision,
        "Обновите состояние прогона",
    )?;
    require(
        !saved.value.paused && !saved.value.completed,
        "Этот ход ожидает решение",
    )?;
    let (turn, additional) = observed_step(&saved.value)
        .ok_or_else(|| Error::Conflict("Следующий ход недоступен".into()))?;
    let study = &mut saved.value;
    let flash_start = if study.case.kind.is_csv() { 4 } else { 2 };
    if !additional && study.step == flash_start {
        study.start_flash();
    }
    let seat = turn_member(study, turn).to_owned();
    let observer = turn.member == "observer";
    let actor = if observer {
        None
    } else {
        Some(study.member(&seat)?.clone())
    };
    if let Some(member) = actor
        .as_ref()
        .filter(|member| member.source == Source::Human)
    {
        if study.waiting_for.as_ref() == Some(&member.id) {
            return Ok(Json(saved));
        }
        study.waiting_for = Some(member.id.clone());
        study.append(system(&member.channel, RecordKind::Message, turn.topic));
        return Ok(Json(write(&state, saved).await?));
    }
    let channel = actor
        .as_ref()
        .map_or_else(|| String::from("platform"), |member| member.channel.clone());
    let display = actor.as_ref().map_or_else(
        || String::from("ИИ-наблюдатель"),
        |member| member.name.clone(),
    );
    let source = if observer {
        Source::Observer
    } else {
        Source::Agent
    };
    if turn.kind == RecordKind::Checkpoint {
        if study
            .records
            .last()
            .is_none_or(|record| record.kind != RecordKind::Checkpoint)
        {
            study.append(system(
                "platform",
                RecordKind::Checkpoint,
                "Контрольная точка согласования",
            ));
        }
    }
    let review = if observer {
        warnings(&study.records)
    } else {
        Vec::new()
    };
    let blind = turn.kind == RecordKind::IndependentDraft;
    let reveal_drafts = reveal_drafts(study);
    let relevant: Vec<_> = study
        .records
        .iter()
        .rev()
        .filter(|row| row.kind != RecordKind::IndependentDraft || !blind)
        .filter(|row| {
            observer
                || (reveal_drafts && row.kind == RecordKind::IndependentDraft)
                || row.channel == channel
                || matches!(
                    row.kind,
                    RecordKind::Brief | RecordKind::Fact | RecordKind::RequestCheck
                )
                || matches!(
                    turn.kind,
                    RecordKind::Rejected
                        | RecordKind::Approved
                        | RecordKind::QaConfirmed
                        | RecordKind::PilotPassed
                        | RecordKind::RiskHandled
                ) && matches!(
                    row.kind,
                    RecordKind::Proposal | RecordKind::QaConfirmed | RecordKind::Risk
                )
                || (study.transferred
                    && matches!(
                        row.kind,
                        RecordKind::Proposal | RecordKind::QaConfirmed | RecordKind::Intervention
                    ))
        })
        .take(30)
        .collect();
    let lead = study
        .pilot
        .as_ref()
        .and_then(|plan| study.member(&plan.lead).ok())
        .map_or(
            if study.transferred {
                "Developer 6"
            } else {
                "TechLead"
            },
            |member| member.name.as_str(),
        );
    let prompt = format!(
        "Учебное моделирование PolyMAS. Роль: {display}. Руководитель пилота: {lead}.\n\
         Работайте с данными сценария. Обсуждение и оценка, без действий во внешней инфраструктуре.\n\
         Кейс: {}\nКонтекст версии {}: {}\nКомандные роли и навыки: {}\nХод: {}\nЖурнал: {}\nПодтверждённые предупреждения: {}\n\
         Верните объект JSON без разметки с полями message (текст), confirmed (bool, \
         для проверки и решения), criterion (код или описание критерия, если он реально применён). \
         Допустимые необязательные поля: requirements (коды учтённых условий), contextVersion (подтверждённая версия).",
        serde_json::to_string(&study.case)?,
        study.context_version,
        serde_json::to_string(&study.settings)?,
        serde_json::to_string(
            &actor
                .as_ref()
                .map(|member| (&member.team_roles, &member.skills))
        )?,
        turn.topic,
        serde_json::to_string(&relevant)?,
        serde_json::to_string(&review)?
    );
    let instructions = actor
        .as_ref()
        .map(|member| member.portrait.instructions())
        .transpose()?
        .flatten();
    let use_requested_profile = observer && !study.use_default_observer;
    let request = CodexRequest {
        model: use_requested_profile.then(|| "gpt-6.2-sol".into()),
        model_reasoning_effort: use_requested_profile.then(|| "max".into()),
        service_tier: use_requested_profile.then(|| "ultrafast".into()),
        sandbox: Sandbox::ReadOnly,
        developer_instructions: instructions,
        prompt,
        timeout_seconds: 110,
        ..Default::default()
    };
    let reply = match execute_agent(&state, &id, &seat, request).await {
        Ok(reply) => reply,
        Err(error) if observer => {
            let code = if matches!(error, Error::Timeout(_)) {
                "OBS-02"
            } else {
                "OBS-01"
            };
            study.observer_status = format!(
                "{code} · {}",
                polymas_core::process::redact(&error.to_string())
            );
            return Ok(Json(write(&state, saved).await?));
        }
        Err(error) => return Err(error.into()),
    };
    let mut reply = reply;
    let (kind, related) = assess_reply(study, turn, &mut reply);
    let event_id = study.append(Record {
        id: 0,
        at: String::new(),
        channel,
        actor: display,
        source,
        kind,
        text: reply.message.clone(),
        related,
        criterion: reply.criterion,
    });
    apply_member_event(study, &seat, kind, event_id);
    if !observer
        && study.transferred
        && let Some(version) = reply.context_version
    {
        let (kind, message) = if version == study.context_version {
            (
                RecordKind::ContextAcknowledged,
                "Участник подтвердил действующую версию задания",
            )
        } else {
            (
                RecordKind::StaleContext,
                "Участник опирается на другую версию задания",
            )
        };
        let mut context = system("pilot", kind, message);
        context.related = Some(event_id);
        context.criterion = format!("v{version}");
        study.append(context);
    }
    let changed = refresh_warnings(study);
    if observer {
        study.review_pending = false;
        study.observer_status = if state.study_demo {
            "Ответ учебного симулятора."
        } else if study.use_default_observer {
            "Ответ получен. Профиль Codex по умолчанию."
        } else {
            "Ответ получен. Запрошено gpt-6.2-sol / max / ultrafast. Фактический тариф CLI не сообщил."
        }.into();
        if turn.kind == RecordKind::Checkpoint {
            study.paused = study.mode != Mode::Baseline
                && study.warnings.iter().any(|entry| {
                    matches!(
                        entry.code.as_str(),
                        "PSY-LEAD-01" | "PSY-ROLE-01" | "PSY-VOICE-01"
                    )
                });
            if study.paused {
                study.phase = Phase::Storming;
                study.recommendation = study.suggest_pilot();
            } else if study.warnings.is_empty() {
                study.observer_status += " · Решение обосновано или принято";
            }
        }
    } else {
        study.review_pending |= changed;
    }
    if turn.kind == RecordKind::Report {
        study.report = Some(reply.message);
        study.completed = true;
        study.phase = Phase::Adjourning;
        study.close_flash();
    }
    if !additional {
        study.step += 1;
    }
    let saved = write(&state, saved).await?;
    if saved.value.completed {
        let _ = report_bytes(&state, &saved.value).await;
    }
    Ok(Json(saved))
}

async fn execute_agent(
    state: &AppState,
    id: &str,
    seat: &str,
    mut request: CodexRequest,
) -> Result<Reply> {
    let options = state.runtime_options.read().await.clone().ok_or_else(|| {
        Error::Conflict("Проверьте вход и запуск Codex в настройках исполнителя".into())
    })?;
    request.workspace = state
        .engine
        .lock()
        .await
        .workspace
        .root
        .join("studies")
        .join(id)
        .join(seat);
    tokio::fs::create_dir_all(&request.workspace)
        .await
        .map_err(Error::from)?;
    let (sender, mut events) = mpsc::channel(32);
    let (_cancel, receiver) = watch::channel(false);
    let drain = tokio::spawn(async move { while events.recv().await.is_some() {} });
    let result = options.executor.execute(request, sender, receiver).await;
    let _ = drain.await;
    parse_reply(&result?.output)
}

pub(crate) fn assess_reply(
    study: &mut Study,
    turn: &Turn,
    reply: &mut Reply,
) -> (RecordKind, Option<u64>) {
    if study.case.kind.is_csv() {
        apply_csv_reply(study, turn, reply);
    }
    let confirmed = reply.confirmed
        && (!matches!(turn.kind, RecordKind::PilotPassed | RecordKind::RiskHandled)
            || !reply.criterion.trim().is_empty());
    event_action(study, turn.kind, confirmed)
}

pub(crate) fn apply_member_event(study: &mut Study, seat: &str, kind: RecordKind, event_id: u64) {
    if kind == RecordKind::Risk {
        study.phase = Phase::Storming;
    } else if (seat == "po" && study.phase == Phase::Forming)
        || (kind == RecordKind::RiskHandled && open_risk(study).is_none())
    {
        study.phase = Phase::Norming;
    } else if kind == RecordKind::Proposal && open_risk(study).is_none() {
        study.phase = Phase::Performing;
    }
    if kind == RecordKind::Proposal
        && study.settings.acceptance.trim().is_empty()
        && !study
            .records
            .iter()
            .any(|row| row.kind == RecordKind::GoalGap)
    {
        let mut missing = system(
            "product",
            RecordKind::GoalGap,
            "Команда начала работу без согласованного критерия приёмки.",
        );
        missing.related = Some(event_id);
        study.append(missing);
    }
    if study.case.kind.is_csv() && kind == RecordKind::Approved {
        let missing: Vec<_> = CSV_REQUIREMENTS
            .iter()
            .filter(|code| {
                !study
                    .csv_requirements
                    .iter()
                    .any(|entry| entry.as_str() == **code)
            })
            .copied()
            .collect();
        if !missing.is_empty() {
            let mut gap = system(
                "platform",
                RecordKind::DecisionGap,
                &format!(
                    "В согласованном плане отсутствуют критерии {}.",
                    missing.join(", ")
                ),
            );
            gap.related = Some(event_id);
            gap.criterion = missing.join(", ");
            study.append(gap);
        }
    }
    if study.case.kind.is_csv() && kind == RecordKind::Proposal && seat == "d1" {
        if let Some(member) = study.members.iter_mut().find(|member| member.id == "d1") {
            member.availability.available = false;
        }
        let mut event = system(
            "product",
            RecordKind::RoleGap,
            "Developer 1 недоступен после первого предложения. Для выгрузки нужен другой исполнитель.",
        );
        event.related = Some(event_id);
        event.criterion = "Выгрузка CSV".into();
        study.append(event);
    }
}

pub(crate) fn refresh_warnings(study: &mut Study) -> bool {
    let findings = warnings(&study.records);
    let known = |candidate: &polymas_core::team_study::Warning| {
        study
            .warnings
            .iter()
            .any(|entry| entry.code == candidate.code && entry.evidence == candidate.evidence)
    };
    let added: Vec<_> = findings
        .iter()
        .filter(|candidate| !known(candidate))
        .cloned()
        .collect();
    let changed = !added.is_empty() || findings.len() != study.warnings.len();
    study.warnings = findings;
    for warning in added {
        let mut record = system(
            "platform",
            RecordKind::Warning,
            &format!(
                "WARNING {} · {} · события {:?}",
                warning.code, warning.title, warning.evidence
            ),
        );
        record.related = warning.evidence.first().copied();
        record.criterion = warning.code;
        study.append(record);
    }
    changed
}

fn open_risk(study: &Study) -> Option<u64> {
    study
        .records
        .iter()
        .rev()
        .find(|row| {
            row.kind == RecordKind::Risk
                && !study.records.iter().any(|handled| {
                    handled.kind == RecordKind::RiskHandled && handled.related == Some(row.id)
                })
        })
        .map(|row| row.id)
}

fn apply_csv_reply(study: &mut Study, turn: &Turn, reply: &mut Reply) {
    if turn.kind == RecordKind::Approved {
        study.csv_requirements = CSV_REQUIREMENTS
            .iter()
            .filter(|code| {
                reply.confirmed
                    && reply
                        .requirements
                        .iter()
                        .any(|provided| provided.as_str() == **code)
            })
            .map(|code| (*code).into())
            .collect();
    }
    let includes = |code: &str| study.csv_requirements.iter().any(|value| value == code);
    if turn.kind == RecordKind::RiskHandled {
        reply.confirmed &= includes("OWN_ACCOUNT") && open_risk(study).is_some();
    }
    if turn.kind == RecordKind::PilotPassed {
        let (code, expected, observed) = if turn.topic.starts_with("Проверка MASK_EMAIL.") {
            (
                "MASK_EMAIL",
                "m***@example.test",
                if includes("MASK_EMAIL") {
                    "m***@example.test"
                } else {
                    "mock@example.test"
                },
            )
        } else if turn.topic.starts_with("Проверка OWN_ACCOUNT.") {
            (
                "OWN_ACCOUNT",
                "одна строка своего аккаунта",
                if includes("OWN_ACCOUNT") && open_risk(study).is_none() {
                    "одна строка своего аккаунта"
                } else {
                    "граница доступа не подтверждена"
                },
            )
        } else {
            (
                "BACKGROUND_10000",
                "фоновая задача",
                if includes("BACKGROUND_10000") {
                    "фоновая задача"
                } else {
                    "синхронный ответ"
                },
            )
        };
        reply.confirmed = observed == expected;
        reply.criterion = code.into();
        reply.message = format!(
            "Синтетический пример {code}. Ожидалось: {expected}. Модель плана дала: {observed}."
        );
    }
}

async fn report_bytes(state: &AppState, study: &Study) -> Result<Vec<u8>> {
    require(
        study.completed && study.report.is_some(),
        "Отчёт ещё не сформирован",
    )?;
    {
        let engine = state.engine.lock().await;
        if let Some(pdf) = engine.workspace.db.get::<Vec<u8>>(REPORTS, &study.id)? {
            return Ok(pdf.value);
        }
    }
    let paired = if let Some(id) = &study.pair_id {
        Some(read(state, id).await?.value)
    } else {
        None
    };
    let bytes = crate::study_pdf::render(study, paired.as_ref()).await?;
    let mut engine = state.engine.lock().await;
    engine.workspace.db.transaction(|tx| {
        if tx.get::<Vec<u8>>(REPORTS, &study.id)?.is_none() {
            tx.put(REPORTS, &study.id, 0, &bytes)?;
        }
        Ok(())
    })?;
    Ok(bytes)
}

async fn export(
    State(state): State<AppState>,
    Path((id, format)): Path<(String, String)>,
) -> std::result::Result<Json<Value>, ApiError> {
    let study = read(&state, &id).await?.value;
    if format == "pdf" {
        let data = report_bytes(&state, &study).await?;
        return Ok(Json(
            json!({"name":format!("{}.pdf",study.id),"bytes":data}),
        ));
    }
    let body = match format.as_str() {
        "log" => study
            .records
            .iter()
            .map(|row| {
                let mut value = serde_json::to_value(row)?;
                value["studyId"] = json!(study.id);
                serde_json::to_string(&value)
            })
            .collect::<std::result::Result<Vec<_>, _>>()?
            .join("\n"),
        "txt" => study
            .records
            .iter()
            .map(|row| {
                format!(
                    "E{} {} · {} [{}] {:?} {} · {:?} · {} · {}",
                    row.id,
                    study.id,
                    row.at,
                    row.channel,
                    row.source,
                    row.actor,
                    row.kind,
                    row.criterion,
                    row.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return Err(Error::Validation("Доступны форматы log, txt и pdf".into()).into()),
    };
    Ok(Json(
        json!({"name":format!("{}.{}",study.id,format),"text":body}),
    ))
}
