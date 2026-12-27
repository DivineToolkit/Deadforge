// Before an emitter is copied into an effect: what comes along, where it goes, and what it needs there.
import { useEffect, useState } from "react";
import { effectName } from "../effects/list";
import { placeKey } from "../effects/shown";
import Still from "../effects/Still";
import { rowsOf, wayTo, type Node } from "../effects/tree";
import { toast } from "../lib/toast";
import { borrow, planBorrow } from "./api";
import { ColorField, Num } from "./Controls";
import { choicesOf, comesText, fixText, idOf, needText, remarksOf, type CopyNeed, type CopyPlan, type Fix } from "./copying";
import { refusalOf } from "./model";
import { emitterName } from "./parts";
import type { Taken } from "./taken";

type Props = {
  from: Taken;
  /** The effect it goes into, and which of its emitters is to start it. */
  root: Node;
  place: number[];
  close: () => void;
  done: () => void;
};

export default function CopySheet({ from, root, place, close, done }: Props) {
  const [under, setUnder] = useState(place);
  const [plan, setPlan] = useState<CopyPlan | null>(null);
  const [fixes, setFixes] = useState<Record<number, Fix>>({});
  const [why, setWhy] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const way = wayTo(root, under);
  const host = way[way.length - 1].path;
  const into = effectName(host);
  useEffect(() => {
    let live = true;
    setPlan(null);
    setWhy(null);
    planBorrow(host, from.path, root.path, from.above).then(
      (p) => {
        if (!live) return;
        setPlan(p);
        setFixes(Object.fromEntries(p.needs.map((n) => [n.point, n.best])));
      },
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [host, from, root.path]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), close());
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [close]);

  const copy = async () => {
    setBusy(true);
    setWhy(null);
    try {
      const points = Object.entries(fixes).filter(([, f]) => f.fix !== "same").map(([point, f]) => ({ ...f, point: Number(point) }));
      const made = await borrow(host, from.path, from.above, points);
      toast([`“${effectName(from.path)}” is in “${into}” now. Your mod has its own copy, so changing it changes no other effect.`, ...made.notes].join(" "));
      done();
    } catch (e) {
      setWhy(refusalOf(e).said);
      setBusy(false);
    }
  };
  const name = effectName(from.path);
  return (
    <div className="ask-dim" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div className="ask-card fxe-sheet" role="dialog" aria-label={`Copy ${name}`}>
        <div className="fxe-sheet-head">
          <Still path={from.path} moving="always" className="of-sheet" />
          <div>
            <h3>Copy “{name}”</h3>
            <label className="fxe-line">
              <span className="muted small">It goes under</span>
              <select value={placeKey(under)} disabled={busy} onChange={(e) => setUnder(rowsOf(root).find((r) => placeKey(r.place) === e.target.value)!.place)}>
                {rowsOf(root)
                  .filter((r) => r.node.found)
                  .map((r) => (
                    <option key={placeKey(r.place)} value={placeKey(r.place)}>
                      {"\u2003".repeat(r.place.length)}
                      {emitterName(r.node.path)}
                    </option>
                  ))}
              </select>
            </label>
            {plan && <p className="muted small">{comesText(plan)}</p>}
          </div>
        </div>
        <div className="fxe fxe-sheet-body">
          {!plan && !why && <p className="muted small">Reading what it needs…</p>}
          {plan && remarksOf(plan, into).map((t) => <p className="small" key={t}>{t}</p>)}
          {plan && plan.needs.length === 0 && <p className="small">It needs nothing but the place of the effect.</p>}
          {plan && plan.needs.length > 0 && (
            <>
              <h4>What it needs</h4>
              <ul>
                {plan.needs.map((n) => (
                  <NeedRow key={n.point} need={n} fix={fixes[n.point] ?? n.best} into={into} set={(f) => setFixes((all) => ({ ...all, [n.point]: f }))} />
                ))}
              </ul>
            </>
          )}
          {why && (
            <p className="fxe-bad" role="alert">
              {why}
            </p>
          )}
        </div>
        <div className="ask-row">
          <button className="ghost" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button className="primary" disabled={!plan || busy} onClick={() => void copy()}>
            Copy it
          </button>
        </div>
      </div>
    </div>
  );
}

const AXES = ["forward", "left", "up"];
function NeedRow({ need: n, fix, into, set }: { need: CopyNeed; fix: Fix; into: string; set: (f: Fix) => void }) {
  const { text, ok } = fixText(n, fix, into);
  return (
    <li>
      <div className="fxe-line">
        <b>Control point {n.point}</b>
        <span className="muted small fxe-grow">{needText(n)}</span>
        <select aria-label={`What control point ${n.point} is in the copy`} value={idOf(fix)} onChange={(e) => set(choicesOf(n).find((c) => c.id === e.target.value)!.fix)}>
          {choicesOf(n).map((c) => (
            <option key={c.id} value={c.id}>
              {c.label}
            </option>
          ))}
        </select>
      </div>
      {fix.fix === "fixed" && n.is_color && <ColorField label={`Control point ${n.point}`} value={fix.value} set={(c) => set({ fix: "fixed", value: [c[0], c[1], c[2]] })} />}
      {fix.fix === "fixed" && !n.is_color && (
        <div className="fxe-line">
          {fix.value.map((v, i) =>
            n.reads[i] ? <Num key={i} label={n.is_value ? `Number ${i + 1}` : AXES[i]} value={v} set={(to) => set({ fix: "fixed", value: fix.value.map((o, k) => (k === i ? to : o)) as [number, number, number] })} /> : null,
          )}
        </div>
      )}
      <p className={"small " + (ok ? "muted" : "fxe-warn")}>{text}</p>
    </li>
  );
}
