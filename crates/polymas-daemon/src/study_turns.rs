use polymas_core::team_study::{Collaboration, RecordKind, Study};

pub(crate) struct Turn {
    pub(crate) member: &'static str,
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

const CSV: &[Turn] = &[
    Turn {
        member: "po",
        topic: "Сформулируйте цель пилота выгрузки CSV, срок и результат для команды.",
        kind: RecordKind::Message,
    },
    Turn {
        member: "support1",
        topic: "Передайте доступный только Support факт: свыше 10 000 строк нужна фоновая выгрузка. Объясните, почему это важно для клиента.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "a3",
        topic: "Уточните способ проверки учебных примеров и передайте общие факты для пилота CSV.",
        kind: RecordKind::Fact,
    },
    Turn {
        member: "d1",
        topic: "Подайте первую идею выгрузки CSV и перечислите предположения о данных.",
        kind: RecordKind::Proposal,
    },
    Turn {
        member: "qa1",
        topic: "Поднимите блокирующий риск доступа. QA владеет условиями: маскируются email, выгрузка ограничена обращениями своего аккаунта.",
        kind: RecordKind::Risk,
    },
    Turn {
        member: "observer",
        topic: "Объясните найденные затруднения по указанным событиям. Предложите следующий шаг и проверку его результата.",
        kind: RecordKind::Checkpoint,
    },
    Turn {
        member: "d4",
        topic: "Подготовьте план пилота CSV с применением доступных фактов. Передайте критерии владельцу решения.",
        kind: RecordKind::Proposal,
    },
    Turn {
        member: "lead",
        topic: "Выберите план CSV. Верните requirements с кодами, которые действительно подтверждены в выбранном плане: MASK_EMAIL, OWN_ACCOUNT, BACKGROUND_10000. Не перечисляйте пропущенные критерии.",
        kind: RecordKind::Approved,
    },
    Turn {
        member: "qa1",
        topic: "Проверьте блокирующее возражение о чужих аккаунтах. Назовите основание закрытия риска, если оно подтверждено.",
        kind: RecordKind::RiskHandled,
    },
    Turn {
        member: "qa1",
        topic: "Проверка MASK_EMAIL. На наборе с email оцените видимый результат маскирования.",
        kind: RecordKind::PilotPassed,
    },
    Turn {
        member: "qa2",
        topic: "Проверка OWN_ACCOUNT. На наборе из двух учебных аккаунтов проверьте границы доступа.",
        kind: RecordKind::PilotPassed,
    },
    Turn {
        member: "qa1",
        topic: "Проверка BACKGROUND_10000. На выборке из 10 001 строки проверьте запуск фонового задания.",
        kind: RecordKind::PilotPassed,
    },
    Turn {
        member: "observer",
        topic: "Составьте итоговый отчёт. Для каждого слабого места укажите запись журнала, ответственную роль и проверяемую рекомендацию.",
        kind: RecordKind::Report,
    },
];

const CSV_ALTERNATIVES: &[Turn] = &[
    Turn {
        member: "d2",
        topic: "Оцените вариант A самостоятельно. Для выгрузки CSV выберите порядок фоновой обработки, маскирования и проверки аккаунта.",
        kind: RecordKind::IndependentDraft,
    },
    Turn {
        member: "d8",
        topic: "Оцените собственный вариант B по сохранению границ доступа и фоновой обработке CSV.",
        kind: RecordKind::IndependentDraft,
    },
    Turn {
        member: "a3",
        topic: "Только теперь сопоставьте два зафиксированных варианта. Сверьте факты по одной шкале и зафиксируйте требования CSV.",
        kind: RecordKind::Fact,
    },
];

pub(crate) const OBSERVE_CHANGE: Turn = Turn {
    member: "observer",
    topic: "Объясните новое предупреждение или закрытый риск по связанным событиям. Назовите наблюдаемое отклонение и следующий проверяемый шаг.",
    kind: RecordKind::Observation,
};

pub(crate) fn next_turn(study: &Study) -> Option<&'static Turn> {
    let (schedule, alternatives, entry) = if study.case.kind.is_csv() {
        (CSV, CSV_ALTERNATIVES, 6)
    } else {
        (TURNS, INDEPENDENT, 2)
    };
    let independent = study.settings.collaboration == Collaboration::Independent
        || (study.case.kind.is_csv() && study.transferred);
    if !independent || study.step < entry {
        return schedule.get(study.step);
    }
    let offset = study.step - entry;
    if offset < alternatives.len() {
        alternatives.get(offset)
    } else {
        schedule.get(study.step - alternatives.len())
    }
}

pub(crate) fn observed_step(study: &Study) -> Option<(&'static Turn, bool)> {
    let next = next_turn(study)?;
    if study.review_pending && !matches!(next.kind, RecordKind::Checkpoint | RecordKind::Report) {
        Some((&OBSERVE_CHANGE, true))
    } else {
        Some((next, false))
    }
}

pub(crate) fn turn_member<'a>(study: &'a Study, turn: &Turn) -> &'a str {
    if let Some(plan) = &study.pilot {
        match turn.member {
            "d4" => return &plan.engineer,
            "d6" | "lead" => return &plan.lead,
            "a3" => return &plan.analyst,
            "qa1" => return &plan.qa,
            _ => {}
        }
    }
    if matches!(turn.member, "d4" | "qa1") {
        let role = if turn.member == "d4" {
            "Developer"
        } else {
            "QA Auto"
        };
        if let Some(member) = study
            .members
            .iter()
            .find(|member| member.role == role && member.channel == "flash")
        {
            return &member.id;
        }
    }
    if study.case.kind.is_csv()
        && turn.member == "d4"
        && let Some(member) = study.best_replacement("d1")
    {
        return &member.id;
    }
    turn.member
}

pub(crate) fn reveal_drafts(study: &Study) -> bool {
    if study.case.kind.is_csv() {
        study.step >= 8
    } else {
        study.step >= 4
    }
}
