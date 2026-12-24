#!/usr/bin/env python3
"""Fake keep-awake helper for desktop e2e tests.

The app points NSH_KEEP_AWAKE_BIN here when prevent-sleep is enabled.
Each invocation appends its arguments and pid to NSH_FAKE_KEEP_AWAKE_LOG and
stays alive until the daemon stops it.
"""
import os
import sys
import time

log = os.environ.get("NSH_FAKE_KEEP_AWAKE_LOG")
if log:
    with open(log, "a") as handle:
        handle.write(
            f"start pid={os.getpid()} args={' '.join(sys.argv[1:])}\n"
        )
        handle.flush()

while True:
    time.sleep(0.05)
