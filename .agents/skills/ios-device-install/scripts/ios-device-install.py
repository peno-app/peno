#!/usr/bin/env python3
"""Package, install, and launch the Rust-only NSH iOS app on a paired physical iPhone."""

import argparse
import fnmatch
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
APP = ROOT / "apps/mobile"
PROFILE_DIRS = [
    Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles",
    Path.home() / "Library/MobileDevice/Provisioning Profiles",
]


def fail(message):
    sys.exit(f"error: {message}")


def decode_profile(path):
    try:
        out = subprocess.run(
            ["security", "cms", "-D", "-i", str(path)],
            capture_output=True,
            check=True,
        )
        return plistlib.loads(out.stdout)
    except Exception:
        return None


def select_device(requested):
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "devices.json"
        subprocess.run(
            ["xcrun", "devicectl", "list", "devices", "--json-output", str(path)],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        entries = json.loads(path.read_text())["result"]["devices"]
    found = []
    for entry in entries:
        props = entry.get("properties", {})
        hardware = props.get("hardware", {})
        if hardware.get("fidelity") != "physical":
            continue
        if (props.get("connection") or {}).get("pairingState") != "paired":
            continue
        found.append((props.get("state", {}).get("name", ""), hardware["udid"]))
    if requested:
        for name, udid in found:
            if requested.lower() in (name.lower(), udid.lower()):
                return udid
        fail(f"paired physical iPhone not found: {requested}")
    if len(found) != 1:
        fail(
            "pass --device; paired physical iPhones: "
            + ", ".join(f"{name} ({udid})" for name, udid in found)
        )
    return found[0][1]


def select_profile(bundle_id, udid, override):
    if override:
        path = Path(override).expanduser()
        profile = decode_profile(path)
        if not profile:
            fail(f"cannot decode provisioning profile: {path}")
        return path, profile
    candidates = []
    for folder in PROFILE_DIRS:
        for path in folder.glob("*.mobileprovision"):
            profile = decode_profile(path)
            if not profile:
                continue
            app_id = (profile.get("Entitlements") or {}).get("application-identifier", "")
            pattern = app_id.split(".", 1)[1] if "." in app_id else ""
            if not fnmatch.fnmatchcase(bundle_id, pattern):
                continue
            if udid not in (profile.get("ProvisionedDevices") or []):
                continue
            expires = profile.get("ExpirationDate")
            if isinstance(expires, datetime):
                if expires <= datetime.now(timezone.utc).replace(tzinfo=None):
                    continue
            candidates.append((expires or datetime.min, path, profile))
    if not candidates:
        fail("no valid provisioning profile covers this app id and device; pass --profile")
    _, path, profile = max(candidates, key=lambda item: item[0])
    return path, profile


def select_identity(team, override):
    if override:
        return override
    output = subprocess.run(
        ["security", "find-identity", "-v", "-p", "codesigning"],
        capture_output=True,
        text=True,
    ).stdout
    for name in re.findall(r'"([^"]+)"', output):
        if not name.startswith("Apple Development:"):
            continue
        cert = subprocess.run(
            ["security", "find-certificate", "-c", name, "-p"],
            capture_output=True,
            text=True,
        )
        if cert.returncode != 0:
            continue
        subject = subprocess.run(
            ["openssl", "x509", "-noout", "-subject", "-nameopt", "RFC2253"],
            input=cert.stdout,
            capture_output=True,
            text=True,
        ).stdout
        if f"OU={team}" in subject:
            return name
    fail(f"no Apple Development identity for team {team}; pass --sign")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--device", help="paired physical iPhone name or UDID")
    parser.add_argument("--sign", help="codesigning identity name")
    parser.add_argument("--profile", help=".mobileprovision path")
    args = parser.parse_args()

    manifest = json.loads((APP / "nsh.json").read_text())
    bundle_id, name = manifest["id"], manifest["name"]
    nsh = shutil.which("nsh") or str(Path.home() / ".local/bin/nsh")
    if not Path(nsh).is_file():
        fail("nsh not found")

    udid = select_device(args.device)
    profile_path, profile = select_profile(bundle_id, udid, args.profile)
    team = (profile.get("TeamIdentifier") or [None])[0]
    if not team:
        fail("provisioning profile has no TeamIdentifier")
    identity = select_identity(team, args.sign)
    print(f"device: {udid}\nprofile: {profile_path}\nteam: {team}\nsign: {identity}")

    # nsh's built-in crate downloader fails when proxy environment variables are set.
    env = {
        key: value
        for key, value in os.environ.items()
        if key.lower() not in ("http_proxy", "https_proxy", "all_proxy")
    }
    subprocess.run(
        [
            nsh,
            "package",
            "--target",
            "ios",
            "--sign",
            identity,
            "--profile",
            str(profile_path),
        ],
        cwd=APP,
        check=True,
        env=env,
    )
    out_dir = APP / ".nsh" / "out"
    ipa = out_dir / f"{name}.ipa"
    if not ipa.is_file():
        ipas = sorted(out_dir.glob("*.ipa"), key=lambda p: p.stat().st_mtime, reverse=True)
        if not ipas:
            fail("nsh package did not create an IPA")
        ipa = ipas[0]
    subprocess.run(
        ["xcrun", "devicectl", "device", "install", "app", "--device", udid, str(ipa)],
        check=True,
    )
    try:
        subprocess.run(
            ["xcrun", "devicectl", "device", "process", "launch", "--device", udid, bundle_id],
            check=True,
        )
    except subprocess.CalledProcessError:
        fail("installed, but could not launch; unlock the iPhone and open the app")


if __name__ == "__main__":
    main()
