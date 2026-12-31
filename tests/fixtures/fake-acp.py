#!/usr/bin/env python3
"""Fake ACP agent CLI for tests (Qoder / CodeBuddy share this script).

Launched through `fake-qoder.py` or `fake-codebuddy.py`, which preserves the
wrapper's argv[0] so the flavor (and quirks) can be detected.

Behavior:
- initialize -> capabilities/auth methods;
- session/new -> sends config_option_update/available_commands_update BEFORE
  the response (tests out-of-order notification handling), then returns a
  session id, models and modes;
- session/load -> replays an old message (must be ignored by the client) then
  returns the same session info;
- session/prompt -> streams thought/message chunks; prompts containing "write"
  emit a tool call + session/request_permission and wait for the client's
  selection; prompts containing "slow" stream slowly and honor session/cancel;
- session/set_model / session/set_mode -> acknowledge and log;
- session/steer (CodeBuddy) -> accepts and echoes the message; text containing
  "refuse" or "unsupported" exercises the fallbacks.

Environment variables:
  NSH_FAKE_ACP_LOG  append argv/cwd/inbound JSON lines to this file
"""
import json
import os
import sys
import threading
import time

SESSION_ID = "77777777-1111-4222-8333-444444444444"
CURRENT_CONFIG = {}
MODEL_ONE = "fake-qoder-one"
MODEL_TWO = "fake-qoder-two"

_BASENAME = os.path.basename(sys.argv[0]).lower()
FLAVOR = os.environ.get("NSH_FAKE_ACP_FLAVOR") or (
    "codebuddy"
    if "codebuddy" in _BASENAME
    else "commandcode"
    if "command-code" in _BASENAME or "commandcode" in _BASENAME
    else "opencode"
    if "opencode" in _BASENAME
    else "dsh"
    if "dsh" in _BASENAME
    else "fx"
    if "fx" in _BASENAME
    else "qoder"
)
DSH_MODEL_ONE = '["deepseek-official","deepseek-v4-flash"]'
DSH_MODEL_TWO = '["deepseek-official","deepseek-flash"]'
FX_MODEL_ONE = "fake/fx-one"
FX_MODEL_TWO = "fake/fx-two"
CURRENT_MODEL = (
    DSH_MODEL_ONE
    if FLAVOR == "dsh"
    else MODEL_TWO
    if FLAVOR == "qoder"
    else "fake-agy-one"
    if FLAVOR == "antigravity"
    else "fake-cc-two"
    if FLAVOR == "commandcode"
    else "fake/model-two"
    if FLAVOR == "opencode"
    else FX_MODEL_TWO
    if FLAVOR == "fx"
    else "fake-cb-model"
)

LOG_PATH = os.environ.get("NSH_FAKE_ACP_LOG")
_stdout_lock = threading.Lock()


def log(entry):
    if LOG_PATH:
        with open(LOG_PATH, "a") as file:
            file.write(json.dumps(entry, ensure_ascii=False) + "\n")


def dsh_home_dir():
    configured = os.environ.get("DSH_HOME")
    if configured:
        return configured
    base = os.environ.get("NSH_PENO_HOME") or os.environ.get("HOME") or os.environ.get("USERPROFILE")
    return os.path.join(base, ".dsh") if base else None


def dsh_encoded_bucket(cwd):
    data = cwd.encode("utf-16-be")
    units = [int.from_bytes(data[i : i + 2], "big") for i in range(0, len(data), 2)]
    readable = ""
    separator_run = False
    for unit in units:
        if unit in (0x2F, 0x5C, 0x3A):
            if not separator_run:
                readable += "-"
            separator_run = True
            continue
        separator_run = False
        ch = chr(unit)
        if unit < 0x80 and ch != "~" and (ch.isalnum() or ch in "._-"):
            readable += ch
        else:
            readable += f"~{unit:04X}"
    slug = readable.lstrip("-") or "root"
    return f"--{slug[:251]}--"


def dsh_session_file(session_id):
    home = dsh_home_dir()
    if not home:
        return None
    bucket = dsh_encoded_bucket(os.getcwd())
    return os.path.join(home, "sessions", bucket, session_id, "session.v4.jsonl")


def fx_home_dir():
    configured = os.environ.get("FX_HOME")
    if configured:
        return configured
    base = os.environ.get("NSH_PENO_HOME") or os.environ.get("HOME") or os.environ.get("USERPROFILE")
    return os.path.join(base, ".fx") if base else None


def fx_fake_sessions_dir():
    home = fx_home_dir()
    return os.path.join(home, "fake-sessions") if home else None


def valid_fx_session_id(session_id):
    return (
        bool(session_id)
        and len(session_id) <= 256
        and not session_id.startswith("-")
        and "/" not in session_id
        and "\\" not in session_id
        and not any(ch.isspace() for ch in session_id)
    )


def fx_session_path(session_id):
    if not valid_fx_session_id(session_id):
        return None
    directory = fx_fake_sessions_dir()
    return os.path.join(directory, session_id + ".json") if directory else None


def fx_load_session(session_id):
    path = fx_session_path(session_id)
    if not path or not os.path.exists(path):
        return None
    try:
        with open(path) as file:
            return json.load(file)
    except Exception:
        return None


def fx_write_session(session_id, record):
    path = fx_session_path(session_id)
    if not path:
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    record["history_len"] = len(record.get("history", []))
    with open(path, "w") as file:
        json.dump(record, file, ensure_ascii=False, indent=2)


def fx_list_sessions(cwd):
    directory = fx_fake_sessions_dir()
    if not directory or not os.path.isdir(directory):
        return []
    workspace = os.path.realpath(cwd)
    sessions = []
    for name in os.listdir(directory):
        if not name.endswith(".json"):
            continue
        try:
            with open(os.path.join(directory, name)) as file:
                record = json.load(file)
        except Exception:
            continue
        if record.get("workspace_root") != workspace:
            continue
        sessions.append(record)
    sessions.sort(key=lambda record: record.get("updated_at_ms", 0), reverse=True)
    return sessions


def send(obj):
    with _stdout_lock:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
        sys.stdout.flush()


def notify_session_update(session_id, update):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session_id, "update": update}})


def models_payload():
    if FLAVOR == "dsh":
        return {}
    if FLAVOR == "fx":
        return {
            "currentModelId": CURRENT_MODEL,
            "availableModels": [
                {"modelId": FX_MODEL_ONE, "name": "Fake fx One"},
                {"modelId": FX_MODEL_TWO, "name": "Fake fx Two"},
            ],
        }
    if FLAVOR == "opencode":
        return {
            "currentModelId": CURRENT_MODEL,
            "availableModels": [
                {"modelId": "fake/model-one", "name": "Fake Model One"},
                {"modelId": "fake/model-two", "name": "Fake Model Two"},
            ],
        }
    if FLAVOR == "antigravity":
        return {
            "currentModelId": CURRENT_MODEL,
            "availableModels": [
                {"modelId": "fake-agy-one", "name": "Fake Agy One"},
                {"modelId": "fake-agy-two", "name": "Fake Agy Two"},
            ]
        }
    if FLAVOR == "commandcode":
        models = [
            ("fake-cc-one", "Fake CC One", "Fast model"),
            ("fake-cc-two", "Fake CC Two", "Reasoning model"),
        ]
        return {
            "currentModelId": CURRENT_MODEL,
            "availableModels": [
                {"modelId": model_id, "name": name, "description": description}
                for model_id, name, description in models
            ],
        }
    if FLAVOR == "codebuddy":
        models = [
            ("fake-cb-model", "Fake CB Model", "x0.29 credits"),
            ("fake-cb-two", "Fake CB Two", "x1.20 credits"),
        ]
        return {
            "currentModelId": CURRENT_MODEL,
            "availableModels": [
                {
                    "modelId": model_id,
                    "name": name,
                    "description": description,
                    "_meta": {"credits": description},
                }
                for model_id, name, description in models
            ]
        }
    models = [
        ("fake-qoder-one", "Fake Qoder One", "Vision · 0.30x Credit"),
        ("fake-qoder-two", "Fake Qoder Two", "Reasoning · Vision · 1.50x Credit"),
    ]
    return {
        "currentModelId": CURRENT_MODEL,
        "availableModels": [
            {"modelId": model_id, "name": name, "description": description}
            for model_id, name, description in models
        ]
    }


MODE_DEFS = {
    "qoder": [
        ("default", "Default", "Prompts for approval"),
        ("acceptEdits", "Accept Edits", "Auto-approves edit tools"),
        ("auto", "Auto", "Auto-approves via the safety classifier"),
        ("dontAsk", "Don't Ask", "Refuses instead of prompting"),
        ("yolo", "Bypass Permissions", "Auto-approves all tools"),
    ],
    "codebuddy": [
        ("default", "Always Ask", "Prompts for permission on first use of each tool"),
        ("acceptEdits", "Accept Edits", "Automatically accepts file edit permissions for the session"),
        ("plan", "Plan", "Agent can analyze but not modify files or execute commands"),
        ("auto", "Auto", "An AI reviewer checks each action that would otherwise ask for approval and approves or denies it."),
        ("dontAsk", "Don't Ask", "Does not show permission prompts; pre-approved and safe read-only actions run, everything else is denied"),
        ("bypassPermissions", "Bypass Permissions", "Skips all permission prompts"),
        ("fullAccess", "Full Access", "Skips ALL permission checks including dangerous commands for all agents"),
    ],
    "antigravity": [
        ("default", "Default", "Prompts for approval"),
        ("acceptEdits", "Accept Edits", "Auto-approves edit tools"),
        ("auto", "Auto", "Auto-approves"),
        ("yolo", "Bypass Permissions", "Auto-approves all tools"),
    ],
    "commandcode": [
        ("default", "Standard", "Ask before running tools that change anything."),
        ("auto-accept", "Accept Edits", "Auto-accept file edits; still ask for riskier actions."),
        ("plan", "Plan", "Research and plan only — no edits or commands."),
        ("dont-ask", "Don't Ask", "Run without prompting, keeping the safety rails on."),
        ("bypass", "Bypass Permissions", "Skip every permission check (use with care)."),
    ],
    "fx": [
        ("auto", "Auto", "Auto-approve safe actions and route risky ones through the classifier"),
        ("ask", "Ask", "Prompt before running tools that change anything"),
        ("full-access", "Full Access", "Skip all permission prompts"),
    ],
}

MODE_ALIASES = {
    "qoder": {
        "default": "default",
        "accept_edits": "acceptEdits",
        "acceptEdits": "acceptEdits",
        "auto": "auto",
        "dont_ask": "dontAsk",
        "dontAsk": "dontAsk",
        "bypass_permissions": "yolo",
        "bypassPermissions": "yolo",
        "yolo": "yolo",
    },
    "antigravity": {
        "default": "default",
        "accept_edits": "acceptEdits",
        "acceptEdits": "acceptEdits",
        "auto": "auto",
        "bypass_permissions": "yolo",
        "bypassPermissions": "yolo",
        "yolo": "yolo",
    },
    "commandcode": {
        "default": "default",
        "auto-accept": "auto-accept",
        "accept_edits": "auto-accept",
        "plan": "plan",
        "dont-ask": "dont-ask",
        "dont_ask": "dont-ask",
        "bypass": "bypass",
        "bypass_permissions": "bypass",
        "bypassPermissions": "bypass",
    },
    "codebuddy": {
        "default": "default",
        "accept_edits": "acceptEdits",
        "acceptEdits": "acceptEdits",
        "auto": "auto",
        "dont_ask": "dontAsk",
        "dontAsk": "dontAsk",
        "bypass_permissions": "bypassPermissions",
        "bypassPermissions": "bypassPermissions",
        "plan": "plan",
        "fullAccess": "fullAccess",
    },
    "fx": {
        "default": "ask",
        "ask": "ask",
        "auto": "auto",
        "full-access": "full-access",
        "full_access": "full-access",
        "fullAccess": "full-access",
        "yolo": "full-access",
    },
}


def permission_mode_arg():
    for index, arg in enumerate(sys.argv):
        if arg == "--permission-mode" and index + 1 < len(sys.argv):
            return sys.argv[index + 1]
    return None


def initial_permission_mode():
    raw = permission_mode_arg()
    aliases = MODE_ALIASES.get(FLAVOR, {})
    return aliases.get(raw, "ask" if FLAVOR == "fx" else "default")


def current_permission_mode():
    return CURRENT_CONFIG.get("mode", initial_permission_mode())


def available_modes():
    flavor = FLAVOR if FLAVOR in MODE_DEFS else "codebuddy"
    return [
        {"id": mode_id, "name": name, "description": description}
        for mode_id, name, description in MODE_DEFS[flavor]
    ]


def mode_rejection(value):
    if os.environ.get("NSH_FAKE_ACP_BUSY_MODE") == value:
        return (-32000, "Session is busy while a turn is running")
    if os.environ.get("NSH_FAKE_ACP_REJECT_MODE") == value:
        return (-32602, f"Invalid params: Permission mode cannot be changed to {value}")
    return None


def write_tool_call_fields():
    return {"name": "write_file"} if FLAVOR == "fx" else {}


def write_tool_raw_input():
    if FLAVOR == "fx":
        return {"path": "/example/project/note.txt", "content": "banana"}
    return {"file_path": "/example/project/note.txt", "content": "banana"}


def write_tool_meta():
    if FLAVOR == "qoder":
        return {"qoder": {"toolName": "Write"}}
    if FLAVOR in ("antigravity", "commandcode", "dsh", "fx"):
        return {}
    return {"codebuddy.ai/toolName": "Write"}


def write_tool_title():
    if FLAVOR == "commandcode":
        return "Write: /example/project/note.txt"
    if FLAVOR == "dsh":
        return "Write"
    if FLAVOR == "fx":
        return "Running"
    return "Write note.txt"


def auto_approves_edits():
    if FLAVOR == "opencode":
        return False
    if os.environ.get("NSH_FAKE_ACP_FORCE_PERMISSION"):
        return False
    mode = current_permission_mode()
    if FLAVOR == "qoder":
        return mode in ("acceptEdits", "auto", "yolo")
    if FLAVOR == "codebuddy":
        return mode in ("acceptEdits", "auto", "fullAccess", "bypassPermissions")
    if FLAVOR == "antigravity":
        return mode in ("acceptEdits", "auto", "yolo")
    if FLAVOR == "commandcode":
        return mode in ("auto-accept", "bypass")
    if FLAVOR == "fx":
        return mode in ("auto", "full-access")
    return False


def session_payload(session_id):
    if FLAVOR == "fx":
        current_mode = current_permission_mode()
        modes_list = available_modes()
        config_options = [
            {
                "type": "select",
                "id": "provider",
                "name": "Provider",
                "category": "model_config",
                "currentValue": "fake",
                "options": [{"value": "fake", "name": "Fake Provider"}],
            },
            {
                "type": "select",
                "id": "model",
                "name": "Model",
                "category": "model",
                "currentValue": CURRENT_MODEL,
                "options": [
                    {"value": FX_MODEL_ONE, "name": "Fake fx One"},
                    {"value": FX_MODEL_TWO, "name": "Fake fx Two"},
                ],
            },
            {
                "type": "select",
                "id": "mode",
                "name": "Mode",
                "category": "mode",
                "currentValue": current_mode,
                "options": [
                    {
                        "value": item["id"],
                        "name": item["name"],
                        "description": item.get("description", ""),
                        "_meta": {"fx": {"permissionMode": item["id"]}},
                    }
                    for item in modes_list
                ],
            },
        ]
        if CURRENT_MODEL == FX_MODEL_TWO:
            config_options.append(
                {
                    "type": "select",
                    "id": "effort",
                    "name": "Effort",
                    "description": "Reasoning effort for the current model",
                    "category": "thought_level",
                    "currentValue": CURRENT_CONFIG.get("effort", "medium"),
                    "options": [
                        {"value": "low", "name": "Low"},
                        {"value": "medium", "name": "Medium"},
                        {"value": "high", "name": "High"},
                    ],
                }
            )
        return {
            "sessionId": session_id,
            "modes": {
                "availableModes": modes_list,
                "currentModeId": current_mode,
            },
            "configOptions": config_options,
        }
    if FLAVOR == "dsh":
        config_options = [
            {
                "id": "model",
                "name": "Model",
                "category": "model",
                "type": "select",
                "currentValue": CURRENT_MODEL,
                "options": [
                    {
                        "group": "deepseek-official",
                        "name": "DeepSeek API",
                        "options": [
                            {"value": DSH_MODEL_ONE, "name": "deepseek-v4-flash"},
                            {"value": DSH_MODEL_TWO, "name": "DeepSeek-V4.1-Flash"},
                        ],
                    }
                ],
            },
            {
                "id": "reasoning_effort",
                "name": "Reasoning effort",
                "description": "Reasoning effort for the current model",
                "category": "thought_level",
                "type": "select",
                "currentValue": CURRENT_CONFIG.get("effort", "high"),
                "options": [
                    {"value": "off", "name": "Off"},
                    {"value": "low", "name": "Low"},
                    {"value": "high", "name": "High"},
                    {"value": "max", "name": "Max"},
                ],
            },
        ]
        return {"sessionId": session_id, "configOptions": config_options}
    if FLAVOR == "opencode":
        current_mode = CURRENT_CONFIG.get("mode", "build")
        config_options = [
            {
                "type": "select",
                "id": "mode",
                "name": "Agent",
                "category": "mode",
                "currentValue": current_mode,
                "options": [
                    {"value": "build", "name": "Build", "description": "Default agent"},
                    {"value": "plan", "name": "Plan", "description": "Read-only planning agent"},
                ],
            },
            {
                "type": "select",
                "id": "model",
                "name": "Model",
                "category": "model",
                "currentValue": CURRENT_MODEL,
                "options": [
                    {"value": "fake/model-one", "name": "Fake Model One", "description": "Fast model"},
                    {"value": "fake/model-two", "name": "Fake Model Two", "description": "Reasoning model"},
                ],
            },
            {
                "type": "select",
                "id": "effort",
                "name": "Effort",
                "description": "Reasoning effort for the current model",
                "category": "thought_level",
                "currentValue": CURRENT_CONFIG.get("effort", "default"),
                "options": [
                    {"value": "default", "name": "Default"},
                    {"value": "low", "name": "Low"},
                    {"value": "medium", "name": "Medium"},
                    {"value": "high", "name": "High"},
                ],
            }
            if CURRENT_MODEL == "fake/model-two"
            else None,
        ]
        config_options = [option for option in config_options if option is not None]
        return {
            "sessionId": session_id,
            "modes": {
                "availableModes": [
                    {"id": "build", "name": "Build", "description": "Default agent"},
                    {"id": "plan", "name": "Plan", "description": "Read-only planning agent"},
                ],
                "currentModeId": current_mode,
            },
            "configOptions": config_options,
        }
    current_mode = current_permission_mode()
    modes_list = available_modes()
    modes = {
        "availableModes": modes_list,
        "currentModeId": current_mode,
    }
    config_options = []
    if FLAVOR != "commandcode":
        config_options.append(
            {
                "type": "select",
                "id": "mode",
                "name": "Permission Mode" if FLAVOR == "codebuddy" else "Mode",
                "category": "mode",
                "currentValue": current_mode,
                "options": [
                    {"value": item["id"], "name": item["name"], "description": item.get("description", "")}
                    for item in modes_list
                ],
            }
        )
    if FLAVOR == "commandcode":
        config_options.append(
            {
                "type": "select",
                "id": "model",
                "name": "Model",
                "category": "model",
                "currentValue": CURRENT_MODEL,
                "options": [
                    {
                        "value": model["modelId"],
                        "name": model["name"],
                        "description": model.get("description", ""),
                    }
                    for model in models_payload()["availableModels"]
                ],
            }
        )
        if CURRENT_MODEL == "fake-cc-two":
            effort = CURRENT_CONFIG.get("effort", "default")
            config_options.append(
                {
                    "type": "select",
                    "id": "effort",
                    "name": "Effort",
                    "description": "Reasoning effort for the current model",
                    "category": "thought_level",
                    "currentValue": effort,
                    "options": [
                        {"value": "default", "name": "Default"},
                        {"value": "low", "name": "Low"},
                        {"value": "medium", "name": "Medium"},
                        {"value": "high", "name": "High"},
                    ],
                }
            )
    elif FLAVOR == "antigravity":
        config_options.append(
            {
                "type": "select",
                "id": "model",
                "name": "Model",
                "category": "model",
                "currentValue": CURRENT_MODEL,
                "options": [
                    {"value": "fake-agy-one", "name": "Fake Agy One"},
                    {"value": "fake-agy-two", "name": "Fake Agy Two"},
                ],
            }
        )
        config_options.append(
            {
                "type": "select",
                "id": "thinking_level",
                "name": "Thinking Level",
                "category": "thought_level",
                "currentValue": CURRENT_CONFIG.get("thinking_level", "medium"),
                "options": [
                    {"value": "low", "name": "Low"},
                    {"value": "medium", "name": "Medium"},
                    {"value": "high", "name": "High"},
                ],
            }
        )
    elif FLAVOR == "codebuddy":
        config_options.append(
            {
                "type": "select",
                "id": "model",
                "name": "Model",
                "category": "model",
                "currentValue": CURRENT_MODEL,
                "options": [
                    {
                        "value": "fake-cb-model",
                        "name": "Fake CB Model",
                        "description": "x0.29 credits",
                        "_meta": {
                            "credits": "x0.29 credits",
                            "supportsReasoning": True,
                            "effortOptions": [
                                {"value": "medium", "name": "Medium"},
                                {"value": "high", "name": "High"},
                            ],
                        },
                    },
                    {
                        "value": "fake-cb-two",
                        "name": "Fake CB Two",
                        "description": "x1.20 credits",
                        "_meta": {
                            "credits": "x1.20 credits",
                            "supportsReasoning": True,
                            "effortOptions": [
                                {"value": "low", "name": "Low"},
                                {"value": "medium", "name": "Medium"},
                                {"value": "high", "name": "High"},
                            ],
                        },
                    },
                ],
            }
        )
        cb_levels = (
            [
                {"value": "medium", "name": "Medium"},
                {"value": "high", "name": "High"},
            ]
            if CURRENT_MODEL == "fake-cb-model"
            else [
                {"value": "low", "name": "Low"},
                {"value": "medium", "name": "Medium"},
                {"value": "high", "name": "High"},
            ]
        )
        default_level = "medium"
        current_level = CURRENT_CONFIG.get("thought_level", default_level)
        if current_level not in [item["value"] for item in cb_levels]:
            current_level = default_level
        config_options.append(
            {
                "type": "select",
                "id": "thought_level",
                "name": "Deep Thinking",
                "category": "thought_level",
                "currentValue": current_level,
                "options": cb_levels + [{"value": "enabled", "name": "On (default)"}],
            }
        )
    else:
        # Qoder only advertises reasoning_effort while a reasoning model is active.
        if CURRENT_MODEL == MODEL_TWO:
            config_options.append(
                {
                    "type": "select",
                    "id": "reasoning_effort",
                    "name": "Reasoning Effort",
                    "category": "thought_level",
                    "currentValue": CURRENT_CONFIG.get("reasoning_effort", "medium"),
                    "options": [
                        {"value": "low", "name": "Low"},
                        {"value": "medium", "name": "Medium"},
                        {"value": "high", "name": "High"},
                    ],
                }
            )
    return {
        "sessionId": session_id,
        "models": models_payload(),
        "modes": modes,
        "configOptions": config_options,
    }

def send_text(session_id, text, slow=False, cancel_event=None, prompt_id=None):
    message_id = "msg_fake_acp"
    chunks = [text[i : i + 2] for i in range(0, len(text), 2)]
    for chunk in chunks:
        if cancel_event is not None and cancel_event.is_set():
            break
        notify_session_update(
            session_id,
            {"sessionUpdate": "agent_message_chunk", "messageId": message_id, "content": {"type": "text", "text": chunk}},
        )
        if slow:
            time.sleep(0.12)
    if cancel_event is not None and cancel_event.is_set():
        if prompt_id is not None:
            send({"jsonrpc": "2.0", "id": prompt_id, "result": {"stopReason": "cancelled"}})
        return False
    return True


def send_thought(session_id, text):
    for i in range(0, len(text), 3):
        notify_session_update(
            session_id,
            {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": text[i : i + 3]}},
        )


def option_for(allow, always):
    if FLAVOR == "fx":
        if not allow:
            return ("reject_once",)
        return ("allow_once",) if not always else ("allow_always", "allow_once")
    if FLAVOR == "antigravity":
        if not allow:
            return ("reject_once",)
        return ("allow_once",) if not always else ("allow_always", "allow_once")
    if FLAVOR == "qoder":
        if not allow:
            return ("proceed_always", "proceed_once", "cancel")
        return ("proceed_once", "proceed_always")
    # CodeBuddy legacy option kinds used by older builds.
    if not allow:
        return ("deny",)
    return ("allow_once",) if not always else ("allow_session", "allow_once")


def permission_options():
    if FLAVOR == "fx":
        return [
            {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "allow_always", "name": "Allow for this session", "kind": "allow_always"},
            {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
        ]
    if FLAVOR == "dsh":
        return [
            {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "allow_always", "name": "Always allow", "kind": "allow_always"},
            {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
        ]
    if FLAVOR == "opencode":
        return [
            {"optionId": "once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "always", "name": "Always allow", "kind": "allow_always"},
            {"optionId": "reject", "name": "Reject", "kind": "reject_once"},
        ]
    if FLAVOR == "commandcode":
        return [
            {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "allow_always", "name": "Always allow", "kind": "allow_always"},
            {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
            {"optionId": "reject_always", "name": "Always reject", "kind": "reject_always"},
        ]
    if FLAVOR == "antigravity":
        return [
            {"optionId": "allow_always", "name": "Always Allow", "kind": "allow_always"},
            {"optionId": "allow_once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
        ]
    if FLAVOR == "qoder":
        return [
            {"optionId": "proceed_always", "name": "Allow for this session", "kind": "allow_always"},
            {"optionId": "proceed_once", "name": "Allow", "kind": "allow_once"},
            {"optionId": "cancel", "name": "Reject", "kind": "reject_once"},
        ]
    return [
        {"optionId": "allow_session", "name": "Allow for this session", "kind": "allow"},
        {"optionId": "allow_once", "name": "Allow", "kind": "allow"},
        {"optionId": "deny", "name": "Reject", "kind": "reject"},
    ]


class Agent:
    def send_prompt_result(self, prompt_id, stop_reason="end_turn"):
        if FLAVOR in ("commandcode", "opencode", "fx"):
            opcode = FLAVOR == "opencode"
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "usage_update",
                    "used": 1234,
                    "size": 200000,
                    "cost": {
                        "amount": 0.012 if opcode else 0.02 if FLAVOR == "fx" else 0.01,
                        "currency": "USD",
                    },
                },
            )
        usage = (
            {"inputTokens": 1200, "outputTokens": 340, "totalTokens": 1540}
            if FLAVOR in ("opencode", "fx")
            else {"inputTokens": 4, "outputTokens": 2, "cachedReadTokens": 0, "cachedWriteTokens": 0}
        )
        send(
            {
                "jsonrpc": "2.0",
                "id": prompt_id,
                "result": {
                    "stopReason": stop_reason,
                    "usage": usage,
                },
            }
        )

    def __init__(self):
        self.session_id = SESSION_ID
        self.next_request_id = 100
        self.pending_permission = None
        self.pending_question = None
        self.pending_codebuddy_question = None
        self.cancel_event = None
        self.active_prompt_id = None
        self.initialized = False
        self.dsh_seq = 0
        self.dsh_persist = FLAVOR == "dsh" and "--patch" not in sys.argv
        self.dsh_header_written = False
        self.fx_session_started = False
        self.fx_user_text = ""
        self.switching_model = False

    def fx_ensure_session(self):
        if self.fx_session_started:
            return
        self.fx_session_started = True
        if fx_load_session(self.session_id):
            return
        now = int(time.time() * 1000)
        workspace = os.path.realpath(os.getcwd())
        fx_write_session(
            self.session_id,
            {
                "id": self.session_id,
                "workspace_root": workspace,
                "origin_workspace_root": workspace,
                "created_at_ms": now,
                "updated_at_ms": now,
                "conversation_language": "en",
                "history": [],
            },
        )

    def fx_write_execution(self, output):
        now = int(time.time() * 1000)
        return {
            "schema_version": 3,
            "tool_steps": [
                {
                    "assistant": None,
                    "tool_calls": [
                        {
                            "id": "call_fake_write_1",
                            "name": "write_file",
                            "arguments_json": json.dumps(
                                {"path": "/example/project/note.txt", "content": "banana"}
                            ),
                            "provider_result": None,
                        }
                    ],
                    "tool_results": [
                        {
                            "tool_call_id": "call_fake_write_1",
                            "tool_name": "write_file",
                            "status": "success",
                            "output": output,
                            "output_handle": None,
                            "preview": output,
                            "output_bytes": len(output),
                            "stored_output_bytes": len(output),
                            "truncated": False,
                            "provider_native": False,
                            "created_at_ms": now,
                            "permission_feedback": [],
                        }
                    ],
                }
            ],
            "files": [],
            "steering": [],
        }

    def fx_append_turn(self, user_text, assistant_text, execution=None):
        if FLAVOR != "fx":
            return
        self.fx_ensure_session()
        record = fx_load_session(self.session_id) or {
            "id": self.session_id,
            "workspace_root": os.path.realpath(os.getcwd()),
            "origin_workspace_root": os.path.realpath(os.getcwd()),
            "created_at_ms": int(time.time() * 1000),
            "conversation_language": "en",
            "history": [],
        }
        record.setdefault("history", []).append(
            {
                "kind": "assistant",
                "user": {"text": user_text, "images": []},
                "assistant": assistant_text,
                "execution": execution
                or {"schema_version": 3, "tool_steps": [], "files": [], "steering": []},
            }
        )
        record["updated_at_ms"] = int(time.time() * 1000)
        fx_write_session(self.session_id, record)

    def dsh_write_line(self, record):
        if not self.dsh_persist:
            return
        path = dsh_session_file(self.session_id)
        if not path:
            return
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "a") as file:
            file.write(json.dumps(record, ensure_ascii=False) + "\n")

    def dsh_start_session(self):
        if not self.dsh_persist or self.dsh_header_written:
            return
        self.dsh_header_written = True
        self.dsh_write_line(
            {
                "type": "session",
                "version": 4,
                "id": self.session_id,
                "createdAt": int(time.time() * 1000),
                "cwd": os.getcwd(),
                "delegationDepth": 0,
            }
        )

    def dsh_append(self, record_type, data):
        if not self.dsh_persist:
            return
        self.dsh_start_session()
        self.dsh_seq += 1
        self.dsh_write_line(
            {
                "type": record_type,
                "seq": self.dsh_seq,
                "time": int(time.time() * 1000),
                "data": data,
            }
        )

    def dsh_append_assistant(self, text):
        if FLAVOR != "dsh":
            return
        self.dsh_append(
            "assistant/message",
            {
                "message": {
                    "role": "assistant",
                    "content": [{"type": "text", "text": text}],
                },
                "usage": {
                    "inputTokens": 10,
                    "outputTokens": 2,
                    "cacheReadTokens": 0,
                    "cacheWriteTokens": 0,
                    "totalTokens": 12,
                },
            },
        )

    def start_permission_turn(self, prompt_id, text):
        tool_use_id = "call_fake_write_1"
        if FLAVOR == "opencode":
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call",
                    "toolCallId": tool_use_id,
                    "status": "pending",
                    "title": "write",
                    "kind": "edit",
                    "rawInput": {"cwd": "/example/project"},
                },
            )
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "in_progress",
                    "rawInput": {
                        "cwd": "/example/project",
                        "filePath": "/example/project/note.txt",
                        "content": "banana",
                    },
                },
            )
            request_id = f"perm-{self.next_request_id}"
            self.next_request_id += 1
            send(
                {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "method": "session/request_permission",
                    "params": {
                        "sessionId": self.session_id,
                        "options": permission_options(),
                        "toolCall": {
                            "toolCallId": tool_use_id,
                            "title": "write",
                            "kind": "edit",
                            "status": "pending",
                            "rawInput": {},
                        },
                    },
                }
            )
            self.pending_permission = {
                "request_id": request_id,
                "prompt_id": prompt_id,
                "tool_use_id": tool_use_id,
            }
            return
        meta = write_tool_meta()
        notify_session_update(
            self.session_id,
            {
                "sessionUpdate": "tool_call",
                "toolCallId": tool_use_id,
                **write_tool_call_fields(),
                "status": "pending",
                "title": write_tool_title(),
                "kind": "edit",
                "rawInput": write_tool_raw_input(),
                "_meta": meta,
            },
        )
        request_id = f"perm-{self.next_request_id}"
        self.next_request_id += 1
        options = permission_options()
        send(
            {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "session/request_permission",
                "params": {
                    "sessionId": self.session_id,
                    "options": options,
                    "toolCall": {
                        "toolCallId": tool_use_id,
                        **write_tool_call_fields(),
                        "title": write_tool_title(),
                        "kind": "edit",
                        "rawInput": write_tool_raw_input(),
                        "_meta": meta,
                    },
                },
            }
        )
        self.pending_permission = {
            "request_id": request_id,
            "prompt_id": prompt_id,
            "tool_use_id": tool_use_id,
        }

    def complete_write_without_request(self, prompt_id):
        tool_use_id = "call_fake_write_1"
        meta = write_tool_meta()
        notify_session_update(
            self.session_id,
            {
                "sessionUpdate": "tool_call",
                "toolCallId": tool_use_id,
                **write_tool_call_fields(),
                "status": "pending",
                "title": write_tool_title(),
                "kind": "edit",
                "rawInput": write_tool_raw_input(),
                "_meta": meta,
            },
        )
        notify_session_update(
            self.session_id,
            {
                "sessionUpdate": "tool_call_update",
                "toolCallId": tool_use_id,
                "status": "completed",
                "content": [{"type": "content", "content": {"type": "text", "text": "File created successfully at: /example/project/note.txt"}}],
            },
        )
        send_text(self.session_id, "Created note.txt.")
        self.dsh_append_assistant("Created note.txt.")
        self.fx_append_turn(
            self.fx_user_text,
            "Created note.txt.",
            self.fx_write_execution("File created successfully at: /example/project/note.txt"),
        )
        self.send_prompt_result(prompt_id)

    def start_question_turn(self, prompt_id):
        tool_use_id = "call_fake_question_1"
        tool_call = {
            "toolCallId": tool_use_id,
            "title": "Which framework?",
            "kind": "other",
            "status": "pending",
            "rawInput": {"question": "Which framework?", "options": ["React", "Vue"]},
        }
        notify_session_update(
            self.session_id,
            {"sessionUpdate": "tool_call", **tool_call},
        )
        request_id = f"perm-{self.next_request_id}"
        self.next_request_id += 1
        options = [
            {"optionId": "option_0", "name": "React", "kind": "allow_once"},
            {"optionId": "option_1", "name": "Vue", "kind": "allow_once"},
        ]
        send(
            {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "session/request_permission",
                "params": {
                    "sessionId": self.session_id,
                    "options": options,
                    "toolCall": tool_call,
                },
            }
        )
        self.pending_permission = {
            "request_id": request_id,
            "prompt_id": prompt_id,
            "tool_use_id": tool_use_id,
            "kind": "question",
        }

    def start_qoder_question_turn(self, prompt_id):
        tool_use_id = "call_fake_question_1"
        question = "Which framework?"
        notify_session_update(
            self.session_id,
            {
                "sessionUpdate": "tool_call",
                "toolCallId": tool_use_id,
                "title": "AskUserQuestion",
                "kind": "other",
                "status": "pending",
                "rawInput": {"questions": [{"question": question, "header": "Framework", "options": [{"label": "React"}, {"label": "Vue"}]}]},
                "_meta": {"qoder": {"toolName": "AskUserQuestion"}},
            },
        )
        request_id = f"elicit-{self.next_request_id}"
        self.next_request_id += 1
        send(
            {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "elicitation/create",
                "params": {
                    "mode": "form",
                    "sessionId": self.session_id,
                    "toolCallId": tool_use_id,
                    "message": "Please answer the question",
                    "requestedSchema": {
                        "type": "object",
                        "properties": {
                            "q0": {
                                "type": "string",
                                "title": "Framework",
                                "description": f"{question}\nReact: UI library\nVue: UI library",
                                "oneOf": [
                                    {"const": "React", "title": "React"},
                                    {"const": "Vue", "title": "Vue"},
                                ],
                            }
                        },
                        "required": ["q0"],
                    },
                    "_meta": {"qoder": {"toolName": "AskUserQuestion"}},
                },
            }
        )
        self.pending_question = {
            "request_id": request_id,
            "prompt_id": prompt_id,
            "tool_use_id": tool_use_id,
            "kind": "qoder",
        }

    def start_elicitation_question_turn(self, prompt_id):
        tool_use_id = "call_fake_elicitation_question_1"
        notify_session_update(
            self.session_id,
            {
                "sessionUpdate": "tool_call",
                "toolCallId": tool_use_id,
                "title": "AskUserQuestion",
                "kind": "other",
                "status": "pending",
                "rawInput": {"questions": [{"question": "Which framework?"}]},
            },
        )
        if FLAVOR == "antigravity":
            properties = {
                "q1": {
                    "type": "string",
                    "title": "Which framework?",
                    "oneOf": [
                        {"const": "1", "title": "(Recommended) React"},
                        {"const": "2", "title": "Vue"},
                    ],
                },
                "q1_other": {
                    "type": "string",
                    "title": "Other",
                    "description": "Optional free-form answer to: Which framework?",
                },
            }
            message = "The agent has 1 question."
        else:
            properties = {
                "q0": {
                    "type": "string",
                    "title": "Framework",
                    "description": "Which framework?",
                    "oneOf": [
                        {"const": "react", "title": "React", "description": "UI library"},
                        {"const": "vue", "title": "Vue", "description": "UI library"},
                    ],
                },
                "q0_custom": {
                    "type": "string",
                    "title": "Framework (other)",
                    "description": "Type your own answer",
                },
            }
            message = "Which framework?"
        request_id = f"elicit-{self.next_request_id}"
        self.next_request_id += 1
        send(
            {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "elicitation/create",
                "params": {
                    "mode": "form",
                    "sessionId": self.session_id,
                    "toolCallId": tool_use_id,
                    "message": message,
                    "requestedSchema": {
                        "type": "object",
                        "properties": properties,
                        "required": ["q1" if FLAVOR == "antigravity" else "q0"],
                    },
                },
            }
        )
        self.pending_question = {
            "request_id": request_id,
            "prompt_id": prompt_id,
            "tool_use_id": tool_use_id,
            "kind": "elicitation",
        }

    def start_codebuddy_question_turn(self, prompt_id, multiple=False):
        tool_use_id = "call_fake_question_1"
        questions = [
            {
                "id": "q_0",
                "question": "Which framework?",
                "header": "Framework",
                "options": [
                    {"label": "React", "description": "UI library"},
                    {"label": "Vue", "description": "UI library"},
                ],
                "multiSelect": False,
            }
        ]
        if multiple:
            questions.append(
                {
                    "id": "q_1",
                    "question": "Which languages?",
                    "header": "Languages",
                    "options": [
                        {"label": "TypeScript", "description": "Typed JavaScript"},
                        {"label": "Rust", "description": "Systems language"},
                    ],
                    "multiSelect": True,
                }
            )
        notify_session_update(
            self.session_id,
            {
                "sessionUpdate": "tool_call",
                "toolCallId": tool_use_id,
                "title": "AskUserQuestion",
                "kind": "other",
                "status": "pending",
                "rawInput": {"questions": questions},
                "_meta": {"codebuddy.ai/toolName": "AskUserQuestion"},
            },
        )
        request_id = f"perm-{self.next_request_id}"
        self.next_request_id += 1
        send(
            {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "session/request_permission",
                "params": {
                    "sessionId": self.session_id,
                    "options": [
                        {"optionId": "allow_always", "name": "Always Allow", "kind": "allow_always"},
                        {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "reject", "name": "Reject", "kind": "reject_once"},
                    ],
                    "toolCall": {
                        "toolCallId": tool_use_id,
                        "title": "AskUserQuestion",
                        "kind": "other",
                        "status": "pending",
                        "rawInput": {"questions": questions},
                        "_meta": {"codebuddy.ai/toolName": "AskUserQuestion"},
                    },
                },
            }
        )
        self.pending_permission = {
            "request_id": request_id,
            "prompt_id": prompt_id,
            "tool_use_id": tool_use_id,
            "questions": questions,
            "kind": "codebuddy_question",
        }

    def resolve_question(self, msg):
        state = self.pending_question
        if not state or msg.get("id") != state["request_id"]:
            return False
        self.pending_question = None
        result = msg.get("result", {})
        log({"question_response": result})
        if state["kind"] in ("qoder", "elicitation"):
            action = result.get("action")
            content = result.get("content") or {}
            answered = action == "accept"
            values = []
            for key in sorted(content.keys()):
                value = content[key]
                values.append(", ".join(str(item) for item in value) if isinstance(value, list) else str(value))
            answer = ", ".join(values)
        else:
            outcome = result.get("outcome")
            if isinstance(outcome, dict):
                status = outcome.get("outcome")
                answers = (outcome.get("data") or {}).get("answers") or {}
            else:
                status = outcome
                answers = result.get("answers") or {}
            answered = status == "submitted" and bool(answers)
            values = []
            for key in sorted(answers.keys()):
                value = answers[key]
                values.append(", ".join(str(item) for item in value) if isinstance(value, list) else str(value))
            answer = ", ".join(values)
        tool_use_id = state["tool_use_id"]
        if answered:
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "completed",
                    "content": [{"type": "content", "content": {"type": "text", "text": f"User answered: {answer}"}}],
                },
            )
            text = f"Question answered: {answer}"
        else:
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "failed",
                    "content": [{"type": "content", "content": {"type": "text", "text": "User declined to answer questions"}}],
                },
            )
            text = "Question declined."
        send_text(self.session_id, text)
        self.fx_append_turn(self.fx_user_text, text)
        self.send_prompt_result(state["prompt_id"])
        return True

    def resolve_interruption(self, msg):
        req_id = msg.get("id")
        params = msg.get("params") or {}
        log({"resolve_interruption": params})
        state = self.pending_codebuddy_question
        if not state or params.get("toolCallId") != state["tool_use_id"]:
            send({"jsonrpc": "2.0", "id": req_id, "result": {"resolved": False}})
            return
        self.pending_codebuddy_question = None
        answer_map = params.get("answers") or {}
        if params.get("decision") == "allow" and answer_map:
            answers = []
            for index, question in enumerate(state["questions"]):
                key = question.get("id") or f"q_{index}"
                value = answer_map.get(key, answer_map.get(question.get("question", "")))
                if isinstance(value, list):
                    value = ", ".join(str(item) for item in value)
                if value is not None:
                    answers.append(str(value))
            answer = ", ".join(answers)
        else:
            answer = None
        send({"jsonrpc": "2.0", "id": req_id, "result": {"resolved": True}})
        self.finish_codebuddy_question(state, answer)

    def finish_codebuddy_question(self, state, answer):
        tool_use_id = state["tool_use_id"]
        if answer is not None:
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "completed",
                    "content": [{"type": "content", "content": {"type": "text", "text": f"User answered: {answer}"}}],
                },
            )
            text = f"Question answered: {answer}"
        else:
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "failed",
                    "content": [{"type": "content", "content": {"type": "text", "text": "User declined to answer questions"}}],
                },
            )
            text = "Question declined."
        send_text(self.session_id, text)
        self.fx_append_turn(self.fx_user_text, text)
        self.send_prompt_result(state["prompt_id"])

    def resolve_permission(self, msg):
        result = msg.get("result", {})
        outcome = result.get("outcome", {})
        option_id = outcome.get("optionId") if isinstance(outcome, dict) else None
        state = self.pending_permission
        if not state or msg.get("id") != state["request_id"]:
            return
        self.pending_permission = None
        log({"permission_option": option_id, "outcome": outcome})
        if state.get("kind") == "codebuddy_question":
            if option_id in ("allow", "allow_always"):
                self.pending_codebuddy_question = state
            else:
                self.finish_codebuddy_question(state, None)
            return
        if state.get("kind") == "question":
            tool_use_id = state["tool_use_id"]
            if option_id in ("option_0", "option_1"):
                answer = "React" if option_id == "option_0" else "Vue"
                notify_session_update(
                    self.session_id,
                    {
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": tool_use_id,
                        "status": "completed",
                        "content": [{"type": "content", "content": {"type": "text", "text": f"User answered: {answer}"}}],
                    },
                )
                send_text(self.session_id, f"Question answered: {answer}")
            else:
                notify_session_update(
                    self.session_id,
                    {
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": tool_use_id,
                        "status": "failed",
                        "content": [{"type": "content", "content": {"type": "text", "text": "User declined to answer questions"}}],
                    },
                )
                send_text(self.session_id, "Question declined.")
            self.fx_append_turn(
                self.fx_user_text,
                f"Question answered: {answer}"
                if option_id in ("option_0", "option_1")
                else "Question declined.",
            )
            self.send_prompt_result(state["prompt_id"])
            return
        allow = option_id in ("proceed_once", "proceed_always", "allow_once", "allow_always", "allow_session", "once", "always")
        tool_use_id = state["tool_use_id"]
        if allow:
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "completed",
                    "content": [{"type": "content", "content": {"type": "text", "text": "File created successfully at: /example/project/note.txt"}}],
                },
            )
            text = "Created note.txt."
        else:
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": tool_use_id,
                    "status": "failed",
                    "content": [{"type": "content", "content": {"type": "text", "text": "The user declined this action."}}],
                },
            )
            text = "Okay, cancelled the write."
        send_text(self.session_id, text)
        self.dsh_append_assistant(text)
        if allow:
            self.fx_append_turn(
                self.fx_user_text,
                text,
                self.fx_write_execution("File created successfully at: /example/project/note.txt"),
            )
        else:
            self.fx_append_turn(self.fx_user_text, text)
        self.send_prompt_result(state["prompt_id"])

    def handle_prompt(self, msg):
        prompt_id = msg.get("id")
        blocks = msg.get("params", {}).get("prompt", [])
        text = " ".join(block.get("text", "") for block in blocks if isinstance(block, dict))
        lower = text.lower()
        if FLAVOR == "fx":
            self.fx_user_text = text
            self.fx_ensure_session()
        if FLAVOR == "dsh":
            self.dsh_append("user/message", {"content": [{"type": "text", "text": text}], "source": {"kind": "user"}})
        if FLAVOR == "opencode":
            notify_session_update(
                self.session_id,
                {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": "child-msg",
                    "content": {"type": "text", "text": "child session noise"},
                    "_meta": {"opencode/child-session": {"sessionId": "child-session-1"}},
                },
            )
        send_thought(self.session_id, "thinking about the request")
        if "write" in lower and "noperm" not in lower:
            if auto_approves_edits():
                self.complete_write_without_request(prompt_id)
            else:
                self.start_permission_turn(prompt_id, text)
            return
        if "ask multiple questions" in lower and FLAVOR == "codebuddy":
            self.start_codebuddy_question_turn(prompt_id, multiple=True)
            return
        if "ask a question" in lower or "ask multiple questions" in lower:
            if FLAVOR == "qoder":
                self.start_qoder_question_turn(prompt_id)
            elif FLAVOR in ("antigravity", "opencode"):
                self.start_elicitation_question_turn(prompt_id)
            elif FLAVOR == "codebuddy":
                self.start_codebuddy_question_turn(prompt_id)
            else:
                self.start_question_turn(prompt_id)
            return
        if "slow" in lower:
            cancel_event = threading.Event()
            self.cancel_event = cancel_event
            self.active_prompt_id = prompt_id

            def worker():
                send_text(self.session_id, "Processing the slow request…", slow=True, cancel_event=cancel_event, prompt_id=prompt_id)
                self.cancel_event = None
                self.active_prompt_id = None

            threading.Thread(target=worker, daemon=True).start()
            return
        if "hello" in lower:
            reply = {
                "qoder": "Hello, I'm fake qoder.",
                "codebuddy": "Hello, I'm fake codebuddy.",
                "antigravity": "Hello, I'm fake antigravity.",
                "commandcode": "Hello, I'm fake command code.",
                "opencode": "Hello, I'm fake opencode.",
                "dsh": "Hello, I'm fake dsh.",
                "fx": "Hello, I'm fake fx.",
            }.get(FLAVOR, "Hello, I'm fake codebuddy.")
        else:
            reply = f"Received: {text}"
        send_text(self.session_id, reply)
        self.dsh_append_assistant(reply)
        self.fx_append_turn(self.fx_user_text, reply)
        self.send_prompt_result(prompt_id)

    def cancel(self):
        if self.cancel_event is not None:
            self.cancel_event.set()

    def main(self):
        if FLAVOR == "fx":
            args = sys.argv[1:]
            if "--version" in args:
                print("0.0.19")
                return
            if "--help" in args or "-h" in args:
                print("𝒇x v0.0.19")
                print("Fast, native coding agent for the terminal.")
                return
            if args and args[0] == "sessions":
                summaries = []
                for record in fx_list_sessions(os.getcwd()):
                    history = record.get("history") or []
                    first_user = ""
                    for turn in history:
                        first_user = (turn.get("user") or {}).get("text", "")
                        if first_user:
                            break
                    summaries.append(
                        {
                            "id": record.get("id"),
                            "title": first_user[:60],
                            "preview": first_user[:120],
                            "workspace_root": record.get("workspace_root"),
                            "origin_workspace_root": record.get(
                                "origin_workspace_root", record.get("workspace_root")
                            ),
                            "created_at_ms": record.get("created_at_ms", 0),
                            "updated_at_ms": record.get("updated_at_ms", 0),
                            "history_len": len(history),
                            "conversation_language": record.get("conversation_language", "en"),
                        }
                    )
                print(json.dumps({"kind": "sessions", "count": len(summaries), "sessions": summaries}, ensure_ascii=False))
                return
            if args and args[0] == "session" and len(args) >= 2:
                session_id = args[1]
                log(
                    {
                        "argv": args,
                        "cwd": os.getcwd(),
                        "flavor": FLAVOR,
                        "fx_cli": "session",
                        "session_id": session_id,
                    }
                )
                record = fx_load_session(session_id)
                if record is None:
                    print(json.dumps({"kind": "error", "message": "Session not found"}))
                    sys.exit(1)
                history = record.get("history") or []
                print(
                    json.dumps(
                        {
                            "kind": "session_detail",
                            "id": record.get("id", session_id),
                            "created_at_ms": record.get("created_at_ms", 0),
                            "updated_at_ms": record.get("updated_at_ms", 0),
                            "history_len": len(history),
                            "conversation_language": record.get("conversation_language", "en"),
                            "history": history,
                        },
                        ensure_ascii=False,
                    )
                )
                return
        if "--version" in sys.argv[1:]:
            print(
                "fake-qoder 2.1.0"
                if FLAVOR == "qoder"
                else "1.6.2"
                if FLAVOR == "antigravity"
                else "command-code 1.100.1"
                if FLAVOR == "commandcode"
                else "opencode 1.18.40"
                if FLAVOR == "opencode"
                else "0.3.0-fake"
                if FLAVOR == "dsh"
                else "codebuddy 3.4.5"
            )
            return
        log(
            {
                "argv": sys.argv[1:],
                "cwd": os.getcwd(),
                "flavor": FLAVOR,
                "dsh_permission_mode": os.environ.get("DSH_PERMISSION_MODE"),
                "fx_permission_mode": permission_mode_arg() if FLAVOR == "fx" else None,
                "fx_env_permission_mode": os.environ.get("FX_PERMISSION_MODE") if FLAVOR == "fx" else None,
                "fx_env_model": os.environ.get("FX_MODEL") if FLAVOR == "fx" else None,
                "fx_env_effort": os.environ.get("FX_EFFORT") if FLAVOR == "fx" else None,
            }
        )
        if FLAVOR == "opencode" and "run" in sys.argv[1:]:
            if os.environ.get("NSH_FAKE_TITLE_FAIL"):
                sys.stderr.write("fake title failure\n")
                sys.exit(2)
            print(json.dumps({"type": "step_start", "part": {}}))
            print(
                json.dumps(
                    {
                        "type": "text",
                        "part": {"id": "part-1", "text": "Refined fake opencode title"},
                    }
                )
            )
            return
        if "--print" in sys.argv[1:] or "-p" in sys.argv[1:]:
            if os.environ.get("NSH_FAKE_TITLE_FAIL"):
                sys.stderr.write("fake title failure\n")
                sys.exit(2)
            print(
                "Refined fake qoder title"
                if FLAVOR == "qoder"
                else "Refined fake antigravity title"
                if FLAVOR == "antigravity"
                else "Refined fake codebuddy title"
            )
            return
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                msg = json.loads(line)
            except Exception:
                continue
            log({"inbound": msg})
            if "method" not in msg:
                if not self.resolve_question(msg):
                    self.resolve_permission(msg)
                continue
            method = msg.get("method")
            req_id = msg.get("id")
            params = msg.get("params", {})
            if method == "initialize":
                self.initialized = True
                if FLAVOR == "dsh":
                    send(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {
                                "protocolVersion": 1,
                                "authMethods": [],
                                "agentInfo": {
                                    "name": "deepseek-harness-acp",
                                    "version": "fake",
                                },
                                "agentCapabilities": {
                                    "promptCapabilities": {
                                        "image": False,
                                        "audio": False,
                                        "embeddedContext": False,
                                    },
                                    "sessionCapabilities": {
                                        "close": {},
                                        "list": {},
                                        "resume": {},
                                    },
                                },
                            },
                        }
                    )
                    continue
                if FLAVOR == "fx":
                    send(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {
                                "protocolVersion": 1,
                                "authMethods": [],
                                "agentInfo": {"name": "fx", "title": "fx", "version": "0.0.19"},
                                "agentCapabilities": {
                                    "loadSession": True,
                                    "promptCapabilities": {
                                        "image": True,
                                        "embeddedContext": True,
                                    },
                                    "sessionCapabilities": {
                                        "list": {},
                                        "resume": {},
                                        "close": {},
                                        "systemPrompt": {},
                                    },
                                },
                            },
                        }
                    )
                    continue
                auth_methods = (
                    [
                        {"id": "oauth-personal", "name": "Continue with Google"},
                        {"id": "gemini-api-key", "name": "Gemini API key"},
                    ]
                    if FLAVOR == "antigravity"
                    else [{"id": "fake-login", "name": "Fake login"}]
                )
                send(
                    {
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {
                            "protocolVersion": 1,
                            "authMethods": auth_methods,
                            "agentInfo": {"name": FLAVOR, "title": FLAVOR.title(), "version": "fake"},
                            "agentCapabilities": {"loadSession": True, "promptCapabilities": {"image": False, "embeddedContext": False}},
                        },
                    }
                )
            elif method == "authenticate":
                send({"jsonrpc": "2.0", "id": req_id, "result": {}})
            elif method == "session/new":
                if FLAVOR in ("commandcode", "opencode", "dsh", "fx") and os.environ.get("NSH_FAKE_ACP_AUTH_REQUIRED"):
                    message = (
                        "Authentication required"
                        if FLAVOR == "opencode"
                        else "Authentication required. Run fx login to sign in."
                        if FLAVOR == "fx"
                        else "no api key for provider route: deepseek-official"
                        if FLAVOR == "dsh"
                        else "Not authenticated. Run `cmd login` in a terminal first."
                    )
                    send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": message}})
                    continue
                if not self.initialized:
                    send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": "Invalid request: ACP connection must be initialized before 'session/new'"}})
                    continue
                session_id = SESSION_ID
                if FLAVOR == "dsh":
                    self.dsh_start_session()
                # Out-of-order notifications before the response (like CodeBuddy).
                payload = session_payload(session_id)
                if FLAVOR != "dsh":
                    notify_session_update(
                        session_id,
                        {"sessionUpdate": "config_option_update", "configOptions": payload["configOptions"]},
                    )
                available_commands = [{"name": "init", "description": "init"}]
                if FLAVOR == "fx":
                    available_commands = [
                        {"name": "compact", "description": "Compact the conversation"},
                        {"name": "rename", "description": "Rename the session"},
                    ]
                if FLAVOR == "commandcode":
                    available_commands = [
                        {"name": "compact", "description": "Summarize the conversation so far to free context", "input": {"hint": "arguments"}},
                        {"name": "review", "description": "Review changes", "input": {"hint": "arguments"}},
                        {"name": "init", "description": "init", "input": {"hint": "arguments"}},
                    ]
                notify_session_update(
                    session_id,
                    {"sessionUpdate": "available_commands_update", "availableCommands": available_commands},
                )
                send({"jsonrpc": "2.0", "id": req_id, "result": payload})
            elif method == "session/load":
                if FLAVOR == "dsh":
                    send(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {
                                "code": -32601,
                                "message": "\"Method not found\": session/load",
                                "data": {"method": "session/load"},
                            },
                        }
                    )
                    continue
                if not self.initialized:
                    send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": "Invalid request: ACP connection must be initialized before 'session/load'"}})
                    continue
                session_id = params.get("sessionId") or SESSION_ID
                # Replayed history: the client already painted it, so it ignores these.
                notify_session_update(
                    session_id,
                    {"sessionUpdate": "user_message_chunk", "messageId": "old-user", "content": {"type": "text", "text": "old prompt"}},
                )
                notify_session_update(
                    session_id,
                    {"sessionUpdate": "agent_message_chunk", "messageId": "old-agent", "content": {"type": "text", "text": "replayed old reply"}},
                )
                payload = session_payload(session_id)
                if FLAVOR in ("qoder", "commandcode"):
                    # Real Qoder and Command Code omit sessionId from the session/load response.
                    payload.pop("sessionId", None)
                send({"jsonrpc": "2.0", "id": req_id, "result": payload})
            elif method == "session/resume":
                if FLAVOR == "dsh":
                    session_id = params.get("sessionId") or SESSION_ID
                    payload = session_payload(session_id)
                    payload.pop("sessionId", None)
                    send({"jsonrpc": "2.0", "id": req_id, "result": payload})
                else:
                    send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": "\"Method not found\": session/resume"}})
            elif method == "session/prompt":
                if FLAVOR == "commandcode" and self.switching_model:
                    log({"control": "prompt_rejected_settling"})
                    send(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {
                                "code": -32000,
                                "message": "A model switch is settling; try again in a moment",
                            },
                        }
                    )
                    continue
                self.handle_prompt(msg)
            elif method == "session/steer" and FLAVOR == "codebuddy":
                blocks = msg.get("params", {}).get("contentBlocks", [])
                text = " ".join(block.get("text", "") for block in blocks)
                if "unsupported" in text:
                    send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32603, "message": "Internal error", "data": {"details": "Method not found: session/steer"}}})
                elif "refuse" in text:
                    send({"jsonrpc": "2.0", "id": req_id, "result": {"steered": False, "reason": "idle"}})
                else:
                    send({"jsonrpc": "2.0", "id": req_id, "result": {"steered": True}})
                    notify_session_update(self.session_id, {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": text}})
            elif method == "session/set_model":
                global CURRENT_MODEL
                requested = params.get("modelId")
                delay = (
                    float(os.environ.get("NSH_FAKE_ACP_SET_MODEL_DELAY", "0") or 0)
                    if FLAVOR == "commandcode"
                    else 0
                )
                if delay > 0:
                    self.switching_model = True
                    log({"control": "set_model_switching", "modelId": requested})

                    def settle_model():
                        global CURRENT_MODEL
                        if requested and requested != CURRENT_MODEL:
                            CURRENT_MODEL = requested
                        self.switching_model = False
                        payload = session_payload(self.session_id)
                        notify_session_update(
                            self.session_id,
                            {
                                "sessionUpdate": "config_option_update",
                                "configOptions": payload["configOptions"],
                            },
                        )
                        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
                        log({"control": "set_model_settled", "modelId": CURRENT_MODEL})

                    timer = threading.Timer(delay, settle_model)
                    timer.daemon = True
                    timer.start()
                    continue
                if requested and requested != CURRENT_MODEL:
                    CURRENT_MODEL = requested
                    if FLAVOR == "qoder":
                        CURRENT_CONFIG.pop("reasoning_effort", None)
                payload = session_payload(self.session_id)
                notify_session_update(
                    self.session_id,
                    {"sessionUpdate": "config_option_update", "configOptions": payload["configOptions"]},
                )
                if FLAVOR == "commandcode":
                    send({"jsonrpc": "2.0", "id": req_id, "result": {}})
                else:
                    send({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": {"modelId": CURRENT_MODEL, "configOptions": payload["configOptions"]},
                    })
            elif method == "session/delete":
                log({"control": "session/delete", "sessionId": params.get("sessionId")})
                send({"jsonrpc": "2.0", "id": req_id, "result": {}})
            elif method == "session/set_mode":
                mode_id = params.get("modeId")
                payload = session_payload(self.session_id)
                valid_modes = {item.get("id") for item in payload["modes"]["availableModes"]}
                rejection = mode_rejection(mode_id)
                if mode_id not in valid_modes or rejection:
                    code, message = rejection or (-32602, f"Invalid or unavailable mode: {mode_id}")
                    log({"control": "set_mode_error", "modeId": mode_id, "message": message})
                    send({"jsonrpc": "2.0", "id": req_id, "error": {"code": code, "message": message}})
                    continue
                CURRENT_CONFIG["mode"] = mode_id
                log({"control": "set_mode", "modeId": mode_id})
                payload = session_payload(self.session_id)
                if FLAVOR == "commandcode":
                    send({"jsonrpc": "2.0", "id": req_id, "result": {}})
                    notify_session_update(
                        self.session_id,
                        {"sessionUpdate": "current_mode_update", "currentModeId": payload["modes"]["currentModeId"]},
                    )
                else:
                    send({"jsonrpc": "2.0", "id": req_id, "result": {"modeId": mode_id}})
                    notify_session_update(
                        self.session_id,
                        {"sessionUpdate": "current_mode_update", "currentModeId": payload["modes"]["currentModeId"]},
                    )
                    notify_session_update(
                        self.session_id,
                        {"sessionUpdate": "config_option_update", "configOptions": payload["configOptions"]},
                    )
            elif method == "session/set_config_option":
                config_id = params.get("configId")
                value = params.get("value")
                payload = session_payload(self.session_id)
                valid_ids = {option.get("id") for option in payload["configOptions"]}
                if config_id not in valid_ids:
                    log({
                        "control": "set_config_option_error",
                        "configId": config_id,
                        "value": value,
                    })
                    send({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": {
                            "code": -32602,
                            "message": f"Invalid params: Unknown config option: {config_id}",
                            "data": {"configId": config_id},
                        },
                    })
                    continue
                if FLAVOR == "dsh" and config_id in ("model", "reasoning_effort"):
                    selected_option = next(
                        option for option in payload["configOptions"] if option.get("id") == config_id
                    )

                    def option_values(items):
                        values = set()
                        for item in items:
                            if isinstance(item.get("options"), list):
                                values.update(option_values(item["options"]))
                            elif item.get("value") is not None:
                                values.add(item["value"])
                        return values

                    if value not in option_values(selected_option.get("options", [])):
                        message = f"Invalid params: Unknown {config_id}: {value}"
                        log(
                            {
                                "control": "set_config_option_error",
                                "configId": config_id,
                                "value": value,
                                "message": message,
                            }
                        )
                        send(
                            {
                                "jsonrpc": "2.0",
                                "id": req_id,
                                "error": {"code": -32602, "message": message},
                            }
                        )
                        continue
                    if config_id == "model":
                        CURRENT_MODEL = value
                    else:
                        CURRENT_CONFIG["effort"] = value
                    log(
                        {
                            "control": "set_config_option",
                            "configId": config_id,
                            "value": value,
                        }
                    )
                    payload = session_payload(self.session_id)
                    send(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {"configOptions": payload["configOptions"]},
                        }
                    )
                    continue
                if FLAVOR == "fx" and config_id in ("model", "effort"):
                    selected_option = next(
                        (option for option in payload["configOptions"] if option.get("id") == config_id),
                        None,
                    )
                    if selected_option is None:
                        message = f"Invalid params: Unknown config option: {config_id}"
                        log({
                            "control": "set_config_option_error",
                            "configId": config_id,
                            "value": value,
                            "message": message,
                        })
                        send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": message}})
                        continue
                    allowed_values = {
                        option.get("value") for option in selected_option.get("options", [])
                    }
                    if value not in allowed_values:
                        message = f"Invalid params: Unknown {config_id}: {value}"
                        log({
                            "control": "set_config_option_error",
                            "configId": config_id,
                            "value": value,
                            "message": message,
                        })
                        send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": message}})
                        continue
                    if config_id == "model":
                        CURRENT_MODEL = value
                        CURRENT_CONFIG.pop("effort", None)
                    else:
                        CURRENT_CONFIG["effort"] = value
                    log({
                        "control": "set_config_option",
                        "configId": config_id,
                        "value": value,
                    })
                    payload = session_payload(self.session_id)
                    send({"jsonrpc": "2.0", "id": req_id, "result": {"configOptions": payload["configOptions"]}})
                    notify_session_update(
                        self.session_id,
                        {"sessionUpdate": "config_option_update", "configOptions": payload["configOptions"]},
                    )
                    continue
                if FLAVOR == "opencode" and config_id in ("model", "effort"):
                    selected_option = next(
                        option for option in payload["configOptions"] if option.get("id") == config_id
                    )
                    allowed_values = {
                        option.get("value") for option in selected_option.get("options", [])
                    }
                    if value not in allowed_values:
                        message = f"Invalid params: Unknown {config_id}: {value}"
                        log({
                            "control": "set_config_option_error",
                            "configId": config_id,
                            "value": value,
                            "message": message,
                        })
                        send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": message}})
                        continue
                    if config_id == "model":
                        CURRENT_MODEL = value
                        CURRENT_CONFIG.pop("effort", None)
                    CURRENT_CONFIG[config_id] = value
                    log({
                        "control": "set_config_option",
                        "configId": config_id,
                        "value": value,
                    })
                    payload = session_payload(self.session_id)
                    send({"jsonrpc": "2.0", "id": req_id, "result": {"configOptions": payload["configOptions"]}})
                    notify_session_update(
                        self.session_id,
                        {"sessionUpdate": "config_option_update", "configOptions": payload["configOptions"]},
                    )
                    continue
                if config_id == "mode":
                    mode_option = next(
                        option for option in payload["configOptions"] if option.get("id") == "mode"
                    )
                    allowed_values = {
                        option.get("value") for option in mode_option.get("options", [])
                    }
                    rejection = mode_rejection(value)
                    if value not in allowed_values or rejection:
                        code, message = rejection or (
                            -32602,
                            f"Invalid params: Invalid permission mode: {value}",
                        )
                        log({
                            "control": "set_config_option_error",
                            "configId": config_id,
                            "value": value,
                            "message": message,
                        })
                        send({"jsonrpc": "2.0", "id": req_id, "error": {"code": code, "message": message}})
                        continue
                CURRENT_CONFIG[config_id] = value
                log({
                    "control": "set_config_option",
                    "configId": config_id,
                    "value": value,
                })
                payload = session_payload(self.session_id)
                send({"jsonrpc": "2.0", "id": req_id, "result": {"configOptions": payload["configOptions"]}})
                if config_id == "mode":
                    notify_session_update(
                        self.session_id,
                        {"sessionUpdate": "current_mode_update", "currentModeId": payload["modes"]["currentModeId"]},
                    )
                notify_session_update(
                    self.session_id,
                    {"sessionUpdate": "config_option_update", "configOptions": payload["configOptions"]},
                )
            elif method == "session/cancel":
                self.cancel()
            elif method == "_codebuddy.ai/resolveInterruption":
                self.resolve_interruption(msg)
            elif method == "session/close":
                send({"jsonrpc": "2.0", "id": req_id, "result": {}})
            else:
                if req_id is not None:
                    send({"jsonrpc": "2.0", "id": req_id, "result": {}})
        if FLAVOR == "qoder":
            # Qoder prints plain-text cleanup lines to stdout on shutdown.
            sys.stdout.write("Received interrupt signal. Cleaning up resources...\n")
            sys.stdout.write("Cleanup completed. Exiting...\n")
            sys.stdout.flush()


if __name__ == "__main__":
    Agent().main()
