// The settings of the whole cloth of a model: what ModelDoc keeps in its "Cloth Params".
import { RotateCcw } from "lucide-react";
import { useState } from "react";
import Popover from "./Popover";
import PhysSlider from "./PhysSlider";
import type { PhysInfo, PhysSettings } from "./PhysicsViewer";
import { typedNumber } from "../lib/numbers";

type Param = { key: string; name: string; tip: string; whole?: boolean; max: number; min?: number };
const PARAMS: Param[] = [
  { key: "gravity", name: "Gravity Scale", tip: "Times the gravity of every joint.", min: -10, max: 10 },
  { key: "iterations", name: "Extra Iterations", tip: "More rounds of keeping the links at their length. Higher is firmer and costs the game more.", whole: true, max: 32 },
  { key: "goal_iterations", name: "Extra Goal Iterations", tip: "More rounds of pulling the joints to the animation.", whole: true, max: 32 },
  { key: "pressure_iterations", name: "Extra Pressure Iterations", tip: "More rounds of the pressure inside closed cloth.", whole: true, max: 32 },
  { key: "pressure", name: "Internal Pressure", tip: "Blows closed cloth up like a balloon.", max: 100 },
  { key: "local_force", name: "Local Force", tip: "How much of the model's own moving through the world the cloth feels.", max: 10 },
  { key: "local_rotation", name: "Local Rotation", tip: "How much of the model's own turning the cloth feels.", max: 10 },
  { key: "windage", name: "Windage", tip: "How much the wind of the map pushes the cloth.", max: 10 },
  { key: "wind_drag", name: "Wind Drag", tip: "How much the air slows the cloth down.", max: 10 },
  { key: "local_drag", name: "Local Drag", tip: "How much the cloth is slowed down next to the model.", max: 10 },
  { key: "world_radius", name: "World Collision Radius", tip: "Extra thickness when the cloth touches the ground, in inches.", max: 20 },
];

export default function ClothParams({ info, settings, onChange, loosen }: { info: PhysInfo; settings: PhysSettings; onChange: (s: PhysSettings) => void; /** Loosens the hair and skirt the model has; null = it has none. */ loosen: ((by: number) => void) | null }) {
  const own = info.params ?? {};
  const list = PARAMS.filter((p) => own[p.key] !== undefined);
  const changed = Object.keys(settings.model).length + (settings.loose > 0 ? 1 : 0);
  if (!list.length && !loosen) return null;
  const set = (key: string, v: number | undefined) => {
    const { [key]: _, ...others } = settings.model;
    onChange({ ...settings, model: v === undefined || Math.abs(v - own[key]) < 1e-6 ? others : { ...others, [key]: v } });
  };
  return (
    <Popover label="Whole model" panel="pa-params" count={changed} title="Settings of all the cloth of this model">
      {loosen && (
        <>
          <label className="vfx-check" title="Weaker pull to the animation, no limit on how far it may swing, and better collision with the hips and legs">
            <input type="checkbox" checked={settings.loose > 0} onChange={(e) => loosen(e.target.checked ? 0.5 : 0)} />
            Loosen the hair and skirt it has
          </label>
          {settings.loose > 0 && <PhysSlider label="Looseness" hint="How freely it swings" min={0.05} max={1} step={0.05} value={settings.loose} onChange={loosen} />}
        </>
      )}
      {list.length > 0 && <h4 className="pop-h">Cloth Params</h4>}
      {list.map((p) => (
        <Field key={p.key} p={p} own={own[p.key]} value={settings.model[p.key] ?? own[p.key]} set={(v) => set(p.key, v)} />
      ))}
    </Popover>
  );
}

function Field({ p, own, value, set }: { p: Param; own: number; value: number; set: (v: number | undefined) => void }) {
  const [text, setText] = useState<string | null>(null);
  const is = String(+value.toFixed(4));
  const enter = () => {
    const v = parseFloat(typedNumber(text ?? ""));
    setText(null);
    if (Number.isFinite(v)) set(Math.min(p.max, Math.max(p.min ?? 0, p.whole ? Math.round(v) : v)));
  };
  const changed = Math.abs(value - own) > 1e-6;
  return (
    <label className={"pa-param" + (changed ? " own" : "")} title={p.tip}>
      <span>{p.name}</span>
      {changed && (
        <button
          className="icon-btn"
          title={`Back to ${+own.toFixed(4)}`}
          aria-label={`Reset ${p.name}`}
          onClick={(e) => {
            e.preventDefault();
            set(undefined);
          }}
        >
          <RotateCcw size={13} />
        </button>
      )}
      <input type="text" inputMode="decimal" value={text ?? is} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setText(e.target.value)} onBlur={() => text !== null && enter()} onKeyDown={(e) => (e.key === "Enter" ? enter() : e.key === "Escape" && setText(null))} />
    </label>
  );
}
