#!/usr/bin/env python3
import json
import os
import runpy
import sys

if len(sys.argv) > 1 and sys.argv[1] == "usage":
    print(
        json.dumps(
            {
                "status": "ERROR",
                "error": "Please sign in to view account usage.",
            }
        )
    )
    sys.exit(0)

os.environ["NSH_FAKE_ACP_FLAVOR"] = "antigravity"

runpy.run_path(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake-acp.py"), run_name="__main__")
