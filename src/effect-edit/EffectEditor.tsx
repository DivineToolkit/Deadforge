// Changing an effect: its emitters, the parts of each, and every setting. What is changed goes into the mod.
import { useEffect, useMemo, useState } from "react";
import { ArrowDown, ArrowUp, ChevronRight, Copy, Pencil, Power, Trash2, Undo2 } from "lucide-react";
import { plainName, plainWhat } from "../effects/classes";
import type { EffectInfo } from "../effects/info";
import { effectName } from "../effects/list";
import { measured, type Unit } from "../effects/settings";
import { placeKey } from "../effects/shown";
import { rowsOf, wayTo, type Known, type Node } from "../effects/tree";
import { openEdit, revertEdit } from "./api";
import { basicParts, basicsOf } from "./basics";
import { changeText } from "./changes";
import { Small } from "./Controls";
import { marksOf, marksOn, type Mark } from "./marks";
import { sharedText, timesIn } from "./parts";
import { onChild, onPart, refusalOf, SYSTEM, at, type Child, type Doc, type Need, type On, type Op, type Part, type PartList, type Problem, type Refusal, type Setting } from "./model";
import SettingRows, { SettingRow, useSettings, type Units } from "./SettingRows";
import { useEdit, type Edit } from "./useEdit";
import "./effect-edit.css";

type Props = {
  /** The effect with everything it starts. */
  root: Node;
  /** The system the page shows. */
  place: number[];
  info: EffectInfo | null;
  known: Map<string, Known> | null;
  /** Changes with every edit made anywhere, and with every opened mod. */
  version: string;
  /** Plays another system; missing when all of them play already. */
  show?: (place: number[]) => void;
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

function Editor({ root, place, info, known, version, show }: Props) {
  const [chosen, setChosen] = useState(place);
  // What is edited is what plays.
  const choose = (to: number[]) => (setChosen(to), show?.(to));
  const here = placeKey(place);
  useEffect(() => setChosen(place), [here]); // eslint-disable-line react-hooks/exhaustive-deps
  const rows = rowsOf(root).filter((r) => r.node.found);
  // After a change the way down may be shorter.
  const way = wayTo(root, chosen);
  const node = way[way.length - 1];
  const at = chosen.slice(0, way.length - 1);
  const edit = useEdit(node.path, version);
  const { doc } = edit;
  const parents = known?.get(node.path)?.parents ?? [];
  const inside = new Set(rows.map((r) => r.node.path));
  const others = parents.filter((p) => !inside.has(p));
  const shared = sharedText(timesIn(root, chosen));
  const [stopped, setStopped] = useState<Refusal | null>(null);
  useEffect(() => setStopped(null), [node.path, version]);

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
              {effectName(r.node.path)}
              {r.node.disabled ? " (off)" : ""}
            </option>
          ))}
        </select>
      </label>
      {above && <Itself key={placeKey(at)} above={above.path} index={at[at.length - 1]} name={effectName(node.path)} say={setStopped} gone={() => choose(at.slice(0, -1))} />}
      {stopped && <Refused why={stopped} close={() => setStopped(null)} />}
      {others.length > 0 && (
        <p className="fxe-note">
          {others.length === 1 ? `“${effectName(others[0])}” starts this emitter too` : `${others.length} other effects start this emitter too`}. What you change here changes there as well.
        </p>
      )}
      {shared && <p className="fxe-note">{shared}</p>}
      {edit.fault && <Refused why={edit.fault} />}
      {doc && <Body key={doc.path} doc={doc} edit={edit} info={info?.path === doc.path ? info : null} choose={(i) => choose([...at, i])} />}
      {!doc && !edit.fault && <p className="muted small">Reading…</p>}
    </>
  );
}

/** Turns the chosen emitter off, copies or removes it, in the file above it. */
function Itself({ above, index, name, say, gone }: { above: string; index: number; name: string; say: (r: Refusal | null) => void; gone: () => void }) {
  const [child, setChild] = useState<Child | null>(null);
  const [n, setN] = useState(0);
  const edit = useEdit(above, String(n));
  useEffect(() => setChild(edit.doc?.children.find((c) => c.index === index) ?? null), [edit.doc, index]);
  const act = async (label: string, op: (on: On) => Op, after?: () => void) => {
    try {
      // Something else may have changed the file above.
      const now = (await openEdit(above)).children[index];
      if (!now || !child || now.name !== child.name) return setN(n + 1);
      const why = await edit.apply(`${label} ${name}`, [op(onChild(now))], true);
      say(why);
      if (!why) after?.();
    } catch (e) {
      say(refusalOf(e));
    }
  };
  if (!child) return null;
  return (
    <div className="fxe-line">
      <button className="small-btn" aria-pressed={!child.enabled} onClick={() => void act(child.enabled ? "turn off" : "turn on", (target) => ({ op: "turn", target, enabled: !child.enabled }))}>
        <Power size={12} /> {child.enabled ? "Turn off" : "Turn on"}
      </button>
      <button className="small-btn" onClick={() => void act("copy", (target) => ({ op: "duplicate", target }))}>
        <Copy size={12} /> Duplicate
      </button>
      <button className="small-btn" onClick={() => void act("remove", (target) => ({ op: "remove", target }), gone)}>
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
function unitsOf(info: EffectInfo | null, list: string, index: number): Units {
  const settings = info?.lists.find((l) => l.key === list)?.parts.find((p) => p.index === index)?.settings ?? [];
  return (field) => unitText(settings.find((s) => s.field === field)?.unit);
}

function Body({ doc, edit, info, choose }: { doc: Doc; edit: Edit; info: EffectInfo | null; choose: (child: number) => void }) {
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
      {doc.recolored && <p className="fxe-note">The Recolor page changed its colours. That lies on top of what you change here: the stage shows both.</p>}
      {doc.other_start && <p className="fxe-note">The game or your mod has another version of this file by now. Your changes stay on the one they were made on.</p>}
      <Problems problems={doc.problems} doc={doc} />
      <Changes doc={doc} />
      <Basics doc={doc} edit={edit} marks={marks} info={info} />
      {doc.lists.map((l) => (
        <Parts key={l.list} list={l} edit={edit} marks={marks} info={info} act={act} />
      ))}
      <Children all={doc.children} marks={marks} act={act} choose={choose} />
      <Needs doc={doc} />
      <Emitter edit={edit} marks={marks} />
    </>
  );
}

function Changes({ doc }: { doc: Doc }) {
  const [fault, setFault] = useState<string | null>(null);
  const n = doc.changes.length;
  if (!n) return null;
  return (
    <details className="fxe-changes">
      <summary>Changed by you · {n}</summary>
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

function Basics({ doc, edit, marks, info }: { doc: Doc; edit: Edit; marks: Mark[]; info: EffectInfo | null }) {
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
            of={b.of ? plainName(b.of) : undefined}
            unit={b.on.on === "part" ? unitsOf(info, b.on.list, b.on.index)(b.setting.field) : undefined}
          />
        ))}
      </div>
    </div>
  );
}

function Parts({ list, edit, marks, info, act }: { list: PartList; edit: Edit; marks: Mark[]; info: EffectInfo | null; act: (label: string, op: Op) => void }) {
  if (!list.parts.length) return null;
  return (
    <div className="fxe-list">
      <h3>
        {list.name} <span className="muted">{list.parts.length}</span>
      </h3>
      <ul>
        {list.parts.map((p, i) => (
          <PartRow key={`${i}/${p.class}`} part={p} at={i} list={list} edit={edit} marks={marksOn(marks, onPart(list, p))} units={unitsOf(info, list.list, p.index)} act={act} />
        ))}
      </ul>
    </div>
  );
}

function PartRow({ part: p, at: i, list, edit, marks, units, act }: { part: Part; at: number; list: PartList; edit: Edit; marks: Mark[]; units: Units; act: (label: string, op: Op) => void }) {
  const [open, setOpen] = useState(false);
  const target = onPart(list, p);
  const name = plainName(p.class);
  const to = (step: number) => list.parts[i + step];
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
        <Small label={p.enabled ? `Turn ${name} off in your mod` : `Turn ${name} on`} icon={<Power size={13} />} on={!p.enabled} act={() => act(`turn ${name} ${p.enabled ? "off" : "on"}`, { op: "turn", target, enabled: !p.enabled })} />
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
            <Small label={`Move ${name} up`} icon={<ArrowUp size={13} />} disabled={!to(-1)} act={() => act(`move ${name}`, { op: "move", target, to: to(-1).index })} />
            <Small label={`Move ${name} down`} icon={<ArrowDown size={13} />} disabled={!to(1)} act={() => act(`move ${name}`, { op: "move", target, to: to(1).index })} />
          </div>
        </div>
      )}
    </li>
  );
}

function Children({ all, marks, act, choose }: { all: Child[]; marks: Mark[]; act: (label: string, op: Op) => void; choose: (i: number) => void }) {
  if (!all.length) return null;
  return (
    <div className="fxe-list">
      <h3>
        Emitters it starts <span className="muted">{all.length}</span>
      </h3>
      <ul>
        {all.map((c) => {
          const target = onChild(c);
          const name = effectName(c.name) || "no file named";
          return (
            <li key={`${c.index}/${c.name}`} className={"efx-part" + (c.enabled ? "" : " gone")}>
              <div className="efx-part-head">
                <button className="efx-open" title={`Edit ${c.name}`} onClick={() => choose(c.index)}>
                  <ChevronRight size={13} />
                  <span>
                    <b>
                      {name}
                      {marksOn(marks, target).length > 0 && <i className="fxe-dot" title="Changed by you" />}
                    </b>
                    <span className="efx-what">{[!c.enabled && "Turned off", c.delay > 0 && `after ${Number(c.delay.toFixed(2))} s`, c.end_cap && "at the end"].filter(Boolean).join(", ")}</span>
                  </span>
                </button>
                <Small label={c.enabled ? `Turn ${name} off in your mod` : `Turn ${name} on`} icon={<Power size={13} />} on={!c.enabled} act={() => act(`turn ${name} ${c.enabled ? "off" : "on"}`, { op: "turn", target, enabled: !c.enabled })} />
                <Small label={`Duplicate ${name}`} icon={<Copy size={13} />} act={() => act(`copy ${name}`, { op: "duplicate", target })} />
                <Small label={`Remove ${name}`} icon={<Trash2 size={13} />} act={() => act(`remove ${name}`, { op: "remove", target })} />
              </div>
            </li>
          );
        })}
      </ul>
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
        {n.is_value ? "Numbers or a colour" : "A place"}
        {by.length > 0 && `, read by ${list(by)}`}. {n.code ? `The game's code usually sets it to ${n.code}.` : n.is_open ? "It stays at 0 unless the game's code or an effect above sets it." : ""}
      </p>
    </li>
  );
}
