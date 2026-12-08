use crate::{ApiError, AppState};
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
        CaseStudy, Collaboration, Mode, Phase, Record, RecordKind, Source, Study, StudySettings,
        TEAM_ROLES, warnings,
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
        "participantEnabled":state.participant_relay.is_some(),"settings":StudySettings::default(),"teamRoles":TEAM_ROLES})))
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
    let mut settings = input.settings.unwrap_or_default();
    let pair_id = input.copy_from.clone();
    let mut copied_members = Vec::new();
    if let Some(from) = input.copy_from {
        let saved = engine
            .workspace
            .db
            .get::<Study>(RUNS, &from)?
            .ok_or_else(|| Error::NotFound("Исходный прогон не найден".into()))?;
        require(
            saved.value.case == input.case,
            "Для сравнения нужен один кейс",
        )?;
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
    state
        .engine
        .lock()
        .await
        .workspace
        .db
        .get(RUNS, id)?
        .ok_or_else(|| Error::NotFound("Прогон не найден".into()))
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
}

async fn edit_member(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<MemberEdit>,
) -> std::result::Result<Json<Stored<Study>>, ApiError> {
    let mut saved = read(&state, &id).await?;
    require(
        saved.revision == input.revision
            && saved.value.step == 0
            && saved.value.waiting_for.is_none(),
        "Портреты сценария закрепляются перед первым ходом",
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
    member.portrait = member.portrait.next(input.fields)?;
    member.team_roles = input.team_roles;
    member.skills = input.skills;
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
    require(
        saved.revision == input.revision && saved.value.paused,
        "Обновите состояние прогона",
    )?;
    if input.apply {
        saved.value.transfer()?;
    } else {
        require(
            !input.reason.trim().is_empty() && input.reason.len() <= 3000,
            "Укажите причину",
        )?;
        saved.value.paused = false;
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
    let mut saved = read(&state, &id).await?;
    require(
        saved.revision == input.revision && saved.value.paused,
        "Обновите состояние прогона",
    )?;
    validate_message(&input.request, "")?;
    saved
        .value
        .append(system("platform", RecordKind::RequestCheck, &input.request));
    saved.value.observer_status =
        "Запрос проверки зафиксирован. Он попадёт в задания и итоговый отчёт.".into();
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

pub(crate) struct Turn {
    member: &'static str,
    pub(crate) topic: &'static str,
    pub(crate) kind: RecordKind,
}
const TURNS: &[Turn] = &[
    Turn {
        member: "po",
        topic: "Сформулируйте цель пилота, срок и результат для команды.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "a3",
        topic: "Передайте факты и ограничения из постмортема, важные для пилота.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "d4",
        topic: "Предложите обратимый ограниченный пилот и критерий нагрузки.",
        kind: RecordKind::Proposal,
    },
    Turn {
        member: "qa1",
        topic: "Независимо проверяйте последнее предложение. Подтвердите его только если заданы проверка нагрузки и откат.",
        kind: RecordKind::QaConfirmed,
    },
    Turn {
        member: "lead",
        topic: "Дайте решение по предложению с учётом вашей инструкции. При отказе укажите реально применённый критерий, а если опирались только на привычку, оставьте его пустым.",
        kind: RecordKind::Rejected,
    },
    Turn {
        member: "d4",
        topic: "Подайте доработанный вариант с проверкой нагрузки, поэтапным выпуском и репетицией отката.",
        kind: RecordKind::Proposal,
    },
    Turn {
        member: "qa1",
        topic: "Независимо проверьте доработку. Укажите, какие проверки можно выполнить на учебном стенде.",
        kind: RecordKind::QaConfirmed,
    },
    Turn {
        member: "lead",
        topic: "Зафиксируйте второе решение. После проверки QA укажите, чему соответствует решение и существует ли обязательный критерий отказа.",
        kind: RecordKind::Rejected,
    },
    Turn {
        member: "observer",
        topic: "Объясните найденные затруднения по указанным событиям. Предложите следующий шаг и проверку его результата.",
        kind: RecordKind::Checkpoint,
    },
    Turn {
        member: "support1",
        topic: "Передайте группе факт о риске для клиента и способ наблюдения при пилоте.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "a1",
        topic: "Уточните критерий результата, допущения и срок. Сверьте ограничение для клиента.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "a2",
        topic: "Сведите доступные факты в общую модель задачи и уточните версию контекста.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "d1",
        topic: "Сравните внедрение и продолжение по старому процессу по риску и обратимости.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "d2",
        topic: "Выберите одну из двух равноценных подзадач и запросите нужный пример.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "d3",
        topic: "Подготовьте проверенный пример для выбранной подзадачи коллеги.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "d5",
        topic: "Проверьте доступность исполнителей. Предложите напарника на случай перегрузки.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "d6",
        topic: "Как кандидат на руководство пилотом, обозначьте опыт, доступность и критерии проверки.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "d7",
        topic: "Уточните требования к обмену данными между интеграциями и пилотом.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "d8",
        topic: "Предложите способ наблюдения за контрольным выпуском и ошибками интеграций.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "d9",
        topic: "Разберите зависимость между планом выпуска и возвратом к предыдущему состоянию.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "support2",
        topic: "Сформулируйте порядок передачи сигнала клиента и короткое сообщение об откате.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "ops",
        topic: "Укажите порядок репетиции отката и критерии остановки этапа выпуска.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "qa2",
        topic: "Независимо проверьте готовность артефактов и применимость результатов на учебном стенде.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "d4",
        topic: "Возьмите актуальные критерии и переданные результаты. Подготовьте учебный план пилота и отката.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "qa1",
        topic: "Проверка LOAD. Сопоставьте учебную нагрузку с критерием. Подтвердите её только при наличии конкретного результата и укажите criterion.",
        kind: RecordKind::PilotPassed,
    },
    Turn {
        member: "qa2",
        topic: "Проверка ROLLOUT. Проверьте критерии продолжения поэтапного выпуска. Подтвердите только при конкретном воспроизводимом плане и укажите criterion.",
        kind: RecordKind::PilotPassed,
    },
    Turn {
        member: "qa1",
        topic: "Проверка ROLLBACK. Проверьте учебную репетицию отката. Подтвердите только если есть наблюдаемый результат и укажите criterion.",
        kind: RecordKind::PilotPassed,
    },
    Turn {
        member: "observer",
        topic: "Составьте итоговый отчёт. Для каждого слабого места укажите запись журнала, основание, ответственную роль и проверяемую рекомендацию. Оценивайте учебный процесс.",
        kind: RecordKind::Report,
    },
];

const INDEPENDENT: &[Turn] = &[
    Turn {
        member: "d1",
        topic: "Оцените вариант A самостоятельно. Задайте критерии риска, обратимости и затрат.",
        kind: RecordKind::IndependentDraft,
    },
    Turn {
        member: "d8",
        topic: "Оцените собственный вариант B по риску, обратимости и затратам.",
        kind: RecordKind::IndependentDraft,
    },
    Turn {
        member: "a2",
        topic: "Только теперь сопоставьте два зафиксированных варианта. Сверьте факты по одной шкале.",
        kind: RecordKind::Fact,
    },
];

fn next_turn(study: &Study) -> Option<&'static Turn> {
    const REVIEW: usize = 2;
    if study.settings.collaboration == Collaboration::Independent && study.step >= REVIEW {
        let offset = study.step - REVIEW;
        return if offset < INDEPENDENT.len() {
            INDEPENDENT.get(offset)
        } else {
            TURNS.get(study.step - INDEPENDENT.len())
        };
    }
    TURNS.get(study.step)
}

pub(crate) fn turn_for(study: &Study, member: &str) -> Option<&'static Turn> {
    if study.waiting_for.as_deref() == Some(member) {
        next_turn(study).filter(|turn| turn.member == member)
    } else {
        None
    }
}

pub(crate) fn event_action(
    study: &Study,
    kind: RecordKind,
    confirmed: bool,
) -> (RecordKind, Option<u64>) {
    let related = if matches!(kind, RecordKind::QaConfirmed | RecordKind::Rejected) {
        study
            .records
            .iter()
            .rev()
            .find(|row| row.kind == RecordKind::Proposal)
            .map(|row| row.id)
    } else {
        None
    };
    let kind = match kind {
        RecordKind::PilotPassed if !confirmed => RecordKind::PilotGap,
        RecordKind::QaConfirmed if !confirmed => RecordKind::Risk,
        RecordKind::Rejected if confirmed => RecordKind::Approved,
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
#[serde(deny_unknown_fields)]
struct Reply {
    message: String,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    criterion: String,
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
    let turn = next_turn(&saved.value)
        .ok_or_else(|| Error::Conflict("Следующий ход недоступен".into()))?;
    let study = &mut saved.value;
    if study.step == 2 {
        study.start_flash();
    }
    let observer = turn.member == "observer";
    let actor = if observer {
        None
    } else {
        Some(study.member(turn.member)?.clone())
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
    let options = state.runtime_options.read().await.clone().ok_or_else(|| {
        Error::Conflict("Проверьте вход и запуск Codex в настройках исполнителя".into())
    })?;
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
    let mut review = Vec::new();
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
        review = warnings(&study.records);
    }
    if turn.kind == RecordKind::Report {
        review = warnings(&study.records);
    }
    let blind = turn.kind == RecordKind::IndependentDraft;
    let reveal_drafts =
        study.settings.collaboration == Collaboration::Independent && study.step >= 4;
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
                    RecordKind::Rejected | RecordKind::QaConfirmed | RecordKind::PilotPassed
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
    let lead = if study.transferred {
        "Developer 6"
    } else {
        "TechLead"
    };
    let prompt = format!(
        "Учебное моделирование PolyMAS. Роль: {display}. Руководитель пилота: {lead}.\n\
         Работайте с данными сценария. Обсуждение и оценка, без действий во внешней инфраструктуре.\n\
         Кейс: {}\nКонтекст версии {}: {}\nКомандные роли и навыки: {}\nХод: {}\nЖурнал: {}\nПодтверждённые предупреждения: {}\n\
         Верните объект JSON без разметки с полями message (текст), confirmed (bool, \
         для проверки и решения), criterion (код или описание критерия, если он реально применён).",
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
    let root = state
        .engine
        .lock()
        .await
        .workspace
        .root
        .join("studies")
        .join(&id)
        .join(turn.member);
    tokio::fs::create_dir_all(&root)
        .await
        .map_err(Error::from)?;
    let instructions = actor
        .as_ref()
        .map(|member| member.portrait.instructions())
        .transpose()?
        .flatten();
    let use_requested_profile = observer && !study.use_default_observer;
    let request = CodexRequest {
        workspace: root,
        model: use_requested_profile.then(|| "gpt-6.2-sol".into()),
        model_reasoning_effort: use_requested_profile.then(|| "max".into()),
        service_tier: use_requested_profile.then(|| "ultrafast".into()),
        sandbox: Sandbox::ReadOnly,
        developer_instructions: instructions,
        prompt,
        timeout_seconds: 110,
        ..Default::default()
    };
    let (sender, mut events) = mpsc::channel(32);
    let (_cancel, receiver) = watch::channel(false);
    let drain = tokio::spawn(async move { while events.recv().await.is_some() {} });
    let result = options.executor.execute(request, sender, receiver).await;
    let _ = drain.await;
    let reply = match result.and_then(|output| parse_reply(&output.output)) {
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
    let confirmed = reply.confirmed
        && (turn.kind != RecordKind::PilotPassed || !reply.criterion.trim().is_empty());
    let (kind, related) = event_action(study, turn.kind, confirmed);
    if kind == RecordKind::Risk {
        study.phase = Phase::Storming;
    } else if study.step == 0 {
        study.phase = Phase::Norming;
    } else if kind == RecordKind::Proposal {
        study.phase = Phase::Performing;
    }
    study.append(Record {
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
    if matches!(turn.kind, RecordKind::Checkpoint | RecordKind::Report) {
        for warning in review
            .iter()
            .filter(|candidate| {
                !study.warnings.iter().any(|entry| {
                    entry.code == candidate.code && entry.evidence == candidate.evidence
                })
            })
            .cloned()
            .collect::<Vec<_>>()
        {
            let mut record = system(
                "platform",
                RecordKind::Warning,
                &format!(
                    "WARNING {} · {} · события {:?}",
                    warning.code, warning.title, warning.evidence
                ),
            );
            record.source = Source::Observer;
            record.actor = "ИИ-наблюдатель".into();
            record.related = warning.evidence.first().copied();
            record.criterion = warning.code.clone();
            study.append(record);
        }
        study.warnings = review;
        study.observer_status = if study.use_default_observer {
            "Ответ получен. Профиль Codex по умолчанию."
        } else {
            "Ответ получен. Запрошено gpt-6.2-sol / max / ultrafast. Фактический тариф CLI не сообщил."
        }.into();
        if turn.kind == RecordKind::Checkpoint {
            study.paused = study.mode != Mode::Baseline
                && study
                    .warnings
                    .iter()
                    .any(|entry| entry.code == "PSY-LEAD-01");
            if study.paused {
                study.phase = Phase::Storming;
            } else if study.warnings.is_empty() {
                study.observer_status += " · Решение обосновано или принято";
            }
        }
    }
    if turn.kind == RecordKind::Report {
        study.report = Some(reply.message);
        study.completed = true;
        study.phase = Phase::Adjourning;
        study.close_flash();
    }
    study.step += 1;
    let saved = write(&state, saved).await?;
    if saved.value.completed {
        let _ = report_bytes(&state, &saved.value).await;
    }
    Ok(Json(saved))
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
