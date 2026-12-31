# iOS TestFlight and App Store releases

This guide covers packaging the mobile app for iOS, uploading builds to TestFlight, and keeping the public App Store listing and review metadata in sync. For local simulator/device development, see [development.md](development.md) and the `ios-device-install` skill.

## Current app identity

| Field | Value |
| --- | --- |
| Bundle ID | `app.peno.mobile` |
| App Store Connect app ID | `6852986116` |
| App Store Connect name | `Peno Remote` |
| Home screen display name | `Peno` |
| Version / build | `version` and `build` in `apps/mobile/nsh.json` (mobile line, independent of desktop `v*` and Android `android-v*` tags) |

`Peno` is already used by another developer in App Store Connect, so the store
record is named `Peno Remote`. The installed app still shows `Peno` under the
icon because `CFBundleDisplayName` comes from `nsh.json` `"name"`.

The iOS project has no `.xcodeproj`: `nsh` builds the Rust runner, assembles the
`.app` bundle, signs it with `codesign`, and zips the IPA. Xcode provides the
iOS SDK and command-line tools only. Do not add an Xcode project just for
signing.

## Signing and upload credentials

Signing and App Store Connect credentials belong outside the repository. Never
commit `.p8`, `.p12`, `.mobileprovision`, keychain files, passwords, personal
email addresses, or phone numbers. See `.gitignore` for ignored local paths.

Packaging needs:

- An **Apple Distribution** certificate installed in a keychain.
- An **App Store** provisioning profile for `app.peno.mobile` that matches the
  certificate. A development or ad-hoc profile is not valid for TestFlight or
  the App Store.
- The signing identity must contain the profile's team ID.

Uploading needs an App Store Connect team API key (App Manager, Developer, or
Admin role):

```sh
export NSH_APP_STORE_ISSUER_ID=<issuer-id>
export NSH_APP_STORE_KEY_ID=<key-id>
export NSH_APP_STORE_PRIVATE_KEY="$HOME/.appstoreconnect/private_keys/AuthKey_<key-id>.p8"
```

`nsh publish ios` reads these variables or the corresponding flags. Keep the
API key outside the checkout (for example `~/.appstoreconnect/private_keys/`).

The optional `asc` CLI is used for App Store Connect metadata, screenshots,
TestFlight review, and status checks. It is not required to build or upload an
IPA.

### Creating signing assets once

From the developer portal or `asc`:

1. Confirm the App ID `app.peno.mobile` exists under the team.
2. Create an **Apple Distribution** certificate and install it locally.
3. Create an **App Store** provisioning profile for the App ID and certificate.
4. Keep the `.mobileprovision` file outside the checkout.

If Push Notifications are needed later, enable the capability on the App ID and
recreate the App Store profile so it grants `aps-environment`. The current
release intentionally omits APNs (see [Push notifications](#push-notifications)).

## Package and verify an IPA

Use the repository script (identity/profile come from the environment):

```sh
security unlock-keychain "$HOME/.my-signing/Peno.keychain-db"

export PENO_IOS_SIGN="Apple Distribution: <Account Name> (<TEAM_ID>)"
export PENO_IOS_PROFILE="$HOME/.my-signing/AppStore.mobileprovision"

scripts/package-ios-release 0.1.0 3 /tmp/peno-ios-out
```

The script runs `nsh package --target ios --sign ... --profile ...` from
`apps/mobile`, then runs `scripts/verify-ios-release`. The verification checks:

- `codesign --verify --strict` and `--deep --strict`
- an arm64 executable slice
- bundle ID, version, and build from `apps/mobile/nsh.json` (override with
  `--version`, `--build`, `--app-id`)
- an embedded, unexpired App Store provisioning profile covering the bundle ID
- `get-task-allow = false` in both the signed entitlements and the profile
- a warning if `ITSAppUsesNonExemptEncryption` is missing

The manual equivalent is:

```sh
cd apps/mobile
nsh package --target ios \
  --sign "Apple Distribution: <Account Name> (<TEAM_ID>)" \
  --profile "$PENO_IOS_PROFILE" \
  --app-version 0.1.0 --build 3 \
  -o /tmp/peno-ios-out
../../scripts/verify-ios-release /tmp/peno-ios-out/Peno.ipa
```

Increment `build` in `apps/mobile/nsh.json` (or pass `--build`) for every
upload. App Store Connect rejects a build number that was already uploaded for
the same version.

## Release preflight

Run the read-only preflight before building a release:

```sh
export PENO_IOS_SIGN="Apple Distribution: <Account Name> (<TEAM_ID>)"
export PENO_IOS_PROFILE="$HOME/.my-signing/AppStore.mobileprovision"

export NSH_APP_STORE_ISSUER_ID=<issuer-id>
export NSH_APP_STORE_KEY_ID=<key-id>
export NSH_APP_STORE_PRIVATE_KEY="$HOME/.appstoreconnect/private_keys/AuthKey_<key-id>.p8"

scripts/check-ios-release
```

It checks:

- current branch is `main`, contains the latest `origin/main`, and the working
  tree is clean (fetch with `--no-fetch` to skip a network check, or allow local
  changes with `--allow-dirty`)
- `PENO_IOS_SIGN` is an Apple Distribution identity and `PENO_IOS_PROFILE` is an
  unexpired App Store profile covering `app.peno.mobile` with
  `get-task-allow = false`
- `nsh publish doctor ios` passes
- `nsh.json` `build` is at least the next available build number for the
  version (`--build`/`--version` override the manifest)
- `asc validate --app 6852986116` has no blocking issues
- App Privacy is published

Options: `--ipa <path>` also verifies a local IPA with
`scripts/verify-ios-release`; `--skip-asc` runs local git/signing checks only;
`--allow-non-main` allows a release branch; `--allow-dirty` permits local
changes. The script only reads state; it never uploads, submits, or expires
builds.

## Upload to TestFlight

Before uploading, you can also check the configuration directly:

```sh
cd apps/mobile
nsh publish doctor ios
```

Upload the signed IPA, wait for processing, and write its "What to Test" note
with the release script:

```sh
scripts/publish-ios-testflight /tmp/peno-ios-out/Peno.ipa \
  --group "External Testers"
```

The script verifies the IPA first, runs `nsh publish doctor ios`, uploads with
`nsh publish ios --testflight-only`, resolves the build ID, and creates or
updates the build's test notes. It does **not** submit the build for external
Beta App Review unless `--submit-review` is passed. Other options:

- `--test-notes <text>` / `--test-notes-file <path>`: custom What to Test text
- `--locale <locale>`: test notes locale (default `en-US`)
- `--group <name>`: repeatable TestFlight group attachment
- `--timeout <minutes>`: processing wait timeout
- `--dry-run`: verify the IPA and print the planned actions without uploading

Internal testers are App Store Connect team users with access to the app and do
not need Beta App Review. External testing needs Test Information, and Beta App
Review is a property of the version train: only the **first** build of a new
version needs a submission. A later build of an already approved version reaches
external testers once it is processed and attached to the group, without a
submission of its own. Such a build returns an empty list from
`asc testflight review submissions list --build-id <build-id>`, while
`asc status --app 6852986116` reports `relationToLatestBuild: sameVersionTrain`.

When the build is the first of its version, submit it after checking the
processed build:

```sh
asc testflight review submit --build-id <build-id> --confirm
asc status --app 6852986116
```

The manual upload equivalent is:

```sh
nsh publish ios .nsh/out/Peno.ipa \
  --testflight-only \
  --beta-group "External Testers"
```

Update test notes manually if needed:

```sh
asc builds test-notes create \
  --app 6852986116 --version 0.1.0 --build-number 3 --platform IOS \
  --locale en-US --whats-new "<test instructions>"
```

Test Information is configured in App Store Connect (or `asc`) and includes a
public privacy policy URL, beta app description, feedback email, and review
contact details. Do not copy personal contact details into the repository.

### Same-train beta review blocking

App Store Connect allows only one build in Beta App Review per version train, and
this only comes up when a submission is needed at all: a build of an already
approved version is distributed without one. If build N is still
`WAITING_FOR_REVIEW` and you submit build N+1 of the same version,
`asc testflight review submit` fails with:

```text
Another build in the same train is already in beta review.
```

Options:

1. Wait for the in-review build to finish, then submit the new build.
2. Expire the obsolete build (`asc builds expire --build-id <id> --confirm`)
   and submit the new build. Expiring a build can detach it from the App Store
   version; reattach the new build with
   `asc versions attach-build --version-id <version-id> --build-id <build-id>`.
3. Upload the new build under a higher marketing version (for example `0.1.1`)
   so it starts a new TestFlight train.

## App Store listing and metadata

Public listing text and screenshots are kept locally in `apps/mobile/store/`
using NSH's store layout. The directory is git-ignored and is not part of the
open-source repository; create it locally when publishing from this checkout:

```text
apps/mobile/store/en-US/description.txt
apps/mobile/store/en-US/name.txt
apps/mobile/store/en-US/subtitle.txt
apps/mobile/store/en-US/keywords.txt
apps/mobile/store/en-US/promotional_text.txt
apps/mobile/store/en-US/support_url.txt
apps/mobile/store/en-US/marketing_url.txt
apps/mobile/store/en-US/privacy_policy_url.txt
apps/mobile/store/en-US/screenshots/phone/01-home.jpg
apps/mobile/store/en-US/screenshots/tablet/01-home.jpg
apps/mobile/store/zh-Hans/...
```

`nsh publish doctor ios` reports how many locales and screenshots it finds when
the local directory is present. A fresh clone has none; App Store Connect stays
the source of truth, and the public listing can be recreated from it.

One-time App Store Connect setup that is not stored in `nsh.json`:

- Create the app record for `app.peno.mobile` before using `nsh publish`.
- Set primary and secondary categories, age rating, copyright, content rights
  declaration, price (free), and territory availability.
- Publish the App Privacy declaration. With `asc web privacy`, `pull` and `plan`
  are read-only: apply the declaration and publish it explicitly:
  ```sh
  asc web privacy pull --app 6852986116 --out /tmp/privacy.json
  asc web privacy apply --app 6852986116 --file /tmp/privacy.json
  asc web privacy publish --app 6852986116 --confirm
  ```
- Fill Test Information and App Store review contact details (private, outside
  the repo).

If you run the full `nsh publish ios` (without `--testflight-only`), it can write
the public listing and screenshots from `apps/mobile/store/` into the App Store
version. `--testflight-only` does not touch listing metadata.

### Screenshots

Requirements:

- Screenshot files must be **RGB PNG or JPEG without alpha**; simulator PNGs
  carry an alpha channel and are rejected by App Store Connect. `sips -s format
  jpeg ...` flattens them to an accepted JPEG.
- iPhone 6.9" (`APP_IPHONE_67`, currently 1320×2868) and iPad 13"
  (`APP_IPAD_PRO_3GEN_129`, currently 2064×2752) sets are required because the
  app's `UIDeviceFamily` includes iPad.
- Keep screenshots free of personal data, real hostnames from a private
  machine, and real account identifiers. Use demo session data.
- Use the simulator language settings to capture localized chrome:
  ```sh
  xcrun simctl spawn <udid> defaults write .GlobalPreferences AppleLanguages -array en-US
  xcrun simctl spawn <udid> defaults write .GlobalPreferences AppleLocale en_US
  xcrun simctl shutdown <udid> && xcrun simctl boot <udid>
  ```
  Use `zh-Hans-CN` / `zh_CN` for Chinese. Reboot the simulator after writing
  the language preferences before launching the app.
- Capture screenshots from the simulator with `xcrun simctl io <udid> screenshot
  <file>`. For reproducible release screenshots, use a temporary dev-only harness
  with synthetic session data (never ship that harness or its environment switch
  in the release build).

Use `asc screenshots validate --path <dir> --device-type ...` before uploading,
then `asc screenshots upload`.

## Export compliance

`apps/mobile/nsh.json` currently sets `ITSAppUsesNonExemptEncryption = false`
and `store.ios.usesNonExemptEncryption = false`. The mobile link uses the
`peno-link` Noise implementation (`snow`, ChaCha20-Poly1305, X25519, SHA-2).
That is standard cryptography, but the classification should be reviewed before
each public App Store release; if the classification changes, update both the
Info.plist value and `store.ios.usesNonExemptEncryption`, then answer the
export-compliance question in App Store Connect.

## Push notifications

APNs is intentionally disabled in the current release:

- The App ID and App Store profile do not include `aps-environment`.
- `nsh-extra`'s `push` feature still adds `UIBackgroundModes =
  remote-notification` to `Info.plist`.
- On iOS, APNs registration fails and is ignored; the app continues to work in
  the foreground and over LAN/relay. TestFlight test notes should mention that
  background push is not available.
- Enabling push later requires the Push Notifications capability on the App ID,
  a regenerated App Store profile, and production APNs configuration on the
  official relay (`topic` set to `app.peno.mobile`, `sandbox: false`).

## References

- `scripts/package-ios-release`: signed IPA packaging wrapper
- `scripts/verify-ios-release`: local IPA verification
- `scripts/publish-ios-testflight`: upload, processing wait, test notes, and optional Beta App Review submission
- `scripts/check-ios-release`: read-only git, signing, build number, App Store validation, and App Privacy preflight
- `.agents/skills/ios-testflight-release/SKILL.md`: agent workflow and pitfalls
- [development.md](development.md): simulator and desktop development setup
