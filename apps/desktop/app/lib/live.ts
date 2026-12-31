import { signal, type Accessor } from "nsh";

/**
 * Mirrors a Rust module's `state()` memo into TSX. Call it at module level so
 * every screen shares one subscription. `undefined` until the first value.
 */
export function live<T>(subscribe: () => Promise<Accessor<T>>): Accessor<T | undefined> {
  const source = signal<{ read: Accessor<T> }>();
  let started = false;
  return () => {
    if (!started) {
      started = true;
      void subscribe().then((read) => source.set({ read }));
    }
    return source()?.read();
  };
}
