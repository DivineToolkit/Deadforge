import type { InputHTMLAttributes } from "react";
import { stepped, typedNumber } from "../lib/numbers";

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "onChange" | "step"> & {
  value: string | number;
  /** `byKey`: the up or down arrow changed it. */
  onText: (text: string, byKey: boolean) => void;
};

/** A field for a number. The browser's own one writes the point as the PC does. */
export default function NumberInput({ onText, onKeyDown, ...props }: Props) {
  return (
    <input
      {...props}
      type="text"
      inputMode="decimal"
      role="spinbutton"
      aria-valuenow={Number.isFinite(Number(props.value)) ? Number(props.value) : undefined}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => onText(typedNumber(e.target.value), false)}
      onKeyDown={(e) => {
        const by = e.key === "ArrowUp" ? 1 : e.key === "ArrowDown" ? -1 : 0;
        const next = by ? stepped(e.currentTarget.value, by) : null;
        if (next !== null) (e.preventDefault(), onText(next, true));
        onKeyDown?.(e);
      }}
    />
  );
}
