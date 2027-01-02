// "Add physics": give swing to bones that have none, built the way Valve's ModelDoc (CSDK) does it.
import { useMemo, useState } from "react";
import { Check, Plus } from "lucide-react";
import type { AddChain, PhysSettings } from "./PhysicsViewer";
import { JIGGLES, jiggleGuess, presetOr } from "./physPresets";
import FindBox from "./FindBox";
import PhysSlider from "./PhysSlider";
import Popover from "./Popover";
import { partName } from "../lib/physParts";
import { whyNotListed } from "../lib/boneSearch";

export type AddBone = { name: string; parent: number; pos: [number, number, number]; cloth: "moving" | "fixed" | null; body: boolean; /** Some of the mesh moves with it. */ skinned?: boolean; /** Why it is not listed on its own. */ hidden?: string };
export type AddInfo = { bones: AddBone[]; body: { bone: string; used: boolean }[] };

/** Names that are usually meant to swing: listed first. */
const LIKELY = /hair|tail|skirt|cape|coat|cloak|scarf|cloth|strap|braid|ribbon|belt|pony|rope|chain|feather|tassel|jacket|flap|hood|sleeve|dress|robe|beard|antenna|tentacle|tongue|jiggle|breast|boob|butt|belly|fringe|charm|pendant|necklace|apron|veil|sash|cuff|purse|pouch|bowtie|(^|_)(ears?|earring|wing|fur|bow|bang|bell|lace|chest_fat)(_|\d|$)/i;
const HELPER = /twist|hlp|helper|target|_vol_fix|_volume/i;

const HAIR = /hair|braid|bangs?(_|\d|$)|fringe|beard/i;
const PONY = /pony|pig_?tail/i;
const CLOTH = /skirt|dress|coat|cape|cloak|robe|jacket|apron|flap|scarf|veil|cloth|sleeve/i;

/** What a chain is, going by its bones' names. */
function kindOf(bones: string[]): "hair" | "skirt" | "other" {
  if (bones.some((b) => HAIR.test(b) || PONY.test(b))) return "hair";
  return bones.some((b) => CLOTH.test(b)) ? "skirt" : "other";
}
/** A new chain, with the settings that suit what it is. */
export function newChain(bones: string[]): AddChain {
  return { bones, ...presetOr(bones).set, ...jiggleGuess(bones[0]).set };
}
/** What suits a chain: its kind's numbers, or a jiggle bone's. */
export const suits = (c: AddChain): AddChain => ({ ...c, ...(c.bones.length > 1 ? presetOr(c.bones).set : jiggleGuess(c.bones[0]).set) });

/** The body parts a chain should not go through. */
function bodyFor(bones: string[], free: string[]): string[] {
  const k = kindOf(bones);
  const r = k === "skirt" ? /pelvis|leg_(upper|lower)/i : k === "hair" ? /neck|spine_[2-9]|chest/i : null;
  return r ? free.filter((b) => r.test(b)) : [];
}

/** The body parts hair and skirts hit, for loosening what the model already has. */
export const looseBody = (offer: AddInfo) => offer.body.filter((b) => !b.used && /^(pelvis|spine_\d|neck_0|leg_(upper|lower)_[lr])$/i.test(b.bone)).map((b) => b.bone);
/** Does the model move hair or clothes of its own? */
export const hasOwnCloth = (offer: AddInfo) => offer.bones.some((b) => b.cloth === "moving" && kindOf([b.name]) !== "other");

/** Straight runs of bones that could swing: the longest way down from each free bone. */
export function chainsOf(bones: AddBone[]): string[][] {
  const kids: number[][] = bones.map(() => []);
  bones.forEach((b, i) => b.parent >= 0 && kids[b.parent].push(i));
  const free = (i: number) => !bones[i].body && !bones[i].cloth;
  const far = (a: number, b: number) => Math.hypot(...[0, 1, 2].map((k) => bones[a].pos[k] - bones[b].pos[k])) > 0.1;
  const next = (i: number) => kids[i].filter((k) => free(k) && far(i, k));
  const depth = new Map<number, number>();
  const deep = (i: number): number => {
    const known = depth.get(i);
    if (known !== undefined) return known;
    depth.set(i, 1);
    const d = 1 + Math.max(0, ...next(i).map(deep));
    depth.set(i, d);
    return d;
  };
  const out: string[][] = [];
  const used = new Set<number>();
  const walk = (start: number) => {
    const run = [start];
    used.add(start);
    for (;;) {
      const n = next(run[run.length - 1]).sort((a, b) => deep(b) - deep(a))[0];
      if (n === undefined || used.has(n)) break;
      used.add(n);
      run.push(n);
    }
    out.push(run.map((i) => bones[i].name));
  };
  // Bones are listed parents first, so the trunk is taken before its side branches.
  bones.forEach((_, i) => free(i) && !used.has(i) && walk(i));
  return out;
}

const label = (c: string[]) => partName(c[0]);

/** What bones without physics can be given some, in the panel of the "Add" button. */
export function AddPhysicsList({ offer, settings, onChange, onSel }: { offer: AddInfo; settings: PhysSettings; onChange: (s: PhysSettings) => void; onSel: (id: string) => void }) {
  const [find, setFind] = useState("");
  const [all, setAll] = useState(false);
  const [body, setBody] = useState(false);
  // Bones no part of the mesh is attached to would move nothing you can see.
  const chains = useMemo(() => {
    const seen = new Set(offer.bones.filter((b) => b.skinned !== false).map((b) => b.name));
    return chainsOf(offer.bones).filter((c) => c.some((b) => seen.has(b)));
  }, [offer]);
  const taken = new Set(settings.added.flatMap((c) => c.bones));
  const q = find.trim().toLowerCase();
  // A side branch of something that swings just rides along with it.
  const loose = new Set([...settings.added.flatMap((c) => (c.bones.length > 1 ? c.bones.slice(1) : c.bones)), ...offer.bones.filter((b) => b.cloth === "moving").map((b) => b.name)]);
  const at = useMemo(() => new Map(offer.bones.map((b, i) => [b.name, i])), [offer]);
  const rides = (name: string) => {
    for (let i = offer.bones[at.get(name) ?? -1]?.parent ?? -1; i >= 0; i = offer.bones[i].parent) if (loose.has(offer.bones[i].name)) return true;
    return false;
  };
  const searched = offer.bones.map(({ name, hidden }) => ({ name, hidden: hidden ?? (taken.has(name) ? "already has physics you added" : rides(name) ? "already swings with the part above it" : undefined) }));
  const open = chains.filter((c) => !c.some((b) => taken.has(b)) && !rides(c[0]));
  const match = open.filter((c) => (q ? c.some((b) => b.toLowerCase().includes(q)) : all || c.some((b) => LIKELY.test(b) && !HELPER.test(b))));
  const hidden = q || all ? 0 : open.length - match.length;
  const bodyFree = offer.body.filter((b) => !b.used).map((b) => b.bone);
  const addAll = (list: string[][]) =>
    onChange({ ...settings, added: [...settings.added, ...list.map(newChain)], added_body: [...new Set([...settings.added_body, ...list.flatMap((c) => bodyFor(c, bodyFree))])] });
  // Hair and skirts without physics, for the one-click button (nothing hanging from another of them).
  const wanted = open.filter((c) => c.length > 1 && kindOf(c) !== "other" && !c.some((b) => HELPER.test(b)));
  const inner = new Set(wanted.flatMap((c) => c.slice(1)));
  const easy = wanted.filter((c) => {
    for (let i = offer.bones[at.get(c[0]) ?? -1]?.parent ?? -1; i >= 0; i = offer.bones[i].parent) if (inner.has(offer.bones[i].name)) return false;
    return true;
  });
  const bodyList = bodyFree.filter((b) => !q || b.toLowerCase().includes(q));
  return (
    <>
      {bodyFree.length > 0 && (
        <div className="seg pa-tabs" role="group" aria-label="What to add">
          <button className={body ? "" : "on"} aria-pressed={!body} onClick={() => setBody(false)}>
            Hair, cloth, tails
          </button>
          <button className={body ? "on" : ""} aria-pressed={body} title="Shapes of the body that hair and cloth bounce off" onClick={() => setBody(true)}>
            Body shapes
          </button>
        </div>
      )}
      <FindBox label="Search bones" placeholder={body ? "Search body parts" : "Hair, skirt, tail…"} value={find} onChange={setFind} />
      {body ? (
        <div className="pa-list">
          {!q && (
            <button className="pick-row" role="menuitemcheckbox" aria-checked={settings.added_body.length === bodyFree.length} onClick={() => onChange({ ...settings, added_body: settings.added_body.length === bodyFree.length ? [] : bodyFree })}>
              <span className="pick-tick">{settings.added_body.length === bodyFree.length && <Check size={15} />}</span>
              <span>The whole body</span>
            </button>
          )}
          {bodyList.map((b) => {
            const on = settings.added_body.includes(b);
            return (
              <button key={b} className="pick-row" role="menuitemcheckbox" aria-checked={on} title={b} onClick={() => onChange({ ...settings, added_body: on ? settings.added_body.filter((x) => x !== b) : [...settings.added_body, b] })}>
                <span className="pick-tick">{on && <Check size={15} />}</span>
                <span>{partName(b)}</span>
              </button>
            );
          })}
        </div>
      ) : (
        <>
          {easy.length > 0 && !q && (
            <button className="primary pa-all" title={easy.map(label).join("\n")} onClick={() => addAll(easy)}>
              Add all hair and skirts ({easy.length})
            </button>
          )}
          <div className="pa-list">
            {match.map((c) => (
              <button
                key={c[0]}
                className="pick-row"
                title={c.join(" → ")}
                onClick={() => {
                  addAll([c]);
                  onSel(`add:${c[0]}`);
                }}
              >
                <Plus size={15} />
                <span>{label(c)}</span>
                <small>{c.length > 1 ? `${c.length} bones` : "1 bone"}</small>
              </button>
            ))}
            {match.length === 0 && <p className="muted small">{q ? (whyNotListed(q, searched) ?? "No bone with that name.") : "Every hair, cloth and tail bone has physics."}</p>}
          </div>
          {hidden > 0 && (
            <button className="small-btn" onClick={() => setAll(true)}>
              Show {hidden} other bones
            </button>
          )}
        </>
      )}
    </>
  );
}

type JiggleKey = "spring" | "damping" | "spring2" | "damping2" | "angle" | "sag" | "bounce" | "bounce_damping" | "bounce_max";
type Slider = { key: JiggleKey; label: string; hint: string; min: number; max: number; step: number; unit?: string };
const SWAY: Slider[] = [
  { key: "spring", label: "Springiness", hint: "Higher = snaps back faster and wobbles quicker.", min: 10, max: 500, step: 5 },
  { key: "damping", label: "Settling", hint: "Higher = stops wobbling sooner.", min: 0, max: 20, step: 0.5 },
];
const SWAY2: Slider[] = [
  { key: "spring2", label: "Springiness, up/down", hint: "The same spring, along the bone's other side.", min: 10, max: 500, step: 5 },
  { key: "damping2", label: "Settling, up/down", hint: "How soon it stops wobbling that way.", min: 0, max: 20, step: 0.5 },
];
const LEAN: Slider[] = [
  { key: "angle", label: "Most it can turn", hint: "The furthest it may lean from its animated pose.", min: 5, max: 90, step: 1, unit: "°" },
  { key: "sag", label: "Weight", hint: "How heavy the end is: it sags under its own weight.", min: 0, max: 600, step: 5 },
];
const BOUNCE: Slider[] = [
  { key: "bounce", label: "Bounce spring", hint: "Higher = the bone is pulled back to its place faster.", min: 20, max: 500, step: 5 },
  { key: "bounce_damping", label: "Bounce settling", hint: "Higher = it stops bouncing sooner.", min: 0, max: 20, step: 0.5 },
  { key: "bounce_max", label: "Bounce reach", hint: "The furthest the bone may move from its place.", min: 0.1, max: 4, step: 0.1, unit: "in" },
];
const FILL: Partial<Record<JiggleKey, number>> = { sag: 0, bounce: 120, bounce_damping: 5, bounce_max: 1 };

/** Ready-made wobbles for one bone. */
export function JigglePresets({ chain, onChange }: { chain: AddChain; onChange: (c: AddChain) => void }) {
  const suits = jiggleGuess(chain.bones[0]).id;
  return (
    <Popover label="Presets" panel="pa-presets">
      {(close) => (
        <div className="pa-list">
          {JIGGLES.map((j) => {
            const on = Object.entries(j.set).every(([k, v]) => (chain[k as JiggleKey] ?? FILL[k as JiggleKey] ?? null) === v);
            return (
              <button
                key={j.id}
                className="pick-row two"
                aria-pressed={on}
                onClick={() => {
                  onChange({ ...chain, ...j.set });
                  close();
                }}
              >
                <span className="pick-tick">{on && <Check size={15} />}</span>
                <span>
                  {j.name} {j.id === suits && <span className="tag">suits it</span>}
                  <small>{j.hint}</small>
                </span>
              </button>
            );
          })}
        </div>
      )}
    </Popover>
  );
}

/** The values of a single bone that jiggles. */
export function JiggleEditor({ chain, onChange }: { chain: AddChain; onChange: (c: AddChain) => void }) {
  const split = chain.spring2 != null;
  const bouncing = (chain.bounce ?? 0) > 0;
  const valueOf = (s: Slider): number => (s.key === "spring2" ? (chain.spring2 ?? chain.spring) : s.key === "damping2" ? (chain.damping2 ?? chain.damping) : (chain[s.key] ?? FILL[s.key] ?? 0));
  const list = [...SWAY, ...(split ? SWAY2 : []), ...LEAN, ...(bouncing ? BOUNCE : [])];
  return (
    <div className="pj">
      <div className="pj-grid">
        {list.map((s) => (
          <PhysSlider key={s.key} label={s.label} hint={s.hint} min={s.min} max={s.max} step={s.step} unit={s.unit} value={valueOf(s)} onChange={(v) => onChange({ ...chain, [s.key]: v })} />
        ))}
      </div>
      <label className="vfx-check">
        <input type="checkbox" checked={split} onChange={(e) => onChange({ ...chain, spring2: e.target.checked ? chain.spring : null, damping2: e.target.checked ? chain.damping : null })} />
        Different up and down than side to side
      </label>
      <label className="vfx-check">
        <input type="checkbox" checked={bouncing} onChange={(e) => onChange({ ...chain, bounce: e.target.checked ? 120 : 0, bounce_damping: chain.bounce_damping ?? 5, bounce_max: chain.bounce_max || 1 })} />
        Bounce in place too (the whole part moves, not only turns)
      </label>
    </div>
  );
}
