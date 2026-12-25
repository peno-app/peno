// Run with: npx --package typescript -- node --test relay-v1.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const fixture = new URL("../fixtures/relay-v1.jsonl", import.meta.url);
const lines = readFileSync(fixture, "utf8").trimEnd().split("\n");
const expected = lines.map(line => JSON.parse(line));

test("relay v1 sample identifiers and opaque values use the expected encodings", () => {
  for (const frame of expected.flatMap(frame => [frame, ...(frame.pairs ?? [])])) {
    for (const [key, value] of Object.entries(frame)) {
      if (key.endsWith("_id")) assert.match(value, /^[\w-]{1,64}$/);
      if (key === "code") assert.match(value, /^[\w-]{16}\.[\w-]{22}$/);
      if (key === "push_token") assert.match(value, /^[\da-fA-F]{64}$/);
      if (["public_key", "token", "payload"].includes(key)) {
        const bytes = Buffer.from(value, "base64url");
        assert.equal(bytes.toString("base64url"), value);
        if (key === "payload") assert.ok(bytes.length > 0);
        else assert.equal(bytes.length, 32);
      }
    }
  }
});

test("relay v1 fixtures satisfy the wire types and round-trip", async () => {
  await checkFixtures(expected, `
    type Frame = Wire.RelayRequest | Wire.RelayResponse;
    type Missing = AssertNever<Exclude<Frame["type"], Fixture["type"]>>;
    type MissingError = AssertNever<Exclude<Wire.ErrorCode, Extract<Fixture, {type: "error"}>["error"]>>;
  `);
});

test("session v1 fixtures satisfy the wire types and round-trip", async () => {
  const fixture = new URL("../fixtures/sessions-v1.jsonl", import.meta.url);
  const frames = readFileSync(fixture, "utf8").trimEnd().split("\n").map(line => JSON.parse(line));
  await checkFixtures(frames, `
    type Frame = Wire.HostFrame | Wire.Update;
    type MissingUpload = AssertNever<Exclude<Wire.PhoneFrame["type"], Extract<Fixture, Wire.PhoneFrame>["type"]>>;
    type Commands = Extract<Fixture, Wire.Query>["command"];
    type Views = Extract<Fixture, Wire.Update>["view"];
    type Sessions = Extract<Views, {type: "sessions"}>["sessions"][number];
    type Messages = Extract<Views, {type: "conversation"}>["messages"][number];
    type HistoryMessages = Extract<Views, {type: "history"}>["messages"][number];
    type MissingCommand = AssertNever<Exclude<Wire.Command["type"], Commands["type"]>>;
    type MissingView = AssertNever<Exclude<Wire.View["type"], Views["type"]>>;
    type MissingStatus = AssertNever<Exclude<Wire.Status, Sessions["status"]>>;
    type MissingMessage = AssertNever<Exclude<Wire.Message["type"], Messages["type"] | HistoryMessages["type"]>>;
    type MissingToolStatus = AssertNever<Exclude<Wire.ToolStatus, Extract<Messages, {type: "tool"}>["status"]>>;
    type MissingTone = AssertNever<Exclude<Wire.NoticeTone, Extract<Messages, {type: "notice"}>["tone"]>>;
    type MissingProblem = AssertNever<Exclude<Wire.Problem, Extract<Views, {type: "error"}>["reason"]>>;
    type Interactions = Extract<Views, {type: "conversation"}>["interaction"];
    type MissingDecision = AssertNever<Exclude<Wire.Decision, Extract<Commands, {type: "respond"}>["decision"]>>;
    type MissingCapability = AssertNever<Exclude<keyof Wire.Capabilities, keyof Extract<Views, {type: "sessions"}>["capabilities"]>>;
    type Controls = Extract<Views, {type: "conversation"}>["controls"];
    type MissingControl = AssertNever<Exclude<keyof Wire.SessionControls, keyof Controls>>;
    type MissingControlModel = AssertNever<Exclude<keyof Wire.ModelOption, keyof Controls["models"][number]>>;
    type MissingAgent = AssertNever<Exclude<keyof Wire.AgentOption, keyof Extract<Views, {type: "sessions"}>["agents"][number]>>;

    // @ts-expect-error Unexpected query field.
    const extraQuery: Wire.Query = { id: 1, command: { type: "list" }, extra: true };
    // @ts-expect-error List takes no session.
    const extraCommand: Wire.Query = { id: 1, command: { type: "list", session: 7 } };
    // @ts-expect-error Every directory group carries its visible session rows.
    const missingSessions: Wire.Workspace = { id: 2, name: "Studio", collapsed: true, truncated: false };
    // @ts-expect-error A row in another group must be selected by workspace ID.
    const selectIncomplete: Wire.Query = { id: 1, command: { type: "select_workspace" } };
    const selectWorkspace: Wire.Query = { id: 2, command: { type: "select_workspace", workspace: 2 } };
    // @ts-expect-error Disclosure is local and cannot issue a generic command.
    const expandFolder: Wire.Query = { id: 3, command: { type: "expand_workspace", workspace: 2 } };
    // @ts-expect-error Send requires text.
    const incomplete: Wire.Query = { id: 1, command: { type: "send", session: 7 } };
    // @ts-expect-error Stop requires session.
    const stopIncomplete: Wire.Query = { id: 1, command: { type: "stop" } };
    // @ts-expect-error Respond requires a decision.
    const respondIncomplete: Wire.Query = { id: 1, command: { type: "respond", session: 7, request_id: "req_1" } };
    // @ts-expect-error History requires a before id.
    const historyIncomplete: Wire.Query = { id: 1, command: { type: "history", session: 7 } };
    // @ts-expect-error Skills are scoped to the open session.
    const skillsIncomplete: Wire.Query = { id: 1, command: { type: "skills", offset: 0 } };
    // @ts-expect-error Slash suggestions never carry a host file path.
    const skillWithPath: Wire.SlashOption = { token: "/deploy", description: "", group: "skill", local: false, path: "/tmp/skill" };
    // @ts-expect-error Pin requires pinned.
    const pinIncomplete: Wire.Query = { id: 1, command: { type: "pin", session: 7 } };
    // @ts-expect-error SetModel requires a model id.
    const modelIncomplete: Wire.Query = { id: 1, command: { type: "set_model", session: 7 } };
    // @ts-expect-error Unknown decision.
    const badDecision: Wire.Query = { id: 1, command: { type: "respond", session: 7, request_id: "req_1", decision: "maybe" } };
    // @ts-expect-error Quotas takes no provider.
    const quotasScoped: Wire.Query = { id: 1, command: { type: "quotas", provider: "claude" } };
    // @ts-expect-error refresh_quotas provider must be a string.
    const refreshBadProvider: Wire.Query = { id: 1, command: { type: "refresh_quotas", provider: 5 } };
    const refreshAll: Wire.Query = { id: 1, command: { type: "refresh_quotas" } };
    const refreshOne: Wire.Query = { id: 1, command: { type: "refresh_quotas", provider: "claude" } };
    // @ts-expect-error Unknown command.
    const unknown: Wire.Query = { id: 1, command: { type: "frobnicate", session: 7 } };
    // @ts-expect-error Unexpected update field.
    const extraUpdate: Wire.Update = { reply: 1, view: { type: "error", reason: "busy" }, extra: true };
    // @ts-expect-error Unexpected view field.
    const extraView: Wire.Update = { reply: 1, view: { type: "error", reason: "busy", extra: true } };
    const interaction: Interactions = { type: "approval", request_id: "req_1", tool: "Write", summary: "note.txt" };
    const capabilities: Extract<Views, {type: "sessions"}>["capabilities"] = {
      stop: true, approvals: true, allow_always: true, queue: true, controls: true, manage: true, quotas: true,
    };
  `);
});

async function checkFixtures(expected, checks) {
  const protocol = fileURLToPath(new URL("./index.ts", import.meta.url));
  const dir = mkdtempSync(join(tmpdir(), "protocol-v1-"));
  try {
    // Check the actual JSON literals, not JSON.parse's untyped result.
    const source = join(dir, "frames.mts");
    writeFileSync(source, `
      import type * as Wire from ${JSON.stringify(protocol)};
      export const frames = [${expected.map(frame => JSON.stringify(frame)).join(",\n")}] satisfies Frame[];
      type Fixture = typeof frames[number];
      type AssertNever<T extends never> = T;
      ${checks}
    `);
    execFileSync("tsc", ["--strict", "--exactOptionalPropertyTypes", "--noEmit",
      "--allowImportingTsExtensions", "--module", "nodenext", source], { stdio: "inherit" });
    const { frames } = await import(pathToFileURL(source));
    assert.deepEqual(JSON.parse(JSON.stringify(frames)), expected);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
