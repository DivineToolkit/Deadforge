import { useState } from "react";

type Values = Record<string, number | boolean | null | undefined>;
type Preset<T> = { name: string; set: T; cat?: string; hint?: string; id?: string };

function readPresets<T extends Values>(key: string, current: T): Preset<T>[] {
  const data = JSON.parse(localStorage.getItem(key) ?? "[]");
  return data.filter((p: Preset<T>) => typeof p?.name === "string" && p.set &&
    Object.keys(p.set).length === Object.keys(current).length &&
    Object.keys(current).every(k => k === "collision" ? typeof p.set[k] === "boolean" :
      Number.isFinite(p.set[k]) || (k === "spring2" || k === "damping2") && p.set[k] === null));
}

export default function KindPicker<T extends Values>({ scope, current, options, suggested, onPick, disabled }: {
  scope: "chain" | "group" | "jiggle";
  current: T;
  options: Preset<T>[];
  suggested?: string;
  onPick: (set: T) => void;
  disabled?: boolean;
}) {
  const key = "deadforge.physics.v1." + scope;
  const [custom, setCustom] = useState(() => {
    try { return readPresets(key, current); } catch { return null; }
  });
  const [name, setName] = useState<string | null>(null);
  const [deleteName, setDeleteName] = useState<string | null>(null);
  const [picked, setPicked] = useState("");
  const [error, setError] = useState("");
  const all = [...(custom ?? []).map(p => ({ ...p, cat: "My presets" })), ...options];
  // Several presets can map to identical multipliers on a particular model.
  const matches = (p: Preset<T>) => Object.keys(current).every(k => p.set[k] === current[k]);
  const preferred = all.findIndex(p => p.name === picked && matches(p));
  const active = preferred >= 0 ? preferred : all.findIndex(matches);
  const removing = deleteName === all[active]?.name;
  const save = (next: Preset<T>[]) => {
    try {
      localStorage.setItem(key, JSON.stringify(next));
      setPicked(name?.trim() ?? "");
      setCustom(next);
      setName(null);
      setDeleteName(null);
      setError("");
    } catch { setError("Could not save presets on this device."); }
  };
  const clean = name?.trim() ?? "";
  const duplicate = all.some(p => p.name.toLowerCase() === clean.toLowerCase());
  return (
    <div className="phys-presets">
      <label>Preset
        <select disabled={disabled} value={active} title={all[active]?.hint} onChange={e => {
          setPicked(all[+e.target.value].name);
          onPick(all[+e.target.value].set);
          setDeleteName(null);
          setName(null);
        }}>
          <option value={-1} disabled>Manual settings</option>
          {[...new Set(all.map(p => p.cat))].map(cat => (
            <optgroup key={cat} label={cat ?? "Jiggle"}>
              {all.map((p, i) => p.cat === cat && (
                <option key={i} value={i} title={p.hint}>{p.name}{suggested && suggested === p.id ? " (suggested)" : ""}</option>
              ))}
            </optgroup>
          ))}
        </select>
      </label>
      {custom && name === null && <>
        <button className="ghost small" disabled={disabled} onClick={() => { setName(""); setDeleteName(null); }}>Save as preset</button>
        {active >= 0 && active < custom.length &&
          <button className="ghost small" onClick={() => removing ? save(custom.filter((_, i) => i !== active)) : setDeleteName(all[active].name)}>
            {removing ? "Confirm delete" : "Delete"}
          </button>}
        {removing && <button className="ghost small" onClick={() => setDeleteName(null)}>Cancel</button>}
      </>}
      {custom && name !== null && <form onSubmit={e => {
        e.preventDefault();
        if (clean && !duplicate) save([{ name: clean, set: current }, ...custom]);
      }}>
        <input autoFocus aria-label="Preset name" placeholder="Preset name" maxLength={48} value={name} onChange={e => setName(e.target.value)} />
        <button disabled={disabled || !clean || duplicate}>Save</button>
        <button type="button" className="ghost small" onClick={() => setName(null)}>Cancel</button>
        {duplicate && <span>Name already in use</span>}
      </form>}
      {(!custom || error) && <span className="vfx-err">{error || "Could not read local presets."}</span>}
    </div>
  );
}
