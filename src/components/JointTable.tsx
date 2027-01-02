// The joints of the picked parts in a table, the way Valve's ModelDoc edits a cloth chain: a row for each
// joint from the top to the tip, a column for each value. Cells are picked as in a spreadsheet; what is
// typed or dragged goes into every picked cell.
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { ChevronRight, ClipboardPaste, Copy, RotateCcw, Rows3, TrendingDown } from "lucide-react";
import type { PhysInfo, PhysSettings } from "./PhysicsViewer";
import { along, asMade, asText, COLUMNS, fromText, inOrder, limit, modelOf, putJoints, shown, valueOf, type Column, type JointKey, type JointValue } from "../lib/joints";
import { typedNumber } from "../lib/numbers";
import { partName } from "../lib/physParts";
import { openMenu } from "./ContextMenu";
import "./joint-table.css";

export type TablePart = { id: string; label: string; anchor: string; nodes: number[] };
type Row = { key: string; label: string; nodes: number[]; depth: number; kind: "joint" | "all" | "part" | "root"; part: string };
/** From one cell to another, both in it; `r` counts only the rows that can be picked. */
type Rect = { r: number; c: number; r2: number; c2: number };
type Set1 = [i: number, key: JointKey, value: number | boolean | undefined];

/** A part with more joints than this shows them together until they are asked for. */
const MANY = 40;
let copied: { text: string; keys: JointKey[]; whole: boolean } | null = null;

const common = (vals: JointValue[]) => vals.every((v) => v === vals[0]);
const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / Math.max(1, v.length);

export default function JointTable({ info, settings, parts, onChange, onHot }: { info: PhysInfo; settings: PhysSettings; parts: TablePart[]; onChange: (s: PhysSettings) => void; /** The joints of the picked rows; none when it is all of them. */ onHot: (joints: ReadonlySet<number>) => void }) {
  const m = useMemo(() => modelOf(info, settings.added), [info, settings.added]);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [edit, setEdit] = useState<string | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const press = useRef(false);

  const rows = useMemo(() => {
    const out: Row[] = [];
    for (const p of parts) {
      const nodes = inOrder(info, p.nodes);
      const many = nodes.length > MANY;
      // A part of one joint needs no heading among others: the joint says it all.
      if (parts.length > 1 && nodes.length === 1) {
        out.push({ key: `j ${nodes[0]}`, label: info.nodes[nodes[0]].name, nodes, depth: 0, kind: "joint", part: p.id });
        continue;
      }
      if (parts.length > 1 || many) out.push({ key: `p ${p.id}`, label: p.label, nodes: [], depth: 0, kind: "part", part: p.id });
      if (many && !open.has(p.id)) {
        out.push({ key: `a ${p.id}`, label: `All ${nodes.length} points`, nodes, depth: 0, kind: "all", part: p.id });
        continue;
      }
      const mine = new Set(nodes);
      const depth = new Map<number, number>();
      let root = -1;
      for (const i of nodes) {
        const up = info.nodes[i].parent;
        if (!mine.has(up) && up !== root && up >= 0 && !many) {
          root = up;
          out.push({ key: `r ${p.id} ${i}`, label: info.nodes[up].name, nodes: [], depth: 0, kind: "root", part: p.id });
        }
        // Side by side joints under one parent are branches: only those are set in.
        const kids = nodes.filter((k) => info.nodes[k].parent === up).length;
        depth.set(i, mine.has(up) ? depth.get(up)! + (kids > 1 ? 1 : 0) : 0);
        out.push({ key: `j ${i}`, label: info.nodes[i].name, nodes: [i], depth: many ? 0 : depth.get(i)!, kind: "joint", part: p.id });
      }
    }
    return out;
  }, [parts, info, open]);
  const picks = useMemo(() => rows.filter((r) => r.nodes.length), [rows]);
  const cols = useMemo(() => COLUMNS.filter((c) => picks.some((r) => r.nodes.some((i) => asMade(m, i, c.key) !== null))), [m, picks]);

  const which = parts.map((p) => p.id).join("|");
  const [sel, setSel] = useState<Rect[]>([]);
  const goalAt = Math.max(0, cols.findIndex((c) => c.key === "goal_strength"));
  // Another part: the value that is changed most, of all its joints.
  const start: Rect[] = [{ r: 0, c: goalAt, r2: picks.length - 1, c2: goalAt }];
  const forPart = useRef("");
  useEffect(() => {
    forPart.current = which;
    setEdit(null);
    setSel(start);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [which, picks.length, cols.length]);
  const rects = (forPart.current === which ? sel : start).filter((x) => x.r < picks.length && x.c < cols.length);
  const at = rects[rects.length - 1] as Rect | undefined;
  const inSel = (r: number, c: number) => rects.some((x) => r >= Math.min(x.r, x.r2) && r <= Math.max(x.r, x.r2) && c >= Math.min(x.c, x.c2) && c <= Math.max(x.c, x.c2));

  /** Every picked cell, row by row. */
  const cells = useMemo(() => {
    const out: { r: number; c: number }[] = [];
    picks.forEach((_, r) => cols.forEach((_, c) => inSel(r, c) && out.push({ r, c })));
    return out;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [picks, cols, rects.map((x) => `${x.r},${x.c},${x.r2},${x.c2}`).join(";")]);
  const pickedCols = [...new Set(cells.map((x) => x.c))].map((c) => cols[c]);
  const joints = useMemo(() => [...new Set(cells.flatMap((x) => picks[x.r].nodes))], [cells, picks]);
  useEffect(() => {
    const all = picks.reduce((n, r) => n + r.nodes.length, 0);
    onHot(joints.length === all ? new Set() : new Set(joints));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [joints, picks]);

  const has = (i: number, key: JointKey) => asMade(m, i, key) !== null;
  const now = (i: number, key: JointKey) => valueOf(m, settings.joints, i, key);
  const put = (set: Set1[]) => onChange(putJoints(info, settings, set));
  const targets = (of = cells): [number, Column][] => of.flatMap(({ r, c }) => picks[r].nodes.filter((i) => has(i, cols[c].key)).map((i): [number, Column] => [i, cols[c]]));
  const same = (v: number) => put(targets().map(([i, c]) => [i, c.key, c.key === "simulate" ? v !== 0 : limit(c, v)]));
  const reset = () => put(targets().map(([i, c]) => [i, c.key, undefined]));
  /** The first and the last picked value of each column, and even steps between them. */
  const slope = (key: JointKey, top: number, tip: number) => {
    const c = cols.find((x) => x.key === key)!;
    const mine = targets().filter(([, x]) => x.key === key).map(([i]) => i);
    const t = along(info, mine);
    put(mine.map((i) => [i, key, +limit(c, top + (tip - top) * t.get(i)!).toFixed(4)]));
  };
  const ends = (key: JointKey) => {
    const mine = targets().filter(([, x]) => x.key === key).map(([i]) => i);
    const t = along(info, mine);
    const of = (end: number) => mean(mine.filter((i) => Math.abs(t.get(i)! - end) < 1e-6).map((i) => Number(now(i, key))));
    return { top: of(0), tip: mine.some((i) => t.get(i) === 1) ? of(1) : of(0) };
  };

  const copy = () => {
    if (!cells.length) return "";
    const rs = [...new Set(cells.map((x) => x.r))];
    const cs = [...new Set(cells.map((x) => x.c))];
    const text = asText(rs.map((r) => cs.map((c) => now(picks[r].nodes[0], cols[c].key))));
    copied = { text, keys: cs.map((c) => cols[c].key), whole: cs.length === cols.length };
    return text;
  };
  const paste = (text: string) => {
    const block = fromText(text);
    if (!block.length || !cells.length) return;
    // Whole rows go by the name of the column: another part may have other columns.
    const byName = copied?.text === text && copied.whole ? copied.keys : null;
    const [w, h] = [Math.max(...block.map((r) => r.length)), block.length];
    const [r0, c0] = [Math.min(...cells.map((x) => x.r)), byName ? 0 : Math.min(...cells.map((x) => x.c))];
    const one = cells.length === 1 || new Set(cells.map((x) => x.r)).size === 1;
    const rs = one ? Array.from({ length: h }, (_, k) => r0 + k) : [...new Set(cells.map((x) => x.r))];
    const cs = byName ? cols.map((_, c) => c) : one || w > 1 ? Array.from({ length: w }, (_, k) => c0 + k) : [...new Set(cells.map((x) => x.c))];
    const out: Set1[] = [];
    for (const r of rs) {
      for (const c of cs) {
        const col = cols[c];
        const from = byName && col ? byName.indexOf(col.key) : (c - c0) % w;
        const v = from < 0 ? null : (block[(r - rs[0]) % h]?.[from] ?? null);
        if (!col || !picks[r] || v === null) continue;
        for (const i of picks[r].nodes) if (has(i, col.key)) out.push([i, col.key, col.key === "simulate" ? v !== 0 : limit(col, v)]);
      }
    }
    put(out);
  };

  const show = (r: number, c: number) => grid.current?.querySelector(`[data-cell="${r} ${c}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  const go = (r: number, c: number, grow: boolean) => {
    const to = { r: Math.max(0, Math.min(picks.length - 1, r)), c: Math.max(0, Math.min(cols.length - 1, c)) };
    setSel(grow && at ? [...rects.slice(0, -1), { ...at, r2: to.r, c2: to.c }] : [{ ...to, r2: to.r, c2: to.c }]);
    requestAnimationFrame(() => show(to.r, to.c));
  };
  const pickCells = (e: React.MouseEvent, to: Rect) => {
    if (e.shiftKey && at) setSel([...rects.slice(0, -1), { r: at.r, c: at.c, r2: to.r2, c2: to.c2 }]);
    else setSel(e.ctrlKey || e.metaKey ? [...rects, to] : [to]);
  };
  const menu = (e: React.MouseEvent) =>
    openMenu(e, [
      { label: "Copy", icon: Copy, keys: "Ctrl+C", run: () => void navigator.clipboard?.writeText(copy()).catch(() => {}) },
      { label: "Paste", icon: ClipboardPaste, keys: "Ctrl+V", off: !copied, run: () => copied && paste(copied.text) },
      "line",
      { label: "Same as the first one", icon: Rows3, off: joints.length < 2, run: () => put(pickedCols.flatMap((c) => targets().filter(([, x]) => x === c).map(([i], _, all): Set1 => [i, c.key, now(all[0][0], c.key) ?? undefined]))) },
      { label: "Even steps, top to tip", icon: TrendingDown, off: joints.length < 3 || pickedCols.length !== 1 || pickedCols[0].key === "simulate", run: () => { const c = pickedCols[0].key; const e = ends(c); slope(c, e.top, e.tip); } },
      "line",
      { label: "Back to the original", icon: RotateCcw, keys: "Del", run: reset },
    ]);
  const commit = (text: string) => {
    setEdit(null);
    const v = parseFloat(typedNumber(text));
    if (Number.isFinite(v)) same(v);
    grid.current?.focus({ preventScroll: true });
  };
  const flip = (r: number, c: number) => {
    const of = inSel(r, c) ? cells.filter((x) => cols[x.c].key === "simulate") : [{ r, c }];
    const on = now(picks[r].nodes[0], "simulate") === true;
    put(targets(of).map(([i]) => [i, "simulate", !on]));
  };
  const key = (e: React.KeyboardEvent) => {
    if (edit !== null || !at) return;
    const c = at.c2, r = at.r2;
    const move = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[e.key];
    if (move) go(r + move[0], c + move[1], e.shiftKey);
    else if (e.key === "Home") go(e.ctrlKey ? 0 : r, 0, e.shiftKey);
    else if (e.key === "End") go(e.ctrlKey ? picks.length - 1 : r, cols.length - 1, e.shiftKey);
    else if (e.key === "Delete" || e.key === "Backspace") reset();
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") setSel([{ r: 0, c: 0, r2: picks.length - 1, c2: cols.length - 1 }]);
    else if (e.key === " " && cols[at.c].key === "simulate") flip(at.r, at.c);
    else if (e.key === "Enter" || e.key === "F2") cols[at.c].key === "simulate" ? flip(at.r, at.c) : setEdit(textOf(picks[at.r], cols[at.c]).edit);
    else if (/^[\d.,-]$/.test(e.key) && !e.ctrlKey && !e.metaKey && !e.altKey) setEdit(e.key);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const textOf = (row: Row, c: Column) => {
    const vals = row.nodes.map((i) => now(i, c.key)).filter((v): v is number | boolean => v !== null);
    if (!vals.length) return { text: "–", edit: "", none: true, fill: 0, on: false, some: false, edited: false };
    const edited = row.nodes.some((i) => settings.joints[info.nodes[i].name]?.[c.key] !== undefined);
    if (c.key === "simulate") return { text: "", edit: "", none: false, fill: 0, on: vals.some(Boolean), some: !common(vals), edited };
    const nums = vals as number[];
    const [lo, hi] = [Math.min(...nums), Math.max(...nums)];
    const text = shown(c, lo) === shown(c, hi) ? shown(c, lo) : `${shown(c, lo)} to ${shown(c, hi)}`;
    return { text, edit: shown(c, nums[0]), none: false, fill: Math.max(0, Math.min(1, (mean(nums) - Math.max(0, c.from)) / (c.to - Math.max(0, c.from)))), on: false, some: false, edited };
  };

  let r = -1;
  return (
    <div className="jt">
      <ValueBar key={which + pickedCols.map((c) => c.key).join()} cols={pickedCols} joints={joints} targets={targets()} value={now} put={put} slope={slope} ends={ends} reset={reset} edited={targets().some(([i, c]) => settings.joints[info.nodes[i].name]?.[c.key] !== undefined)} />
      <div
        ref={grid}
        className="jt-grid"
        role="grid"
        aria-label="Joints"
        aria-multiselectable
        aria-rowcount={picks.length}
        tabIndex={0}
        aria-activedescendant={at ? `jt-${at.r2}-${at.c2}` : undefined}
        style={{ "--cols": cols.length } as CSSProperties}
        onKeyDown={key}
        onPointerUp={() => (press.current = false)}
        onPointerLeave={() => (press.current = false)}
        onCopy={(e) => {
          if (edit !== null) return;
          e.preventDefault();
          e.clipboardData.setData("text/plain", copy());
        }}
        onPaste={(e) => {
          if (edit !== null) return;
          e.preventDefault();
          paste(e.clipboardData.getData("text/plain"));
        }}
      >
        <div className="jt-row jt-head" role="row">
          <button className="jt-name" tabIndex={-1} title="Pick everything (Ctrl+A)" onClick={() => setSel([{ r: 0, c: 0, r2: picks.length - 1, c2: cols.length - 1 }])}>
            Joint
          </button>
          {cols.map((c, i) => (
            <button key={c.key} role="columnheader" tabIndex={-1} className={`${c.tint ?? ""}${pickedCols.includes(c) ? " on" : ""}`} title={`${c.name}\n${c.tip}`} onClick={(e) => pickCells(e, { r: 0, c: i, r2: picks.length - 1, c2: i })}>
              {c.short}
            </button>
          ))}
        </div>
        {rows.map((row) => {
          if (row.kind === "part") {
            const many = (parts.find((p) => p.id === row.part)?.nodes.length ?? 0) > MANY;
            const isOpen = open.has(row.part);
            return (
              <div key={row.key} className="jt-part">
                <b>{row.label}</b>
                {many && (
                  <button className="small-btn" aria-expanded={isOpen} onClick={() => setOpen((o) => new Set(isOpen ? [...o].filter((x) => x !== row.part) : [...o, row.part]))}>
                    <ChevronRight size={14} className={isOpen ? "open" : ""} /> {isOpen ? "Points together" : "Each point"}
                  </button>
                )}
              </div>
            );
          }
          if (row.kind === "root")
            return (
              <div key={row.key} className="jt-row jt-root" title={`${row.label}\nThe joint the chain hangs from. It follows the animation.`}>
                <span className="jt-name">{partName(row.label)}</span>
                <span className="jt-fixed">holds the chain</span>
              </div>
            );
          const me = ++r;
          return (
            <div key={row.key} className="jt-row" role="row">
              <button className="jt-name" role="rowheader" tabIndex={-1} style={row.depth ? { paddingLeft: 12 + row.depth * 12 } : undefined} title={row.kind === "joint" ? `${row.label}\nHangs from ${info.nodes[info.nodes[row.nodes[0]].parent]?.name ?? "nothing"}` : undefined} onClick={(e) => pickCells(e, { r: me, c: 0, r2: me, c2: cols.length - 1 })}>
                {row.kind === "joint" ? partName(row.label) : row.label}
              </button>
              {cols.map((c, k) => {
                const v = textOf(row, c);
                const on = inSel(me, k);
                const here = !!at && at.r2 === me && at.c2 === k;
                const typing = edit !== null && !!at && at.r === me && at.c === k;
                return (
                  <div
                    key={c.key}
                    id={`jt-${me}-${k}`}
                    data-cell={`${me} ${k}`}
                    role="gridcell"
                    aria-selected={on}
                    aria-label={v.none ? `${c.name}: none` : undefined}
                    className={`jt-cell ${c.tint ?? ""}${on ? " on" : ""}${here ? " at" : ""}${v.edited ? " own" : ""}${v.none ? " none" : ""}${c.to > 1 || c.key === "goal_damping" || c.key === "friction" ? " plain" : ""}`}
                    style={v.none ? undefined : ({ "--v": v.fill } as CSSProperties)}
                    onPointerDown={(e) => {
                      if (typing || (e.target as HTMLElement).tagName === "INPUT") return;
                      if (e.button === 2 && on) return;
                      press.current = e.button === 0;
                      if (edit !== null) commit(edit);
                      pickCells(e, { r: me, c: k, r2: me, c2: k });
                    }}
                    onPointerEnter={() => press.current && at && setSel([...rects.slice(0, -1), { ...at, r2: me, c2: k }])}
                    onDoubleClick={() => !v.none && c.key !== "simulate" && setEdit(v.edit)}
                    onContextMenu={menu}
                  >
                    {typing ? (
                      <input
                        autoFocus
                        className="jt-type"
                        inputMode="decimal"
                        aria-label={`${c.name} of ${cells.length} cells`}
                        value={edit}
                        onChange={(e) => setEdit(e.target.value)}
                        onBlur={() => edit !== null && commit(edit)}
                        onKeyDown={(e) => {
                          e.stopPropagation();
                          if (e.key === "Escape") {
                            setEdit(null);
                            grid.current?.focus({ preventScroll: true });
                          } else if (e.key === "Enter" || e.key === "Tab") {
                            e.preventDefault();
                            commit(edit);
                            if (cells.length === 1) e.key === "Enter" ? go(me + 1, k, false) : go(me, k + 1, false);
                          }
                        }}
                      />
                    ) : c.key === "simulate" && !v.none ? (
                      <input type="checkbox" tabIndex={-1} aria-label={`Simulate ${row.label}`} checked={v.on} ref={(el) => void (el && (el.indeterminate = v.some))} onChange={() => flip(me, k)} />
                    ) : (
                      v.text
                    )}
                  </div>
                );
              })}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** One slider for whatever cells are picked. */
function ValueBar({ cols, joints, targets, value, put, slope, ends, reset, edited }: { cols: Column[]; joints: number[]; targets: [number, Column][]; value: (i: number, key: JointKey) => JointValue; put: (set: Set1[]) => void; slope: (key: JointKey, top: number, tip: number) => void; ends: (key: JointKey) => { top: number; tip: number }; reset: () => void; edited: boolean }) {
  const [how, setHow] = useState<"together" | "same" | "slope">("together");
  /** The values the slider started from: they keep their differences while it is dragged. */
  const from = useRef<[number, number][] | null>(null);
  if (!cols.length) return <div className="jt-bar" />;
  const back = (
    <button className="icon-btn" disabled={!edited} title="Back to the original (Del)" aria-label="Back to the original" onClick={reset}>
      <RotateCcw size={15} />
    </button>
  );
  const c = cols[0];
  if (cols.length > 1)
    return (
      <div className="jt-bar">
        <b>{targets.length} cells</b>
        <span className="jt-tip">Type a number to put it into all of them. Click a column's name to change one value of every joint.</span>
        {back}
      </div>
    );
  if (c.key === "simulate") {
    const on = joints.filter((i) => value(i, "simulate") === true).length;
    const to = (v: boolean) => put(targets.map(([i]) => [i, "simulate", v]));
    return (
      <div className="jt-bar">
        <b title={c.tip}>{c.name}</b>
        <div className="seg">
          <button className={on === joints.length ? "on" : ""} aria-pressed={on === joints.length} onClick={() => to(true)}>
            On
          </button>
          <button className={on === 0 ? "on" : ""} aria-pressed={on === 0} onClick={() => to(false)}>
            Off
          </button>
        </div>
        <span className="jt-tip short">{c.tip}</span>
        {back}
      </div>
    );
  }
  const vals = targets.map(([i]) => Number(value(i, c.key)));
  const avg = mean(vals);
  const drag = (x: number) => {
    if (how === "same") return put(targets.map(([i]) => [i, c.key, x]));
    const base = (from.current ??= targets.map(([i], k) => [i, vals[k]]));
    const was = mean(base.map(([, v]) => v));
    put(base.map(([i, v]) => [i, c.key, +limit(c, Math.abs(was) < 1e-4 ? x : (v * x) / was).toFixed(4)]));
  };
  const done = () => (from.current = null);
  const e = how === "slope" ? ends(c.key) : null;
  return (
    <div className="jt-bar">
      <b className={c.tint} title={c.tip}>{c.name}</b>
      {e ? (
        <>
          <Knob label="Top" name={`${c.name} at the top`} c={c} value={e.top} set={(v) => slope(c.key, v, e.tip)} />
          <Knob label="Tip" name={`${c.name} at the tip`} c={c} value={e.tip} set={(v) => slope(c.key, e.top, v)} />
        </>
      ) : (
        <Knob name={c.name} c={c} value={avg} set={drag} done={done} />
      )}
      {joints.length > 1 && (
        <div className="seg" role="group" aria-label={`How ${joints.length} joints change`}>
          <button className={how === "together" ? "on" : ""} aria-pressed={how === "together"} title="Every joint goes up or down, and they keep their differences" onClick={() => setHow("together")}>
            Together
          </button>
          <button className={how === "same" ? "on" : ""} aria-pressed={how === "same"} title="Every joint gets the same number" onClick={() => setHow("same")}>
            Same
          </button>
          <button className={how === "slope" ? "on" : ""} aria-pressed={how === "slope"} title="One number for the top of the chain, one for its tip, and even steps between them" onClick={() => setHow("slope")}>
            Top to tip
          </button>
        </div>
      )}
      <span className="jt-tip short">{c.tip}</span>
      {back}
    </div>
  );
}

function Knob({ label, name, c, value, set, done }: { label?: string; name: string; c: Column; value: number; set: (v: number) => void; done?: () => void }) {
  const [text, setText] = useState<string | null>(null);
  const enter = () => {
    const v = parseFloat(typedNumber(text ?? ""));
    setText(null);
    if (Number.isFinite(v)) set(limit(c, v));
    done?.();
  };
  return (
    <span className="jt-knob">
      {label && <small>{label}</small>}
      <input type="range" aria-label={name} min={c.from} max={c.to} step={c.step} value={value} onChange={(e) => set(+e.target.value)} onPointerUp={done} onKeyUp={done} onBlur={done} />
      <input
        type="text"
        inputMode="decimal"
        aria-label={`${name}, as a number`}
        value={text ?? shown(c, value) + (c.unit ? ` ${c.unit}` : "")}
        onFocus={(e) => {
          setText(shown(c, value));
          const el = e.currentTarget;
          requestAnimationFrame(() => el.select());
        }}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => (text !== null && text !== shown(c, value) ? enter() : setText(null))}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") setText(null);
        }}
      />
    </span>
  );
}
