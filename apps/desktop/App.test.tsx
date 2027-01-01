// TSX smoke test for the Rust root component: `nsh check` type-checks it and
// `nsh test` starts the root (nsh.json "root") in a headless runner and asserts
// the first screen. The full flow (open folder -> chat -> approval -> stop ->
// resume) lives in tests/e2e.rs (cargo test, using tests/fixtures/fake-claude.py).
import { expect, open, test } from "nsh/test";

// The app detects the test runner and stays off the user's background service.
test("mounts the workspace shell", async () => {
  const app = await open(".");
  // Native hosts follow the system language, unlike the English headless runner.
  expect(app.shows("id:welcome-open-folder")).toBe(true);
});
