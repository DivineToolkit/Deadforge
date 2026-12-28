import { useState, type InputHTMLAttributes } from "react";
import { stepped, typedNumber } from "../lib/numbers";

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "onChange" | "step"> & {
  value: string | number;
  /** `byKey`: the up or down arrow changed it. */
  onText: (text: string, byKey: boolean) => void;
};

/** A field for a number. The browser's own one writes the point as the PC does. */
export default function NumberInput({ onText, onKeyDown, onBlur, ...props }: Props) {
  // The text stays as typed, or the cursor would jump; `value` is the answer to it.
  const [typed, setTyped] = useState<{ text: string; value?: string | number } | null>(null);
  if (typed && typed.value === undefined) setTyped({ ...typed, value: props.value });
  // Another value from outside: the typed text is of the past.
  else if (typed && typed.value !== props.value) setTyped(null);
  return (
    <input
      {...props}
      value={typed?.text ?? props.value}
      type="text"
      inputMode="decimal"
      role="spinbutton"
      aria-valuenow={Number.isFinite(Number(props.value)) ? Number(props.value) : undefined}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => {
        setTyped({ text: e.target.value });
        onText(typedNumber(e.target.value), false);
      }}
      onBlur={(e) => {
        setTyped(null);
        onBlur?.(e);
      }}
      onKeyDown={(e) => {
        const by = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0;
        const next = by ? stepped(typedNumber(e.currentTarget.value), by) : null;
        if (next !== null) (e.preventDefault(), onText(next, true));
        if (next !== null || e.key === "Enter" || e.key === "Escape") setTyped(null);
        onKeyDown?.(e);
      }}
    />
  );
}
