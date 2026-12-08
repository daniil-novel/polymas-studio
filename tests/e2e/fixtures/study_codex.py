"""Deterministic command-line transport fixture. Uses no provider account or network."""
import json
import sys
import uuid

args = sys.argv[1:]
if args == ["--version"]:
    print("codex-cli 0.144.1")
elif args == ["login", "status"]:
    print("Logged in using ChatGPT")
elif args and args[0] == "exec":
    prompt = sys.stdin.read()
    confirmed = "Роль: QA Auto 1." in prompt
    if "Составьте итоговый отчёт" in prompt:
        message = "QA сверяет критерии нагрузки и репетицию отката. См. E4, E5."
    elif "Независимо" in prompt:
        message = "План задаёт контроль нагрузки и безопасный откат."
    else:
        message = "Учебная реплика по условиям ограниченного выпуска."
    criterion = ""
    if "Ход: Проверка " in prompt:
        confirmed = True
        criterion = prompt.split("Ход: Проверка ", 1)[1].split(".", 1)[0]
    reply = {"message": message, "confirmed": confirmed, "criterion": criterion}
    events = [
        {"type": "thread.started", "thread_id": str(uuid.uuid4())},
        {"type": "turn.started"},
        {"type": "item.completed", "item": {
            "id": "message", "type": "agent_message",
            "text": json.dumps(reply, ensure_ascii=False),
        }},
        {"type": "turn.completed", "usage": {
            "input_tokens": 7, "cached_input_tokens": 0, "output_tokens": 23,
        }},
    ]
    for event in events:
        print(json.dumps(event, ensure_ascii=False))
else:
    sys.exit("Unexpected fixture command")
