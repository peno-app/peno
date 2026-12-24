#!/usr/bin/env python3
import os
import runpy

os.environ["NSH_FAKE_ACP_FLAVOR"] = "antigravity"

runpy.run_path(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake-acp.py"), run_name="__main__")
