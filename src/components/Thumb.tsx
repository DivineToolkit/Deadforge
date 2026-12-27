import { useEffect, useRef, useState, type ReactNode } from "react";
import { loaded } from "../lib/picture";

const cache = new Map<string, string>();
// Decoding is work: only a few at a time, so scrolling stays smooth. Models are slower and
// have a lane of their own, so they never hold the pictures up. What was scrolled to last
// comes first.
type Lane = { running: number; most: number; waiting: (() => void)[] };
const lanes: Record<string, Lane> = { file: { running: 0, most: 4, waiting: [] }, model: { running: 0, most: 2, waiting: [] } };
const slot = (l: Lane) =>
  new Promise<void>((res) => {
    if (l.running < l.most) {
      l.running++;
      res();
    } else l.waiting.push(() => (l.running++, res()));
  });
const free = (l: Lane) => {
  l.running--;
  l.waiting.pop()?.();
};

/** Forget cached thumbnails (after an edit changed what they show). */
export const clearThumbs = (prefix = "") => {
  for (const k of [...cache.keys()]) if (k.startsWith(prefix)) cache.delete(k);
};

/** An image that loads only once it scrolls into view. `load` returns its URL ("" = none). */
export default function Thumb({ id, load, fallback, className, lane = "file" }: { id: string; load: () => Promise<string>; fallback: ReactNode; className?: string; lane?: "file" | "model" }) {
  const [src, setSrc] = useState<string | null>(cache.get(id) ?? null);
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (cache.has(id)) {
      setSrc(cache.get(id)!);
      return;
    }
    setSrc(null);
    let live = true;
    let seen = false;
    let asked = false;
    const el = host.current;
    if (!el) return;
    const l = lanes[lane];
    const go = async () => {
      if (asked) return;
      asked = true;
      await slot(l);
      // Scrolled away (or gone) while it waited: leave the turn to one that can be seen.
      if (!live || !seen) {
        asked = false;
        free(l);
        return;
      }
      io.disconnect();
      try {
        // The turn is over once the picture is there, not when its URL is.
        cache.set(id, await loaded(await load()));
      } catch {
        cache.set(id, "");
      } finally {
        free(l);
      }
      if (live) setSrc(cache.get(id)!);
    };
    const io = new IntersectionObserver(
      (es) => {
        seen = es[es.length - 1].isIntersecting;
        if (seen) void go();
      },
      { rootMargin: "200px" },
    );
    io.observe(el);
    return () => {
      live = false;
      io.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  return (
    <div ref={host} className={"thumb" + (className ? " " + className : "") + (src === null ? " loading-shimmer" : "")}>
      {src ? <img src={src} alt="" draggable={false} onError={() => setSrc("")} /> : fallback}
    </div>
  );
}
