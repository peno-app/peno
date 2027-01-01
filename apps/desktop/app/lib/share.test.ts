import { expect, test } from "nsh/test";
import { share } from "./share";

const row = (id: number, title: string) => ({ id, title });

test("keeps the identity of everything that did not change", () => {
  const before = { workspaces: [{ id: 1, sessions: [row(1, "a"), row(2, "b")] }] };
  const after = share(before, { workspaces: [{ id: 1, sessions: [row(1, "a"), row(2, "renamed")] }] });
  expect(after).not.toBe(before);
  expect(after.workspaces[0]!.sessions[0]).toBe(before.workspaces[0]!.sessions[0]!);
  expect(after.workspaces[0]!.sessions[1]).toEqual(row(2, "renamed"));
});

test("matches rows by id when they move, and returns the previous value when equal", () => {
  const before = [row(1, "a"), row(2, "b")];
  const moved = share(before, [row(2, "b"), row(1, "a")]);
  expect(moved[0]).toBe(before[1]!);
  expect(moved[1]).toBe(before[0]!);
  expect(share(before, [row(1, "a"), row(2, "b")])).toBe(before);
});
