/**
 * Returns `next` with every part that did not change replaced by the same part of
 * `previous`. A bridge state arrives as new objects each time; this keeps `<Each>`
 * rows whose data is unchanged from updating. Array items match by `id`.
 */
export function share<T>(previous: T | undefined, next: T): T {
  if (Object.is(previous, next) || next === null || typeof next !== "object") return next;
  if (previous === null || typeof previous !== "object") return next;
  if (Array.isArray(next)) {
    if (!Array.isArray(previous)) return next;
    const known = new Map<unknown, unknown>(previous.map((item, index) => [idOf(item) ?? index, item]));
    let same = next.length === previous.length;
    const result = next.map((item, index) => {
      const shared = share(known.get(idOf(item) ?? index), item);
      if (shared !== previous[index]) same = false;
      return shared;
    });
    return (same ? previous : result) as T;
  }
  const before = previous as Record<string, unknown>;
  const after = next as Record<string, unknown>;
  let same = Object.keys(before).length === Object.keys(after).length;
  const result: Record<string, unknown> = {};
  for (const key of Object.keys(after)) {
    result[key] = share(before[key], after[key]);
    if (result[key] !== before[key]) same = false;
  }
  return (same ? previous : result) as T;
}

function idOf(item: unknown): unknown {
  return item !== null && typeof item === "object" ? (item as { id?: unknown }).id : undefined;
}
