use polymas_core::{
    codex::{CodexRequest, CodexResult},
    error::{Error, Result},
    process::ProcessEvent,
};
use polymas_daemon::runtime::{Execution, Executor};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

pub struct DemoExecutor;

impl Executor for DemoExecutor {
    fn execute(
        &self,
        request: CodexRequest,
        _events: mpsc::Sender<ProcessEvent>,
        cancelled: watch::Receiver<bool>,
    ) -> Execution {
        Box::pin(async move {
            if *cancelled.borrow() {
                return Err(Error::Cancelled("Учебный ход отменён".into()));
            }
            Ok(CodexResult {
                session_id: uuid::Uuid::new_v4().to_string(),
                pid: std::process::id(),
                output: reply(&request)?.to_string(),
                usage: None,
            })
        })
    }
}

fn reply(request: &CodexRequest) -> Result<Value> {
    let prompt = &request.prompt;
    if prompt.starts_with("Учебная независимая проверка PolyMAS.") {
        return Ok(json!({
            "message":"Учебная проверка завершена. QA сверил связанное предложение с условиями допуска.",
            "confirmed":true, "criterion":"УЧЕБНАЯ СВЕРКА QA"
        }));
    }
    if !prompt.starts_with("Учебное моделирование PolyMAS.") {
        return Err(Error::Denied(
            "Учебный исполнитель принимает только сценарии команды".into(),
        ));
    }
    let topic = prompt
        .lines()
        .find_map(|line| line.strip_prefix("Ход: "))
        .unwrap_or_default();
    let csv = prompt.contains("\"kind\":\"csv\"");
    let adjusted = prompt.contains("\"kind\":\"intervention\"")
        && prompt.contains("\"channel\":\"pilot\"");
    if topic.starts_with("Выберите план CSV.") {
        let requirements = if adjusted {
            vec!["MASK_EMAIL", "OWN_ACCOUNT", "BACKGROUND_10000"]
        } else {
            vec!["BACKGROUND_10000"]
        };
        return Ok(json!({
            "message":if adjusted {
                "Согласована выгрузка с фоновой очередью, маскированием email и ограничением своим аккаунтом."
            } else {
                "В штатном ходе подтверждена фоновая очередь. Ограничения на доступ и маскирование ещё требуют решения."
            },
            "confirmed":true, "criterion":"Учтённые условия выгрузки", "requirements":requirements
        }));
    }
    if topic.starts_with("Проверьте блокирующее возражение") {
        return Ok(json!({
            "message":if adjusted { "Негативный пример подтверждает изоляцию аккаунтов." } else {
                "План пока не ограничивает записи своим аккаунтом. Риск открыт."
            },
            "confirmed":adjusted, "criterion":if adjusted {"OWN_ACCOUNT"} else {""}
        }));
    }
    if topic.starts_with("Поднимите блокирующий риск") {
        return Ok(json!({
            "message":"Файл может содержать записи из чужого аккаунта или немаскированные email.",
            "confirmed":false, "criterion":"OWN_ACCOUNT"
        }));
    }
    if let Some(check) = topic.strip_prefix("Проверка ") {
        return Ok(json!({
            "message":"На учебном примере проверен заявленный критерий.",
            "confirmed":true,
            "criterion":check.split('.').next().unwrap_or(check)
        }));
    }
    if topic.starts_with("Дайте решение по предложению")
        || topic.starts_with("Зафиксируйте второе решение")
    {
        let conservative = request
            .developer_instructions
            .as_ref()
            .is_some_and(|text| text.to_lowercase().contains("консерватив"));
        return Ok(json!({
            "message":if conservative {
                "Продолжаю привычный порядок релиза. Дополнительный критерий отказа пока не сформулирован."
            } else {
                "Поддерживаю проверяемый пилот с малой областью риска и условием отката."
            },
            "confirmed":!conservative, "criterion":if conservative {""} else {"Обратимость пилота"}
        }));
    }
    let message = if topic.contains("итоговый отчёт") {
        if csv {
            "Сверены модель выгрузки, решения по доступу и результаты трёх синтетических примеров. Ответственные и события приведены в журнале."
        } else {
            "В отчёте сопоставлены проверка нагрузки, поэтапный выпуск и откат. QA проверяет критерии, согласующий привязывает решение к событиям."
        }
    } else if topic.starts_with("Передайте доступный только Support факт")
    {
        "Support передаёт ограничение. Для выгрузок свыше 10 000 строк нужна фоновая очередь."
    } else if topic.starts_with("Объясните") {
        "Объяснение относится к событиям, указанным в карточках предупреждений. Следующий шаг — сверить проверку, владельца и ограничение."
    } else if topic.starts_with("Только теперь сопоставьте") {
        "Два независимых варианта сопоставлены по доступу, обратимости и стоимости внедрения."
    } else if topic.starts_with("Предложите обратимый") || topic.starts_with("Подайте доработанный")
    {
        "Предлагаю малую выборку, численный порог нагрузки и репетицию отката перед расширением."
    } else if topic.starts_with("Независимо проверяйте")
        || topic.starts_with("Независимо проверьте доработку")
    {
        "План включает отдельную проверку нагрузки, наблюдение и критерий отката."
    } else {
        topic
    };
    Ok(json!({"message":message,"confirmed":topic.starts_with("Независимо"),"criterion":""}))
}
