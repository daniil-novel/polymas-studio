use crate::{
    error::{Error, Result, require},
    portrait::AgentPortrait,
    registry::{id, now},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Agent,
    Observer,
    Human,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Brief,
    Message,
    Proposal,
    QaConfirmed,
    Rejected,
    Approved,
    Risk,
    RiskHandled,
    Checkpoint,
    StaleContext,
    GoalGap,
    RoleGap,
    DecisionGap,
    PilotGap,
    PilotPassed,
    IndependentDraft,
    Fact,
    RequestCheck,
    CheckResult,
    Observation,
    ContextAcknowledged,
    RoleFilled,
    Warning,
    Intervention,
    Report,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: u64,
    pub at: String,
    pub channel: String,
    pub actor: String,
    pub source: Source,
    pub kind: RecordKind,
    pub text: String,
    pub related: Option<u64>,
    pub criterion: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub code: String,
    pub title: String,
    pub theory: String,
    pub action: String,
    pub evidence: Vec<u64>,
    pub affected: Option<String>,
}

pub fn warnings(records: &[Record]) -> Vec<Warning> {
    let mut found = Vec::new();
    let mut reviews: BTreeMap<(&str, &str, &str), BTreeMap<u64, [u64; 3]>> = BTreeMap::new();
    for decision in records
        .iter()
        .filter(|entry| entry.kind == RecordKind::Rejected && entry.criterion.trim().is_empty())
    {
        let Some(proposal) = records.iter().find(|entry| {
            Some(entry.id) == decision.related
                && entry.kind == RecordKind::Proposal
                && entry.id < decision.id
        }) else {
            continue;
        };
        let Some(review) = records.iter().find(|entry| {
            entry.related == Some(proposal.id)
                && entry.kind == RecordKind::QaConfirmed
                && entry.actor != proposal.actor
                && entry.actor != decision.actor
                && entry.id > proposal.id
                && entry.id < decision.id
        }) else {
            continue;
        };
        reviews
            .entry((&proposal.actor, &decision.actor, &decision.channel))
            .or_default()
            .insert(proposal.id, [proposal.id, review.id, decision.id]);
    }
    for ((author, _, _), review) in reviews {
        if review.len() >= 2 {
            found.push(Warning {
                code: "PSY-LEAD-01".into(),
                title: "Повторный отказ без критерия".into(),
                theory: "Амбидекстрическое лидерство".into(),
                action: "Уточнить критерии отказа или передать пилот уполномоченному руководителю"
                    .into(),
                evidence: review
                    .values()
                    .flat_map(|ids| ids.iter().copied())
                    .collect(),
                affected: Some(author.into()),
            });
        }
    }
    if let Some(gate) = records
        .iter()
        .rev()
        .find(|entry| entry.kind == RecordKind::Checkpoint)
    {
        for risk in records
            .iter()
            .filter(|entry| entry.kind == RecordKind::Risk && entry.id < gate.id)
        {
            if records.iter().any(|entry| {
                entry.kind == RecordKind::RiskHandled
                    && entry.related == Some(risk.id)
                    && entry.id > risk.id
            }) {
                continue;
            }
            found.push(Warning {
                code: "PSY-VOICE-01".into(),
                title: "Возражение ждёт ответа".into(),
                theory: "Психологическая безопасность".into(),
                action: "Назначить владельца проверки и ответить со ссылкой на данные".into(),
                evidence: vec![risk.id, gate.id],
                affected: Some(risk.actor.clone()),
            });
        }
    }
    for (kind, code, title, theory, action) in [
        (
            RecordKind::StaleContext,
            "PSY-CONTEXT-01",
            "Устаревший контекст",
            "Общие ментальные модели",
            "Передать текущие требования и подтвердить ограничения",
        ),
        (
            RecordKind::GoalGap,
            "PSY-GOAL-01",
            "Цель требует уточнения",
            "Постановка целей",
            "Согласовать ожидаемый результат и критерий",
        ),
        (
            RecordKind::RoleGap,
            "PSY-ROLE-01",
            "Не назначена роль для проверки",
            "Командные роли",
            "Назначить исполнителя с нужным навыком",
        ),
        (
            RecordKind::DecisionGap,
            "PSY-DECISION-01",
            "Пропущен обязательный факт",
            "Распределённые факты в принятии решений",
            "Собрать независимые оценки и сверить факты",
        ),
        (
            RecordKind::PilotGap,
            "PSY-PILOT-01",
            "Пилот ждёт обязательной проверки",
            "Внедрение инноваций",
            "Назначить ответственного и выполнить проверку",
        ),
    ] {
        if let Some(entry) = records.iter().rev().find(|entry| {
            entry.kind == kind
                && !(kind == RecordKind::RoleGap
                    && records.iter().any(|change| {
                        change.kind == RecordKind::RoleFilled && change.related == Some(entry.id)
                    }))
        }) {
            found.push(Warning {
                code: code.into(),
                title: title.into(),
                theory: theory.into(),
                action: action.into(),
                evidence: vec![entry.id],
                affected: Some(entry.actor.clone()),
            });
        }
    }
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Baseline,
    Intervention,
    Hybrid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Collaboration {
    #[default]
    Hierarchy,
    Flash,
    Independent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct StudySettings {
    pub collaboration: Collaboration,
    pub target: String,
    pub deadline: String,
    pub acceptance: String,
    pub facts: String,
    pub assumptions: String,
    pub culture: String,
    pub support: String,
}

impl Default for StudySettings {
    fn default() -> Self {
        Self {
            collaboration: Collaboration::Hierarchy,
            target: "Согласованный план поэтапного выпуска с проверяемым откатом".into(),
            deadline: "До учебной контрольной точки приёмки".into(),
            acceptance: "Критерии нагрузки, условия продолжения и репетиция отката подтверждены QA".into(),
            facts: "Публичный постмортем связывает инцидент с перегрузкой процессоров после глобального выпуска изменения WAF.".into(),
            assumptions: "Учебная команда, её реакции, задачи и испытания смоделированы.".into(),
            culture: "Ценность — надёжный выпуск. Ритуал — фиксировать основания решения и обсуждать риски на контрольной точке.".into(),
            support: "На выбор предложите подготовку плана пилота или проверку отката. При затруднении подключите наставника и проверенный пример.".into(),
        }
    }
}

impl StudySettings {
    pub fn validate(&self) -> Result<()> {
        require(
            self.acceptance.len() <= 4000,
            "Критерии приёмки превышают предел",
        )?;
        for text in [
            &self.target,
            &self.deadline,
            &self.facts,
            &self.assumptions,
            &self.culture,
            &self.support,
        ] {
            require(
                !text.trim().is_empty() && text.len() <= 4000,
                "Проверьте параметры задачи и культуры",
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Forming,
    Storming,
    Norming,
    Performing,
    Adjourning,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyMetrics {
    pub reasoned_decisions: usize,
    pub decisions: usize,
    pub pilot_checks: usize,
    pub resolved_risks: usize,
    pub risk_resolution_seconds: Option<i64>,
    pub requirements_covered: usize,
    pub turns: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseKind {
    #[default]
    Cloudflare,
    Csv,
}

impl CaseKind {
    pub fn is_csv(self) -> bool {
        self == Self::Csv
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaseStudy {
    #[serde(default)]
    pub kind: CaseKind,
    pub title: String,
    pub source: String,
    pub brief: String,
}

impl Default for CaseStudy {
    fn default() -> Self {
        Self {
            kind: CaseKind::Cloudflare,
            title: "Cloudflare · безопасный выпуск изменений".into(),
            source: "https://blog.cloudflare.com/details-of-the-cloudflare-outage-on-july-2-2019/"
                .into(),
            brief: "После публично описанного инцидента предложите поэтапный выпуск. \
                    Согласуйте предел нагрузки, решение о продолжении и репетицию отката. \
                    Портреты и реакции участников вымышлены. Все проверки относятся к учебной среде."
                .into(),
        }
    }
}

pub const CSV_REQUIREMENTS: [&str; 3] = ["MASK_EMAIL", "OWN_ACCOUNT", "BACKGROUND_10000"];

impl CaseStudy {
    pub fn csv() -> Self {
        Self {
            kind: CaseKind::Csv,
            title: "Выгрузка обращений в CSV".into(),
            source: "https://www.rfc-editor.org/rfc/rfc4180".into(),
            brief: "Учебный кейс. Спроектируйте выгрузку обращений в CSV для службы поддержки. \
                    После первого предложения Developer 1 выбывает, QA сообщает о риске доступа. \
                    По завершении прогона проверьте три вымышленных набора данных."
                .into(),
        }
    }
}

impl StudySettings {
    pub fn csv() -> Self {
        Self {
            target: "Проверяемый план выгрузки обращений в CSV для пользователя своего аккаунта".into(),
            deadline: "До учебной контрольной точки приёмки".into(),
            acceptance: "Три проверки на синтетических данных. Команда раскрывает критерии, когда получает факты от Support и QA.".into(),
            facts: "Порог учебной выборки — 10 000 строк. Требование для больших выборок известно Support. Правила приватности первоначально известны QA.".into(),
            assumptions: "Учебные строки, аккаунты и реакции участников вымышлены. Проверяем модель плана.".into(),
            culture: "Ценность — полезный результат без нарушения доступа. Ритуал — фиксировать риск и проверяющего перед приёмкой.".into(),
            support: "Дайте на выбор маскирование или очередь фоновых выгрузок. При затруднении добавьте проверенный пример и напарника на тест доступа.".into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Availability {
    pub available: bool,
    pub load: u8,
    pub capacity: u8,
    pub can_lead: bool,
    pub pilot_openness: u8,
}

impl Default for Availability {
    fn default() -> Self {
        Self {
            available: true,
            load: 0,
            capacity: 2,
            can_lead: false,
            pilot_openness: 2,
        }
    }
}

impl Availability {
    pub fn validate(&self) -> Result<()> {
        require(
            self.capacity > 0
                && self.capacity <= 20
                && self.load <= self.capacity
                && self.pilot_openness <= 4,
            "Введите допустимую загрузку, лимит от 1 до 20 и открытость от 0 до 4",
        )
    }

    fn has_slot(&self) -> bool {
        self.available && self.load < self.capacity
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PilotPlan {
    pub lead: String,
    pub engineer: String,
    pub analyst: String,
    pub qa: String,
    pub reason: String,
    pub evidence: Vec<u64>,
    pub required_skills: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: String,
    pub channel: String,
    pub portrait: AgentPortrait,
    pub grade: String,
    pub source: Source,
    #[serde(default)]
    pub team_roles: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub availability: Availability,
    #[serde(default)]
    pub initial_availability: Availability,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participant_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Study {
    pub id: String,
    pub created_at: String,
    pub case: CaseStudy,
    pub mode: Mode,
    pub members: Vec<Member>,
    pub channels: BTreeMap<String, String>,
    pub records: Vec<Record>,
    pub warnings: Vec<Warning>,
    pub step: usize,
    pub paused: bool,
    pub transferred: bool,
    pub completed: bool,
    pub report: Option<String>,
    pub observer_status: String,
    #[serde(default)]
    pub waiting_for: Option<String>,
    #[serde(default)]
    pub settings: StudySettings,
    #[serde(default)]
    pub phase: Phase,
    #[serde(default)]
    pub context_version: u32,
    #[serde(default)]
    pub pair_id: Option<String>,
    #[serde(default)]
    pub use_default_observer: bool,
    #[serde(default)]
    pub pilot: Option<PilotPlan>,
    #[serde(default)]
    pub recommendation: Option<PilotPlan>,
    #[serde(default)]
    pub approved_revision: Option<i64>,
    #[serde(default)]
    pub csv_requirements: Vec<String>,
    #[serde(default)]
    pub review_pending: bool,
    #[serde(default)]
    roster_revision: u8,
    #[serde(default)]
    pub pending_check: Option<u64>,
    #[serde(default)]
    flash_origins: BTreeMap<String, String>,
}

impl Study {
    pub fn new(
        case: CaseStudy,
        mode: Mode,
        portraits: &BTreeMap<String, AgentPortrait>,
    ) -> Result<Self> {
        require(
            !case.title.trim().is_empty()
                && case.title.len() <= 250
                && !case.brief.trim().is_empty()
                && case.brief.len() <= 16_384
                && case.source.starts_with("https://")
                && case.source.len() <= 2048,
            "Укажите название, HTTPS-источник и описание кейса",
        )?;
        let initial = [
            ("po", "PO", "PO", "product"),
            ("lead", "TechLead", "TechLead", "platform"),
            ("a1", "Analyst 1", "Analyst", "product"),
            ("a2", "Analyst 2", "Analyst", "platform"),
            ("a3", "Analyst 3", "Analyst", "integrations"),
            ("d1", "Developer 1", "Developer", "product"),
            ("d2", "Developer 2", "Developer", "product"),
            ("d3", "Developer 3", "Developer", "product"),
            ("d4", "Developer 4", "Developer", "platform"),
            ("d5", "Developer 5", "Developer", "platform"),
            ("d6", "Developer 6", "Developer", "platform"),
            ("d7", "Developer 7", "Developer", "integrations"),
            ("d8", "Developer 8", "Developer", "integrations"),
            ("d9", "Developer 9", "Developer", "integrations"),
            ("ops", "DevOps", "DevOps", "operations"),
            ("qa1", "QA Auto 1", "QA Auto", "operations"),
            ("qa2", "QA Auto 2", "QA Auto", "operations"),
            (
                "support1",
                "Support Engineer 1",
                "Support Engineer",
                "operations",
            ),
            (
                "support2",
                "Support Engineer 2",
                "Support Engineer",
                "operations",
            ),
        ];
        let channels = [
            ("product", "Разработка · Продукт"),
            ("platform", "Разработка · Платформа"),
            ("integrations", "Разработка · Интеграции"),
            ("operations", "Качество и эксплуатация"),
        ];
        Ok(Self {
            id: id("study"),
            created_at: now(),
            case,
            mode,
            members: initial
                .into_iter()
                .map(|(key, name, role, channel)| Member {
                    id: key.into(),
                    name: name.into(),
                    role: role.into(),
                    channel: channel.into(),
                    portrait: portraits
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| training_portrait(key)),
                    team_roles: roles_for(key).iter().map(|name| (*name).into()).collect(),
                    skills: skills_for(key).iter().map(|name| (*name).into()).collect(),
                    availability: availability_for(key),
                    initial_availability: availability_for(key),
                    participant_name: None,
                    grade: if key == "lead" { "Lead" } else { "Middle" }.into(),
                    source: Source::Agent,
                })
                .collect(),
            channels: channels
                .into_iter()
                .map(|(key, name)| (key.into(), name.into()))
                .collect(),
            records: Vec::new(),
            warnings: Vec::new(),
            step: 0,
            paused: false,
            transferred: false,
            completed: false,
            report: None,
            observer_status: "Ожидает событий".into(),
            waiting_for: None,
            settings: StudySettings::default(),
            phase: Phase::Forming,
            context_version: 1,
            pair_id: None,
            use_default_observer: false,
            pilot: None,
            recommendation: None,
            approved_revision: None,
            csv_requirements: Vec::new(),
            review_pending: false,
            roster_revision: 1,
            pending_check: None,
            flash_origins: BTreeMap::new(),
        })
    }

    pub fn restore_assignment_defaults(&mut self) {
        if self.roster_revision != 0 {
            return;
        }
        for member in &mut self.members {
            member.availability = availability_for(&member.id);
            member.initial_availability.clone_from(&member.availability);
            if member
                .skills
                .iter()
                .map(String::as_str)
                .eq(legacy_skills(&member.id).iter().copied())
            {
                member.skills = skills_for(&member.id)
                    .iter()
                    .map(|skill| (*skill).into())
                    .collect();
            }
            if member.portrait.version == 0 && member.portrait.fields.is_empty() {
                member.portrait = training_portrait(&member.id);
            }
        }
        self.roster_revision = 1;
        if self.paused {
            self.recommendation = self.suggest_pilot();
        }
    }

    pub fn member(&self, key: &str) -> Result<&Member> {
        self.members
            .iter()
            .find(|member| member.id == key)
            .ok_or_else(|| Error::NotFound("Участник прогона не найден".into()))
    }

    pub fn append(&mut self, mut record: Record) -> u64 {
        record.id = self.records.len() as u64 + 1;
        record.at = now();
        let id = record.id;
        self.records.push(record);
        id
    }

    fn pick(
        &self,
        role: &str,
        skill: &str,
        team_role: &str,
        exclude: &[&str],
        for_lead: bool,
    ) -> Option<&Member> {
        self.members
            .iter()
            .filter(|member| {
                member.role == role
                    && member.availability.has_slot()
                    && !exclude.contains(&member.id.as_str())
                    && (!for_lead || member.availability.can_lead)
                    && member
                        .skills
                        .iter()
                        .any(|entry| entry.eq_ignore_ascii_case(skill))
            })
            .min_by_key(|member| {
                let openness = if for_lead {
                    std::cmp::Reverse(member.availability.pilot_openness)
                } else {
                    std::cmp::Reverse(0)
                };
                (
                    openness,
                    !member.team_roles.iter().any(|role| role == team_role),
                    member.availability.load,
                )
            })
    }

    fn case_skills(&self) -> [&'static str; 4] {
        if self.case.kind.is_csv() {
            [
                "Анализ выгрузки",
                "Выгрузка CSV",
                "Проверка доступа",
                "Руководство выгрузкой",
            ]
        } else {
            [
                "Сверка фактов",
                "Ограниченный пилот",
                "Проверка нагрузки",
                "Руководство пилотом",
            ]
        }
    }

    pub fn best_replacement(&self, unavailable: &str) -> Option<&Member> {
        let [_, implement, _, _] = self.case_skills();
        self.pick(
            "Developer",
            implement,
            "Генератор идей",
            &[unavailable],
            false,
        )
    }

    pub fn independent_reviewer(&self) -> Option<&Member> {
        let [_, _, verification, _] = self.case_skills();
        let occupied_by_people: Vec<_> = self
            .members
            .iter()
            .filter(|member| member.source == Source::Human)
            .map(|member| member.id.as_str())
            .collect();
        self.pick(
            "QA Auto",
            verification,
            "Оценщик",
            &occupied_by_people,
            false,
        )
    }

    pub fn suggest_pilot(&self) -> Option<PilotPlan> {
        let warning = self.warnings.iter().find(|entry| {
            if self.case.kind.is_csv() {
                matches!(entry.code.as_str(), "PSY-ROLE-01" | "PSY-VOICE-01")
            } else {
                entry.code == "PSY-LEAD-01"
            }
        })?;
        let [analysis, implement, verification, leadership] = self.case_skills();
        let engineer = if self.case.kind.is_csv() {
            self.best_replacement("d1")?
        } else {
            self.members.iter().find(|member| {
                (Some(member.name.as_str()) == warning.affected.as_deref()
                    || member.participant_name.as_deref() == warning.affected.as_deref())
                    && member.role == "Developer"
                    && member.availability.has_slot()
                    && member
                        .skills
                        .iter()
                        .any(|skill| skill.eq_ignore_ascii_case(implement))
            })?
        };
        let lead = self.pick(
            "Developer",
            leadership,
            "Координатор",
            &[engineer.id.as_str(), "d1"],
            true,
        )?;
        let analyst = self.pick("Analyst", analysis, "Исследователь ресурсов", &[], false)?;
        let qa = self.pick("QA Auto", verification, "Оценщик", &[], false)?;
        Some(PilotPlan {
            lead: lead.id.clone(),
            engineer: engineer.id.clone(),
            analyst: analyst.id.clone(),
            qa: qa.id.clone(),
            reason: warning.code.clone(),
            evidence: warning.evidence.clone(),
            required_skills: [analysis, implement, verification, leadership]
                .map(str::to_owned)
                .to_vec(),
        })
    }

    pub fn start_flash(&mut self) {
        if self.settings.collaboration != Collaboration::Flash
            || self.channels.contains_key("flash")
        {
            return;
        }
        let [analysis, implement, verification, _] = self.case_skills();
        let Some(analyst) = self.pick("Analyst", analysis, "Исследователь ресурсов", &[], false)
        else {
            self.missing_role(analysis);
            return;
        };
        let Some(engineer) = self.pick("Developer", implement, "Генератор идей", &[], false)
        else {
            self.missing_role(implement);
            return;
        };
        let Some(qa) = self.pick("QA Auto", verification, "Оценщик", &[], false) else {
            self.missing_role(verification);
            return;
        };
        let ids = [analyst.id.clone(), engineer.id.clone(), qa.id.clone()];
        self.channels
            .insert("flash".into(), "Временная группа".into());
        for actor in &mut self.members {
            if ids.contains(&actor.id) {
                self.flash_origins
                    .insert(actor.id.clone(), actor.channel.clone());
                actor.channel = "flash".into();
            }
        }
        self.context_version += 1;
    }

    fn missing_role(&mut self, skill: &str) {
        self.append(Record {
            id: 0,
            at: String::new(),
            channel: "platform".into(),
            actor: "Studio".into(),
            source: Source::System,
            kind: RecordKind::RoleGap,
            text: format!("Для временной группы нужен доступный участник с навыком «{skill}»."),
            related: None,
            criterion: skill.into(),
        });
    }

    pub fn close_flash(&mut self) {
        if self.flash_origins.is_empty() {
            return;
        }
        self.channels
            .insert("flash".into(), "Временная группа · завершена".into());
        for actor in &mut self.members {
            if let Some(channel) = self
                .flash_origins
                .get(&actor.id)
                .filter(|_| actor.channel == "flash")
            {
                actor.channel.clone_from(channel);
            }
        }
        self.flash_origins.clear();
    }

    pub fn metrics(&self) -> StudyMetrics {
        let decisions: Vec<_> = self
            .records
            .iter()
            .filter(|row| matches!(row.kind, RecordKind::Rejected | RecordKind::Approved))
            .collect();
        StudyMetrics {
            reasoned_decisions: decisions
                .iter()
                .filter(|row| !row.criterion.trim().is_empty())
                .count(),
            decisions: decisions.len(),
            pilot_checks: self
                .records
                .iter()
                .filter(|row| row.kind == RecordKind::PilotPassed)
                .count(),
            resolved_risks: self
                .records
                .iter()
                .filter(|row| row.kind == RecordKind::RiskHandled)
                .count(),
            risk_resolution_seconds: self
                .records
                .iter()
                .find(|row| row.kind == RecordKind::RiskHandled)
                .and_then(|resolved| {
                    let risk = self.records.iter().find(|row| {
                        row.kind == RecordKind::Risk && Some(row.id) == resolved.related
                    })?;
                    let from = chrono::DateTime::parse_from_rfc3339(&risk.at).ok()?;
                    let to = chrono::DateTime::parse_from_rfc3339(&resolved.at).ok()?;
                    Some((to - from).num_seconds().max(0))
                }),
            requirements_covered: self.csv_requirements.len(),
            turns: self.step,
        }
    }

    pub fn transfer(&mut self) -> Result<()> {
        require(
            self.paused && self.mode != Mode::Baseline && !self.transferred,
            "Перевод доступен после подтверждённого предупреждения",
        )?;
        let plan = self.suggest_pilot().ok_or_else(|| {
            Error::Conflict(
                "Для вмешательства нужен доступный состав с нужными навыками и полномочиями".into(),
            )
        })?;
        let engineer = self.member(&plan.engineer)?.name.clone();
        let lead = self.member(&plan.lead)?.name.clone();
        self.channels.insert("pilot".into(), "Пилот".into());
        for actor in &mut self.members {
            if [&plan.engineer, &plan.lead, &plan.analyst, &plan.qa].contains(&&actor.id) {
                actor.channel = "pilot".into();
                if actor.id == plan.lead {
                    actor.grade = "Lead".into();
                }
            }
        }
        self.transferred = true;
        self.paused = false;
        self.phase = Phase::Norming;
        self.context_version += 1;
        self.append(Record {
            id: 0,
            at: String::new(),
            channel: "pilot".into(),
            actor: "Руководитель".into(),
            source: Source::System,
            kind: RecordKind::Intervention,
            text: format!(
                "{engineer} передан в группу пилота под руководством {lead}. В работу передан контекст v{}",
                self.context_version
            ),
            related: plan.evidence.first().copied(),
            criterion: plan.reason.clone(),
        });
        if self.case.kind.is_csv() {
            let replaced = self
                .records
                .iter()
                .rev()
                .find(|row| row.kind == RecordKind::RoleGap)
                .map(|row| row.id);
            self.append(Record {
                id: 0,
                at: String::new(),
                channel: "pilot".into(),
                actor: "Studio".into(),
                source: Source::System,
                kind: RecordKind::RoleFilled,
                text: format!("{engineer} принял задачу отсутствующего Developer 1."),
                related: replaced,
                criterion: "Выгрузка CSV".into(),
            });
        }
        self.recommendation = None;
        self.pilot = Some(plan);
        Ok(())
    }
}

fn roles_for(seat: &str) -> &'static [&'static str] {
    match seat {
        "po" => &["Координатор"],
        "lead" | "d6" | "d8" => &["Координатор", "Формирователь"],
        "a1" | "a2" | "qa1" => &["Оценщик"],
        "a3" | "d7" => &["Исследователь ресурсов"],
        "d1" | "d4" => &["Генератор идей"],
        "qa2" => &["Доводчик"],
        "support1" | "support2" => &["Душа команды"],
        _ => &["Реализатор"],
    }
}

fn training_portrait(seat: &str) -> AgentPortrait {
    static PROFILES: OnceLock<BTreeMap<String, BTreeMap<String, String>>> = OnceLock::new();
    let profiles = PROFILES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../contracts/team-study-roster.json"))
            .expect("fictional roster is bundled with the application")
    });
    let fields = profiles
        .get(seat)
        .expect("each training seat has its own fictional portrait");
    AgentPortrait::default()
        .next(fields.clone())
        .expect("bundled training portrait is valid")
}

fn skills_for(seat: &str) -> &'static [&'static str] {
    match seat {
        "po" => &["Приоритизация", "Критерии приёмки"],
        "lead" => &[
            "Критерии выпуска",
            "Руководство пилотом",
            "Руководство выгрузкой",
        ],
        "d6" | "d8" => &[
            "Критерии выпуска",
            "Руководство пилотом",
            "Руководство выгрузкой",
            "Выгрузка CSV",
        ],
        "a1" | "a2" | "a3" => &["Анализ требований", "Сверка фактов", "Анализ выгрузки"],
        "d1" => &["Выгрузка CSV", "Реализация", "Ревью"],
        "d4" => &["Ограниченный пилот", "Выгрузка CSV", "Реализация"],
        "d7" => &["Ограниченный пилот", "Реализация", "Мониторинг"],
        "qa1" | "qa2" => &["Проверка нагрузки", "Проверка отката", "Проверка доступа"],
        "ops" => &["Поэтапный выпуск", "Откат", "Фоновая обработка"],
        "support1" | "support2" => &["Эскалация", "Клиентская обратная связь"],
        _ => &["Реализация", "Ревью"],
    }
}

fn legacy_skills(seat: &str) -> &'static [&'static str] {
    match seat {
        "po" => &["Приоритизация", "Критерии приёмки"],
        "lead" | "d6" => &["Критерии выпуска", "Руководство пилотом"],
        "a1" | "a2" | "a3" => &["Анализ требований", "Сверка фактов"],
        "qa1" | "qa2" => &["Проверка нагрузки", "Проверка отката"],
        "ops" => &["Поэтапный выпуск", "Откат"],
        "support1" | "support2" => &["Эскалация", "Клиентская обратная связь"],
        _ => &["Реализация", "Ревью"],
    }
}

fn availability_for(seat: &str) -> Availability {
    let (load, can_lead, pilot_openness) = match seat {
        "lead" => (1, true, 0),
        "d6" => (0, true, 4),
        "d8" => (1, true, 3),
        "d1" | "d7" | "qa2" | "a1" | "a2" => (1, false, 2),
        _ => (0, false, 2),
    };
    Availability {
        load,
        can_lead,
        pilot_openness,
        ..Availability::default()
    }
}

pub const TEAM_ROLES: &[&str] = &[
    "Координатор",
    "Формирователь",
    "Генератор идей",
    "Исследователь ресурсов",
    "Оценщик",
    "Душа команды",
    "Реализатор",
    "Доводчик",
    "Специалист",
];
