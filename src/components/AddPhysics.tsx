// "Add physics": give swing to bones that have none, built the way Valve's ModelDoc (CSDK) does it.
import { useMemo, useState } from "react";
import { Plus, X } from "lucide-react";
import type { AddChain, PhysSettings } from "./PhysicsViewer";
import { JIGGLES, jiggleGuess, kindGuess, KINDS, presetOr } from "./physPresets";
import KindPicker from "./KindPicker";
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
const suits = (c: AddChain): AddChain => ({ ...c, ...(c.bones.length > 1 ? presetOr(c.bones).set : jiggleGuess(c.bones[0]).set) });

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

const label = (c: string[]) => (c.length > 1 ? `${c[0]} → ${c[c.length - 1]}` : c[0]);

/** The physics added so far, each with a button to remove it. */
export function AddedPhysics({ settings, onChange, sel, onSel }: { settings: PhysSettings; onChange: (s: PhysSettings) => void; sel: string | null; onSel: (id: string | null) => void }) {
  const remove = (k: number) => {
    onSel(null);
    onChange({ ...settings, added: settings.added.filter((_, i) => i !== k) });
  };
  if (!settings.added.length) return null;
  return (
    <div className="phys-groups">
      {settings.added.map((c, k) => (
        <div key={c.bones[0]} className={`phys-group${sel === `add:${c.bones[0]}` ? " on" : ""}`} onClick={() => onSel(`add:${c.bones[0]}`)}>
          <span className="phys-dot add" />
          <span className="phys-group-name" title={c.bones.join(" → ")}>
            {label(c.bones)}
          </span>
          <span className="muted small">{c.bones.length > 1 ? `${c.bones.length} bones` : "jiggle"}</span>
          <button
            className="icon-btn"
            title="Remove this physics"
            onClick={(e) => {
              e.stopPropagation();
              remove(k);
            }}
          >
            <X size={13} />
          </button>
        </div>
      ))}
    </div>
  );
}

export function AddPhysicsList({
  offer,
  settings,
  onChange,
  sel,
  onSel,
}: {
  offer: AddInfo;
  settings: PhysSettings;
  onChange: (s: PhysSettings) => void;
  sel: string | null;
  onSel: (id: string | null) => void;
}) {
  const [find, setFind] = useState("");
  const [all, setAll] = useState(false);
  const [bodyOpen, setBodyOpen] = useState(false);
  // Bones no part of the mesh is attached to would move nothing you can see.
  const chains = useMemo(() => {
    const shown = new Set(offer.bones.filter((b) => b.skinned !== false).map((b) => b.name));
    return chainsOf(offer.bones).filter((c) => c.some((b) => shown.has(b)));
  }, [offer]);
  const unlisted = useMemo(() => {
    const listed = new Set(chains.flat());
    const why = new Map<string, number>();
    for (const b of offer.bones) if (b.hidden && !listed.has(b.name)) why.set(b.hidden, (why.get(b.hidden) ?? 0) + 1);
    return [...why].map(([reason, n]) => `${reason} (${n})`).join("; ");
  }, [offer, chains]);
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
  const retune = () => onChange({ ...settings, added: settings.added.map(suits) });
  const add = (bones: string[]) => {
    addAll([bones]);
    onSel(`add:${bones[0]}`);
  };
  const setBody = (list: string[]) => onChange({ ...settings, added_body: list });
  return (
    <>
      <AddedPhysics settings={settings} onChange={onChange} sel={sel} onSel={onSel} />
      {easy.length > 0 && (
        <button className="primary small" title={easy.map(label).join("\n")} onClick={() => addAll(easy)}>
          Add all hair and skirts ({easy.length})
        </button>
      )}
      {settings.added.length > 0 && (
        <button className="ghost small" title="Set every added part to the values Valve uses for that kind of part" onClick={retune}>
          Use the right settings for all
        </button>
      )}
      {open.length > 0 && <input className="phys-add-find" placeholder="Search bones (hair, skirt, tail…)" value={find} onChange={(e) => setFind(e.target.value)} />}
      <div className="phys-groups phys-add-list">
        {match.map((c) => (
          <div key={c[0]} className="phys-group" onClick={() => add(c)} title={`${c.join(" → ")}\nClick to add physics`}>
            <Plus size={13} />
            <span className="phys-group-name">{label(c)}</span>
            <span className="muted small">{c.length > 1 ? `${c.length} bones` : "1 bone"}</span>
          </div>
        ))}
        {match.length === 0 && <p className="muted small">{q ? (whyNotListed(q, searched) ?? "No bone with that name.") : "No hair, cloth or tail bones without physics."}</p>}
        {hidden > 0 && (
          <button className="ghost small" onClick={() => setAll(true)}>
            show {hidden} other bones
          </button>
        )}
        {unlisted && <p className="muted small">Bones not listed: {unlisted}.</p>}
      </div>
      {bodyFree.length > 0 && (
        <>
          <label className="vfx-check">
            <input
              type="checkbox"
              checked={settings.added_body.length > 0}
              ref={(el) => {
                if (el) el.indeterminate = settings.added_body.length > 0 && settings.added_body.length < bodyFree.length;
              }}
              onChange={(e) => setBody(e.target.checked ? bodyFree : [])}
            />
            Bounce off the body
            <button className="ghost small" onClick={() => setBodyOpen(!bodyOpen)}>
              {bodyOpen ? "hide parts" : `${settings.added_body.length}/${bodyFree.length} parts`}
            </button>
          </label>
          {bodyOpen && (
            <div className="phys-groups phys-add-body">
              {bodyFree.map((b) => (
                <label key={b} className="vfx-check small">
                  <input type="checkbox" checked={settings.added_body.includes(b)} onChange={(e) => setBody(e.target.checked ? [...settings.added_body, b] : settings.added_body.filter((x) => x !== b))} />
                  {b}
                </label>
              ))}
            </div>
          )}
        </>
      )}
    </>
  );
}

type ChainKey = "stiff_top" | "stiff_tip" | "gravity" | "radius" | "radius_tip" | "bend" | "friction";
type JiggleKey = "spring" | "damping" | "spring2" | "damping2" | "angle" | "sag" | "bounce" | "bounce_damping" | "bounce_max";
type Slider = { key: ChainKey | JiggleKey; label: string; hint: string; min: number; max: number; step: number; unit?: string };
const CHAIN: Slider[] = [
  { key: "stiff_top", label: "Stiffness, top", hint: "How hard the top of the chain holds its animated shape. 0 = only hangs.", min: 0, max: 1, step: 0.01 },
  { key: "stiff_tip", label: "Stiffness, tip", hint: "The same at the end of the chain. Lower than the top = the end swings more.", min: 0, max: 1, step: 0.01 },
  { key: "gravity", label: "Gravity", hint: "How much it hangs down. 1 = normal.", min: 0, max: 3, step: 0.05 },
  { key: "bend", label: "Resist folding", hint: "How much the chain resists folding on itself.", min: 0, max: 1, step: 0.01 },
  { key: "radius", label: "Thickness, top", hint: "How far from the body it stays when it hits it.", min: 0, max: 6, step: 0.1, unit: "in" },
  { key: "radius_tip", label: "Thickness, tip", hint: "The same at the end of the chain.", min: 0, max: 8, step: 0.1, unit: "in" },
  { key: "friction", label: "Friction", hint: "How much it drags when it rubs on the body.", min: 0, max: 1, step: 0.01 },
];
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

export function AddPhysicsEditor({ chain, full, onChange, onRemove }: { chain: AddChain; full: string[]; onChange: (c: AddChain) => void; onRemove: () => void }) {
  const jiggle = chain.bones.length === 1;
  const split = chain.spring2 != null;
  const bouncing = (chain.bounce ?? 0) > 0;
  const FILL: Partial<Record<JiggleKey, number>> = { sag: 0, bounce: 120, bounce_damping: 5, bounce_max: 1 };
  const valueOf = (s: Slider): number =>
    s.key === "radius_tip" ? (chain.radius_tip ?? chain.radius) : s.key === "spring2" ? (chain.spring2 ?? chain.spring) : s.key === "damping2" ? (chain.damping2 ?? chain.damping) : (chain[s.key] ?? FILL[s.key as JiggleKey] ?? 0);
  const sliders = (list: Slider[]) =>
    list.map((s) => (
      <div key={s.key} className="phys-slider" title={s.hint}>
        <span>{s.label}</span>
        <input type="range" min={s.min} max={s.max} step={s.step} value={valueOf(s)} onChange={(e) => onChange({ ...chain, [s.key]: +e.target.value })} />
        <span className="phys-val">
          {valueOf(s).toFixed(s.step >= 1 ? 0 : s.step >= 0.1 ? 1 : 2)}
          {s.unit ? ` ${s.unit}` : ""}
        </span>
      </div>
    ));
  const { stiff_top, stiff_tip, gravity, bend, radius, radius_tip = radius, friction, collision = true,
    spring, damping, spring2 = null, damping2 = null, angle, sag = 0, bounce = 0, bounce_damping = 5, bounce_max = 1 } = chain;
  return (
    <>
      <div className="phys-edit-head">
        <strong>{label(chain.bones)}</strong>
        <span className="muted small">{jiggle ? "added physics · one bone that jiggles" : `added physics · hangs from ${chain.bones[0]}`}</span>
        {full.length > 1 && (
          <label className="small phys-add-end">
            ends at
            <select
              value={chain.bones[chain.bones.length - 1]}
              onChange={(e) => {
                const bones = full.slice(0, full.indexOf(e.target.value) + 1);
                const next = { ...chain, bones };
                // Between a chain and a single bone the numbers mean other things.
                onChange(bones.length > 1 !== !jiggle ? suits(next) : next);
              }}
            >
              {full.map((b, i) => (
                <option key={b} value={b}>
                  {b}
                  {i === 0 ? " (jiggle only this bone)" : ""}
                </option>
              ))}
            </select>
          </label>
        )}
        <button className="ghost small" onClick={onRemove}>
          remove
        </button>
      </div>
      {jiggle ? (
        <>
          <KindPicker key={chain.bones[0]} scope="jiggle" options={JIGGLES}
            current={{ spring, damping, spring2, damping2, angle, sag, bounce, bounce_damping, bounce_max }}
            onPick={set => onChange({ ...chain, ...set })} />
          {sliders(SWAY)}
          <label className="vfx-check small phys-opt">
            <input type="checkbox" checked={split} onChange={(e) => onChange({ ...chain, spring2: e.target.checked ? chain.spring : null, damping2: e.target.checked ? chain.damping : null })} />
            Different up and down than side to side
          </label>
          {split && sliders(SWAY2)}
          {sliders(LEAN)}
          <label className="vfx-check small phys-opt">
            <input type="checkbox" checked={bouncing} onChange={(e) => onChange({ ...chain, bounce: e.target.checked ? 120 : 0, bounce_damping: chain.bounce_damping ?? 5, bounce_max: chain.bounce_max || 1 })} />
            Bounce in place too (the whole part moves, not only turns)
          </label>
          {bouncing && sliders(BOUNCE)}
        </>
      ) : (
        <>
          <KindPicker key={chain.bones[0]} scope="chain" suggested={kindGuess(chain.bones)?.id}
            options={KINDS.map(p => ({ ...p, set: { ...p.set, radius_tip: p.set.radius_tip ?? p.set.radius, collision: true } }))}
            current={{ stiff_top, stiff_tip, gravity, bend, radius, radius_tip: radius_tip ?? radius, friction, collision }}
            onPick={set => onChange({ ...chain, ...set })} />
          {sliders(CHAIN.slice(0, 4))}
          <label className="vfx-check small phys-opt">
            <input type="checkbox" checked={collision} onChange={e => onChange({ ...chain, collision: e.target.checked })} />
            Body collision
          </label>
          {collision && sliders(CHAIN.slice(4))}
        </>
      )}
    </>
  );
}
