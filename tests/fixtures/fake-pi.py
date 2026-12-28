#!/usr/bin/env python3
"""Fake Pi CLI for tests: speaks `pi --mode rpc` JSONL records.

Usage (the app points NSH_PI_BIN at this script):
  fake-pi.py --mode rpc [--session <id>]

Behavior:
- `get_state` -> response with a fixed session id and model;
- `prompt` -> response started, then agent/message/tool events and `agent_settled`;
- prompts containing "write" emit a thinking block, a `write` tool call,
  tool execution events and a final text message;
- prompts containing "slow" stream text slowly and honor `abort`.

Environment variables:
  NSH_FAKE_PI_LOG  if set, append argv and cwd to this file (tests --session)
"""
import json
import os
import queue
import sys
import threading
import time

SESSION_ID = "22222222-3333-4444-8555-666666666666"
MODEL = "fake-pi-model"
COST_PER_MESSAGE = 0.001

commands = queue.Queue()
THINKING_LEVELS = ["off", "minimal", "low", "medium", "high"]
thinking_level = "medium"
allowed_tools = set()
extension_request_seq = 0


def write_log(entry):
    log_path = os.environ.get("NSH_FAKE_PI_LOG")
    if log_path:
        with open(log_path, "a") as file:
            file.write(json.dumps(entry) + "\n")


def has_permission_gate():
    return "--extension" in sys.argv[1:] or "-e" in sys.argv[1:]


def wait_tool_permission(tool_name):
    """Mirror the injected permission-gate extension for a tool call."""
    global extension_request_seq
    if tool_name in allowed_tools:
        return "allow"
    extension_request_seq += 1
    request_id = f"ext-ui-{extension_request_seq}"
    send(
        {
            "type": "extension_ui_request",
            "id": request_id,
            "method": "select",
            "title": f"Allow {tool_name}?",
            "options": ["Allow once", "Always allow for this session", "Deny"],
        }
    )
    while True:
        cmd = commands.get()
        if cmd is None:
            return "aborted"
        kind = cmd.get("type")
        if kind == "extension_ui_response" and cmd.get("id") == request_id:
            write_log({"extension_response": cmd})
            value = cmd.get("value")
            if value == "Allow once":
                return "allow"
            if value == "Always allow for this session":
                allowed_tools.add(tool_name)
                return "allow"
            return "deny"
        if kind == "abort":
            respond(cmd)
            send({"type": "agent_end", "messages": [], "willRetry": False})
            send({"type": "agent_settled", "aborted": True})
            return "aborted"
        if kind == "get_state":
            respond(
                cmd,
                data={
                    "model": {"id": MODEL, "name": "Fake Pi One", "provider": "fake"},
                    "sessionId": SESSION_ID,
                    "isStreaming": False,
                    "messageCount": 0,
                    "thinkingLevel": thinking_level,
                },
            )


def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def respond(req, data=None, error=None, ok=True):
    out = {"type": "response", "command": req.get("type"), "success": ok}
    if "id" in req:
        out["id"] = req["id"]
    if data is not None:
        out["data"] = data
    if error is not None:
        out["error"] = error
    send(out)


def ts():
    return int(time.time() * 1000)


def assistant_message(content):
    return {
        "role": "assistant",
        "content": content,
        "model": MODEL,
        "provider": "fake",
        "usage": {
            "input": 10,
            "output": 5,
            "cacheRead": 0,
            "cacheWrite": 0,
            "totalTokens": 15,
            "cost": {
                "input": 0,
                "output": 0,
                "cacheRead": 0,
                "cacheWrite": 0,
                "total": COST_PER_MESSAGE,
            },
        },
        "stopReason": "stop",
        "timestamp": ts(),
    }


def assistant_start():
    send(
        {
            "type": "message_start",
            "message": {
                "role": "assistant",
                "content": [],
                "model": MODEL,
                "provider": "fake",
                "stopReason": "pending",
                "timestamp": ts(),
            },
        }
    )


def poll_abort():
    """If an abort command is queued, acknowledge it and settle the session."""
    try:
        cmd = commands.get_nowait()
    except queue.Empty:
        return False
    if cmd is None:
        return False
    if cmd.get("type") == "abort":
        respond(cmd)
        send({"type": "agent_end", "messages": [], "willRetry": False})
        send({"type": "agent_settled", "aborted": True})
        return True
    if cmd.get("type") == "steer":
        log_path = os.environ.get("NSH_FAKE_PI_LOG")
        if log_path:
            with open(log_path, "a") as file:
                file.write(json.dumps({"steer": cmd}, ensure_ascii=False) + "\n")
        if os.environ.get("NSH_FAKE_PI_STEER_UNSUPPORTED"):
            respond(cmd, ok=False, error="Unknown command: steer")
        else:
            respond(cmd)
        return False
    if cmd.get("type") == "get_state":
        respond(cmd, data={"model": {"id": MODEL, "name": MODEL}, "sessionId": SESSION_ID})
    return False


def stream_text(text, slow):
    assistant_start()
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {"type": "text_start", "contentIndex": 0},
        }
    )
    for i in range(0, len(text), 2):
        send(
            {
                "type": "message_update",
                "assistantMessageEvent": {
                    "type": "text_delta",
                    "contentIndex": 0,
                    "delta": text[i : i + 2],
                },
            }
        )
        if slow:
            time.sleep(0.08)
            if poll_abort():
                return "aborted"
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {
                "type": "text_end",
                "contentIndex": 0,
                "content": text,
            },
        }
    )
    message = assistant_message([{"type": "text", "text": text}])
    send({"type": "message_end", "message": message})
    send({"type": "turn_end", "message": message, "toolResults": []})
    return "done"


def tool_turn(commentary=False):
    assistant_start()
    blocks = []
    base = 0
    if commentary:
        commentary_text = "Checking the note first."
        send(
            {
                "type": "message_update",
                "assistantMessageEvent": {"type": "text_start", "contentIndex": 0},
            }
        )
        send(
            {
                "type": "message_update",
                "assistantMessageEvent": {
                    "type": "text_delta",
                    "contentIndex": 0,
                    "delta": commentary_text,
                },
            }
        )
        send(
            {
                "type": "message_update",
                "assistantMessageEvent": {
                    "type": "text_end",
                    "contentIndex": 0,
                    "content": commentary_text,
                },
            }
        )
        blocks.append({"type": "text", "text": commentary_text})
        base = 1
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {"type": "thinking_start", "contentIndex": base},
        }
    )
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {
                "type": "thinking_delta",
                "contentIndex": base,
                "delta": "let me write it",
            },
        }
    )
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {
                "type": "thinking_end",
                "contentIndex": base,
                "content": "let me write it",
            },
        }
    )
    blocks.append({"type": "thinking", "thinking": "let me write it"})
    tool_call = {
        "type": "toolCall",
        "id": "toolu_pi_1",
        "name": "write",
        "arguments": {"path": "note.txt", "content": "banana"},
    }
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {
                "type": "toolcall_start",
                "contentIndex": base + 1,
                "id": "toolu_pi_1",
                "toolName": "write",
            },
        }
    )
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {
                "type": "toolcall_delta",
                "contentIndex": base + 1,
                "delta": '{"path": "note.txt"}',
            },
        }
    )
    send(
        {
            "type": "message_update",
            "assistantMessageEvent": {
                "type": "toolcall_end",
                "contentIndex": base + 1,
                "toolCall": tool_call,
            },
        }
    )
    blocks.append(tool_call)
    first = assistant_message(blocks)
    send({"type": "message_end", "message": first})
    send({"type": "turn_end", "message": first, "toolResults": []})

    if has_permission_gate():
        decision = wait_tool_permission("write")
        if decision == "aborted":
            return "aborted"
        if decision == "deny":
            return stream_text("Blocked by user.", slow=False)

    send(
        {
            "type": "tool_execution_start",
            "toolCallId": "toolu_pi_1",
            "toolName": "write",
            "args": {"path": "note.txt", "content": "banana"},
        }
    )
    send(
        {
            "type": "tool_execution_end",
            "toolCallId": "toolu_pi_1",
            "toolName": "write",
            "result": {"content": [{"type": "text", "text": "File created: note.txt"}]},
            "isError": False,
            "durationMs": 12,
        }
    )
    return stream_text("Created note.txt.", slow=False)


def run_turn(prompt):
    send({"type": "agent_start"})
    user = {"role": "user", "content": prompt, "timestamp": ts()}
    send({"type": "message_start", "message": user})
    send({"type": "message_end", "message": user})
    send({"type": "turn_start"})
    lower = prompt.lower()
    if "write" in lower:
        status = tool_turn(commentary="commentary" in lower)
    else:
        reply = "Hello, I'm fake pi." if "hello" in lower else f"Received: {prompt}"
        status = stream_text(reply, slow="slow" in lower)
    return status


def main():
    if "--version" in sys.argv[1:]:
        print("fake-pi 0.30.1")
        return
    global thinking_level
    log = os.environ.get("NSH_FAKE_PI_LOG")
    if log:
        with open(log, "a") as file:
            file.write(json.dumps({"argv": sys.argv[1:], "cwd": os.getcwd()}) + "\n")
    if "--print" in sys.argv[1:]:
        if os.environ.get("NSH_FAKE_TITLE_FAIL"):
            sys.stderr.write("fake title failure\n")
            sys.exit(2)
        print("Refined fake pi title")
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

    while True:
        cmd = commands.get()
        if cmd is None:
            break
        kind = cmd.get("type")
        if kind == "get_state":
            respond(
                cmd,
                data={
                    "model": {"id": MODEL, "name": "Fake Pi One", "provider": "fake"},
                    "sessionId": SESSION_ID,
                    "isStreaming": False,
                    "messageCount": 0,
                    "thinkingLevel": thinking_level,
                },
            )
        elif kind == "get_commands":
            respond(
                cmd,
                data={
                    "commands": [
                        {"name": "review", "description": "Review the changes"},
                        {"name": "fix-tests", "description": "Fix failing tests"},
                    ]
                },
            )
        elif kind == "get_available_models":
            listed = os.environ.get("NSH_FAKE_PI_MODELS")
            if listed is None:
                models = [
                    {
                        "id": "fake-pi-model",
                        "name": "Fake Pi One",
                        "provider": "fake",
                    },
                    {
                        "id": "fake-pi-two",
                        "name": "Fake Pi Two",
                        "provider": "fake",
                    },
                ]
            else:
                models = [
                    {
                        "id": model_id,
                        "name": model_id,
                        "provider": "fake",
                    }
                    for model_id in (part.strip() for part in listed.split(","))
                    if model_id
                ]
            respond(cmd, data={"models": models})
        elif kind == "get_available_thinking_levels":
            respond(cmd, data={"levels": THINKING_LEVELS})
        elif kind == "set_thinking_level":
            level = cmd.get("level")
            log_path = os.environ.get("NSH_FAKE_PI_LOG")
            if log_path:
                with open(log_path, "a") as file:
                    file.write(
                        json.dumps({"control": "set_thinking_level", "level": level}) + "\n"
                    )
            if level in THINKING_LEVELS:
                thinking_level = level
                respond(cmd, data={"level": level})
                send({"type": "thinking_level_changed", "level": level})
            else:
                respond(cmd, ok=False, error=f"unknown thinking level {level}")
        elif kind == "set_model":
            log_path = os.environ.get("NSH_FAKE_PI_LOG")
            if log_path:
                with open(log_path, "a") as file:
                    file.write(
                        json.dumps(
                            {
                                "control": "set_model",
                                "provider": cmd.get("provider"),
                                "modelId": cmd.get("modelId"),
                            }
                        )
                        + "\n"
                    )
            respond(
                cmd,
                data={
                    "id": cmd.get("modelId"),
                    "name": cmd.get("modelId"),
                    "provider": cmd.get("provider"),
                },
            )
        elif kind == "prompt":
            log_path = os.environ.get("NSH_FAKE_PI_LOG")
            if log_path:
                with open(log_path, "a") as file:
                    file.write(json.dumps({"prompt": cmd}) + "\n")
            respond(cmd, data={"disposition": "started"})
            status = run_turn(cmd.get("message", ""))
            if status == "done":
                send({"type": "agent_end", "messages": [], "willRetry": False})
                send({"type": "agent_settled", "aborted": False})
        elif kind == "abort":
            respond(cmd)
        elif kind == "steer":
            log_path = os.environ.get("NSH_FAKE_PI_LOG")
            if log_path:
                with open(log_path, "a") as file:
                    file.write(json.dumps({"steer": cmd}, ensure_ascii=False) + "\n")
            if os.environ.get("NSH_FAKE_PI_STEER_UNSUPPORTED"):
                respond(cmd, ok=False, error="Unknown command: steer")
            else:
                respond(cmd)


if __name__ == "__main__":
    main()
