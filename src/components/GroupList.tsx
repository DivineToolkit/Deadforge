import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ChevronRight, Star } from "lucide-react";
import { visibleRows } from "../effects/list";
import { grouped, isHead, rowsOfGroups, treeKey } from "../lib/grouped";
import "./group-list.css";

const ROW = 46;
/** Milliseconds the arrow keys rest on a row before it opens. */
const SETTLE = 180;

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
  picture?: (id: string) => ReactNode;
  /** Shown when there is nothing to list. */
  empty: ReactNode;
};

/** A long list in groups that open and close. Only the rows on screen exist. */
export default function GroupList({ label, items, picked, onPick, openAll = false, first, last, byEnter = false, stars, picture, empty }: Props) {
  const id = useId();
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(0);
  /** Opened or closed by hand. */
  const [hand, setHand] = useState<Record<string, boolean>>({});
  const [cursor, setCursor] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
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
  useEffect(() => () => clearTimeout(timer.current), []);
  // Another search starts with every group open again.
  useEffect(() => setHand({}), [openAll]);
  useEffect(() => {
    if (openAll) box.current?.scrollTo({ top: 0 });
  }, [items, openAll]);

  const show = (i: number, middle = false) => {
    const el = box.current!;
    if (i * ROW >= el.scrollTop && (i + 1) * ROW <= el.scrollTop + height) return;
    el.scrollTop = middle ? Math.max(0, i * ROW - height / 2) : i * ROW < el.scrollTop ? i * ROW : (i + 1) * ROW - height;
  };
  // What was opened elsewhere is brought into view, with its group open.
  const seen = useRef<string | null>(null);
  useEffect(() => {
    if (!picked || !height || seen.current === picked) return;
    const group = items.find((i) => i.id === picked)?.group;
    if (group === undefined) return;
    const i = rows.findIndex((r) => !isHead(r) && r.item.id === picked);
    if (i < 0) return setHand((h) => ({ ...h, [group]: true }));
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
  const toggle = (group: string) => {
    setHand((h) => ({ ...h, [group]: !(h[group] ?? few) }));
    setCursor(`group ${group}`);
  };
  const press = (e: React.KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const row = rows[at];
    if (row && !isHead(row) && (e.key === "Enter" || (e.key === " " && stars))) {
      e.preventDefault();
      return e.key === "Enter" ? pick(row.item.id) : stars!.toggle(row.item.id);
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

  const { from, to } = visibleRows(rows.length, ROW, top, height);
  return (
    <div
      className="gl"
      ref={box}
      role="tree"
      tabIndex={0}
      aria-label={label}
      aria-activedescendant={at >= from && at < to ? `${id}-${at}` : undefined}
      onScroll={(e) => setTop(e.currentTarget.scrollTop)}
      onKeyDown={press}
      onBlur={() => setCursor(null)}
    >
      <div role="presentation" style={{ height: rows.length * ROW, position: "relative" }}>
        {rows.slice(from, to).map((r, k) => {
          const i = from + k;
          const place = { id: `${id}-${i}`, role: "treeitem", style: { top: i * ROW, height: ROW } };
          const here = i === at ? " at" : "";
          if (isHead(r))
            return (
              <div key={keyOf(r)} {...place} aria-level={1} aria-expanded={r.open} className={"gl-head" + here} onClick={() => toggle(r.group)}>
                <ChevronRight size={15} className={r.open ? "open" : ""} />
                <b>{r.group}</b>
                <span className="gl-count">{r.count.toLocaleString("en")}</span>
              </div>
            );
          const { item } = r;
          const starred = stars?.on.includes(item.id);
          return (
            <div key={item.id} {...place} aria-level={2} aria-selected={item.id === picked} className={"gl-row" + here + (item.id === picked ? " on" : "")} title={item.title} onClick={() => pick(item.id)}>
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
                  title={starred ? "Remove the star (Space)" : "Star it, to find it again (Space)"}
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
    </div>
  );
}
