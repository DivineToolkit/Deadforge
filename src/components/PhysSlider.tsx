import { useId, useState } from "react";
import { RotateCcw } from "lucide-react";
import { typedNumber } from "../lib/numbers";

/** One value of the physics: a slider, the number to type, and a button back to `own` when that is known. */
export default function PhysSlider({ label, hint, value, min, max, step, unit = "", own, mixed = false, disabled = false, onChange }: { label: string; hint?: string; value: number; min: number; max: number; step: number; unit?: string; own?: number; /** The parts it changes have other values now. */ mixed?: boolean; disabled?: boolean; onChange: (v: number) => void }) {
  const id = useId();
  /** What is being typed: it may not be a number yet. */
  const [text, setText] = useState<string | null>(null);
  const places = step >= 1 ? 0 : step >= 0.1 ? 1 : 2;
  const put = () => {
    const v = parseFloat(typedNumber(text ?? ""));
    setText(null);
    if (Number.isFinite(v)) onChange(Math.min(max, Math.max(min, v)));
  };
  return (
    <div className="ps">
      <label htmlFor={id}>
        {label}
        {mixed && <em title="These parts have different values now. Moving the slider gives all of them the same one."> differs</em>}
      </label>
      <span className="ps-num">
        <input
          type="text"
          inputMode="decimal"
          aria-label={`${label}, as a number`}
          disabled={disabled}
          value={text ?? value.toFixed(places)}
          onFocus={(e) => e.currentTarget.select()}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => text !== null && put()}
          onKeyDown={(e) => {
            if (e.key === "Enter") put();
            if (e.key === "Escape") setText(null);
          }}
        />
        {unit}
      </span>
      {own !== undefined && (
        <button className="ps-own" disabled={disabled || (!mixed && Math.abs(value - own) < 1e-6)} aria-label={`Reset ${label}`} title="Back to the model's own" onClick={() => onChange(own)}>
          <RotateCcw size={13} />
        </button>
      )}
      <input id={id} type="range" min={min} max={max} step={step} value={value} disabled={disabled} aria-describedby={hint ? `${id}-hint` : undefined} onChange={(e) => onChange(+e.target.value)} />
      {hint && (
        <p id={`${id}-hint`} className="ps-hint">
          {hint}
        </p>
      )}
    </div>
  );
}
