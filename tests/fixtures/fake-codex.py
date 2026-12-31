#!/usr/bin/env python3
"""Fake Codex CLI for tests: speaks the `codex app-server` JSON-RPC stdio protocol.

Usage (the app points NSH_CODEX_BIN at this script):
  fake-codex.py app-server

Behavior:
- initialize -> response; initialized ignored; thread/start and thread/resume
  return a fixed thread id; model/list returns two fake models;
- turn/start -> streams an agentMessage via item/agentMessage/delta, or for
  prompts containing "write" emits a commandExecution item and a
  `item/commandExecution/requestApproval` server request that waits for the
  client's JSON-RPC result decision;
- prompts containing "slow" stream slowly and honor `turn/interrupt`.

Environment variables:
  NSH_FAKE_CODEX_LOG  if set, append argv, requests and inbound messages to this file
"""
import json
import os
import queue
import sys
import threading
import time

THREAD_ID = "33333333-4444-4555-8666-777777777777"
MODEL = "fake-codex-one"
COST = None

commands = queue.Queue()
log_path = os.environ.get("NSH_FAKE_CODEX_LOG")


def log(entry):
    if log_path:
        with open(log_path, "a") as file:
            file.write(json.dumps(entry, ensure_ascii=False) + "\n")


def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def respond(req, result=None, error=None):
    out = {"jsonrpc": "2.0", "id": req.get("id")}
    if error is not None:
        out["error"] = {"code": -32000, "message": error}
    else:
        out["result"] = result if result is not None else {}
    send(out)


def notify(method, params):
    send({"jsonrpc": "2.0", "method": method, "params": params})


def now_ms():
    return int(time.time() * 1000)


def handle_steer(msg, active_turn_id):
    log({"inbound": msg})
    params = msg.get("params") or {}
    if params.get("threadId") != THREAD_ID or (
        active_turn_id is not None and params.get("expectedTurnId") != active_turn_id
    ):
        respond(msg, error="no active turn")
        return
    if os.environ.get("NSH_FAKE_CODEX_STEER_UNSUPPORTED"):
        respond(msg, error="steer unsupported")
        return
    respond(msg, result={})


def stream_text(text, turn_id, slow=False):
    item_id = f"msg_{now_ms()}"
    notify("item/started", {"item": {"type": "agentMessage", "id": item_id, "text": ""}, "threadId": THREAD_ID, "turnId": turn_id, "startedAtMs": now_ms()})
    for i in range(0, len(text), 2):
        notify("item/agentMessage/delta", {"threadId": THREAD_ID, "turnId": turn_id, "itemId": item_id, "delta": text[i : i + 2]})
        if slow:
            time.sleep(0.08)
            try:
                msg = commands.get_nowait()
            except queue.Empty:
                msg = None
            if isinstance(msg, dict) and msg.get("method") == "turn/interrupt":
                log({"inbound": msg})
                respond(msg, result={})
                notify("turn/completed", {"threadId": THREAD_ID, "turn": {"id": turn_id, "status": "interrupted", "error": None, "durationMs": 80}})
                return "interrupted"
            elif isinstance(msg, dict) and msg.get("method") == "turn/steer":
                handle_steer(msg, turn_id)
    notify("item/completed", {"item": {"type": "agentMessage", "id": item_id, "text": text, "phase": "final_answer"}, "threadId": THREAD_ID, "turnId": turn_id, "completedAtMs": now_ms()})
    return "completed"


def tool_turn(turn_id, cwd):
    item_id = "call_codex_1"
    command = "touch note.txt"
    notify("item/started", {"item": {"type": "commandExecution", "id": item_id, "command": command, "cwd": cwd, "status": "inProgress"}, "threadId": THREAD_ID, "turnId": turn_id, "startedAtMs": now_ms()})
    approval_id = 0
    send({
        "jsonrpc": "2.0",
        "id": approval_id,
        "method": "item/commandExecution/requestApproval",
        "params": {
            "kind": "command",
            "threadId": THREAD_ID,
            "turnId": turn_id,
            "itemId": item_id,
            "startedAtMs": now_ms(),
            "environmentId": "local",
            "command": command,
            "cwd": cwd,
        },
    })
    decision = "decline"
    while True:
        msg = commands.get()
        if msg is None:
            return "interrupted"
        log({"inbound": msg})
        if msg.get("id") == approval_id and "result" in msg:
            decision = msg["result"].get("decision", "decline")
            break
    if decision in ("accept", "acceptForSession"):
        notify("item/completed", {"item": {"type": "commandExecution", "id": item_id, "command": command, "cwd": cwd, "status": "completed", "aggregatedOutput": "note.txt created\n", "exitCode": 0}, "threadId": THREAD_ID, "turnId": turn_id, "completedAtMs": now_ms()})
        return stream_text("Created note.txt.", turn_id)
    notify("item/completed", {"item": {"type": "commandExecution", "id": item_id, "command": command, "cwd": cwd, "status": "declined", "aggregatedOutput": "", "exitCode": None}, "threadId": THREAD_ID, "turnId": turn_id, "completedAtMs": now_ms()})
    return stream_text("Okay, cancelled.", turn_id)


def question_turn(turn_id):
    item_id = "call_codex_question_1"
    request_id = 42
    questions = [
        {
            "id": "framework",
            "header": "Framework",
            "question": "Which framework?",
            "isOther": False,
            "isSecret": False,
            "options": [
                {"label": "React", "description": "UI library"},
                {"label": "Vue", "description": "UI library"},
            ],
        }
    ]
    send({
        "jsonrpc": "2.0",
        "id": request_id,
        "method": "item/tool/requestUserInput",
        "params": {
            "threadId": THREAD_ID,
            "turnId": turn_id,
            "itemId": item_id,
            "isBlocking": True,
            "questions": questions,
        },
    })
    response = {}
    while True:
        msg = commands.get()
        if msg is None:
            return "interrupted"
        log({"inbound": msg})
        if msg.get("id") == request_id and "result" in msg:
            response = msg.get("result") or {}
            break
    answers = response.get("answers") or {}
    answer = None
    framework = answers.get("framework")
    if isinstance(framework, dict):
        values = framework.get("answers") or []
        if values:
            answer = ", ".join(str(value) for value in values)
    if answer:
        return stream_text(f"Question answered: {answer}", turn_id)
    return stream_text("Question declined.", turn_id)


def async_question_turn(turn_id):
    item_id = "call_codex_async_question_1"
    title = "Which framework (async)?"
    options = ["React", "Vue"]
    text = title + "\n" + "\n".join(f"- {option}" for option in options)
    item = {
        "type": "agentMessage",
        "id": item_id,
        "text": text,
        "phase": "final_answer",
        "delivery": "async",
        "questions": [{"title": title, "options": options}],
    }
    notify("item/started", {"item": item, "threadId": THREAD_ID, "turnId": turn_id, "startedAtMs": now_ms()})
    notify("item/completed", {"item": item, "threadId": THREAD_ID, "turnId": turn_id, "completedAtMs": now_ms()})
    return "completed"


def tool_turn_auto(turn_id, cwd):
    item_id = "call_codex_auto_1"
    command = "touch note.txt"
    notify("item/started", {"item": {"type": "commandExecution", "id": item_id, "command": command, "cwd": cwd, "status": "inProgress"}, "threadId": THREAD_ID, "turnId": turn_id, "startedAtMs": now_ms()})
    notify("item/completed", {"item": {"type": "commandExecution", "id": item_id, "command": command, "cwd": cwd, "status": "completed", "aggregatedOutput": "note.txt created\n", "exitCode": 0}, "threadId": THREAD_ID, "turnId": turn_id, "completedAtMs": now_ms()})
    return stream_text("Created note.txt.", turn_id)


def run_turn(turn_id, text, cwd, auto_review=False, approval_policy="on-request"):
    notify("turn/started", {"threadId": THREAD_ID, "turn": {"id": turn_id, "status": "inProgress"}})
    lower = text.lower()
    if "async question" in lower:
        status = async_question_turn(turn_id)
    elif lower.strip() == "vue":
        status = stream_text("Async question answered: Vue", turn_id)
    elif "ask a question" in lower:
        status = question_turn(turn_id)
    elif "write" in lower:
        if auto_review or approval_policy == "never":
            status = tool_turn_auto(turn_id, cwd)
        else:
            status = tool_turn(turn_id, cwd)
    else:
        reply = "Hello, I'm fake codex." if "hello" in lower else f"Received: {text}"
        status = stream_text(reply, turn_id, slow="slow" in lower)
    if status == "completed":
        notify("turn/completed", {"threadId": THREAD_ID, "turn": {"id": turn_id, "status": "completed", "error": None, "durationMs": 120}})


def main():
    if "--version" in sys.argv[1:]:
        print("codex-cli 0.174.0")
        return
    log({"argv": sys.argv[1:], "cwd": os.getcwd()})
    if len(sys.argv) > 1 and sys.argv[1] == "exec":
        sys.stdin.read()
        if os.environ.get("NSH_FAKE_TITLE_FAIL"):
            sys.stderr.write("fake title failure\n")
            sys.exit(2)
        title = "Refined fake codex title"
        args = sys.argv[2:]
        output_path = None
        for flag in ("-o", "--output-last-message"):
            if flag in args and args.index(flag) + 1 < len(args):
                output_path = args[args.index(flag) + 1]
        if output_path:
            with open(output_path, "w") as file:
                file.write(title)
        else:
            print(title)
        return

    def read_stdin():
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                commands.put(json.loads(line))
            except Exception:
                continue
        commands.put(None)

    threading.Thread(target=read_stdin, daemon=True).start()

    current_model = MODEL
    cwd = os.getcwd()
    approvals_reviewer = "user"
    approval_policy = "on-request"
    turn_seq = 0
    while True:
        msg = commands.get()
        if msg is None:
            break
        if "method" not in msg:
            # A response we did not wait for synchronously (rare).
            continue
        method = msg.get("method")
        params = msg.get("params") or {}
        if method == "initialized":
            continue
        log({"request": method, "params": params})
        if method == "initialize":
            respond(msg, result={"userAgent": "fake-codex/0.174.0", "codexHome": "/tmp", "platformFamily": "unix", "platformOs": "macos"})
        elif method == "thread/start":
            if params.get("cwd"):
                cwd = params["cwd"]
            if params.get("model"):
                current_model = params["model"]
            if params.get("approvalsReviewer"):
                approvals_reviewer = params["approvalsReviewer"]
            if params.get("approvalPolicy"):
                approval_policy = params["approvalPolicy"]
            respond(msg, result={"thread": {"id": THREAD_ID}, "model": current_model})
            notify("thread/started", {"thread": {"id": THREAD_ID}})
        elif method == "thread/resume":
            if params.get("model"):
                current_model = params["model"]
            if params.get("approvalsReviewer"):
                approvals_reviewer = params["approvalsReviewer"]
            if params.get("approvalPolicy"):
                approval_policy = params["approvalPolicy"]
            respond(msg, result={"thread": {"id": params.get("threadId", THREAD_ID)}, "model": current_model})
        elif method == "thread/settings/update":
            if os.environ.get("NSH_FAKE_CODEX_REJECT_SETTINGS"):
                respond(msg, error="thread settings cannot be changed while a turn is running")
                continue
            if params.get("approvalPolicy"):
                approval_policy = params["approvalPolicy"]
            if params.get("approvalsReviewer"):
                approvals_reviewer = params["approvalsReviewer"]
            respond(msg, result={})
            notify("thread/settings/updated", {"threadId": THREAD_ID, "threadSettings": {
                "approvalPolicy": approval_policy,
                "approvalsReviewer": approvals_reviewer,
                "sandboxPolicy": params.get("sandboxPolicy") or {"type": "readOnly"},
                "cwd": cwd,
                "model": current_model,
                "modelProvider": "fake",
                "collaborationMode": {"mode": "default", "settings": {"model": current_model}},
            }})
        elif method == "model/list":
            efforts = [
                {"reasoningEffort": "low", "description": "Fast responses with lighter reasoning"},
                {"reasoningEffort": "medium", "description": "Balanced reasoning"},
                {"reasoningEffort": "high", "description": "Deeper reasoning"},
            ]
            efforts_two = efforts + [
                {"reasoningEffort": "xhigh", "description": "Maximum reasoning depth"},
            ]
            respond(msg, result={"data": [
                {"id": "fake-codex-one", "model": "fake-codex-one", "displayName": "Fake Codex One", "hidden": False, "defaultReasoningEffort": "medium", "supportedReasoningEfforts": efforts},
                {"id": "fake-codex-two", "model": "fake-codex-two", "displayName": "Fake Codex Two", "hidden": False, "defaultReasoningEffort": "low", "supportedReasoningEfforts": efforts_two},
                {"id": "fake-codex-three", "model": "fake-codex-three", "displayName": "Fake Codex Three", "hidden": False, "supportedReasoningEfforts": []},
            ]})
        elif method == "turn/start":
            if params.get("model"):
                current_model = params["model"]
            turn_seq += 1
            turn_id = f"turn_{turn_seq}"
            respond(msg, result={"turn": {"id": turn_id, "status": "inProgress"}})
            text = " ".join(block.get("text", "") for block in params.get("input", []) if isinstance(block, dict))
            run_turn(turn_id, text, params.get("cwd") or cwd, approvals_reviewer == "auto_review", approval_policy)
        elif method == "turn/steer":
            handle_steer(msg, None)
        elif method == "turn/interrupt":
            log({"inbound": msg})
            respond(msg, result={})
        else:
            respond(msg, error=f"unsupported method {method}")


if __name__ == "__main__":
    main()
