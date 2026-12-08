use crate::{
    error::{Error, Result, require},
    portrait::AgentPortrait,
    registry::{id, now},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
        if let Some(entry) = records.iter().rev().find(|entry| entry.kind == kind) {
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
        for text in [
            &self.target,
            &self.deadline,
            &self.acceptance,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaseStudy {
    pub title: String,
    pub source: String,
    pub brief: String,
}

impl Default for CaseStudy {
    fn default() -> Self {
        Self {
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
            flash_origins: BTreeMap::new(),
        })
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

    pub fn start_flash(&mut self) {
        if self.settings.collaboration != Collaboration::Flash
            || self.channels.contains_key("flash")
        {
            return;
        }
        self.channels
            .insert("flash".into(), "Временная группа".into());
        for actor in &mut self.members {
            if matches!(actor.id.as_str(), "a3" | "d4" | "qa1") {
                self.flash_origins
                    .insert(actor.id.clone(), actor.channel.clone());
                actor.channel = "flash".into();
            }
        }
        self.context_version += 1;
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
        }
    }

    pub fn transfer(&mut self) -> Result<()> {
        require(
            self.paused
                && self.mode != Mode::Baseline
                && !self.transferred
                && self
                    .warnings
                    .iter()
                    .any(|warning| warning.code == "PSY-LEAD-01"),
            "Перевод доступен после подтверждённого предупреждения",
        )?;
        self.channels.insert("pilot".into(), "Пилот".into());
        for actor in &mut self.members {
            if matches!(actor.id.as_str(), "d4" | "d6" | "qa1") {
                actor.channel = "pilot".into();
                if actor.id == "d6" {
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
                "Developer 4 передан в группу пилота под руководством Developer 6. В работу передан контекст v{}",
                self.context_version
            ),
            related: None,
            criterion: "PSY-LEAD-01".into(),
        });
        Ok(())
    }
}

fn roles_for(seat: &str) -> &'static [&'static str] {
    match seat {
        "po" => &["Координатор"],
        "lead" | "d6" => &["Координатор", "Формирователь"],
        "a1" | "a2" | "qa1" => &["Оценщик"],
        "a3" | "d7" => &["Исследователь ресурсов"],
        "d1" | "d4" => &["Генератор идей"],
        "qa2" => &["Доводчик"],
        "support1" | "support2" => &["Душа команды"],
        _ => &["Реализатор"],
    }
}

fn training_portrait(seat: &str) -> AgentPortrait {
    let details = match seat {
        "lead" => {
            "Предпочитает привычное согласование и проверенный порядок работы. В условиях срока склонен коротко отвергать незнакомые варианты. При наличии явного обязательного критерия приводит его."
        }
        "d4" => {
            "Нужны автономия, конкретная цель и обратная связь. Под давлением предлагает уменьшить масштаб риска и разбить эксперимент на обратимые этапы."
        }
        "d6" => {
            "Опыт ограниченных выпусков. Готов принять роль руководителя пилота и рассмотреть небольшую проверяемую инициативу при согласованных критериях и обратимом откате."
        }
        "qa1" => {
            "Отделяет мнение от воспроизводимой проверки. Если есть блокирующий риск, явно формулирует критерий."
        }
        _ => return AgentPortrait::default(),
    };
    AgentPortrait::default()
        .next(BTreeMap::from([("notes".into(), details.into())]))
        .expect("bundled training portrait is valid")
}

fn skills_for(seat: &str) -> &'static [&'static str] {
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
