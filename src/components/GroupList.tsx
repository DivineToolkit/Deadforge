import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronRight, Minus, Star } from "lucide-react";
import { visibleRows } from "../effects/list";
import { between, grouped, isHead, rowsOfGroups, treeKey, withTicks } from "../lib/grouped";
import { grouped as thousands } from "../lib/numbers";
import "./group-list.css";

const ROW = 46;
/** Milliseconds the arrow keys rest on a row before it opens. */
const SETTLE = 180;
/** Milliseconds the pointer rests on a row before its big picture shows. */
const PEEK = 350;

export type ListItem = { id: string; name: string; group: string; /** A second line. */ sub?: ReactNode; tags?: ReactNode; title?: string };
type Props = {
  label: string;
  items: ListItem[];
  picked: string | null;
  onPick: (id: string) => void;
  /** Every group is open, as while a search is on. */
  openAll?: boolean;
  /** Groups that come first and last; the others go by name. */
  first?: string[];
  last?: string[];
  /** The arrow keys only move, and Enter opens: for what takes long to open. */
  byEnter?: boolean;
  stars?: { on: string[]; toggle: (id: string) => void };
  /** Rows that can be ticked, to do something with all of them. */
  ticks?: { on: ReadonlySet<string>; set: (on: Set<string>) => void };
  picture?: (id: string) => ReactNode;
  /** Shown big beside the list while the pointer rests on a row. */
  peek?: (id: string) => ReactNode;
  /** Shown when there is nothing to list. */
  empty: ReactNode;
};

/** A long list in groups that open and close. Only the rows on screen exist. */
export default function GroupList({ label, items, picked, onPick, openAll = false, first, last, byEnter = false, stars, ticks, picture, peek, empty }: Props) {
  const id = useId();
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(0);
  /** Opened or closed by hand. */
  const [hand, setHand] = useState<Record<string, boolean>>({});
  const [cursor, setCursor] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
  const [peeked, setPeeked] = useState<{ id: string; left: number; top: number } | null>(null);
  const resting = useRef(0);
  /** The row the pointer rests on, or whose picture shows. */
  const restsOn = useRef<string | null>(null);
  /** The row ticked last: Shift ticks from there. */
  const lastTick = useRef<string | null>(null);
  /** What was picked when it was last brought into view. */
  const seen = useRef<string | null>(null);
  const groups = useMemo(() => grouped(items, (i) => i.group, first, last), [items, first?.join(), last?.join()]); // eslint-disable-line react-hooks/exhaustive-deps
  const few = openAll || groups.length <= 2;
  const rows = useMemo(() => rowsOfGroups(groups, (g) => hand[g] ?? few), [groups, hand, few]);
  const keyOf = (r: (typeof rows)[number]) => (isHead(r) ? `group ${r.group}` : r.item.id);
  const at = rows.findIndex((r) => keyOf(r) === (cursor ?? picked));

  useLayoutEffect(() => {
    const el = box.current!;
    const watch = new ResizeObserver(() => setHeight(el.clientHeight));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  useEffect(
    () => () => {
      clearTimeout(timer.current);
      clearTimeout(resting.current);
    },
    [],
  );
  // Another search starts with every group open again.
  useEffect(() => {
    setHand({});
    // After it the list shows where what is picked lies, not only closed groups.
    if (!openAll) seen.current = null;
  }, [openAll]);
  useEffect(() => {
    if (openAll) box.current?.scrollTo({ top: 0 });
  }, [items, openAll]);

  const show = (i: number, middle = false) => {
    const el = box.current!;
    if (i * ROW >= el.scrollTop && (i + 1) * ROW <= el.scrollTop + height) return;
    el.scrollTop = middle ? Math.max(0, i * ROW - height / 2) : i * ROW < el.scrollTop ? i * ROW : (i + 1) * ROW - height;
  };
  // What was opened elsewhere is brought into view, with its group open.
  useEffect(() => {
    if (!picked || !height || seen.current === picked) return;
    const group = items.find((i) => i.id === picked)?.group;
    if (group === undefined) return;
    const i = rows.findIndex((r) => !isHead(r) && r.item.id === picked);
    if (i < 0) return void setHand((h) => ({ ...h, [group]: true }));
    seen.current = picked;
    // Its group stays open when another is picked.
    setHand((h) => (h[group] ? h : { ...h, [group]: true }));
    show(i, true);
  });

  const pick = (to: string) => {
    clearTimeout(timer.current);
    setCursor(null);
    seen.current = to;
    onPick(to);
  };
  const unpeek = () => {
    clearTimeout(resting.current);
    restsOn.current = null;
    setPeeked(null);
  };
  const rest = (id: string, row: HTMLElement) => {
    if (!peek || restsOn.current === id) return;
    unpeek();
    restsOn.current = id;
    resting.current = window.setTimeout(() => {
      const [b, r] = [box.current!.getBoundingClientRect(), row.getBoundingClientRect()];
      // The app may be zoomed: a fixed place counts in the page's own pixels.
      const zoom = b.width / box.current!.offsetWidth || 1;
      setPeeked({ id, left: b.right / zoom + 10, top: r.top / zoom });
    }, PEEK);
  };
  const tick = (to: string, range: boolean) => {
    const order = rows.flatMap((r) => (isHead(r) ? [] : r.item.id));
    ticks!.set(withTicks(ticks!.on, range ? between(order, lastTick.current, to) : [to], range || !ticks!.on.has(to)));
    lastTick.current = to;
  };
  const toggle = (group: string) => {
    setHand((h) => ({ ...h, [group]: !(h[group] ?? few) }));
    setCursor(`group ${group}`);
  };
  const press = (e: React.KeyboardEvent) => {
    if (ticks && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      return ticks.set(withTicks(ticks.on, items.map((i) => i.id), true));
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const row = rows[at];
    if (row && !isHead(row)) {
      const { id } = row.item;
      const act = e.key === "Enter" ? () => pick(id) : e.key === " " && ticks ? () => tick(id, e.shiftKey) : stars && e.key.toLowerCase() === starKey ? () => stars.toggle(id) : null;
      if (act) {
        e.preventDefault();
        return act();
      }
    }
    const act = treeKey(rows, at, e.key, Math.max(1, Math.floor(height / ROW) - 1));
    if (!act) return;
    e.preventDefault();
    clearTimeout(timer.current);
    if ("toggle" in act) return toggle(act.toggle);
    show(act.to);
    const next = rows[act.to];
    setCursor(keyOf(next));
    if (!byEnter && !isHead(next)) timer.current = window.setTimeout(() => pick(next.item.id), SETTLE);
  };

  const starKey = ticks ? "s" : " ";
  const starHint = ticks ? "S" : "Space";
  const { from, to } = visibleRows(rows.length, ROW, top, height);
  return (
    <div
      className="gl"
      ref={box}
      role="tree"
      tabIndex={0}
      aria-label={label}
      aria-activedescendant={at >= from && at < to ? `${id}-${at}` : undefined}
      onScroll={(e) => (setTop(e.currentTarget.scrollTop), unpeek())}
      onPointerLeave={unpeek}
      onKeyDown={press}
      onBlur={() => setCursor(null)}
    >
      <div role="presentation" style={{ height: rows.length * ROW, position: "relative" }}>
        {rows.slice(from, to).map((r, k) => {
          const i = from + k;
          const place = { id: `${id}-${i}`, role: "treeitem", style: { top: i * ROW, height: ROW } };
          const here = i === at ? " at" : "";
          if (isHead(r)) {
            const all = ticks ? groups.find((g) => g.name === r.group)!.items.map((x) => x.id) : [];
            const n = ticks ? all.filter((x) => ticks.on.has(x)).length : 0;
            return (
              <div key={keyOf(r)} {...place} aria-level={1} aria-expanded={r.open} className={"gl-head" + here} onClick={() => toggle(r.group)}>
                <ChevronRight size={15} className={r.open ? "open" : ""} />
                <b>{r.group}</b>
                <span className="gl-count">{thousands(r.count)}</span>
                {ticks && <Tick on={n === all.length} some={n > 0} title={n === all.length ? "Untick this group" : "Tick all of this group"} click={() => ticks.set(withTicks(ticks.on, all, n < all.length))} />}
              </div>
            );
          }
          const { item } = r;
          const starred = stars?.on.includes(item.id);
          return (
            <div key={item.id} {...place} aria-level={2} aria-selected={item.id === picked} aria-checked={ticks ? ticks.on.has(item.id) : undefined} className={"gl-row" + here + (item.id === picked ? " on" : "")} title={item.title} onClick={() => pick(item.id)} onPointerMove={(e) => e.pointerType === "mouse" && rest(item.id, e.currentTarget)}>
              {ticks && <Tick on={ticks.on.has(item.id)} title="Tick it (Space). Shift+click ticks all up to here." click={(shift) => tick(item.id, shift)} />}
              {picture && <span className="gl-pic" aria-hidden>{picture(item.id)}</span>}
              <span className="gl-text">
                <span className="gl-name">{item.name}</span>
                {item.sub && <span className="gl-sub">{item.sub}</span>}
              </span>
              {item.tags}
              {stars && (
                <button
                  className={"gl-star" + (starred ? " on" : "")}
                  tabIndex={-1}
                  aria-pressed={starred}
                  aria-label={`Star ${item.name}`}
                  title={starred ? `Remove the star (${starHint})` : `Star it, to find it again (${starHint})`}
                  onClick={(e) => {
                    e.stopPropagation();
                    stars.toggle(item.id);
                  }}
                >
                  <Star size={15} />
                </button>
              )}
            </div>
          );
        })}
      </div>
      {!items.length && empty}
      {peeked && peek && createPortal(<div className="gl-peek" style={{ left: peeked.left, "--at": `${peeked.top}px` } as CSSProperties}>{peek(peeked.id)}</div>, document.body)}
    </div>
  );
}

/** A box to tick. The row says to a screen reader whether it is. */
function Tick({ on, some = false, title, click }: { on: boolean; some?: boolean; title: string; click: (shift: boolean) => void }) {
  return (
    <span
      className={"gl-tick" + (on || some ? " on" : "")}
      title={title}
      aria-hidden
      onClick={(e) => {
        e.stopPropagation();
        click(e.shiftKey);
      }}
    >
      <i>{on ? <Check size={12} strokeWidth={3} /> : some && <Minus size={12} strokeWidth={3} />}</i>
    </span>
  );
}
