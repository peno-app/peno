---
name: ios-testflight-release
description: 'Package and release the Peno mobile app to TestFlight and the App Store: sign and verify an iOS IPA, upload with nsh publish, manage TestFlight test notes/group review, and fill App Store Connect metadata with asc. Use when building a release iOS IPA, submitting a TestFlight build for review, or updating App Store listing/screenshots/privacy.'
---

# iOS TestFlight and App Store release

The iOS app is a Rust NSH project at `apps/mobile` with **no `.xcodeproj`**.
`nsh package --target ios --sign ... --profile ...` builds and signs the IPA;
`nsh publish ios` uploads it; `asc` handles App Store Connect metadata,
screenshots, TestFlight review, and status checks. Full background and
open-source setup rules are in `docs/ios-release.md`.

## Non-negotiables

- Never commit or print secrets, `.p8`, `.p12`, `.mobileprovision`,
  `.provisionprofile`, signing keychains, Apple ID passwords, or personal
  phone numbers/emails. Use environment variables, CI secrets, or local files
  outside the repository (`.gitignore` already covers common local names).
- Public listing text, privacy URLs, support URLs, and screenshots live in
  `apps/mobile/store/` (and `store` in `apps/mobile/nsh.json`). Private review
  contact details stay in App Store Connect.
- Use an **Apple Distribution** identity and an **App Store** provisioning
  profile. Development/Ad Hoc profiles fail TestFlight/App Store upload.
- Keep `apps/mobile/nsh.json` `build` increasing for every upload. Do not reuse
  an uploaded `(version, build)` pair. The mobile version line is independent of
  desktop `v*` and Android `android-v*` release tags.
- Run `scripts/verify-ios-release` before every upload.
- Do not run real agent CLIs in tests or store test/screenshot fixtures in the
  release build.

## Preflight

1. Confirm the release commit is on latest `main` and the working tree changes
   are intentional.
2. Export signing and upload credentials outside the checkout, then run the
   read-only preflight script:
   ```sh
   export PENO_IOS_SIGN="Apple Distribution: <Account Name> (<TEAM_ID>)"
   export PENO_IOS_PROFILE="$HOME/.my-signing/AppStore.mobileprovision"
   export NSH_APP_STORE_ISSUER_ID=...
   export NSH_APP_STORE_KEY_ID=...
   export NSH_APP_STORE_PRIVATE_KEY="$HOME/.appstoreconnect/private_keys/AuthKey_<key-id>.p8"

   scripts/check-ios-release
   ```
   It checks git main freshness/cleanliness, signing identity and profile,
   `nsh publish doctor ios`, the next available ASC build number, `asc validate`,
   and App Privacy publication. Use `--ipa <path>` to verify an existing IPA,
   `--skip-asc` for local-only checks, `--allow-dirty` to allow local changes,
   and `--no-fetch` to skip fetching `origin/main`. It never uploads or mutates
   App Store Connect.
3. If you need the individual checks manually:
   ```sh
   security unlock-keychain "$PENO_IOS_KEYCHAIN"   # if a dedicated keychain is used
   security find-identity -v -p codesigning | grep "Apple Distribution"
   security cms -D -i "$PENO_IOS_PROFILE" | plutil -p - | grep -E 'application-identifier|ExpirationDate'
   cd apps/mobile && nsh publish doctor ios
   ```

## Build and verify

```sh
export PENO_IOS_SIGN="Apple Distribution: <Account Name> (<TEAM_ID>)"
export PENO_IOS_PROFILE="$HOME/.my-signing/AppStore.mobileprovision"

scripts/package-ios-release <version> <build> /tmp/peno-ios-out
scripts/verify-ios-release /tmp/peno-ios-out/Peno.ipa \
  --version <version> --build <build>
```

`package-ios-release` passes `--app-version`/`--build` to `nsh package` and
checks the signed IPA. It verifies arm64, codesign (`--strict --deep`), bundle
ID/version/build, unexpired App Store profile, and `get-task-allow = false`.
It does not modify `nsh.json`; update `build` (and commit when appropriate) so
the repository matches the uploaded build.

Inspect manually if needed:

```sh
unzip -q -o /tmp/peno-ios-out/Peno.ipa -d /tmp/peno-ipa
codesign --verify --strict --verbose=2 /tmp/peno-ipa/Payload/Peno.app
codesign -d --entitlements :- /tmp/peno-ipa/Payload/Peno.app
```

## Upload and TestFlight review

Use the publish script by default; it verifies the IPA, uploads, waits for
processing, and writes the build's test notes, but does **not** submit external
Beta App Review unless `--submit-review` is passed:

```sh
scripts/publish-ios-testflight /tmp/peno-ios-out/Peno.ipa \
  --group "External Testers"
```

Options: `--test-notes <text>` / `--test-notes-file <path>`, `--locale <locale>`
(default `en-US`), repeatable `--group`, `--timeout <minutes>`, and `--dry-run`
to verify and print planned commands without uploading. Pass `--submit-review`
only after the build is verified, and only when it is the first build of its
version train; a build that joins an already approved version needs no review.

- Internal testers are App Store Connect team users with app access; no Beta
  App Review is needed.
- External testers need Test Information (including a public privacy policy URL)
  and a Beta App Review approval on the version train. Only the **first** build of
  a new version needs a submission: once a build of that version is approved,
  later builds attached to the external group reach external testers on their own.
  Such a build has no submission record of its own
  (`asc testflight review submissions list --build-id <build-id>` returns empty)
  while `asc status` reports `relationToLatestBuild: sameVersionTrain`. Check
  `asc status --app 6852986116` before submitting.
- Old build test notes do not carry over; the script creates or updates them.
- Submit only for the first build of a version train (or via `--submit-review`):
  ```sh
  asc testflight review submit --build-id <build-id> --confirm
  asc status --app 6852986116
  ```

### If another build is already in review

App Store Connect allows only one Beta App Review submission per version train.
`Another build is in review` (or `Another build in the same train is already in
beta review`) means a previous build of the same version is still waiting. This
only bites on the first build of a train; a later build of an already approved
version needs no submission at all.

- Wait for it to finish, then submit again, **or**
- Expire the obsolete build (`asc builds expire --build-id <old-id> --confirm`)
  and submit the new build. Expiring can detach the old build from the App
  Store version; reattach the new build:
  ```sh
  asc versions attach-build --version-id <version-id> --build-id <new-build-id>
  ```
- Never expire a build blindly: it is irreversible for TestFlight. Prefer
  waiting or bumping the marketing version (for example `0.1.1`) if the old
  build is still wanted.

## App Store listing, screenshots, and privacy

- Public listing text and screenshots are kept locally in
  `apps/mobile/store/<locale>/` (`name.txt`, `subtitle.txt`, `description.txt`,
  `keywords.txt`, `promotional_text.txt`, `support_url.txt`, `marketing_url.txt`,
  `privacy_policy_url.txt`, `screenshots/{phone,tablet}/*.jpg`). This directory
  is git-ignored and must not be committed to the open-source repository; App
  Store Connect remains the source of truth.
- `nsh publish doctor ios` reports `2 locales, 16 App Store screenshots` only
  when the local store assets exist; a fresh clone has none.
- Screenshot rules: RGB PNG/JPEG **without alpha** (simulator PNGs have alpha;
  flatten with `sips -s format jpeg`), iPhone 6.9" (`APP_IPHONE_67`) and iPad
  13" (`APP_IPAD_PRO_3GEN_129`) because the app supports iPad. Use synthetic
  demo data only.
- `asc validate --app 6852986116` should report 0 blocking issues before App
  Store submission.
- App Privacy is published via `asc web privacy` (apply then publish; `pull` and
  `plan` alone do not publish):
  ```sh
  asc web privacy pull --app 6852986116 --out /tmp/peno-privacy.json
  asc web privacy apply --app 6852986116 --file /tmp/peno-privacy.json
  asc web privacy publish --app 6852986116 --confirm
  ```
- One-time App Store Connect fields not stored in the repo: app record, primary
  and secondary category, age rating, copyright, content rights, free price and
  territory availability, Test Information, and review contact details.
- The App Store Connect record name is `Peno Remote` because `Peno` is globally
  taken. The home-screen name remains `Peno` via `CFBundleDisplayName`.

## Known pitfalls

| Symptom | Cause / fix |
| --- | --- |
| `The app name you entered is already being used` | App Store Connect names are globally unique; use the existing record name or a variant. `CFBundleDisplayName` is unaffected. |
| `Another build is in review` | Same version train already has a build in Beta App Review; see above. |
| Build rejected for icon/screenshot alpha | Flatten PNG/JPEG to RGB without alpha before uploading (`sips -s format jpeg`). |
| `App Privacy` publish returns `APP_DATA_USAGES_REQUIRED` | Run `asc web privacy apply` first, then `publish`. |
| `users update` returns 403 | API key lacks Admin permission to change team-user app visibility. Use an Admin key only for that operation and remove it when no longer needed; do not commit it. |
| Profile doesn't cover app id / signing fails | Profile is Development/Ad Hoc or for another bundle ID; create an App Store profile for `app.peno.mobile`, check expiry and team match. |
| Push registration fails silently | APNs is disabled in this release: no `aps-environment` entitlement although `nsh-extra` adds `UIBackgroundModes = remote-notification`. Document it in test notes; enable capability + production profile when implementing push. |
| Export compliance unanswered | `ITSAppUsesNonExemptEncryption`/`store.ios.usesNonExemptEncryption` missing or incorrect; review the Noise/crypto classification before changing it. |
