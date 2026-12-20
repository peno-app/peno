// TSX smoke test for the Rust root component: `nsh check` type-checks it and
// `nsh test` starts the root (nsh.json "root") in a headless runner and asserts
// the first screen. The full flow (open folder -> chat -> approval -> stop ->
// resume) lives in tests/e2e.rs (cargo test, using tests/fixtures/fake-claude.py).
import { expect, open, test } from "nsh/test";

test("mounts the workspace shell", async () => {
  const app = await open(".");
  const texts = app.texts();
  expect(texts).toContain("Native Agent IDE");
  expect(texts).toContain("Workspaces");
  expect(texts).toContain("Open Folder");
  expect(texts).toContain("+ New Session");
});
