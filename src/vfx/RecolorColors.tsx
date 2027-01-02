// How the colors of an effect change: turned together, all to one color, or along a palette.
import { ArrowLeftRight, Minus, Plus, RotateCcw } from "lucide-react";
import ColorChangeWheel from "../components/ColorChangeWheel";
import ColorPicker from "../components/ColorPicker";
import { css, parseHex, PALETTES, rgbToHsv, toHex, tweaked, type HeatBy, type Recolor, type Rgb, type Tweak } from "./color";

export type Mode = "shift" | "pick" | "palette";
const MODES: [Mode, string, string][] = [
  ["shift", "Shift", "Turns every color by the same amount"],
  ["pick", "One color", "Gives everything the same color"],
  ["palette", "Palette", "Hot parts take the first color, cold parts the last"],
];
const SAME: Tweak = { hue: 0, sat: 1, val: 1 };
const MOST = 8;

type Props = {
  mode: Mode;
  setMode: (m: Mode) => void;
  t: Tweak;
  setT: (t: Tweak) => void;
  picked: Rgb;
  setPicked: (c: Rgb) => void;
  palette: Rgb[];
  setPalette: (c: Rgb[]) => void;
  heatBy: HeatBy;
  setHeatBy: (b: HeatBy) => void;
  /** Each color keeps how bright it is. */
  keep: boolean;
  setKeep: (k: boolean) => void;
  recolor: Recolor;
  /** The colors that change, as they are now. */
  colors: Rgb[];
};

export default function RecolorColors({ mode, setMode, t, setT, picked, setPicked, palette, setPalette, heatBy, setHeatBy, keep, setKeep, recolor, colors }: Props) {
  // The sliders show what the effect's strongest color becomes at each point.
  const base = colors.length
    ? colors.reduce((a, b) => {
        const [, sa, va] = rgbToHsv(a);
        const [, sb, vb] = rgbToHsv(b);
        return sb * vb > sa * va ? b : a;
      })
    : ([255, 80, 40] as Rgb);
  const track = (f: (p: number) => Tweak, n = 13) => `linear-gradient(90deg, ${Array.from({ length: n }, (_, i) => toHex(tweaked(base, f(i / (n - 1))))).join(", ")})`;
  const more = () => {
    const last = palette[palette.length - 1] ?? [255, 255, 255];
    setPalette([...palette, last.map((x) => Math.round(x * 0.6)) as Rgb]);
  };
  const same = t.hue === 0 && t.sat === 1 && t.val === 1;

  return (
    <section className="rc-new">
      <div className="seg" role="group" aria-label="How the colors change">
        {MODES.map(([m, label, tip]) => (
          <button key={m} className={mode === m ? "on" : ""} aria-pressed={mode === m} title={tip} onClick={() => setMode(m)}>
            {label}
          </button>
        ))}
      </div>

      {mode === "shift" && (
        <>
          <Slide label="Hue" shown={`${t.hue > 0 ? "+" : ""}${t.hue}°`} track={track((p) => ({ ...t, hue: -180 + 360 * p }))} min={-180} max={180} step={1} value={t.hue} set={(hue) => setT({ ...t, hue })} back={0} />
          <Slide label="Saturation" shown={`${Math.round(t.sat * 100)}%`} track={track((p) => ({ ...t, sat: 2 * p }), 7)} min={0} max={2} step={0.05} value={t.sat} set={(sat) => setT({ ...t, sat })} back={1} />
          <Slide label="Brightness" shown={`${Math.round(t.val * 100)}%`} track={track((p) => ({ ...t, val: 2 * p }), 7)} min={0} max={2} step={0.05} value={t.val} set={(val) => setT({ ...t, val })} back={1} />
        </>
      )}

      {mode === "pick" && <ColorPicker value={picked} onChange={setPicked} />}

      {mode === "palette" && (
        <div className="rc-pal">
          <div className="rc-bars">
            {palette.map((c, i) => (
              <label key={i} style={{ background: css(c) }} title={i === 0 ? "The hottest parts" : i === palette.length - 1 ? "The coldest parts" : "In between"}>
                <input type="color" aria-label={`Color ${i + 1}`} value={toHex(c)} onChange={(e) => setPalette(palette.map((x, j) => (j === i ? (parseHex(e.target.value) ?? x) : x)))} />
              </label>
            ))}
          </div>
          <div className="rc-pal-row">
            <span>Hot</span>
            <button className="icon-btn" title="One color less" aria-label="One color less" disabled={palette.length < 2} onClick={() => setPalette(palette.slice(0, -1))}>
              <Minus size={15} />
            </button>
            <button className="icon-btn" title="Swap hot and cold" aria-label="Swap hot and cold" onClick={() => setPalette([...palette].reverse())}>
              <ArrowLeftRight size={15} />
            </button>
            <button className="icon-btn" title="One color more" aria-label="One color more" disabled={palette.length >= MOST} onClick={more}>
              <Plus size={15} />
            </button>
            <span>Cold</span>
          </div>
          <div className="rc-presets">
            {PALETTES.map((p) => (
              <button key={p.name} onClick={() => setPalette(p.colors)}>
                <i style={{ background: `linear-gradient(90deg, ${p.colors.map(css).join(", ")})` }} />
                {p.name}
              </button>
            ))}
          </div>
          <label className="rc-hot">
            Hot means
            <select value={heatBy} onChange={(e) => setHeatBy(e.target.value as HeatBy)}>
              <option value="bright">bright</option>
              <option value="warm">red and orange</option>
            </select>
          </label>
        </div>
      )}

      {mode !== "shift" && (
        <label className="pop-check" title="Dark parts stay dark and bright parts stay bright, which looks more natural">
          <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> Keep light and dark parts
        </label>
      )}
      {mode === "shift" && colors.length > 0 && <ColorChangeWheel colors={colors} recolor={recolor} size={164} onHue={(hue) => setT({ ...t, hue })} />}
      {mode === "shift" && !same && (
        <button className="small-btn rc-reset" onClick={() => setT(SAME)}>
          <RotateCcw size={13} /> Reset the sliders
        </button>
      )}
    </section>
  );
}

function Slide({ label, shown, track, min, max, step, value, set, back }: { label: string; shown: string; track: string; min: number; max: number; step: number; value: number; set: (v: number) => void; back: number }) {
  return (
    <label className="rc-slide" title="Double-click puts it back">
      <span>
        {label} <b>{shown}</b>
      </span>
      <input className="grad-range" style={{ background: track }} type="range" min={min} max={max} step={step} value={value} onChange={(e) => set(+e.target.value)} onDoubleClick={() => set(back)} />
    </label>
  );
}
