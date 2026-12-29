// The settings of a part, an emitter or a group inside them, each with its control.
import { useEffect, useRef, useState } from "react";
import { ArrowUp, ChevronRight, RotateCcw, Undo2, X } from "lucide-react";
import { fieldName } from "../effects/classes";
import { settingLabel } from "./changes";
import { Add, Small, ValueField } from "./Controls";
import { markAt, type Mark } from "./marks";
import { at, refusalOf, type At, type On, type Op, type Setting, type Value } from "./model";
import { backTo, plainPicked, withItem } from "./ops";
import { formulaOf } from "./formula";
import { snapshotText } from "./parts";
import type { Edit } from "./useEdit";
import { blank, idleText } from "./words";

/** What a setting is measured in, by its field; only for those of the part itself. */
export type Units = (field: string) => string | undefined;
type Of = { edit: Edit; on: On; marks: Mark[]; units?: Units };

/** Reads them again whenever the effect changed. The old ones stay until the new ones are there. */
export function useSettings(edit: Edit, target: At | null): { settings: Setting[] | null; fault: string | null } {
  const [settings, setSettings] = useState<Setting[] | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  const { doc, read } = edit;
  const key = target && JSON.stringify(target);
  useEffect(() => {
    if (!key || !doc) return;
    let live = true;
    read(JSON.parse(key)).then(
      (s) => live && (setSettings(s), setFault(null)),
      (e) => live && setFault(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [read, key, doc]);
  return { settings, fault };
}

export default function SettingRows({ edit, on, marks, units, path = [] }: Of & { path?: At["path"] }) {
  const { settings, fault } = useSettings(edit, at(on, ...path));
  const [all, setAll] = useState(false);
  if (fault) return <p className="fxe-bad">{fault}</p>;
  if (!settings) return <p className="muted small">Reading…</p>;
  // The power button has its own place.
  const mine = settings.filter((s) => s.field !== "m_bDisableOperator" && s.takes !== "unknown");
  const set = mine.filter((s) => s.state === "stored" || s.state === "unreadable" || markAt(marks, [...path, s.field]));
  const shown = all ? mine : set;
  const formula = on.on === "part" && !path.length ? formulaOf(on.class, settings) : null;
  const snapshot = on.on === "part" && !path.length ? edit.doc?.snapshots.find((s) => s.list === on.list && s.index === on.index) : null;
  return (
    <div className="fxe-settings">
      {formula && (
        <p className="fxe-formula">
          {formula.text}
          {formula.idle.length > 0 && <span className="muted"> It does not use {formula.idle.join(" and ")}.</span>}
        </p>
      )}
      {snapshot && on.on === "part" && <p className="fxe-formula">{snapshotText(on.class, snapshot)}</p>}
      {!shown.length && <p className="muted small">The file sets nothing here: the game uses its own values.</p>}
      {shown.map((s) => (
        <SettingRow key={s.field} edit={edit} on={on} marks={marks} path={[...path, s.field]} setting={s} unit={path.length ? undefined : units?.(s.field)} />
      ))}
      {mine.length > set.length && (
        <button className="small-btn" aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? "Only what the file sets" : `Show all settings (${mine.length - set.length} more)`}
        </button>
      )}
    </div>
  );
}

/** `name`: what to call it instead of its field's name. */
export function SettingRow({ edit, on, marks, path, setting: s, name = fieldName(s.field), of, unit }: Of & { path: At["path"]; setting: Setting; name?: string; /** Where it is. */ of?: string; unit?: string }) {
  // What was asked for, until the effect has it.
  const [draft, setDraft] = useState<Value | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const waiting = useRef(0);
  useEffect(() => {
    if (!waiting.current) setDraft(null);
  }, [s]);
  const here = at(on, ...path);
  const mark = markAt(marks, path);
  const label = settingLabel(here);
  const value = draft ?? s.value;

  const send = async (ops: Op[], next: Value | null) => {
    if (next) setDraft(next);
    waiting.current++;
    const why = await edit.apply(label, ops, true);
    waiting.current--;
    setSaid(why?.said ?? null);
    if (why) {
      setDraft(null);
      throw why.said;
    }
  };
  // The value there is already is no change.
  const put = async (to: Value) => (JSON.stringify(to) === JSON.stringify(value) ? undefined : send([{ op: "set", at: here, value: to }], to));
  const quiet = (ops: Op[]) => void send(ops, null).catch(() => {});
  const idle = on.on === "part" && path.length === 1 ? idleText(on.class, s.field) : null;
  const back = mark?.was && mark.path.length === path.length ? mark.was : null;
  const wide = s.takes === "object" || s.takes === "list";
  return (
    <div className={"fxe-setting" + (mark ? " changed" : "") + (wide ? " wide" : "")}>
      <div className="fxe-name" title={s.field}>
        <span>
          {name}
          {mark && <i className="fxe-dot" title="Changed by you" />}
        </span>
        {of && <span className="muted">{of}</span>}
        <span className="fxe-acts">
          {back && <Small label={`${name}: back to what it was`} icon={<Undo2 size={12} />} act={() => quiet([backTo(here, back)])} />}
          {s.state === "stored" && !back && <Small label={`${name}: use the game's own value`} icon={<RotateCcw size={12} />} act={() => quiet([{ op: "reset", at: here }])} />}
        </span>
      </div>
      <div className="fxe-value">
        {s.takes === "list" ? (
          <Items edit={edit} on={on} marks={marks} path={path} setting={s} items={value?.kind === "list" ? value.items : []} put={(ops) => send(ops, null)} />
        ) : s.takes === "object" ? (
          s.state === "stored" || value ? (
            <Group title={`Settings of “${name}”`} edit={edit} on={on} marks={marks} path={path} />
          ) : (
            <span className="muted">not set</span>
          )
        ) : value && value.kind !== "null" ? (
          <ValueField label={name} value={value} about={s} unit={unit} set={put} plain={(t) => quiet(plainPicked(here, t))} />
        ) : (
          <Missing setting={s} put={put} />
        )}
        {s.state === "default" && !draft && <span className="muted fxe-own">the game's own value</span>}
        {idle && <span className="muted fxe-own">{idle}</span>}
        {said && (
          <span className="fxe-bad" role="alert">
            {said}
          </span>
        )}
      </div>
    </div>
  );
}

function Missing({ setting: s, put }: { setting: Setting; put: (v: Value) => Promise<unknown> }) {
  const first = blank(s);
  return (
    <span className="fxe-line">
      <span className="muted">{s.state === "unreadable" ? "stored in a way that cannot be shown here" : "decided by the game"}</span>
      {first && (
        <button className="small-btn" onClick={() => void put(first).catch(() => {})}>
          {s.state === "unreadable" ? "Replace it" : "Set it"}
        </button>
      )}
    </span>
  );
}

function Group({ title, ...of }: Of & { title: string; path: At["path"] }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="fxe-group">
      <button className="efx-open" aria-expanded={open} onClick={() => setOpen(!open)}>
        <ChevronRight size={13} />
        <span>{title}</span>
      </button>
      {open && <SettingRows {...of} />}
    </div>
  );
}

function Items({ edit, on, marks, path, setting: s, items, put }: Of & { path: At["path"]; setting: Setting; items: Value[]; put: (ops: Op[]) => Promise<void> }) {
  const send = (ops: Op[]) => void put(ops).catch(() => {});
  const here = at(on, ...path);
  return (
    <div className="fxe-stack">
      {items.map((v, i) => (
        <div className="fxe-line fxe-item" key={i}>
          {v.kind === "object" ? (
            <Group title={`${i + 1}. ${fileOf(v) ?? "entry"}`} edit={edit} on={on} marks={marks} path={[...path, i]} />
          ) : (
            <ValueField
              label={`${fieldName(s.field)} ${i + 1}`}
              value={v}
              about={{ takes: s.items ?? "unknown", choices: s.choices, per_particle: s.per_particle }}
              set={(value) => put([withItem(here, items, i, value)])}
            />
          )}
          <span className="fxe-acts">
            {i > 0 && <Small label={`Move ${i + 1} up`} icon={<ArrowUp size={12} />} act={() => send([{ op: "move_item", at: here, index: i, to: i - 1 }])} />}
            <Small label={`Remove ${i + 1}`} icon={<X size={12} />} act={() => send([{ op: "remove_item", at: here, index: i }])} />
          </span>
        </div>
      ))}
      <Add text="Add one" act={() => send([{ op: "add_item", at: here, index: items.length, item: null }])} />
    </div>
  );
}

/** The file an entry names, to tell textures apart. */
function fileOf(v: Value): string | undefined {
  if (v.kind !== "object") return;
  for (const f of Object.values(v.fields)) if (f.kind === "file" && f.name) return f.name.split("/").pop()?.replace(/\.\w+$/, "");
}
