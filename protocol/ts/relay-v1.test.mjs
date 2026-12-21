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
  const protocol = fileURLToPath(new URL("./index.ts", import.meta.url));
  const dir = mkdtempSync(join(tmpdir(), "relay-v1-"));
  try {
    // Check the actual JSON literals, not JSON.parse's untyped result.
    const source = join(dir, "frames.mts");
    writeFileSync(source, `
      import type { ErrorCode, RelayRequest, RelayResponse } from ${JSON.stringify(protocol)};
      type Frame = RelayRequest | RelayResponse;
      export const frames = [${expected.map(frame => JSON.stringify(frame)).join(",\n")}] satisfies Frame[];
      type Fixture = typeof frames[number];
      type AssertNever<T extends never> = T;
      type Missing = AssertNever<Exclude<Frame["type"], Fixture["type"]>>;
      type MissingError = AssertNever<Exclude<ErrorCode, Extract<Fixture, {type: "error"}>["error"]>>;
    `);
    execFileSync("tsc", ["--strict", "--exactOptionalPropertyTypes", "--noEmit",
      "--allowImportingTsExtensions", "--module", "nodenext", source], { stdio: "inherit" });
    const { frames } = await import(pathToFileURL(source));
    assert.deepEqual(JSON.parse(JSON.stringify(frames)), expected);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
