use polymas_core::{
    error::{Error, Result, require},
    team_study::Study,
};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

pub async fn render(study: &Study, counterpart: Option<&Study>) -> Result<Vec<u8>> {
    let program = std::env::var_os("POLYMAS_PYTHON")
        .unwrap_or_else(|| if cfg!(windows) { "python" } else { "python3" }.into());
    let mut command = tokio::process::Command::new(program);
    command
        .args(["-c", include_str!("../../../scripts/render_team_report.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|error| {
        Error::Runtime(format!(
            "Требуется Python с ReportLab и шрифтом для PDF: {error}"
        ))
    })?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| Error::Runtime("Нет канала генератора PDF".into()))?;
    let input = serde_json::to_vec(&serde_json::json!({
        "study": study,
        "metrics": study.metrics(),
        "comparison": counterpart.map(|pair| serde_json::json!({
            "id": pair.id,
            "mode": pair.mode,
            "metrics": pair.metrics(),
        }))
    }))?;
    let output = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let writer = async move {
            stdin.write_all(&input).await?;
            stdin.shutdown().await
        };
        let (_, output) = tokio::try_join!(writer, child.wait_with_output())?;
        Ok::<_, std::io::Error>(output)
    })
    .await
    .map_err(|_| Error::Timeout("Истёк срок генерации PDF".into()))??;
    require(
        output.status.success()
            && output.stdout.starts_with(b"%PDF")
            && output.stdout.len() <= 2 * 1024 * 1024,
        "Генератор PDF не вернул документ. Проверьте ReportLab и шрифт",
    )?;
    Ok(output.stdout)
}
