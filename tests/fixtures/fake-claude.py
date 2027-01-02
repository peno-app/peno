#!/usr/bin/env python3
"""Fake Claude Code CLI for tests: speaks the protocol in docs/claude-stream-json.md.

Usage (the app points NSH_CLAUDE_BIN at this script):
  fake-claude.py --print --verbose --input-format stream-json ...

Behavior:
- On a user message: emit system/init, stream token by token as stream_event,
  then emit assistant and result;
- If the message contains "write" (and not "noperm"): emit a Write tool call and
  control_request(can_use_tool), wait for control_response: allow returns a
  tool_result, deny returns a rejection tool_result.

Environment variables:
  NSH_FAKE_CLAUDE_LOG   if set, append argv and cwd to this file (tests --resume)
  NSH_FAKE_CLAUDE_SLOW  sleep between text deltas (default 0.15s, tests the stop button)
  NSH_FAKE_CLAUDE_FIRST_DELAY  seconds to wait before the first turn output
  NSH_FAKE_CLAUDE_TOOL_RESULT_DELAY  seconds between a tool call and its image result
  NSH_FAKE_CLAUDE_OUTPUT_TOKENS  reported output tokens for a completed turn (default 500)
  NSH_FAKE_CLAUDE_STREAM_CHARS  characters per text delta (default 2)
  NSH_FAKE_CLAUDE_REPLY_WORDS  word count for a long streaming reply (default 0)
"""
import json
import os
import queue
import sys
import threading
import time

SESSION_ID = "11111111-2222-4333-8444-555555555555"
MODEL = "fake-claude-model"
# Mutable session permission mode, switched live by set_permission_mode.
CURRENT_PERMISSION_MODE = "default"
LAUNCHED_PERMISSION_MODE = "default"


def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


inbox = queue.Queue()
deferred = []


def start_stdin_reader():
    def read_stdin():
        for line in sys.stdin:
            inbox.put(line)
        inbox.put(None)

    threading.Thread(target=read_stdin, daemon=True).start()


def next_raw_line():
    if deferred:
        return deferred.pop(0)
    return inbox.get()


def poll_priority():
    while True:
        try:
            line = inbox.get_nowait()
        except queue.Empty:
            return
        if line is None:
            deferred.append(None)
            return
        stripped = line.strip()
        if not stripped:
            continue
        try:
            msg = json.loads(stripped)
        except Exception:
            deferred.append(line)
            continue
        if msg.get("type") == "user" and msg.get("priority") in ("now", "next"):
            log = os.environ.get("NSH_FAKE_CLAUDE_LOG")
            if log:
                with open(log, "a") as file:
                    file.write(
                        json.dumps({"priority_user": msg.get("message"), "priority": msg.get("priority")}) + "\n"
                    )
            continue
        deferred.append(line)


def emit(event):
    send({"type": "stream_event", "event": event})


def assistant_usage():
    output_tokens = int(os.environ.get("NSH_FAKE_CLAUDE_OUTPUT_TOKENS", "500") or "500")
    return {
        "input_tokens": 12000,
        "output_tokens": output_tokens,
        "cache_read_input_tokens": 0,
        "cache_creation_input_tokens": 0,
    }


def text_turn(text, slow=0.0):
    message_id = "msg_fake_text"
    emit({"type": "message_start", "message": {"id": message_id, "model": MODEL}})
    emit({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})
    # two characters per chunk to mimic a token stream
    width = max(1, int(os.environ.get("NSH_FAKE_CLAUDE_STREAM_CHARS", "2") or "2"))
    chunks = [text[i : i + width] for i in range(0, len(text), width)]
    # Use a fixed timeline: coalesced background timers on macOS can otherwise
    # add a full scheduling delay to every delta and outlast the turn timeout.
    next_delta = time.monotonic()
    for chunk in chunks:
        emit(
            {
                "type": "content_block_delta",
                "index": 0,
                "delta": {"type": "text_delta", "text": chunk},
            }
        )
        if slow:
            next_delta += slow
            remaining = next_delta - time.monotonic()
            if remaining > 0:
                time.sleep(remaining)
            poll_priority()
    send(
        {
            "type": "assistant",
            "message": {
                "id": message_id,
                "role": "assistant",
                "usage": assistant_usage(),
                "content": [{"type": "text", "text": text}],
            },
            "session_id": SESSION_ID,
        }
    )
    emit({"type": "content_block_stop", "index": 0})
    emit({"type": "message_stop"})


def thinking_block_turn(message_id, text):
    emit({"type": "message_start", "message": {"id": message_id, "model": MODEL}})
    emit({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}})
    emit(
        {
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "thinking_delta", "thinking": text},
        }
    )
    send(
        {
            "type": "assistant",
            "message": {
                "id": message_id,
                "role": "assistant",
                "usage": assistant_usage(),
                "content": [{"type": "thinking", "thinking": text}],
            },
            "session_id": SESSION_ID,
        }
    )
    emit({"type": "content_block_stop", "index": 0})
    emit({"type": "message_stop"})


def read_tool_turn(message_id, tool_use_id, file_path):
    emit({"type": "message_start", "message": {"id": message_id, "model": MODEL}})
    emit(
        {
            "type": "content_block_start",
            "index": 0,
            "content_block": {"type": "tool_use", "id": tool_use_id, "name": "Read", "input": {}},
        }
    )
    send(
        {
            "type": "assistant",
            "message": {
                "id": message_id,
                "role": "assistant",
                "usage": assistant_usage(),
                "content": [
                    {
                        "type": "tool_use",
                        "id": tool_use_id,
                        "name": "Read",
                        "input": {"file_path": file_path},
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    emit({"type": "content_block_stop", "index": 0})
    emit({"type": "message_stop"})
    send(
        {
            "type": "user",
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": f"Read {file_path}",
                        "is_error": False,
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )


def mark_phase(log, phase):
    if log:
        with open(log, "a") as file:
            file.write(json.dumps({"phase": phase}) + "\n")


def thinking_gap_turn(gap_delay, log):
    suffix = str(time.monotonic_ns())[-8:]
    thinking_block_turn("msg_fake_think_1" + suffix, "Inspecting the first file")
    mark_phase(log, "single_think")
    time.sleep(gap_delay)
    read_tool_turn("msg_fake_read_1" + suffix, "toolu_fake_gap_1_" + suffix, "first.txt")
    mark_phase(log, "gap_after_tool1")
    time.sleep(gap_delay)
    thinking_block_turn("msg_fake_think_2" + suffix, "Inspecting the second file")
    mark_phase(log, "gap_after_think2")
    time.sleep(gap_delay)
    read_tool_turn("msg_fake_read_2" + suffix, "toolu_fake_gap_2_" + suffix, "second.txt")
    mark_phase(log, "gap_after_tool2")
    time.sleep(gap_delay)
    reply = "Finished gap check."
    text_turn(reply)
    return reply


def tool_image_turn(tool_use_id):
    message_id = "msg_fake_image"
    emit({"type": "message_start", "message": {"id": message_id, "model": MODEL}})
    emit(
        {
            "type": "content_block_start",
            "index": 0,
            "content_block": {"type": "tool_use", "id": tool_use_id, "name": "Read", "input": {}},
        }
    )
    send(
        {
            "type": "assistant",
            "message": {
                "id": message_id,
                "role": "assistant",
                "usage": assistant_usage(),
                "content": [
                    {
                        "type": "tool_use",
                        "id": tool_use_id,
                        "name": "Read",
                        "input": {"file_path": "shot.png"},
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    emit({"type": "content_block_stop", "index": 0})
    emit({"type": "message_stop"})
    result_delay = float(os.environ.get("NSH_FAKE_CLAUDE_TOOL_RESULT_DELAY", "0") or "0")
    if result_delay > 0:
        time.sleep(result_delay)
    send(
        {
            "type": "user",
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": [
                            {"type": "text", "text": "Read image shot.png"},
                            {
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": "image/png",
                                    "data": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGMAAQAABQABDQottAAAAABJRU5ErkJggg==",
                                },
                            },
                        ],
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    text_turn("Here is the screenshot.", slow=0.0)


def tool_turn(tool_use_id, auto_approved=False):
    message_id = "msg_fake_tool"
    emit({"type": "message_start", "message": {"id": message_id, "model": MODEL}})
    emit(
        {
            "type": "content_block_start",
            "index": 0,
            "content_block": {
                "type": "tool_use",
                "id": tool_use_id,
                "name": "Write",
                "input": {},
            },
        }
    )
    partial = json.dumps({"file_path": "/example/project/note.txt", "content": "banana"})
    for i in range(0, len(partial), 12):
        emit(
            {
                "type": "content_block_delta",
                "index": 0,
                "delta": {"type": "input_json_delta", "partial_json": partial[i : i + 12]},
            }
        )
    send(
        {
            "type": "assistant",
            "message": {
                "id": message_id,
                "role": "assistant",
                "usage": assistant_usage(),
                "content": [
                    {
                        "type": "tool_use",
                        "id": tool_use_id,
                        "name": "Write",
                        "input": {"file_path": "/example/project/note.txt", "content": "banana"},
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    emit({"type": "content_block_stop", "index": 0})
    emit({"type": "message_stop"})
    if auto_approved:
        send(
            {
                "type": "user",
                "message": {
                    "role": "user",
                    "content": [
                        {
                            "type": "tool_result",
                            "tool_use_id": tool_use_id,
                            "content": "File created successfully at: /example/project/note.txt",
                            "is_error": False,
                        }
                    ],
                },
                "session_id": SESSION_ID,
            }
        )
        text_turn("Created note.txt.")
        return
    request_id = "req-fake-1"
    send(
        {
            "type": "control_request",
            "request_id": request_id,
            "request": {
                "subtype": "can_use_tool",
                "tool_name": "Write",
                "display_name": "Write",
                "input": {"file_path": "/example/project/note.txt", "content": "banana"},
                "description": "note.txt",
                "tool_use_id": tool_use_id,
                "permission_suggestions": [
                    {"type": "setMode", "mode": "acceptEdits", "destination": "session"}
                ],
            },
        }
    )
    # wait for the approval response
    global CURRENT_PERMISSION_MODE
    allowed = None
    while True:
        line = next_raw_line()
        if line is None:
            break
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except Exception:
            continue
        if msg.get("type") == "control_response" and msg.get("response", {}).get("request_id") == request_id:
            result = msg["response"].get("response", {})
            allowed = result.get("behavior") == "allow"
            updates = result.get("updatedPermissions") or []
            log = os.environ.get("NSH_FAKE_CLAUDE_LOG")
            if log and updates:
                with open(log, "a") as file:
                    file.write(json.dumps({"updatedPermissions": updates}) + "\n")
            for update in updates:
                if (
                    isinstance(update, dict)
                    and update.get("type") == "setMode"
                    and update.get("destination") == "session"
                    and update.get("mode")
                ):
                    CURRENT_PERMISSION_MODE = update["mode"]
            break
    if allowed:
        result_text = "File created successfully at: /example/project/note.txt"
        is_error = False
    else:
        result_text = "The user declined this action."
        is_error = True
    send(
        {
            "type": "user",
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": result_text,
                        "is_error": is_error,
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    if allowed:
        text_turn("Created note.txt.")
    else:
        text_turn("Okay, cancelled the write.")


def question_turn(log):
    message_id = "msg_fake_question"
    tool_use_id = "toolu_fake_question_1"
    questions = [
        {
            "question": "Which framework?",
            "header": "Framework",
            "options": [
                {"label": "React", "description": "UI library"},
                {"label": "Vue", "description": "UI library"},
            ],
            "multiSelect": False,
        }
    ]
    emit({"type": "message_start", "message": {"id": message_id, "model": MODEL}})
    emit(
        {
            "type": "content_block_start",
            "index": 0,
            "content_block": {
                "type": "tool_use",
                "id": tool_use_id,
                "name": "AskUserQuestion",
                "input": {},
            },
        }
    )
    send(
        {
            "type": "assistant",
            "message": {
                "id": message_id,
                "role": "assistant",
                "usage": assistant_usage(),
                "content": [
                    {
                        "type": "tool_use",
                        "id": tool_use_id,
                        "name": "AskUserQuestion",
                        "input": {"questions": questions},
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    emit({"type": "content_block_stop", "index": 0})
    emit({"type": "message_stop"})
    request_id = "req-fake-question-1"
    send(
        {
            "type": "control_request",
            "request_id": request_id,
            "request": {
                "subtype": "can_use_tool",
                "tool_name": "AskUserQuestion",
                "display_name": "AskUserQuestion",
                "input": {"questions": questions},
                "description": "Which framework?",
                "tool_use_id": tool_use_id,
            },
        }
    )
    response = {}
    while True:
        line = next_raw_line()
        if line is None:
            break
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except Exception:
            continue
        if msg.get("type") == "control_response" and msg.get("response", {}).get("request_id") == request_id:
            response = msg["response"].get("response", {})
            break
    if log:
        with open(log, "a") as file:
            file.write(json.dumps({"control": "ask_user_question", "response": response}) + "\n")
    allowed = response.get("behavior") == "allow"
    answers = (response.get("updatedInput") or {}).get("answers") or {}
    answer = answers.get("Which framework?") if isinstance(answers, dict) else None
    if allowed and answer:
        result_text = f"User answered: {answer}"
        is_error = False
        reply = f"Question answered: {answer}"
    else:
        result_text = "User declined to answer questions."
        is_error = True
        reply = "Question declined."
    send(
        {
            "type": "user",
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": result_text,
                        "is_error": is_error,
                    }
                ],
            },
            "session_id": SESSION_ID,
        }
    )
    text_turn(reply)
    return reply


def permission_mode_from_argv(argv):
    mode = "default"
    for index, arg in enumerate(argv):
        if arg == "--permission-mode" and index + 1 < len(argv):
            mode = argv[index + 1]
        elif arg.startswith("--permission-mode="):
            mode = arg.split("=", 1)[1]
    return mode


def main():
    if "--version" in sys.argv[1:]:
        print("fake-claude 1.4.2 (Claude Code)")
        return
    permission_mode = permission_mode_from_argv(sys.argv[1:])
    global CURRENT_PERMISSION_MODE, LAUNCHED_PERMISSION_MODE
    CURRENT_PERMISSION_MODE = permission_mode
    LAUNCHED_PERMISSION_MODE = permission_mode
    log = os.environ.get("NSH_FAKE_CLAUDE_LOG")
    if log:
        with open(log, "a") as file:
            file.write(json.dumps({"argv": sys.argv[1:], "cwd": os.getcwd()}) + "\n")
    # One-shot title mode: --print without the stream-json input protocol.
    if "--print" in sys.argv[1:] and "--input-format" not in sys.argv[1:]:
        if os.environ.get("NSH_FAKE_TITLE_FAIL"):
            sys.stderr.write("fake title failure\n")
            sys.exit(2)
        print("Refined fake claude title")
        return
    start_stdin_reader()
    slow = float(os.environ.get("NSH_FAKE_CLAUDE_SLOW", "0.15") or "0.15")
    model = MODEL
    while True:
        line = next_raw_line()
        if line is None:
            break
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except Exception:
            continue
        if msg.get("type") == "control_request":
            request = msg.get("request", {})
            subtype = request.get("subtype")
            if subtype == "interrupt":
                # interrupt request: acknowledge per protocol and end the turn
                send(
                    {
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": msg.get("request_id", ""),
                            "response": {"still_queued": []},
                        },
                    }
                )
                send(
                    {
                        "type": "result",
                        "subtype": "error_during_execution",
                        "is_error": True,
                        "result": "",
                        "session_id": SESSION_ID,
                        "total_cost_usd": 0.001,
                        "num_turns": 1,
                        "duration_ms": 120,
                        "usage": {"input_tokens": 10, "output_tokens": 2},
                    }
                )
            elif subtype == "list_models":
                send(
                    {
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": msg.get("request_id", ""),
                            "response": {
                                "models": [
                                    {
                                        "value": "default",
                                        "resolvedModel": MODEL,
                                        "displayName": "Default (recommended)",
                                    },
                                    {
                                        "value": "sonnet",
                                        "resolvedModel": MODEL,
                                        "displayName": "Sonnet",
                                    },
                                    {
                                        "value": "haiku",
                                        "resolvedModel": MODEL,
                                        "displayName": "Haiku",
                                    },
                                ]
                            },
                        },
                    }
                )
            elif subtype == "set_model":
                if log:
                    with open(log, "a") as file:
                        file.write(
                            json.dumps({"control": "set_model", "model": request.get("model")})
                            + "\n"
                        )
                if request.get("model") == "rejected-model":
                    send(
                        {
                            "type": "control_response",
                            "response": {
                                "subtype": "error",
                                "request_id": msg.get("request_id", ""),
                                "error": "model is not available",
                            },
                        }
                    )
                    continue
                send(
                    {
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": msg.get("request_id", ""),
                            "response": {"model": request.get("model")},
                        },
                    }
                )
            elif subtype == "set_permission_mode":
                mode = request.get("mode")
                if log:
                    with open(log, "a") as file:
                        file.write(
                            json.dumps({"control": "set_permission_mode", "mode": mode}) + "\n"
                        )
                if mode == "bypassPermissions" and LAUNCHED_PERMISSION_MODE != "bypassPermissions":
                    send(
                        {
                            "type": "control_response",
                            "response": {
                                "subtype": "error",
                                "request_id": msg.get("request_id", ""),
                                "error": "Cannot set permission mode to bypassPermissions because the session was not launched with --dangerously-skip-permissions",
                            },
                        }
                    )
                    continue
                if mode == "manual":
                    mode = "default"
                CURRENT_PERMISSION_MODE = mode
                send(
                    {
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": msg.get("request_id", ""),
                            "response": {"mode": mode},
                        },
                    }
                )
            else:
                send(
                    {
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": msg.get("request_id", ""),
                            "response": {},
                        },
                    }
                )
            continue
        if msg.get("type") != "user":
            continue
        content = msg.get("message", {}).get("content", [])
        if log:
            with open(log, "a") as file:
                file.write(json.dumps({"user": msg.get("message")}) + "\n")
        first_delay = float(os.environ.get("NSH_FAKE_CLAUDE_FIRST_DELAY", "0") or "0")
        if first_delay > 0:
            time.sleep(first_delay)
        text = " ".join(
            block.get("text", "") for block in content if isinstance(block, dict) and block.get("type") == "text"
        )
        send(
            {
                "type": "system",
                "subtype": "init",
                "session_id": SESSION_ID,
                "cwd": os.getcwd(),
                "model": model,
                "permissionMode": CURRENT_PERMISSION_MODE,
                "tools": ["Read", "Write", "Bash"],
                "slash_commands": ["review"],
            }
        )
        send({"type": "system", "subtype": "status", "status": "requesting", "session_id": SESSION_ID})
        reply = "Done"
        if "ask a question" in text.lower():
            reply = question_turn(log)
        elif "thinking gap" in text.lower():
            reply = thinking_gap_turn(
                float(os.environ.get("NSH_FAKE_CLAUDE_STEP_GAP", "0") or "0"), log
            )
        elif "write" in text.lower() and "noperm" not in text.lower():
            tool_turn(
                "toolu_fake_write_1",
                auto_approved=CURRENT_PERMISSION_MODE in ("acceptEdits", "auto", "bypassPermissions"),
            )
        elif "screenshot" in text.lower():
            tool_image_turn("toolu_fake_image_1")
            reply = "Here is the screenshot."
        elif "diagram" in text.lower():
            reply = "Here is the diagram:\n\n![diagram](shot.png)\n\nDone."
            text_turn(reply, slow=0.0)
        else:
            if "codeblock" in text.lower():
                reply = "Here is the code:\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nDone."
            else:
                reply = "Hello, I'm fake claude." if "hello" in text.lower() else f"Received: {text}"
            words = int(os.environ.get("NSH_FAKE_CLAUDE_REPLY_WORDS", "0") or "0")
            if words > 0:
                reply = "word " * words
            text_turn(reply, slow=slow if "slow" in text.lower() else 0.0)
        output_tokens = int(os.environ.get("NSH_FAKE_CLAUDE_OUTPUT_TOKENS", "500") or "500")
        send(
            {
                "type": "result",
                "subtype": "success",
                "is_error": False,
                "result": reply if "write" not in text.lower() else "Done",
                "session_id": SESSION_ID,
                "total_cost_usd": 0.0012,
                "num_turns": 1,
                "duration_ms": 250,
                "usage": {
                    "input_tokens": 12000,
                    "output_tokens": output_tokens,
                    "cache_read_input_tokens": 0,
                    "cache_creation_input_tokens": 0,
                },
                "modelUsage": {
                    model: {
                        "inputTokens": 12000,
                        "outputTokens": output_tokens,
                        "contextWindow": 200000,
                    }
                },
            }
        )


if __name__ == "__main__":
    main()
