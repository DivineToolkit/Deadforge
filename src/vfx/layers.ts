// An effect with its child effects, read one level after the other.
type Children = { children: { path: string; delay: number }[] };
export type Loaded<C> = { path: string; delay: number; cfg: C; parent: number };

const MAX_LAYERS = 32;
const MAX_DEPTH = 4;

/** The effect plus its child effects (and theirs), breadth first. Children that `read` refuses are counted in `unread`. */
export async function loadLayers<C extends Children>(path: string, read: (path: string) => Promise<C>): Promise<{ layers: Loaded<C>[]; unread: number }> {
  const layers: Loaded<C>[] = [];
  const seen = new Set<string>();
  let unread = 0;
  let level = [{ path, delay: 0, parent: -1 }];
  for (let depth = 0; depth < MAX_DEPTH && level.length && layers.length < MAX_LAYERS; depth++) {
    const next: typeof level = [];
    const loaded = await Promise.all(
      level
        .filter((l) => !seen.has(l.path) && (seen.add(l.path), true))
        .map(async (l) => {
          try {
            return { ...l, cfg: await read(l.path) };
          } catch (e) {
            if (l.path === path) throw e; // the effect itself must load
            unread++;
            return null;
          }
        }),
    );
    for (const l of loaded) {
      if (!l || layers.length >= MAX_LAYERS) continue;
      layers.push(l);
      for (const ch of l.cfg.children) next.push({ path: ch.path, delay: l.delay + ch.delay, parent: layers.length - 1 });
    }
    level = next;
  }
  return { layers, unread };
}
