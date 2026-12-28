#!/usr/bin/env python3
"""Return offline native CLI manifests, digests and tarballs. No network."""
import gzip
import hashlib
import io
import json
import pathlib
import sys
import tarfile
import time

args = sys.argv[1:]
assert args[0] == "-q" and args[args.index("--proto") + 1] == "=https"
assert "-L" not in args and "--location" not in args
out = pathlib.Path(args[args.index("--output") + 1])
url = args[-1]
home = pathlib.Path.home()
assert out.is_relative_to(home)
version = "v0.0.21"
fx_root = "https://releases.fx.sh/"
agy_root = "https://storage.googleapis.com/antigravity-public/antigravity-cli/"
manifest = "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/"
if (home / "hold-native").exists():
    (home / "native-started").touch()
    while (home / "hold-native").exists():
        time.sleep(0.02)
if url == fx_root + "latest.txt":
    out.write_text(version + "\n")
    sys.exit(0)
fx = url.startswith(fx_root)
member = "fx" if fx else "antigravity"
# Test binaries are independent of the user's PATH and of the real agents.
program = b'#!/bin/sh\nif [ "$1" = --help ]; then echo "Fast, native coding agent for the terminal."; else echo 1.6.4; fi\n'
stream = io.BytesIO()
with tarfile.open(fileobj=stream, mode="w") as archive:
    entry = tarfile.TarInfo(member)
    entry.size = len(program)
    archive.addfile(entry, io.BytesIO(program))
payload = gzip.compress(stream.getvalue(), mtime=0)
if fx:
    assert url.startswith(fx_root + version + "/fx-")
    if url.endswith(".sha256"):
        filename = url.rsplit("/", 1)[1][:-7]
        out.write_text(f"{hashlib.sha256(payload).hexdigest()}  {filename}\n")
        sys.exit(0)
elif url.startswith(manifest):
    assert url.endswith(".json")
    out.write_text(json.dumps({"url": agy_root + "test/agy.tar.gz", "sha512": hashlib.sha512(payload).hexdigest()}))
    sys.exit(0)
else:
    assert url == agy_root + "test/agy.tar.gz"
assert url.endswith(".tar.gz")
out.write_bytes(payload + (b"corrupt" if (home / "corrupt").exists() else b""))
