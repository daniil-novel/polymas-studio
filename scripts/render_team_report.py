"""Render the saved PolyMAS study with a Unicode font."""
import html
import io
import json
import os
from pathlib import Path
import sys

from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.platypus import Paragraph, SimpleDocTemplate


def render(study, metrics, comparison):
    paths = (os.environ.get("POLYMAS_REPORT_FONT"),
             "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
             r"C:\Windows\Fonts\arial.ttf",
             "/System/Library/Fonts/Supplemental/Arial.ttf")
    font = next((path for path in paths if path and Path(path).is_file()), None)
    if font is None:
        raise RuntimeError("Установите DejaVu Sans или задайте POLYMAS_REPORT_FONT")
    pdfmetrics.registerFont(TTFont("TeamReport", font))
    body = ParagraphStyle("Body", fontName="TeamReport", fontSize=9, leading=14, spaceAfter=7)
    heading = ParagraphStyle("Heading", parent=body, fontSize=16, leading=21, spaceAfter=12)
    out = io.BytesIO()
    doc = SimpleDocTemplate(out, pagesize=A4, title=study["case"]["title"])
    items = []

    def add(text, style=body):
        items.append(Paragraph(html.escape(str(text)).replace("\n", "<br/>"), style))

    add("PolyMAS Studio · Отчёт о моделировании", heading)
    add(study["case"]["title"])
    add("Прогон " + study["id"] + " · " + study["mode"])
    add("Источник " + study["case"]["source"])
    add("Наблюдатель " + study["observerStatus"])
    add("Участники " + ", ".join(member["name"] for member in study["members"]))
    add("Наблюдения и рекомендации", heading)
    add("Решения с критерием: " + str(metrics["reasonedDecisions"]) + " из " + str(metrics["decisions"]))
    add("Подтверждённые проверки пилота: " + str(metrics["pilotChecks"]) + " из 3")
    add("Закрытые риски: " + str(metrics["resolvedRisks"]))
    time = metrics.get("riskResolutionSeconds")
    add("Время до закрытия первого риска: " + (str(time) + " с" if time is not None else "не закрыт"))
    if study["case"].get("kind") == "csv":
        add("Учтённые условия выгрузки: " + str(metrics["requirementsCovered"]) + " из 3")
        add("Ходы сценария: " + str(metrics["turns"]))
    if comparison:
        add("Парный прогон " + comparison["id"] + " · " + comparison["mode"])
        add("Проверки пилота в парном прогоне: " + str(comparison["metrics"]["pilotChecks"]) + " из 3")
    add(study.get("settings", {}).get("assumptions", "Учебное моделирование."))
    for warning in study["warnings"]:
        add(warning["code"] + " · " + warning["title"])
        add(warning["theory"] + ". " + warning["action"])
        add("События " + ", ".join("E" + str(key) for key in warning["evidence"]))
    for paragraph in (study.get("report") or "").splitlines():
        if paragraph.strip():
            add(paragraph)
    add("Подтверждающие записи", heading)
    event_ids = {key for warning in study["warnings"] for key in warning["evidence"]}
    for event in study["records"]:
        if event["id"] in event_ids or event["kind"] in (
            "pilot_passed", "pilot_gap", "risk_handled", "role_filled", "check_result",
            "warning", "intervention",
        ):
            add("E" + str(event["id"]) + " · " + event["actor"] + " · " + event["text"])
    doc.build(items)
    return out.getvalue()


if __name__ == "__main__":
    data = json.load(sys.stdin)
    sys.stdout.buffer.write(render(data["study"], data["metrics"], data["comparison"]))
