#!/usr/bin/env python3
"""Offline, user-local npm fixture. Never dispatch to a package manager."""
import os
from pathlib import Path
import shutil
import sys
import time

args = sys.argv[1:]
assert args[:3] == ["install", "--global", "--prefix"]
assert "--registry=https://registry.npmjs.org/" in args
assert "--userconfig=/dev/null" in args
assert "--engine-strict" in args
assert "NODE_OPTIONS" not in os.environ
assert "NPM_CONFIG_REGISTRY" not in os.environ
home = Path.home()
prefix = Path(args[3])
assert prefix.samefile(Path.cwd())
assert prefix.parent.samefile(home / ".local/share/peno/agents")
name = {
    "@openai/codex": "codex",
    "@earendil-works/pi-coding-agent": "pi",
    "@anthropic-ai/claude-code": "claude",
}[args[-1]]
if name == "pi":
    assert "--ignore-scripts" in args
with (home / "attempts").open("a") as log:
    print(name, file=log)
if (home / "network-error").exists():
    sys.exit("npm error code ETIMEDOUT - secret diagnostic should not appear")
if (home / "no-bin").exists():
    sys.exit(0)
if (home / "hold").exists():
    (home / "started").touch()
    while (home / "hold").exists():
        time.sleep(0.02)
(prefix / "bin").mkdir()
shutil.copy2(Path(__file__).with_name(f"fake-{name}.py"), prefix / "bin" / name)
