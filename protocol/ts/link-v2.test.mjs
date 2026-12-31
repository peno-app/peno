// Run with: npx --package typescript -- node --test link-v2.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

function readJsonLines(url) {
  return readFileSync(url, "utf8")
    .trimEnd()
    .split("\n")
    .map(line => JSON.parse(line));
}

const relayFixture = new URL("../fixtures/relay-v2.jsonl", import.meta.url);
const directFixture = new URL("../fixtures/direct-v2.jsonl", import.meta.url);
const appFixture = new URL("../fixtures/app-v2.jsonl", import.meta.url);
const inviteFixture = new URL("../fixtures/invite-v2.txt", import.meta.url);

const relayFrames = readJsonLines(relayFixture);
const directFrames = readJsonLines(directFixture);
const appFrames = readJsonLines(appFixture);

test("link v2 sample identifiers and opaque values use the expected encodings", () => {
  for (const frame of relayFrames) assert.equal(frame.v, 2);
  for (const frame of directFrames) assert.equal(frame.v, 2);
  for (const frame of [...relayFrames.flatMap(frame => [frame, ...(frame.pairs ?? [])]), ...directFrames]) {
    for (const [key, value] of Object.entries(frame)) {
      if (key.endsWith("_id")) assert.match(value, /^[\w-]{1,64}$/);
      if (key === "code") assert.match(value, /^[\w-]{16,64}$/);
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

test("relay v2 fixtures satisfy the wire types and round-trip", async () => {
  await checkFixtures("relay", relayFrames, `
    type Frame = Wire.RelayRequest | Wire.RelayResponse;
    type Missing = AssertNever<Exclude<Frame["type"], Fixture["type"]>>;
    type MissingError = AssertNever<Exclude<Wire.ErrorCode, Extract<Fixture, {type: "error"}>["error"]>>;

    // @ts-expect-error Register requires role, device_id and public_key.
    const incompleteRegister: Wire.RelayRequest = { v: 2, type: "hello", device_id: "host_01", public_key: "key" };
    // @ts-expect-error Reconnect carries only device_id and token.
    const mixedReconnect: Wire.RelayRequest = { v: 2, type: "hello", device_id: "host_01", token: "t", role: "host" };
    // @ts-expect-error offer_register requires an expiry.
    const offerWithoutExpiry: Wire.RelayRequest = { v: 2, type: "offer_register", pairing_id: "pair_01", code: "0123456789abcdef" };
    // @ts-expect-error An active pairing has no expires_at.
    const activeWithExpiry: Wire.RelayResponse = { v: 2, type: "pair_status", pairing_id: "pair_01", peer_id: "mobile_01", public_key: "key", confirmed: true, state: "active", expires_at: 1 };
    const active: Wire.RelayResponse = { v: 2, type: "pair_status", pairing_id: "pair_01", peer_id: "mobile_01", public_key: "key", confirmed: true, state: "active" };
    const pending: Wire.RelayResponse = { v: 2, type: "pair_status", pairing_id: "pair_01", peer_id: "mobile_01", public_key: "key", confirmed: false, state: "pending", expires_at: 1 };
    // @ts-expect-error Unknown error code.
    const badError: Wire.RelayResponse = { v: 2, type: "error", error: "unknown" };
    const invite: Wire.PairInvite = {
      host: "host_01", key: "key", pairing: "pair_01", code: "code", secret: "secret",
      relay: "wss://relay.example.com/v2/ws", direct: ["ws://192.168.1.20:6769/v2/link"],
    };
    // @ts-expect-error Direct candidates are URL strings.
    const badInvite: Wire.PairInvite = { host: "h", key: "k", pairing: "p", code: "c", secret: "s", direct: [1] };
  `);
});

test("direct v2 fixtures satisfy the wire types and round-trip", async () => {
  await checkFixtures("direct", directFrames, `
    type Frame = Wire.DirectRequest | Wire.DirectResponse;
    type Missing = AssertNever<Exclude<Frame["type"], Fixture["type"]>>;

    // @ts-expect-error pair_claim requires the phone public key.
    const incompleteClaim: Wire.DirectRequest = { v: 2, type: "pair_claim", code: "code", phone_id: "phone_01" };
    // @ts-expect-error Hello mode is pair or resume.
    const badMode: Wire.DirectRequest = { v: 2, type: "hello", host_id: "host_01", pairing_id: "pair_01", mode: "connect" };
    // @ts-expect-error Only the phone sends pair_claim.
    const hostClaim: Wire.DirectResponse = { v: 2, type: "pair_claim", code: "code", phone_id: "phone_01", public_key: "key" };
    const phoneHello: Wire.DirectRequest = { v: 2, type: "hello", host_id: "host_01", pairing_id: "pair_01", mode: "resume" };
    const hostHello: Wire.DirectResponse = { v: 2, type: "hello", host_id: "host_01", pairing_id: "pair_01", mode: "pair" };
  `);
});

test("app v2 fixtures satisfy the wire types and round-trip", async () => {
  await checkFixtures("app", appFrames, `
    type Frame = Wire.HostFrame | Wire.HostOut;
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
    type MissingControlModel = AssertNever<Exclude<Exclude<keyof Wire.ModelOption, "credit_multiplier">, keyof Controls["models"][number]>>;
    type MissingAgent = AssertNever<Exclude<keyof Wire.AgentOption, keyof Extract<Views, {type: "sessions"}>["agents"][number]>>;

    const creditModel: Wire.ModelOption = { id: "sonnet", provider: null, name: "Sonnet", credit_multiplier: "0.30x" };
    // @ts-expect-error Unexpected query field.
    const extraQuery: Wire.Query = { id: 1, command: { type: "list" }, extra: true };
    // @ts-expect-error List takes no session.
    const extraCommand: Wire.Query = { id: 1, command: { type: "list", session: 7 } };
    // @ts-expect-error Every directory group carries its visible session rows.
    const missingSessions: Wire.Workspace = { id: 2, name: "Studio", truncated: false };
    // @ts-expect-error A row in another group must be selected by workspace ID.
    const selectIncomplete: Wire.Query = { id: 1, command: { type: "select_workspace" } };
    const selectWorkspace: Wire.Query = { id: 2, command: { type: "select_workspace", workspace: 2 } };
    // @ts-expect-error Workspace rename requires a workspace id.
    const renameWorkspaceIncomplete: Wire.Query = { id: 3, command: { type: "rename_workspace", name: "Renamed" } };
    const renameWorkspace: Wire.Query = { id: 3, command: { type: "rename_workspace", workspace: 2, name: null } };
    // @ts-expect-error Built-in workspace icon ids are strings or null.
    const workspaceIconBad: Wire.Query = { id: 4, command: { type: "set_workspace_icon", workspace: 2, icon: 5 } };
    const clearWorkspaceIcon: Wire.Query = { id: 4, command: { type: "set_workspace_icon", workspace: 2, icon: null } };
    // @ts-expect-error Remove workspace requires a workspace id.
    const removeWorkspaceIncomplete: Wire.Query = { id: 5, command: { type: "remove_workspace" } };
    // @ts-expect-error Workspace icon requires a hash.
    const loadWorkspaceIconIncomplete: Wire.Query = { id: 6, command: { type: "load_workspace_icon", workspace: 2 } };
    // @ts-expect-error Workspace image upload requires attachment metadata.
    const workspaceIconUploadIncomplete: Wire.Query = { id: 7, command: { type: "set_workspace_icon_image", workspace: 2 } };
    // @ts-expect-error Unknown workspace icon kind.
    const badWorkspaceIcon: Wire.Workspace = { id: 2, name: "Studio", icon: { kind: "remote", hash: "x" }, sessions: [], truncated: false };
    // @ts-expect-error Workspace target for new must be a numeric workspace id.
    const badNewWorkspace: Wire.Query = { id: 1, command: { type: "new", agent: "codex", workspace: "2" } };
    const newInWorkspace: Wire.Query = { id: 2, command: { type: "new", agent: "codex", workspace: 2 } };
    const newInSelectedWorkspace: Wire.Query = { id: 3, command: { type: "new", agent: null, workspace: null } };
    // @ts-expect-error Send requires text.
    const incomplete: Wire.Query = { id: 1, command: { type: "send", session: 7 } };
    // @ts-expect-error Respond requires a decision.
    const respondIncomplete: Wire.Query = { id: 1, command: { type: "respond", session: 7, request_id: "req_1" } };
    // @ts-expect-error Unknown decision.
    const badDecision: Wire.Query = { id: 1, command: { type: "respond", session: 7, request_id: "req_1", decision: "maybe" } };
    // @ts-expect-error Slash suggestions never carry a host file path.
    const skillWithPath: Wire.SlashOption = { token: "/deploy", description: "", group: "skill", local: false, path: "/tmp/skill" };
    // @ts-expect-error Unexpected update field.
    const extraUpdate: Wire.Update = { reply: 1, view: { type: "error", reason: "busy" }, extra: true };
    // @ts-expect-error Provider icons are bundled locally, never sent in directory frames.
    const workspaceIcons: Wire.View = { type: "workspaces", active: 1, workspaces: [], agent: null, agents: [], agent_icons: {}, capabilities: { stop: false, approvals: false, allow_always: false, queue: false, controls: false, manage: false }, more: false };
    // @ts-expect-error Provider icons are bundled locally, never sent in session lists.
    const sessionIcons: Wire.View = { type: "sessions", workspace: "w", workspace_count: 1, agent: null, agents: [], agent_icons: {}, sessions: [], truncated: false, capabilities: { stop: false, approvals: false, allow_always: false, queue: false, controls: false, manage: false } };
    // @ts-expect-error Provider icons are bundled locally, never sent in usage views.
    const usageIcons: Wire.View = { type: "usage", quotas: [], provider_icons: {}, capabilities: { stop: false, approvals: false, allow_always: false, queue: false, controls: false, manage: false } };
    const interaction: Interactions = { type: "approval", request_id: "req_1", tool: "Write", summary: "note.txt" };
    // workspace_count is omitted when zero; decoders default it to 0.
    const zeroCountSessions: Wire.View = { type: "sessions", workspace: "empty", agent: null, agents: [], sessions: [], truncated: false, capabilities: capabilitiesZero() };
    function capabilitiesZero(): Wire.Capabilities { return { stop: false, approvals: false, allow_always: false, queue: false, controls: false, manage: false }; }
    const omittedCountFixture = frames.find(frame => JSON.stringify(frame).includes('"workspace":"empty"'));
    if (!omittedCountFixture || !("view" in omittedCountFixture) || "workspace_count" in omittedCountFixture.view) throw new Error("zero workspace_count golden frame must omit workspace_count");
    const capabilities: Extract<Views, {type: "sessions"}>["capabilities"] = {
      stop: true, approvals: true, allow_always: true, queue: true, queue_actions: true, controls: true, manage: true, quotas: true, latency: true, device_name: true,
    };
  `);
});

test("invite v2 samples parse into the PairInvite shape", () => {
  const urls = readFileSync(inviteFixture, "utf8").trimEnd().split("\n");
  assert.equal(urls.length, 2);
  const parsed = urls.map(raw => {
    const url = new URL(raw);
    assert.equal(url.protocol, "peno:");
    assert.equal(url.host, "pair");
    assert.equal(url.searchParams.get("v"), "2");
    const direct = url.searchParams.getAll("direct");
    assert.ok(direct.length <= 4);
    const invite = {
      host: url.searchParams.get("host"),
      key: url.searchParams.get("key"),
      pairing: url.searchParams.get("pairing"),
      code: url.searchParams.get("code"),
      secret: url.searchParams.get("secret"),
      direct,
      ...(url.searchParams.has("relay") ? { relay: url.searchParams.get("relay") } : {}),
    };
    return invite;
  });
  assert.equal(parsed[0].relay, "wss://relay.example.com/v2/ws");
  assert.deepEqual(parsed[0].direct, [
    "ws://192.168.1.20:6769/v2/link",
    "ws://[fd00::20]:6769/v2/link",
  ]);
  assert.equal(parsed[1].relay, undefined);
  assert.deepEqual(parsed[1].direct, ["ws://192.168.1.30:6769/v2/link"]);
});

async function checkFixtures(name, expected, checks) {
  const protocol = fileURLToPath(new URL("./index.ts", import.meta.url));
  const dir = mkdtempSync(join(tmpdir(), `protocol-link-v2-${name}-`));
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
