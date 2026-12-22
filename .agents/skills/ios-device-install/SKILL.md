---
name: ios-device-install
description: Package, install, and launch the Rust-only NSH iOS app on a paired physical iPhone. Use when testing the mobile app on a real device, or when `nsh run --target ios --device` refuses a Rust-only app.
---

# iOS device install

`nsh run --target ios --device` refuses Rust-only NSH apps on physical devices. This skill
packages the app with `nsh package --target ios`, then installs and launches the signed IPA
with `xcrun devicectl`.

From the repository root:

```sh
.agents/skills/ios-device-install/scripts/ios-device-install.py
```

The script reads `apps/mobile/nsh.json` for the app id and name, selects the only paired
physical iPhone (or matches `--device <name-or-udid>`), picks a valid provisioning profile for
that app id and device, and matches the Apple Development identity to the profile's team.
Nothing device- or signing-specific is stored in the repository.

Optional overrides:

```sh
# Multiple paired iPhones
.agents/skills/ios-device-install/scripts/ios-device-install.py --device <name-or-udid>

# Explicit signing identity or provisioning profile
.agents/skills/ios-device-install/scripts/ios-device-install.py \
  --sign "Apple Development: <name>" --profile /path/to/profile.mobileprovision
```

Requirements: Xcode command line tools, Python 3, `nsh` (0.10.1) on `PATH` or in
`~/.local/bin`, and a paired unlocked iPhone with Developer Mode enabled.

If no profile matches, open the app in Xcode once or add the device to the App ID so automatic
signing refreshes profiles. For simulator builds, install the missing Rust target with
`rustup target add aarch64-apple-ios-sim` and use `nsh run --target ios --device <simulator>`.
