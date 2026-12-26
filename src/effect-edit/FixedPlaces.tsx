// Where new particles start: one fixed place for each.
import { useState } from "react";
import { ArrowUp, Trash2, X } from "lucide-react";
import { plainName } from "../effects/classes";
import type { Fit } from "../effects/fit";
import { placeOps } from "./api";
import { Add, Num, Small, Switch, Three } from "./Controls";
import { onPart, refusalOf, type Doc, type Op, type Places } from "./model";
import { switched } from "./ops";
import { arranged, firstPlaces, MOST_PLACES, oneMore, SHAPES, type Shape } from "./places";
import type { Edit } from "./useEdit";

const START = { many: 5, apart: 20 };

export default function FixedPlaces({ doc, edit, placed }: { doc: Doc; edit: Edit; placed: (at: Fit | null) => void }) {
  const { fixed, others, movers, fast, is_counted, is_from_file, is_look, at_once } = doc.places;
  const partsAt = (list: string, at: number[]) => {
    const l = doc.lists.find((x) => x.list === list);
    return l?.parts.filter((p) => at.includes(p.index)).map((p) => ({ name: plainName(p.class), target: onPart(l, p), enabled: p.enabled })) ?? [];
  };
  const named = (parts: { name: string }[]) => [...new Set(parts.map((p) => `“${p.name}”`))].join(", ");
  const later = partsAt("m_Operators", movers);
  const [open, setOpen] = useState(!!fixed);
  const [many, setMany] = useState(fixed?.at.length ?? START.many);
  const [apart, setApart] = useState(START.apart);
  const [said, setSaid] = useState<string | null>(null);
  const names = named(partsAt("m_Initializers", others));
  const quick = partsAt("m_Initializers", fast);
  const slowed = quick.filter((p) => !p.enabled);
  const lose = quick.filter((p) => p.enabled);
  const lost = lose.length > 0 && ` The particles then lose the speed that ${named(lose)} ${lose.length === 1 ? "gives" : "give"} them.`;
  const put = (label: string, places: Places | null) => run(label, () => placeOps(doc.path, places), places);
  const run = async (label: string, ops: () => Op[] | Promise<Op[]>, places: Places | null) => {
    let why: string | null;
    // The stage plays the change before the answer is here.
    placed(places);
    try {
      why = (await edit.apply(label, await ops(), true))?.said ?? null;
    } catch (e) {
      why = refusalOf(e).said;
    }
    setSaid(why);
    if (why) placed(null);
    if (why) throw why;
  };
  const quiet = (label: string, places: Places | null) => void put(label, places).catch(() => {});
  const change = (to: Partial<Places>) => put("change the places", { ...fixed!, ...to });
  const arrange = (shape: Shape) => {
    const at = arranged(shape, many, apart);
    quiet("arrange the places", fixed ? { ...fixed, at } : firstPlaces(doc, at));
  };
  return (
    <details className="fxe-list fxe-places" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>
        <b>A fixed place for each particle</b> {fixed && <span className="muted">{fixed.at.length}</span>}
      </summary>
      <div className="fxe-stack">
        <div className="fxe-line">
          <Num label="How many places" tag="how many" whole most={MOST_PLACES} value={many} set={(v) => setMany(Math.max(1, v))} />
          <Num label="How far apart" tag="apart" value={apart} set={setApart} />
        </div>
        <div className="fxe-line">
          {SHAPES.map(([shape, name]) => (
            <button key={shape} className="small-btn" onClick={() => arrange(shape)}>
              {name}
            </button>
          ))}
        </div>
        {!fixed && <p className="muted small">Puts the first particle on the first place, the second on the second, and so on. You can move each one after that.{names && ` This turns off ${names}, as ${others.length === 1 ? "it places" : "they place"} them now.`}{lost}{is_counted && " As many particles come as there are places."}</p>}
        {fixed && (
          <>
            <p className="muted small">x is forward, y is left and z is up from the control point.</p>
            <ol className="fxe-spots">
              {fixed.at.map((p, i) => (
                <li key={i}>
                  <Three label={`Place ${i + 1}`} value={p} set={(v) => change({ at: fixed.at.map((o, k) => (k === i ? v : o)) })} />
                  <span className="fxe-acts">
                    {i > 0 && <Small label={`Move place ${i + 1} up`} icon={<ArrowUp size={12} />} act={() => quiet("change the places", { ...fixed, at: fixed.at.map((o, k) => fixed.at[k === i ? i - 1 : k === i - 1 ? i : k] ?? o) })} />}
                    {fixed.at.length > 1 && <Small label={`Remove place ${i + 1}`} icon={<X size={12} />} act={() => quiet("remove a place", { ...fixed, at: fixed.at.filter((_, k) => k !== i) })} />}
                  </span>
                </li>
              ))}
            </ol>
            <div className="fxe-line">
              {fixed.at.length < MOST_PLACES && <Add text="Add a place" act={() => quiet("add a place", { ...fixed, at: oneMore(fixed.at) })} />}
              <button className="small-btn" onClick={() => quiet("remove the fixed places", null)}>
                <Trash2 size={12} /> No fixed places
              </button>
            </div>
            {is_from_file && (
              <p className="muted small">
                These places came with the file, which does not say what was there before. Without them all particles start on the control point{is_counted && ", and as many come as now"}. You then set by hand what spreads them, under “How it starts”{is_counted && ", and how many come, under “How many”"}.
              </p>
            )}
            <Num label="Control point the places are seen from" tag="control point" whole most={63} value={fixed.point} set={(point) => change({ point })} />
            <div className="fxe-line">
              <span>Start over after the last place</span>
              <Switch label="Start over after the last place" on={fixed.again} set={(again) => quiet("change the places", { ...fixed, again })} />
            </div>
            {!fixed.again && <p className="muted small">When more particles come than there are places, the rest start on the last one.</p>}
            {others.length > 0 && (
              <p className="fxe-note">
                {names} also {others.length === 1 ? "places" : "place"} the particles, so they start somewhere else.{lost}{" "}
                <button className="small-btn" onClick={() => quiet("keep to the places", fixed)}>
                  Turn {others.length === 1 ? "it" : "them"} off
                </button>
              </p>
            )}
            {slowed.length > 0 && (
              <p className="fxe-note">
                {named(slowed)} also gave the particles their speed and {slowed.length === 1 ? "is" : "are"} off now, so they may stand still. To let them move, add “{plainName("C_INIT_VelocityRandom")}” under “How it starts”.
              </p>
            )}
            {later.length > 0 && (
              <p className="fxe-note">
                {named(later)} {later.length === 1 ? "moves" : "move"} the particles after they start, so they do not stay on their places.{" "}
                <button className="small-btn" onClick={() => void run("keep to the places", () => later.map((p) => switched(p.target, p)), fixed).catch(() => {})}>
                  Turn {later.length === 1 ? "it" : "them"} off
                </button>
              </p>
            )}
          </>
        )}
        {is_look && <p className="fxe-note">This effect makes the look of a status effect on a hero, so fixed places may do nothing here.</p>}
        {at_once > 0 && (
          <p className="fxe-note">
            {at_once === 1 ? "One particle is there before the others come and takes the first place" : `${at_once} particles are there before the others come and take the first places`} too, so two particles can start on the same place.
          </p>
        )}
        {said && (
          <p className="fxe-bad" role="alert">
            {said}
          </p>
        )}
      </div>
    </details>
  );
}
