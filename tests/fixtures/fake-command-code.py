#!/usr/bin/env python3
import os
import runpy
import sys

os.environ["NSH_FAKE_ACP_FLAVOR"] = "commandcode"

runpy.run_path(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake-acp.py"), run_name="__main__")
