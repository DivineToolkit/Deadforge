// Changing an effect: its emitters, the parts of each, and every setting. What is changed goes into the mod.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowDown, ArrowUp, ChevronRight, Copy, Pencil, Power, Trash2, Undo2 } from "lucide-react";
import { plainName, plainWhat } from "../effects/classes";
import type { EffectInfo } from "../effects/info";
import type { Fit } from "../effects/fit";
import { effectName, type EffectFile } from "../effects/list";
import { measured, type Unit } from "../effects/settings";
import { placeKey } from "../effects/shown";
import { placeWithout } from "../effects/opening";
import { rowsOf, wayTo, type Known, type Node } from "../effects/tree";
import { toast } from "../lib/toast";
import { AddEmitter, AddPart, FirstEmitter, type Others } from "./Adding";
import { duplicateEmitter, makeOwn, openEdit, replayEdit, revertEdit } from "./api";
import { basicParts, basicsOf, type Basic } from "./basics";
import { emitterName, neededAs, neededFrom, othersOf, partNames, sharedText, timesIn } from "./parts";
import { changeText, newerFile } from "./changes";
import { Small } from "./Controls";
import { marksOf, marksOn, type Mark } from "./marks";
import { onChild, onPart, refusalOf, SYSTEM, at, type Child, type Doc, type Lost, type Need, type On, type Op, type Part, type PartList, type Problem, type Refusal, type Setting } from "./model";
import { stepped, switched } from "./ops";
import FixedPlaces from "./FixedPlaces";
import SettingRows, { SettingRow, useSettings, type Units } from "./SettingRows";
import type { Taken } from "./taken";
import { useEdit, type Edit } from "./useEdit";
import "./effect-edit.css";

type Info = Pick<EffectInfo, "path" | "lists">;
type Props = {
  /** The effect with everything it starts. */
  root: Node;
  /** The system the page shows. */
  place: number[];
  /** The settings of what plays, with their units. */
  infos: Info[];
  files: EffectFile[];
  known: Map<string, Known> | null;
  /** Changes with every edit made anywhere, and with every opened mod. */
  version: string;
  /** Plays another system; missing when all of them play already. */
  show?: (place: number[]) => void;
  /** The emitter at `gone` was removed, maybe long after that was asked for. */
  left: (gone: number[]) => void;
  /** Particles get fixed places with the next change; null when it is not made. */
  placed: (at: Fit | null) => void;
  /** Opens the library, to take an emitter that the one at `place` is to start. */
  library: (place: number[]) => void;
  /** Asks how to copy an emitter below the one at `place`. */
  sheet: (from: Taken, place: number[]) => void;
  /** Shows what to know after a change, until it is closed. */
  tell: (notes: string[]) => void;
};

// Stays open from one effect to the next.
let wasOpen = false;

export default function EffectEditor(props: Props) {
  const [open, setOpen] = useState(wasOpen);
  const toggle = () => setOpen((wasOpen = !open));
  return (
    <section className="fxe">
      <button className={"fxe-start" + (open ? "" : " primary")} aria-expanded={open} onClick={toggle}>
        <Pencil size={13} /> {open ? "Close the editor" : "Edit this effect"}
      </button>
      {open && <Editor {...props} />}
    </section>
  );
}

/** Duplicates an emitter that `above` starts, so that each can be changed alone. */
async function duplicate(above: string, child: Child, say: (r: Refusal | null) => void, tell: Props["tell"]) {
  try {
    const made = await duplicateEmitter(above, onChild(child));
    say(null);
    const name = effectName(child.name);
    toast(`“${name}” duplicated.`);
    tell([...(made.path ? ["The copy has a file of its own, so each can be changed alone."] : []), ...made.notes]);
  } catch (e) {
    say(refusalOf(e));
  }
}

function Editor({ root, place, infos, files, known, version, show, left, placed, library, sheet, tell }: Props) {
  const [chosen, setChosen] = useState(place);
  // What is edited is what plays.
  const choose = (to: number[]) => (setChosen(to), show?.(to));
  const latest = useRef(root.path);
  latest.current = root.path;
  const here = placeKey(place);
  useEffect(() => void setChosen(place), [here]); // eslint-disable-line react-hooks/exhaustive-deps
  const rows = rowsOf(root).filter((r) => r.node.found);
  // After a change the way down may be shorter.
  const way = wayTo(root, chosen);
  const node = way[way.length - 1];
  const at = chosen.slice(0, way.length - 1);
  const edit = useEdit(node.path, version);
  const { doc } = edit;
  const others = useMemo(() => othersOf(root, chosen, known), [root, chosen, known]);
  const shared = sharedText(timesIn(root, chosen));
  const [stopped, setStopped] = useState<Refusal | null>(null);
  useEffect(() => void setStopped(null), [node.path, version]);

  const removed = () => {
    // Another effect, or another emitter of this one, may have been picked meanwhile.
    if (latest.current !== root.path) return;
    setChosen((now) => placeWithout(now, at));
    left(at);
  };
  // The emitter itself is a line in the file of the one that starts it.
  const above = way.length > 1 ? way[way.length - 2] : null;
  return (
    <>
      <label className="fxe-which">
        <span className="muted small">Emitter</span>
        <select value={placeKey(at)} onChange={(e) => choose(rows.find((r) => placeKey(r.place) === e.target.value)!.place)}>
          {rows.map((r) => (
            <option key={placeKey(r.place)} value={placeKey(r.place)}>
              {"\u2003".repeat(r.place.length)}
              {emitterName(r.node.path)}
              {r.node.disabled ? " (off)" : ""}
            </option>
          ))}
        </select>
      </label>
      {above && <Itself key={placeKey(at)} above={above.path} version={version} index={at[at.length - 1]} name={effectName(node.path)} say={setStopped} tell={tell} gone={removed} />}
      {stopped && <Refused why={stopped} close={() => setStopped(null)} />}
      {others.length > 0 && (
        <p className="fxe-note">
          {others.length === 1 ? `“${effectName(others[0])}” starts this emitter too` : `${others.length} other effects start this emitter too`}. What you change here changes there as well.
          {at.length > 0 && <MakeOwn root={root.path} place={at} name={effectName(node.path)} say={setStopped} tell={tell} />}
        </p>
      )}
      {shared && <p className="fxe-note">{shared} To change one alone, duplicate it and remove the first one.</p>}
      {!known && <p className="muted small">Still looking up which other effects start this emitter…</p>}
      {known && !others.length && node.path.startsWith("particles/deadforge/") && <p className="muted small">Your mod's own copy: no other effect starts it.</p>}
      {edit.fault && <Refused why={edit.fault} />}
      {doc && <Body key={doc.path} doc={doc} edit={edit} info={infos.find((i) => i.path === doc.path) ?? null} others={{ files, known }} say={setStopped} tell={tell} choose={(i) => choose([...at, i])} placed={placed} add={<AddEmitter library={() => library(at)} sheet={(from) => sheet(from, at)} />} />}
      {!doc && !edit.fault && <p className="muted small">Reading…</p>}
    </>
  );
}

/** Gives this effect a copy of an emitter that others start too. */
function MakeOwn({ root, place, name, say, tell }: { root: string; place: number[]; name: string; say: (r: Refusal | null) => void; tell: Props["tell"] }) {
  const [busy, setBusy] = useState(false);
  const act = async () => {
    setBusy(true);
    try {
      const made = await makeOwn(root, place);
      say(null);
      toast(`Your mod has its own “${name}” now.`);
      tell(["What you change in it changes no other effect.", ...made.notes]);
    } catch (e) {
      say(refusalOf(e));
    }
    setBusy(false);
  };
  return (
    <button className="small-btn" disabled={busy} onClick={() => void act()}>
      <Copy size={12} /> Make it this effect's own
    </button>
  );
}

/** Turns the chosen emitter off, copies or removes it, in the file above it. */
function Itself({ above, version, index, name, say, tell, gone }: { above: string; version: string; index: number; name: string; say: (r: Refusal | null) => void; tell: Props["tell"]; gone: () => void }) {
  const [child, setChild] = useState<Child | null>(null);
  const [n, setN] = useState(0);
  const edit = useEdit(above, `${version}/${n}`);
  useEffect(() => void setChild(edit.doc?.children.find((c) => c.index === index) ?? null), [edit.doc, index]);
  const act = async (run: (now: Child) => Promise<Refusal | null | void>, after?: () => void) => {
    try {
      // Something else may have changed the file above.
      const now = (await openEdit(above)).children[index];
      if (!now || !child || now.name !== child.name) return setN(n + 1);
      const why = await run(now);
      if (why === undefined) return;
      say(why);
      if (!why) after?.();
    } catch (e) {
      say(refusalOf(e));
    }
  };
  const change = (label: string, op: (on: On) => Op) => (now: Child) => edit.apply(`${label} ${name}`, [op(onChild(now))], true, tell);
  if (!child) return null;
  return (
    <div className="fxe-line">
      <button className="small-btn" aria-pressed={!child.enabled} onClick={() => void act(change(child.enabled ? "turn off" : "turn on", (target) => switched(target, child)))}>
        <Power size={12} /> {child.enabled ? "Turn off" : "Turn on"}
      </button>
      <button className="small-btn" onClick={() => void act((now) => duplicate(above, now, say, tell))}>
        <Copy size={12} /> Duplicate
      </button>
      <button className="small-btn" onClick={() => void act(change("remove", (target) => ({ op: "remove", target })), gone)}>
        <Trash2 size={12} /> Remove
      </button>
    </div>
  );
}

function Refused({ why, close }: { why: Refusal; close?: () => void }) {
  return (
    <div className="fxe-note bad" role="alert">
      <p>{why.said}</p>
      {why.detail && (
        <details>
          <summary>Details</summary>
          {why.detail}
        </details>
      )}
      {close && (
        <button className="small-btn" onClick={close}>
          OK
        </button>
      )}
    </div>
  );
}

/** " s", or words after the number. */
function unitText(unit: Unit | undefined): string | undefined {
  if (!unit) return;
  if (unit === "life") return "of its life, 1 is all of it";
  if (unit === "period") return "of each round, 1 is all of it";
  if (unit === "spin") return "(turns 6.3 times as fast)";
  return measured([[0]], unit).slice(1).trim();
}
function unitsOf(info: Info | null, list: string, index: number): Units {
  const settings = info?.lists.find((l) => l.key === list)?.parts.find((p) => p.index === index)?.settings ?? [];
  return (field) => unitText(settings.find((s) => s.field === field)?.unit);
}

function Body({ doc, edit, info, others, say, tell, choose, placed, add }: { doc: Doc; edit: Edit; info: Info | null; others: Others; say: (r: Refusal | null) => void; tell: Props["tell"]; choose: (child: number) => void; placed: Props["placed"]; add: ReactNode }) {
  const marks = useMemo(() => marksOf(doc.changes), [doc.changes]);
  const act = (label: string, op: Op) => void edit.apply(label, [op]);
  return (
    <>
      {edit.refused && <Refused why={edit.refused} close={edit.forget} />}
      {edit.notes.map((n) => (
        <p className="fxe-note" key={n}>
          {n}
        </p>
      ))}
      {doc.hidden && <p className="fxe-note">This emitter is hidden on the Recolor page, so nothing of it is drawn. Your changes are kept.</p>}
      {doc.recolored && <p className="fxe-note">The Recolor page changed its colors. That lies on top of what you change here: the stage shows both.</p>}
      <Newer doc={doc} />
      <Problems problems={doc.problems} doc={doc} />
      <Changes doc={doc} />
      {!doc.children.length && doc.lists.every((l) => !l.parts.length) && <FirstEmitter doc={doc} edit={edit} />}
      <Basics doc={doc} edit={edit} marks={marks} info={info} />
      {(doc.places.fixed || doc.lists.some((l) => l.list === "m_Emitters" && l.parts.length > 0)) && <FixedPlaces doc={doc} edit={edit} placed={placed} />}
      {doc.lists.map((l) => (
        <Parts key={l.list} list={l} edit={edit} marks={marks} info={info} act={act} add={<AddPart key={doc.path} doc={doc} list={l} edit={edit} others={others} />} />
      ))}
      <Children all={doc.children} hidden={doc.hidden} marks={marks} act={act} copy={(c) => void duplicate(doc.path, c, say, tell)} choose={choose} add={add} />
      <Needs doc={doc} />
      <Emitter edit={edit} marks={marks} />
    </>
  );
}

/** The file under the changes is not the newest: offers to go on with that. */
function Newer({ doc }: { doc: Doc }) {
  const [lost, setLost] = useState<Lost[]>([]);
  const [why, setWhy] = useState<Refusal | null>(null);
  const [busy, setBusy] = useState(false);
  const newer = newerFile(doc);
  const act = async () => {
    setBusy(true);
    try {
      if (newer?.way === "revert") await revertEdit(doc.path);
      const r = newer?.way === "revert" ? { lost: [] } : await replayEdit(doc.path);
      setLost(r.lost);
      setWhy(null);
      toast(newer?.way === "revert" ? "The effect is as the newest file has it." : r.lost.length ? "Your changes are on the new version, but not all of them fit it." : "All your changes are on the new version now.");
    } catch (e) {
      setWhy(refusalOf(e));
    }
    setBusy(false);
  };
  return (
    <>
      {newer && (
        <div className="fxe-note">
          <p>{newer.said}</p>
          <button className="small-btn" disabled={busy} onClick={() => void act()}>
            {newer.button}
          </button>
        </div>
      )}
      {why && <Refused why={why} close={() => setWhy(null)} />}
      {!doc.other_start && lost.length > 0 && (
        <div className="fxe-note bad" role="alert">
          <p>{lost.length === 1 ? "One change does" : `${lost.length} changes do`} not fit the new version and {lost.length === 1 ? "was" : "were"} left out. Undo brings the old version back.</p>
          <ol>
            {lost.map((l, i) => (
              <li key={i}>
                {changeText(l.change)}
                <p className="muted small">{l.why.said}</p>
              </li>
            ))}
          </ol>
          <button className="small-btn" onClick={() => setLost([])}>
            OK
          </button>
        </div>
      )}
    </>
  );
}

function Changes({ doc }: { doc: Doc }) {
  const [fault, setFault] = useState<string | null>(null);
  const n = doc.changes.length;
  if (!n) return null;
  return (
    <details className="fxe-changes">
      <summary>
        {n} change{n === 1 ? "" : "s"} in this effect
      </summary>
      <ol>
        {doc.changes.map((c, i) => (
          <li key={i}>{changeText(c)}</li>
        ))}
      </ol>
      <button className="small-btn" onClick={() => void revertEdit(doc.path).then(() => setFault(null), (e) => setFault(refusalOf(e).said))}>
        <Undo2 size={12} /> Undo all of them
      </button>
      {fault && <p className="fxe-bad">{fault}</p>}
    </details>
  );
}

function Basics({ doc, edit, marks, info }: { doc: Doc; edit: Edit; marks: Mark[]; info: Info | null }) {
  const system = useSettings(edit, at(SYSTEM)).settings;
  const [parts, setParts] = useState<{ on: On; class: string; settings: Setting[] }[] | null>(null);
  const { read } = edit;
  useEffect(() => {
    let live = true;
    Promise.all(basicParts(doc).map(async (p) => ({ ...p, settings: await read(at(p.on)) }))).then(
      (all) => live && setParts(all),
      // Another change came between; its answer reads them again.
      () => {},
    );
    return () => void (live = false);
  }, [doc, read]);
  const all = useMemo(() => (system && parts ? basicsOf(system, parts) : []), [system, parts]);
  const names = useMemo(() => new Map(doc.lists.map((l) => [l.list, partNames(l.parts)])), [doc]);
  const nameOf = ({ on, of }: Basic) => (on.on === "part" && names.get(on.list)?.[doc.lists.find((l) => l.list === on.list)?.parts.findIndex((p) => p.index === on.index) ?? -1]) || (of ? plainName(of) : undefined);
  if (!all.length) return null;
  return (
    <div className="fxe-list">
      <h3>Basics</h3>
      <div className="fxe-settings">
        {all.map((b) => (
          <SettingRow
            key={`${b.on.on === "part" ? `${b.on.list}/${b.on.index}/${b.on.class}` : ""}/${b.setting.field}`}
            edit={edit}
            on={b.on}
            marks={marksOn(marks, b.on)}
            path={[b.setting.field]}
            setting={b.setting}
            name={b.label}
            of={nameOf(b)}
            unit={b.on.on === "part" ? unitsOf(info, b.on.list, b.on.index)(b.setting.field) : undefined}
          />
        ))}
      </div>
    </div>
  );
}

function Parts({ list, edit, marks, info, act, add }: { list: PartList; edit: Edit; marks: Mark[]; info: Info | null; act: (label: string, op: Op) => void; add: ReactNode }) {
  // Few effects have these.
  if (!list.parts.length && list.list === "m_PreEmissionOperators") return null;
  const names = partNames(list.parts);
  return (
    <div className="fxe-list">
      <h3>
        {list.name} <span className="muted">{list.parts.length}</span>
      </h3>
      <ul>
        {list.parts.map((p, i) => (
          <PartRow key={`${i}/${p.class}`} part={p} name={names[i]} at={i} list={list} edit={edit} marks={marksOn(marks, onPart(list, p))} units={unitsOf(info, list.list, p.index)} act={act} />
        ))}
      </ul>
      {add}
    </div>
  );
}

function PartRow({ part: p, name, at: i, list, edit, marks, units, act }: { part: Part; name: string; at: number; list: PartList; edit: Edit; marks: Mark[]; units: Units; act: (label: string, op: Op) => void }) {
  const [open, setOpen] = useState(false);
  const target = onPart(list, p);
  const up = stepped(target, list.parts, i, -1);
  const down = stepped(target, list.parts, i, 1);
  return (
    <li className={"efx-part" + (p.enabled ? "" : " gone")}>
      <div className="efx-part-head">
        <button className="efx-open" aria-expanded={open} title={p.class} onClick={() => setOpen(!open)}>
          <ChevronRight size={13} />
          <span>
            <b>
              {name}
              {marks.length > 0 && <i className="fxe-dot" title="Changed by you" />}
            </b>
            <span className="efx-what">{p.enabled ? plainWhat(p.class) : "Turned off"}</span>
          </span>
        </button>
        <Small label={p.enabled ? `Turn ${name} off in your mod` : `Turn ${name} on`} icon={<Power size={13} />} on={!p.enabled} act={() => act(`turn ${name} ${p.enabled ? "off" : "on"}`, switched(target, p))} />
        <Small label={`Remove ${name}`} icon={<Trash2 size={13} />} act={() => act(`remove ${name}`, { op: "remove", target })} />
      </div>
      {open && (
        <div className="efx-inside">
          <SettingRows edit={edit} on={target} marks={marks} units={units} />
          <div className="fxe-line">
            <button className="small-btn" onClick={() => act(`copy ${name}`, { op: "duplicate", target })}>
              <Copy size={12} /> Duplicate
            </button>
            {/* The order of parts counts: later ones work on what earlier ones left. */}
            <Small label={`Move ${name} up`} icon={<ArrowUp size={13} />} disabled={!up} act={() => up && act(`move ${name}`, up)} />
            <Small label={`Move ${name} down`} icon={<ArrowDown size={13} />} disabled={!down} act={() => down && act(`move ${name}`, down)} />
          </div>
        </div>
      )}
    </li>
  );
}

function Children({ all, hidden, marks, act, copy, choose, add }: { all: Child[]; /** What it starts does not play, so none can be opened. */ hidden: boolean; marks: Mark[]; copy: (c: Child) => void; act: (label: string, op: Op) => void; choose: (i: number) => void; add: ReactNode }) {
  return (
    <div className="fxe-list">
      <h3>
        Emitters it starts <span className="muted">{all.length}</span>
      </h3>
      {hidden && all.length > 0 && <p className="muted small">Show the effect first to open one of them. The Recolor page hides and shows it.</p>}
      <ul>
        {all.map((c) => {
          const target = onChild(c);
          const name = effectName(c.name) || "no file named";
          return (
            <li key={`${c.index}/${c.name}`} className={"efx-part" + (c.enabled ? "" : " gone")}>
              <div className="efx-part-head">
                <button className="efx-open" title={hidden ? "Show the effect first" : `Edit ${c.name}`} disabled={hidden} onClick={() => choose(c.index)}>
                  <ChevronRight size={13} />
                  <span>
                    <b>
                      {c.name ? emitterName(c.name) : name}
                      {marksOn(marks, target).length > 0 && <i className="fxe-dot" title="Changed by you" />}
                    </b>
                    <span className="efx-what">{[!c.enabled && "Turned off", c.delay > 0 && `after ${Number(c.delay.toFixed(2))} s`, c.end_cap && "at the end"].filter(Boolean).join(", ")}</span>
                  </span>
                </button>
                <Small label={c.enabled ? `Turn ${name} off in your mod` : `Turn ${name} on`} icon={<Power size={13} />} on={!c.enabled} act={() => act(`turn ${name} ${c.enabled ? "off" : "on"}`, switched(target, c))} />
                <Small label={`Duplicate ${name}`} icon={<Copy size={13} />} act={() => copy(c)} />
                <Small label={`Remove ${name}`} icon={<Trash2 size={13} />} act={() => act(`remove ${name}`, { op: "remove", target })} />
              </div>
            </li>
          );
        })}
      </ul>
      {add}
    </div>
  );
}

function Emitter({ edit, marks }: { edit: Edit; marks: Mark[] }) {
  const [open, setOpen] = useState(false);
  const mine = marksOn(marks, SYSTEM);
  return (
    <div className="fxe-list">
      <button className="efx-open" aria-expanded={open} onClick={() => setOpen(!open)}>
        <ChevronRight size={13} />
        <span>
          <b>
            The emitter itself
            {mine.length > 0 && <i className="fxe-dot" title="Changed by you" />}
          </b>
          <span className="efx-what">Limits, sizes and start values for all of it</span>
        </span>
      </button>
      {open && <SettingRows edit={edit} on={SYSTEM} marks={mine} />}
      {open && edit.doc && <p className="muted small">Made for version {edit.doc.behavior_version} of the game's effects. That stays as it is: it decides how the game reads every setting here.</p>}
    </div>
  );
}

function Problems({ problems, doc }: { problems: Problem[]; doc: Doc }) {
  if (!problems.length) return null;
  return (
    <>
      {problems.map((p, i) => {
        const part = p.part && doc.lists.find((l) => l.list === p.part![0])?.parts.find((x) => x.index === p.part![1]);
        return (
          <div className={"fxe-note" + (p.is_error ? " bad" : "")} key={i}>
            <p>
              {part && <b>{plainName(part.class)}: </b>}
              {p.said}
            </p>
            <details>
              <summary>Details</summary>
              {p.detail}
            </details>
          </div>
        );
      })}
    </>
  );
}

const list = (all: string[]) => (all.length > 3 ? `${all.slice(0, 3).join(", ")} and ${all.length - 3} more` : all.join(", "));
function Needs({ doc }: { doc: Doc }) {
  // The file's own start value of a point that the game's code sets does not count.
  const lost = doc.points.filter((p) => p.code && p.places.some((x) => x.is_start));
  const open = doc.needs.filter((n) => n.is_open).length;
  if (!doc.needs.length && !lost.length) return null;
  return (
    <details className="fxe-list">
      <summary>
        <b>Control points it needs</b> {open > 0 && <span className="tag warn">{open} not set in the effect</span>}
      </summary>
      <ul>
        {doc.needs.map((n) => (
          <PointNeed key={n.point} need={n} />
        ))}
        {lost.map((p) => (
          <li className="efx-point" key={`lost ${p.point}`}>
            <b>Control point {p.point}</b> <span className="tag warn">the game overwrites it</span>
            <p className="muted small">The file gives it a start value, but the game's code usually sets it to {p.code}. Changing the start value may do nothing in the game.</p>
          </li>
        ))}
      </ul>
    </details>
  );
}

function PointNeed({ need: n }: { need: Need }) {
  const by = [...new Set(n.classes.map(plainName))];
  return (
    <li className="efx-point">
      <b>Control point {n.point}</b> {n.is_open && <span className="tag warn">not set in the effect</span>}
      <p className="muted small">
        {neededAs(n)}
        {by.length > 0 && `, read by ${list(by)}`}. {neededFrom(n)}
      </p>
    </li>
  );
}
