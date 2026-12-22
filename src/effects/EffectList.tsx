// The list of effects. Only the rows on screen exist: the game has some eighteen thousand.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { effectFolder, effectName, filterEffects, visibleRows, type EffectFile } from "./list";

const ROW = 42;
/** Milliseconds the arrow keys rest on a row before it opens. */
const SETTLE = 180;

export default function EffectList({ files, picked, onPick }: { files: EffectFile[]; picked: string | null; onPick: (path: string) => void }) {
  const [search, setSearch] = useState("");
  const [onlyMod, setOnlyMod] = useState(false);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(0);
  const [cursor, setCursor] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
  const hasMod = files.some((f) => f.mod);
  const mine = onlyMod && hasMod;
  const found = useMemo(() => filterEffects(files, search, mine), [files, search, mine]);
  const at = cursor ?? picked;

  useLayoutEffect(() => {
    const el = box.current!;
    const watch = new ResizeObserver(() => setHeight(el.clientHeight));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  useEffect(() => () => clearTimeout(timer.current), []);
  // Another search starts at its first result.
  useEffect(() => void box.current?.scrollTo({ top: 0 }), [search, mine]);

  const move = (e: React.KeyboardEvent) => {
    const page = Math.max(1, Math.floor(height / ROW) - 1);
    const by = ({ ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page } as Record<string, number>)[e.key];
    if (e.key === "Enter" && at) {
      clearTimeout(timer.current);
      onPick(at);
    }
    if (!by || !found.length) return;
    e.preventDefault();
    const from = found.findIndex((f) => f.path === at);
    const to = from < 0 ? 0 : Math.max(0, Math.min(found.length - 1, from + by));
    const el = box.current!;
    if (to * ROW < el.scrollTop) el.scrollTop = to * ROW;
    if ((to + 1) * ROW > el.scrollTop + height) el.scrollTop = (to + 1) * ROW - height;
    setCursor(found[to].path);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      setCursor(null);
      onPick(found[to].path);
    }, SETTLE);
  };

  const { from, to } = visibleRows(found.length, ROW, top, height);
  return (
    <div className="efx-list" onKeyDown={move}>
      <input className="search" type="search" placeholder="Search: hero, ability, name…" aria-label="Search effects" value={search} onChange={(e) => setSearch(e.target.value)} />
      <div className="efx-count muted small">
        <span>{found.length === files.length ? `${files.length.toLocaleString()} effects` : `${found.length.toLocaleString()} of ${files.length.toLocaleString()} effects`}</span>
        {hasMod && (
          <button className={"chip" + (mine ? " on" : "")} aria-pressed={mine} onClick={() => setOnlyMod(!mine)}>
            Only my mod
          </button>
        )}
      </div>
      <div className="efx-rows" ref={box} tabIndex={0} role="listbox" aria-label="Effects" onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
        <div style={{ height: found.length * ROW, position: "relative" }}>
          {found.slice(from, to).map((f, i) => (
            <div
              key={f.path}
              role="option"
              aria-selected={f.path === at}
              className={"efx-row" + (f.path === at ? " on" : "")}
              style={{ top: (from + i) * ROW, height: ROW }}
              title={f.path}
              onClick={() => {
                clearTimeout(timer.current);
                setCursor(null);
                onPick(f.path);
              }}
            >
              <span className="efx-name">{effectName(f.path)}</span>
              <span className="efx-where">
                {f.mod && <span className="tag warn">mod</span>}
                {f.hero && <b>{f.hero}</b>}
                <span>{effectFolder(f.path)}</span>
              </span>
            </div>
          ))}
        </div>
        {!found.length && <p className="muted small efx-none">No effect matches. Try fewer words, such as a hero's name.</p>}
      </div>
    </div>
  );
}
