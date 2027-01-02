// Before an emitter is copied into an effect: what comes along, where it goes, and what it needs there.
import { useEffect, useMemo, useState } from "react";
import { effectName } from "../effects/list";
import { placeKey } from "../effects/shown";
import Still, { Picture } from "../effects/Still";
import { rowsOf, wayTo, type Known, type Node } from "../effects/tree";
import { useFocusBack } from "../lib/dialog";
import { toast } from "../lib/toast";
import { borrow, planBorrow } from "./api";
import { ColorField, Num } from "./Controls";
import { alsoIn, choicesOf, comesText, endText, fixText, goesOnText, idOf, lateText, needText, remarksOf, staysOn, type CopyNeed, type CopyPlan, type End, type Fix } from "./copying";
import { refusalOf } from "./model";
import { emitterName, othersOf } from "./parts";
import { takenName, type Taken } from "./taken";

type Props = {
  from: Taken;
  /** The effect it goes into, and which of its emitters is to start it. */
  root: Node;
  place: number[];
  /** What the index says; null while it is read. */
  known: Map<string, Known> | null;
  close: () => void;
  /** It is there; `notes`: what to know about it. */
  done: (notes: string[]) => void;
};

export default function CopySheet({ from, root, place, known, close, done }: Props) {
  useFocusBack();
  const [under, setUnder] = useState(place);
  const [plan, setPlan] = useState<CopyPlan | null>(null);
  const [fixes, setFixes] = useState<Record<number, Fix>>({});
  const [end, setEnd] = useState<End | null>(null);
  const [atEnd, setAtEnd] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const way = wayTo(root, under);
  const host = way[way.length - 1].path;
  const into = effectName(host);
  const also = useMemo(() => alsoIn(othersOf(root, under, known), into), [root, under, known, into]);
  useEffect(() => {
    let live = true;
    setPlan(null);
    setWhy(null);
    planBorrow(host, from, root.path).then(
      (p) => {
        if (!live) return;
        setPlan(p);
        setAtEnd(p.end_cap);
        setEnd(p.end);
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

  const stays = !!plan && staysOn(plan, atEnd);
  const ends = stays ? endText(plan, end, into) : null;
  const goesOn = plan && (goesOnText(plan, atEnd, into) ?? lateText(plan, atEnd, into));
  const copy = async () => {
    setBusy(true);
    setWhy(null);
    try {
      const points = Object.entries(fixes).filter(([, f]) => f.fix !== "same").map(([point, f]) => ({ ...f, point: Number(point) }));
      const made = await borrow(host, from, points, atEnd, stays ? end : null);
      toast(`“${takenName(from)}” is in “${into}” now, as your mod's own copy.`);
      done(made.notes);
    } catch (e) {
      setWhy(refusalOf(e).said);
      setBusy(false);
    }
  };
  const name = takenName(from);
  return (
    <div className="ask-dim" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div className="ask-card fxe-sheet" role="dialog" aria-label={`Copy ${name}`}>
        <div className="fxe-sheet-head">
          {from.piece ? <Picture url={from.piece.picture} className="of-sheet" /> : <Still path={from.path} moving="always" className="of-sheet" />}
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
            {plan && (
              <label className="fxe-line small">
                <input type="checkbox" checked={atEnd} disabled={busy} onChange={(e) => setAtEnd(e.target.checked)} />
                Start it only when “{into}” ends{plan.end_cap && ", as it did"}
              </label>
            )}
            {plan && <p className="muted small">{comesText(plan)}</p>}
          </div>
        </div>
        <div className="fxe fxe-sheet-body">
          {!plan && !why && <p className="muted small">Reading what it needs…</p>}
          {stays && plan.end && (
            <div className="fxe-line small">
              <label>
                <input type="checkbox" checked={!!end} disabled={busy} onChange={(e) => setEnd(e.target.checked ? plan.end : null)} /> {atEnd ? "Give it an end" : `End it with “${into}”`}
              </label>
              {end && <Num label="Seconds until it ends" tag="after" unit="s" most={600} value={end.seconds} set={(seconds) => setEnd({ ...end, seconds: Math.max(0.05, seconds) })} />}
            </div>
          )}
          {ends && <p className={"small " + (ends.ok ? "muted" : "fxe-warn")}>{ends.text}</p>}
          {goesOn && <p className="small">{goesOn}</p>}
          {also && <p className="small">{also}</p>}
          {plan && remarksOf(plan, into).map((t) => <p className="small" key={t}>{t}</p>)}
          {plan && plan.needs.length === 0 && <p className="small">It needs nothing but the place of the effect.</p>}
          {plan && plan.needs.length > 0 && (
            <>
              <h4>What it needs</h4>
              <ul>
                {plan.needs.map((n) => (
                  <NeedRow key={n.point} need={n} fix={fixes[n.point] ?? n.best} fixes={fixes} into={into} set={(f) => setFixes((all) => ({ ...all, [n.point]: f }))} />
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
function NeedRow({ need: n, fix, fixes, into, set }: { need: CopyNeed; fix: Fix; fixes: Record<number, Fix>; into: string; set: (f: Fix) => void }) {
  const { text, ok } = fixText(n, fix, into, fixes);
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
