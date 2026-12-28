// One control for each kind of value a setting holds.
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Plus, X } from "lucide-react";
import ColorPicker from "../components/ColorPicker";
import { cssColor, cssGradient, curvePath, digits, type Rgba } from "../effects/settings";
import { usePending } from "../lib/edits";
import type { Rgb } from "../vfx/color";
import PlainTextures from "./PlainTextures";
import SnapshotPicker from "./SnapshotPicker";
import { BENDS, bendOf, pointAdded, pointBent, pointMoved, pointRemoved } from "./curves";
import type { Choice, Color, Curve, FloatInput, Pair, PlainTexture, Setting, Stop, Value, Vec3, VecInput } from "./model";
import { commit as commitTyped, exact, type Typed } from "./typed";
import { attributes, choiceNames, HOW, howOf, sourceName, straight, VEC_HOW, vecHowOf, vecSourceName, withHow, withVecHow } from "./words";

/** Puts a value into the effect; it fails when the backend refuses it. */
export type Put<T> = (v: T) => Promise<unknown> | void;

/** Text that counts once Enter is pressed or the field is left. */
function useTyped<T>(shown: string, read: Typed<T>["read"], show: Typed<T>["show"], put: Put<T>) {
  const [text, setText] = useState(shown);
  const [bad, setBad] = useState(false);
  const now = useRef<Typed<T>>({ text, shown, sent: null, read, show, put });
  Object.assign(now.current, { shown, read, show, put });
  const write = useCallback((t: string) => {
    now.current.text = t;
    setText(t);
  }, []);
  useEffect(() => {
    const { text, sent } = now.current;
    // What is typed while another number goes in stays.
    if (sent == null || text === sent) (write(shown), setBad(false));
  }, [shown, write]);
  const commit = useCallback(() => commitTyped(now.current, write, setBad), [write]);
  usePending(text !== shown, commit);
  const leave = () => void commit().catch(() => {});
  return {
    bad,
    write,
    leave,
    props: {
      value: text,
      onBlur: leave,
      onKeyDown: (e: React.KeyboardEvent) => {
        if (e.key === "Enter") leave();
        if (e.key === "Escape") (write(shown), setBad(false));
      },
    },
  };
}

export function Num({ label, value, set, whole, most, unit, tag }: { label: string; value: number; set: Put<number>; whole?: boolean; /** It goes from 0 to this. */ most?: number; unit?: string; /** Shown before the field. */ tag?: string }) {
  const typed = useTyped(exact(value), (t) => (t.trim() && Number.isFinite(Number(t)) && (!whole || Number.isInteger(Number(t))) && (most == null || (Number(t) >= 0 && Number(t) <= most)) ? Number(t) : null), exact, set);
  const step = useRef<ReturnType<typeof setTimeout>>();
  return (
    <span className="fxe-num">
      {tag && <span className="muted">{tag}</span>}
      <input
        {...typed.props}
        type="number"
        step={whole ? 1 : "any"}
        aria-label={label}
        aria-invalid={typed.bad}
        onChange={(e) => {
          typed.write(e.target.value);
          clearTimeout(step.current);
          // The arrows send no kind of input: nobody presses Enter after them.
          if (!(e.nativeEvent as InputEvent).inputType) step.current = setTimeout(typed.leave, 250);
        }}
      />
      {unit && <span className="muted">{unit}</span>}
      {typed.bad && <span className="fxe-bad">{most != null ? `This must be a whole number from 0 to ${most}.` : whole ? "This must be a whole number." : "This must be a number."}</span>}
    </span>
  );
}

function Text({ label, value, set, hint }: { label: string; value: string; set: Put<string>; hint?: string }) {
  const typed = useTyped(value, (t) => t.trim(), (t) => t, set);
  return <input {...typed.props} className="fxe-text" aria-label={label} placeholder={hint} spellCheck={false} onChange={(e) => typed.write(e.target.value)} />;
}

function Select<T extends string | number>({ label, value, all, set }: { label: string; value: T; all: [T, string][]; set: Put<T> }) {
  const known = all.some(([v]) => v === value);
  return (
    <select aria-label={label} value={String(value)} onChange={(e) => void set(all.find(([v]) => String(v) === e.target.value)![0])}>
      {!known && <option value={String(value)}>{String(value)}</option>}
      {all.map(([v, name]) => (
        <option key={String(v)} value={String(v)}>
          {name}
        </option>
      ))}
    </select>
  );
}

const AXES = ["x", "y", "z"];
export function Three({ label, value, set, axes = AXES }: { label: string; value: Vec3; set: Put<Vec3>; axes?: string[] }) {
  return (
    <span className="fxe-three">
      {axes.map((a, i) => (
        <Num key={a} label={`${label} ${a}`} tag={a} value={value[i]} set={(v) => set(value.map((o, k) => (k === i ? v : o)) as Vec3)} />
      ))}
    </span>
  );
}

function Range({ label, value, set, names = ["from", "to"] }: { label: string; value: Pair; set: Put<Pair>; names?: [string, string] }) {
  return (
    <span className="fxe-range">
      <Num label={`${label} ${names[0]}`} tag={names[0]} value={value[0]} set={(v) => set([v, value[1]])} />
      <Num label={`${label} ${names[1]}`} tag={names[1]} value={value[1]} set={(v) => set([value[0], v])} />
    </span>
  );
}

const rgba = (c: Color): Rgba => [c[0], c[1], c[2], c[3] ?? 255];
/** How long the picker rests before the colour counts. */
const REST = 250;

/** A swatch that opens the app's colour picker. */
export function ColorField({ label, value, set }: { label: string; value: Color; set: Put<Color> }) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<Color | null>(null);
  const shown = draft ?? value;
  const wait = useRef<ReturnType<typeof setTimeout>>();
  const now = useRef({ draft, set });
  now.current.set = set;
  const commit = useCallback(async () => {
    clearTimeout(wait.current);
    const { draft, set } = now.current;
    if (!draft) return;
    now.current.draft = null;
    try {
      await set(draft);
    } finally {
      // A newer one may be chosen meanwhile.
      if (!now.current.draft) setDraft(null);
    }
  }, []);
  const leave = useCallback(() => void commit().catch(() => {}), [commit]);
  usePending(draft != null, commit);
  useEffect(() => () => leave(), [leave]);
  const pick = (c: Rgb) => {
    // The file keeps its opacity.
    now.current.draft = [...c, ...value.slice(3)];
    setDraft(now.current.draft);
    clearTimeout(wait.current);
    wait.current = setTimeout(leave, REST);
  };
  return (
    <span className="fxe-color">
      <button className="fxe-swatch" aria-expanded={open} aria-label={`${label}: ${shown.slice(0, 3).join(", ")}. Choose another color`} onClick={() => setOpen(!open)}>
        <i style={{ background: cssColor(rgba(shown)) }} />
        {shown.slice(0, 3).join(", ")}
      </button>
      {value.length > 3 && <Num label={`${label}, opacity in percent`} value={Math.round((value[3] / 255) * 1000) / 10} unit="% opaque" set={(v) => set([...shown.slice(0, 3), Math.round((Math.min(100, Math.max(0, v)) / 100) * 255)])} />}
      {open && <ColorPicker value={shown.slice(0, 3) as Rgb} onChange={pick} />}
    </span>
  );
}

function Gradient({ label, stops, set }: { label: string; stops: Stop[]; set: Put<Stop[]> }) {
  const change = (i: number, s: Partial<Stop>) => set(stops.map((o, k) => (k === i ? { ...o, ...s } : o)).sort((a, b) => a.position - b.position));
  const last = stops[stops.length - 1];
  return (
    <span className="fxe-stack">
      <span className="efx-gradient" role="img" aria-label={`${label}: ${stops.length} colors`}>
        <i style={{ background: cssGradient(stops.map((s) => [s.position, rgba(s.color)])) }} />
      </span>
      {stops.map((s, i) => (
        <span className="fxe-line" key={i}>
          <Num label={`${label}, place of color ${i + 1}`} tag="at" value={s.position} set={(v) => change(i, { position: v })} />
          <ColorField label={`${label}, color ${i + 1}`} value={s.color} set={(color) => change(i, { color })} />
          {stops.length > 1 && <Small label={`Remove color ${i + 1}`} icon={<X size={12} />} act={() => set(stops.filter((_, k) => k !== i))} />}
        </span>
      ))}
      <Add text="Add a color" act={() => set([...stops, { position: 1, color: last?.color ?? [255, 255, 255, 255] }])} />
    </span>
  );
}

const SHAPES: [string, [number, number][]][] = [
  ["Fade in", [[0, 0], [1, 1]]],
  ["Fade out", [[0, 1], [1, 0]]],
  ["Pulse", [[0, 0], [0.5, 1], [1, 0]]],
];
const [W, H] = [180, 40];
function CurveField({ label, curve, set }: { label: string; curve: Curve; set: Put<Curve> }) {
  const { keys } = curve;
  const points = keys.map((k): [number, number] => [k.x, k.y]);
  const [low, high] = [Math.min(...points.map((p) => p[1])), Math.max(...points.map((p) => p[1]))];
  const over = points.length > 1 ? [points[0][0], points[points.length - 1][0]] : [0, 1];
  // A shape keeps the height and the length there are.
  const shape = (s: [number, number][]) => set(straight(s.map(([x, y]) => [over[0] + x * (over[1] - over[0]), high > low ? low + y * (high - low) : y * (high || 1)])));
  const { path } = curvePath(keys.map((k) => [k.x, k.y, k.slope_in, k.slope_out]), W, H, [curve.min[1], curve.max[1]]);
  // Between its points it can go higher and lower than they are.
  const ys = [0, H, ...Array.from(path.matchAll(/-?[\d.]+ (-?[\d.]+)/g), (m) => Number(m[1]))];
  const [upper, lower] = [Math.min(...ys), Math.max(...ys)];
  return (
    <span className="fxe-stack">
      <svg className="fxe-curve" preserveAspectRatio="none" viewBox={`-2 ${upper - 2} ${W + 4} ${lower - upper + 4}`} role="img" aria-label={`${label}, a curve from ${digits(points[0]?.[1] ?? 0)} to ${digits(points[points.length - 1]?.[1] ?? 0)}`}>
        <path d={path} />
      </svg>
      <span className="fxe-line">
        {SHAPES.map(([name, s]) => (
          <button key={name} className="small-btn" onClick={() => void shape(s)}>
            {name}
          </button>
        ))}
      </span>
      {points.map((p, i) => (
        <span className="fxe-line" key={i}>
          <Num label={`${label}, point ${i + 1} at`} tag="at" value={p[0]} set={(x) => set(pointMoved(curve, i, { x }))} />
          <Num label={`${label}, point ${i + 1} value`} tag="is" value={p[1]} set={(y) => set(pointMoved(curve, i, { y }))} />
          <select aria-label={`${label}, how point ${i + 1} bends`} value={bendOf(curve, i)} onChange={(e) => void set(pointBent(curve, i, e.target.value))}>
            {!bendOf(curve, i) && <option value="">Its own way</option>}
            {BENDS.map(([bend, name]) => (
              <option key={bend} value={bend}>
                {name}
              </option>
            ))}
          </select>
          {points.length > 2 && <Small label={`Remove point ${i + 1}`} icon={<X size={12} />} act={() => set(pointRemoved(curve, i))} />}
        </span>
      ))}
      <Add text="Add a point" act={() => set(pointAdded(curve))} />
    </span>
  );
}

export function Small({ label, icon, act, on, disabled }: { label: string; icon: ReactNode; act: () => unknown; on?: boolean; disabled?: boolean }) {
  return (
    <button className={"efx-mini" + (on ? " on" : "")} aria-label={label} aria-pressed={on} title={label} disabled={disabled} onClick={() => void act()}>
      {icon}
    </button>
  );
}
export const Add = ({ text, act }: { text: string; act: () => unknown }) => (
  <button className="small-btn efx-add" onClick={() => void act()}>
    <Plus size={12} /> {text}
  </button>
);

const COMPONENTS: [number, string][] = [
  [0, "x"],
  [1, "y"],
  [2, "z"],
];
const Point = ({ label, value, set }: { label: string; value: number; set: Put<number> }) => <Num label={label} tag="control point" whole most={63} value={value} set={set} />;

/** What the number is made of, below how it is decided. */
function SourceFields({ label, input, set }: { label: string; input: FloatInput; set: Put<FloatInput> }) {
  const s = input.source;
  const put = (source: FloatInput["source"]) => set({ ...input, source });
  switch (s.from) {
    case "literal":
      return <Num label={label} value={s.value} set={(value) => put({ ...s, value })} />;
    case "random":
    case "random_biased":
      return <Range label={label} value={[s.min, s.max]} set={([min, max]) => put({ ...s, min, max })} />;
    case "point":
      return (
        <span className="fxe-line">
          <Point label={`${label}, control point`} value={s.point} set={(point) => put({ ...s, point })} />
          <Select label={`${label}, which number`} value={s.component} all={COMPONENTS} set={(component) => put({ ...s, component })} />
        </span>
      );
    case "point_change_age":
    case "point_speed":
    case "point_distance":
      return <Point label={`${label}, control point`} value={s.point} set={(point) => put({ ...s, point })} />;
    case "noise":
      return (
        <>
          <Range label={label} value={s.output} set={(output) => put({ ...s, output })} />
          <Num label={`${label}, how fine the noise is`} tag="fineness" value={s.scale} set={(scale) => put({ ...s, scale })} />
        </>
      );
    case "attribute":
    case "attribute_at_birth":
      return <Select label={`${label}, which value`} value={s.attribute} all={attributes(s.attribute)} set={(attribute) => put({ ...s, attribute })} />;
    case "vector_attribute":
      return (
        <span className="fxe-line">
          <Select label={`${label}, which value`} value={s.attribute} all={attributes(s.attribute)} set={(attribute) => put({ ...s, attribute })} />
          <Select label={`${label}, which number`} value={s.component} all={COMPONENTS} set={(component) => put({ ...s, component })} />
        </span>
      );
    default:
      return null;
  }
}

function MapFields({ label, input, set }: { label: string; input: FloatInput; set: Put<FloatInput> }) {
  const m = input.map;
  const put = (map: FloatInput["map"]) => set({ ...input, map });
  switch (m.map) {
    case "direct":
      return null;
    case "times":
      return <Num label={`${label}, times`} tag="times" value={m.factor} set={(factor) => put({ ...m, factor })} />;
    case "remap":
    case "remap_biased":
      return (
        <>
          <Range label={label} value={m.output} set={(output) => put({ ...m, output })} />
          <Range label={`${label}, while it goes`} names={["while it goes", "to"]} value={m.input} set={(input) => put({ ...m, input })} />
        </>
      );
    case "curve":
      return <CurveField label={label} curve={m.curve} set={(curve) => put({ ...m, curve })} />;
    case "notched":
      return (
        <>
          <Range label={`${label}, between`} names={["between", "and"]} value={m.range} set={(range) => put({ ...m, range })} />
          <Range label={label} names={["it is", "else"]} value={[m.inside, m.outside]} set={([inside, outside]) => put({ ...m, inside, outside })} />
        </>
      );
    case "mod":
      return <Num label={`${label}, starts again at`} tag="starts again at" value={m.divisor} set={(divisor) => put({ ...m, divisor })} />;
    case "round":
      return <span className="muted">rounded</span>;
    default:
      return <span className="muted">changed in a way this version cannot show</span>;
  }
}

function HowPick<H extends string>({ label, now, all, set }: { label: string; now: H | "other"; all: [H, string][]; set: (h: H) => void }) {
  return (
    <select className="fxe-how" aria-label={`${label}: how is it decided?`} title="How is it decided?" value={now} onChange={(e) => set(e.target.value as H)}>
      {now === "other" && <option value="other">its own way</option>}
      {all.map(([h, name]) => (
        <option key={h} value={h}>
          {name}
        </option>
      ))}
    </select>
  );
}

function FloatField({ label, input, set, particle, unit }: { label: string; input: FloatInput; set: Put<FloatInput>; particle: boolean; unit?: string }) {
  const how = howOf(input);
  const all = (Object.entries(HOW) as [keyof typeof HOW, string][]).filter(([h]) => particle || h !== "life" || how === "life");
  return (
    <span className="fxe-stack">
      <HowPick label={label} now={how} all={all} set={(h) => void set(withHow(input, h))} />
      {how === "other" && <span className="muted">{sourceName(input.source)}</span>}
      <span className="fxe-line">
        <SourceFields label={label} input={input} set={set} />
        <MapFields label={label} input={input} set={set} />
        {unit && <span className="muted">{unit}</span>}
      </span>
    </span>
  );
}

function VecField({ label, input: v, set, particle }: { label: string; input: VecInput; set: Put<VecInput>; particle: boolean }) {
  const how = vecHowOf(v);
  const all = (Object.entries(VEC_HOW) as [keyof typeof VEC_HOW, string][]).filter(([h]) => particle || h !== "gradient" || how === "gradient");
  return (
    <span className="fxe-stack">
      <HowPick label={label} now={how} all={all} set={(h) => void set(withVecHow(v, h))} />
      {how === "other" && <span className="muted">{vecSourceName(v)}</span>}
      <VecFields label={label} v={v} set={set} particle={particle} />
    </span>
  );
}

function VecFields({ label, v, set, particle }: { label: string; v: VecInput; set: Put<VecInput>; particle: boolean }) {
  switch (v.from) {
    case "literal":
      return <Three label={label} value={v.value} set={(value) => set({ ...v, value })} />;
    case "color":
      return <ColorField label={label} value={v.color} set={(color) => set({ ...v, color })} />;
    case "random":
    case "random_offset":
      return (
        <>
          <span className="muted">from</span>
          <Three label={`${label} from`} value={v.min} set={(min) => set({ ...v, min })} />
          <span className="muted">to</span>
          <Three label={`${label} to`} value={v.max} set={(max) => set({ ...v, max })} />
        </>
      );
    case "gradient":
      return (
        <>
          <Gradient label={label} stops={v.stops} set={(stops) => set({ ...v, stops })} />
          <span className="muted">{sourceName(v.input.source)} chooses the color, going</span>
          <Range label={`${label}, going`} value={v.range} set={(range) => set({ ...v, range })} />
        </>
      );
    case "point":
      return (
        <>
          <Point label={`${label}, control point`} value={v.point} set={(point) => set({ ...v, point })} />
          <span className="muted">times</span>
          <Three label={`${label}, times`} value={v.scale} set={(scale) => set({ ...v, scale })} />
        </>
      );
    case "point_position":
      return (
        <>
          <Point label={`${label}, control point`} value={v.point} set={(point) => set({ ...v, point })} />
          <Three label={label} value={v.position} set={(position) => set({ ...v, position })} />
        </>
      );
    case "point_direction":
      return (
        <>
          <Point label={`${label}, control point`} value={v.point} set={(point) => set({ ...v, point })} />
          <Three label={label} value={v.direction} set={(direction) => set({ ...v, direction })} />
        </>
      );
    case "attribute":
    case "attribute_at_birth":
      return (
        <>
          <Select label={`${label}, which value`} value={v.attribute} all={attributes(v.attribute)} set={(attribute) => set({ ...v, attribute })} />
          <span className="muted">times</span>
          <Three label={`${label}, times`} value={v.scale} set={(scale) => set({ ...v, scale })} />
        </>
      );
    case "velocity":
      return <Three label={`${label}, times`} value={v.scale} set={(scale) => set({ ...v, scale })} />;
    case "between":
      return (
        <>
          <span className="muted">{sourceName(v.input.source)} chooses, going</span>
          <Range label={`${label}, going`} value={v.range} set={(range) => set({ ...v, range })} />
          <Three label={`${label} first`} value={v.output[0]} set={(a) => set({ ...v, output: [a, v.output[1]] })} />
          <Three label={`${label} last`} value={v.output[1]} set={(b) => set({ ...v, output: [v.output[0], b] })} />
        </>
      );
    case "components":
      return (
        <>
          {AXES.map((a, i) => (
            <span className="fxe-line" key={a}>
              <span className="muted">{a}</span>
              <FloatField label={`${label} ${a}`} input={v.parts[i]} particle={particle} set={(f) => set({ ...v, parts: v.parts.map((o, k) => (k === i ? f : o)) as typeof v.parts })} />
            </span>
          ))}
        </>
      );
    default:
      return null;
  }
}

export function Switch({ label, on, set }: { label: string; on: boolean; set: Put<boolean> }) {
  const id = useId();
  return (
    <label className="fxe-switch" htmlFor={id}>
      <input id={id} type="checkbox" aria-label={label} checked={on} onChange={(e) => void set(e.target.checked)} />
      {on ? "yes" : "no"}
    </label>
  );
}

type About = Pick<Setting, "takes" | "choices" | "per_particle" | "ending">;

/** The control for a value; null for lists and groups, which the settings show themselves. */
export function ValueField({ label, value, about, unit, set, plain }: { label: string; value: Value; about: About; unit?: string; set: Put<Value>; /** Takes a plain texture instead of `set`. */ plain?: (t: PlainTexture) => void }) {
  switch (value.kind) {
    case "bool":
      return <Switch label={label} on={value.on} set={(on) => set({ ...value, on })} />;
    case "int":
      if (about.takes === "attribute") return <Select label={label} value={value.value} all={attributes(value.value)} set={(v) => set({ ...value, value: v })} />;
      return <Num label={label} whole value={value.value} unit={unit} set={(v) => set({ ...value, value: v })} />;
    case "float":
      return <Num label={label} value={value.value} unit={unit} set={(v) => set({ ...value, value: v })} />;
    case "choice":
      return <Select<Choice> label={label} value={value.choice} all={choiceNames(about.choices ?? [], value.choice)} set={(choice) => set({ ...value, choice })} />;
    case "vector":
      return <Three label={label} value={value.value} set={(v) => set({ ...value, value: v })} />;
    case "color":
      return <ColorField label={label} value={value.color} set={(color) => set({ ...value, color })} />;
    case "text":
      return <Text label={label} value={value.text} set={(text) => set({ ...value, text })} />;
    case "file":
      return (
        <span className="fxe-stack">
          <Text label={label} value={value.name} hint="no file" set={(name) => set({ ...value, name })} />
          {about.ending === "vsnap" && <SnapshotPicker label={label} now={value.name} pick={(name) => void set({ ...value, name })} />}
          {about.ending === "vtex" && <PlainTextures label={label} now={value.name} pick={plain ?? ((t) => void set({ ...value, name: t.file }))} />}
        </span>
      );
    case "float_input":
      return <FloatField label={label} input={value} particle={about.per_particle} unit={unit} set={(f) => set({ kind: "float_input", ...f })} />;
    case "vec_input":
      return <VecField label={label} input={value.input} particle={about.per_particle} set={(input) => set({ ...value, input })} />;
    case "transform":
    case "model":
      return <Point label={`${label}, control point`} value={value.point} set={(point) => set({ ...value, point })} />;
    case "curve":
      return <CurveField label={label} curve={value} set={(c) => set({ kind: "curve", ...c })} />;
    case "gradient":
      return <Gradient label={label} stops={value.stops} set={(stops) => set({ ...value, stops })} />;
    default:
      return null;
  }
}
