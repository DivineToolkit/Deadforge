// Putting more into an effect: new parts, and parts and emitters of other effects.
import { useEffect, useMemo, useState } from "react";
import { ChevronRight, Plus } from "lucide-react";
import { fieldName, plainName, plainWhat } from "../effects/classes";
import { effectFolder, effectName, filterEffects, type EffectFile } from "../effects/list";
import type { Known } from "../effects/tree";
import { toast } from "../lib/toast";
import { borrow, newParts, openEdit, partFields, partOf } from "./api";
import { onPart, refusalOf, type Doc, type NewPart, type PartList, type Refusal, type Setting } from "./model";
import { partNames } from "./parts";
import { appended } from "./ops";
import { usesOf } from "./parts";
import type { Edit } from "./useEdit";
import { brief } from "./words";

export type Others = { files: EffectFile[]; known: Map<string, Known> | null };

const Fault = ({ why }: { why: string | null }) =>
  why ? (
    <p className="fxe-bad" role="alert">
      {why}
    </p>
  ) : null;

/** "Add" below a list of parts. */
export function AddPart({ doc, list, edit, others }: { doc: Doc; list: PartList; edit: Edit; others: Others }) {
  const [from, setFrom] = useState<"new" | "other" | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const put = async (name: string, part: string) => {
    const no = await edit.apply(`add ${name}`, [appended(list, part)], true);
    setWhy(no?.said ?? null);
    if (no) return;
    setFrom(null);
    toast(`${name} added. It is the last one under “${list.name}”.`);
  };
  const pick = (what: "new" | "other") => (setWhy(null), setFrom(from === what ? null : what));
  return (
    <div className="fxe-add">
      <div className="fxe-line">
        <button className="small-btn ghost" aria-expanded={from === "new"} onClick={() => pick("new")}>
          <Plus size={12} /> Add a part
        </button>
        <button className="small-btn ghost" aria-expanded={from === "other"} onClick={() => pick("other")}>
          From another effect
        </button>
      </div>
      {from === "new" && <NewParts path={doc.path} list={list.list} known={others.known} put={put} />}
      {from === "other" && <Pick others={others} but={doc.path} show={(path, choose) => <TheirParts key={path} path={path} list={list} put={put} choose={choose} />} />}
      <Fault why={why} />
    </div>
  );
}

function NewParts({ path, list, known, put }: { path: string; list: string; known: Others["known"]; put: (name: string, part: string) => Promise<void> }) {
  const [all, setAll] = useState<NewPart[] | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [unused, setUnused] = useState(false);
  useEffect(() => {
    let live = true;
    newParts(path, list).then(
      (a) => live && setAll(a),
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [path, list]);
  const uses = useMemo(() => usesOf(known), [known]);
  if (why) return <Fault why={why} />;
  if (!all) return <p className="muted small">Reading…</p>;
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const found = all
    .filter((p) => words.every((w) => `${plainName(p.class)} ${plainWhat(p.class) ?? ""} ${p.class}`.toLowerCase().includes(w)))
    .sort((a, b) => (uses.get(b.class) ?? 0) - (uses.get(a.class) ?? 0) || plainName(a.class).localeCompare(plainName(b.class)));
  // Without the index nothing is known about what the game uses.
  const common = known ? found.filter((p) => uses.has(p.class)) : found;
  const rest = found.length - common.length;
  return (
    <>
      <input className="fxe-text" type="search" placeholder="What should it do?" aria-label="Search parts" value={search} onChange={(e) => setSearch(e.target.value)} />
      <ul className="fxe-choose">
        {(unused ? found : common).map((p) => (
          <NewRow key={p.class} part={p} path={path} list={list} uses={known ? (uses.get(p.class) ?? 0) : null} put={put} />
        ))}
      </ul>
      {!found.length && <p className="muted small">No part matches. Try fewer words.</p>}
      {rest > 0 && (
        <button className="small-btn" aria-expanded={unused} onClick={() => setUnused(!unused)}>
          {unused ? "Only those the game uses" : `${rest} more that no effect of the game uses`}
        </button>
      )}
    </>
  );
}

function NewRow({ part: p, path, list, uses, put }: { part: NewPart; path: string; list: string; uses: number | null; put: (name: string, part: string) => Promise<void> }) {
  const [open, setOpen] = useState(false);
  const [settings, setSettings] = useState<Setting[] | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    if (!open || settings) return;
    let live = true;
    partFields(path, list, p.part).then(
      (s) => live && setSettings(s),
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [open, settings, path, list, p.part]);
  const name = plainName(p.class);
  return (
    <li>
      <div className="efx-part-head">
        <button className="efx-open" aria-expanded={open} title={p.class} onClick={() => setOpen(!open)}>
          <ChevronRight size={13} />
          <span>
            <b>{name}</b>
            <span className="efx-what">{[plainWhat(p.class), uses != null && (uses ? `in ${uses.toLocaleString("en")} effects` : "in no effect of the game")].filter(Boolean).join(" · ")}</span>
          </span>
        </button>
        <button className="small-btn" aria-label={`Add ${name}`} onClick={() => void put(name, p.part)}>
          Add
        </button>
      </div>
      {open && (
        <div className="efx-inside">
          <Fault why={why} />
          {settings && <Begins settings={settings} />}
        </div>
      )}
    </li>
  );
}

/** What the settings of a part are before anybody sets them. */
function Begins({ settings }: { settings: Setting[] }) {
  // Every part has those of its base; they say nothing about this one.
  const shown = settings.filter((s) => s.takes !== "unknown" && !/^m_(bDisableOperator|Notes|flOp|nOp|nToolsState|bNormalizeToStopTime)/.test(s.field));
  if (!shown.length) return <p className="muted small">It has no settings of its own.</p>;
  const known = shown.filter((s) => s.value);
  const rest = shown.filter((s) => !s.value).map((s) => fieldName(s.field).toLowerCase());
  return (
    <>
      {known.length > 0 && (
        <dl className="fxe-begins">
          {known.map((s) => (
            <div key={s.field}>
              <dt>{fieldName(s.field)}</dt>
              <dd>{(s.value && brief(s.value)) || "none"}</dd>
            </div>
          ))}
        </dl>
      )}
      {rest.length > 0 && (
        <p className="muted small">
          {known.length ? "You can also set" : "You can set"} {rest.slice(0, 12).join(", ")}
          {rest.length > 12 && ` and ${rest.length - 12} more`}. The game decides what they are until you do.
        </p>
      )}
    </>
  );
}

const MOST = 40;
/** Finds an effect, then `show`s what can be taken from it. */
function Pick({ others: { files, known }, but, show }: { others: Others; but: string; show: (path: string, choose: (path: string) => void) => React.ReactNode }) {
  const [search, setSearch] = useState("");
  const [chosen, setChosen] = useState<string | null>(null);
  const found = useMemo(() => (search.trim() ? filterEffects(files, search, false, {}, known).filter((f) => f.path !== but) : []), [files, search, known, but]);
  if (chosen)
    return (
      <>
        <div className="fxe-line">
          <b title={chosen}>{effectName(chosen)}</b>
          <button className="small-btn" onClick={() => setChosen(null)}>
            Another one
          </button>
        </div>
        {show(chosen, setChosen)}
      </>
    );
  return (
    <>
      <input className="fxe-text" type="search" placeholder="Hero or name of an effect…" aria-label="Search an effect to take from" value={search} onChange={(e) => setSearch(e.target.value)} autoFocus />
      <ul className="fxe-choose">
        {found.slice(0, MOST).map((f) => (
          <li key={f.path}>
            <button className="efx-open" title={f.path} onClick={() => setChosen(f.path)}>
              <span>
                <b>{effectName(f.path)}</b>
                <span className="efx-what">{[f.hero, effectFolder(f.path)].filter(Boolean).join(" · ")}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
      {found.length > MOST && <p className="muted small">And {(found.length - MOST).toLocaleString("en")} more. Another word narrows it down.</p>}
      {search.trim() && !found.length && <p className="muted small">No effect matches. Try fewer words, such as a hero's name.</p>}
    </>
  );
}

function useDoc(path: string): { doc: Doc | null; why: string | null } {
  const [doc, setDoc] = useState<Doc | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    openEdit(path).then(
      (d) => live && setDoc(d),
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [path]);
  return { doc, why };
}

/** The files of the emitters an effect starts, each once. */
const startedBy = (doc: Doc) => [...new Set(doc.children.map((c) => c.name).filter(Boolean))].map((n) => `${n.toLowerCase().replace(/_c$/, "")}_c`);

function TheirParts({ path, list, put, choose }: { path: string; list: PartList; put: (name: string, part: string) => Promise<void>; choose: (path: string) => void }) {
  const { doc, why } = useDoc(path);
  const [no, setNo] = useState<string | null>(null);
  if (why) return <Fault why={why} />;
  if (!doc) return <p className="muted small">Reading…</p>;
  const theirs = doc.lists.find((l) => l.list === list.list);
  const below = startedBy(doc);
  if (!theirs?.parts.length)
    return (
      <>
        <p className="muted small">
          It has no parts under “{list.name}”.{below.length > 0 && " Look in what it starts:"}
        </p>
        <div className="fxe-line">
          {below.map((p) => (
            <button key={p} className="small-btn" title={p} onClick={() => choose(p)}>
              {effectName(p)}
            </button>
          ))}
        </div>
      </>
    );
  const names = partNames(theirs.parts);
  return (
    <ul className="fxe-choose">
      {theirs.parts.map((p, i) => (
        <li key={p.index} className="efx-part-head">
          <span className="fxe-grow">
            <b>{names[i]}</b>
            <span className="efx-what">{p.enabled ? plainWhat(p.class) : "Turned off there"}</span>
          </span>
          <button
            className="small-btn"
            aria-label={`Take ${names[i]}`}
            onClick={() =>
              partOf(path, onPart(theirs, p)).then(
                (part) => (setNo(null), put(plainName(p.class), part)),
                (e) => setNo(refusalOf(e).said),
              )
            }
          >
            Take it
          </button>
        </li>
      ))}
      <Fault why={no} />
    </ul>
  );
}

/** "Add an emitter" below the emitters an effect starts. */
export function AddEmitter({ path, others, say }: { path: string; others: Others; say: (r: Refusal | null) => void }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const take = async (from: string) => {
    setBusy(true);
    try {
      const made = await borrow(path, from);
      setOpen(false);
      say(null);
      toast([`“${effectName(from)}” added. Your mod has a copy of its own, so changing it changes no other effect.`, ...made.notes].join(" "));
    } catch (e) {
      say(refusalOf(e));
    }
    setBusy(false);
  };
  return (
    <div className="fxe-add">
      <button className="small-btn ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Plus size={12} /> Add an emitter from another effect
      </button>
      {open && <Pick others={others} but={path} show={(from) => <TheirEmitters path={from} busy={busy} take={take} />} />}
    </div>
  );
}

function TheirEmitters({ path, busy, take }: { path: string; busy: boolean; take: (from: string) => Promise<void> }) {
  const { doc, why } = useDoc(path);
  if (why) return <Fault why={why} />;
  if (!doc) return <p className="muted small">Reading…</p>;
  const all = [{ path, what: doc.children.length ? "with every emitter it starts" : "" }, ...startedBy(doc).map((p) => ({ path: p, what: "one of those it starts" }))];
  return (
    <ul className="fxe-choose">
      {all.map((e) => (
        <li key={e.path} className="efx-part-head">
          <span className="fxe-grow">
            <b>{effectName(e.path)}</b>
            <span className="efx-what">{e.what}</span>
          </span>
          <button className="small-btn" disabled={busy} aria-label={`Add ${effectName(e.path)}`} onClick={() => void take(e.path)}>
            Add
          </button>
        </li>
      ))}
    </ul>
  );
}
