import { useState, type ComponentProps } from "react";
import NumberInput from "./NumberInput";

type Props = Omit<ComponentProps<typeof NumberInput>, "value" | "onText" | "onBlur" | "onKeyDown"> & {
  value: number;
  show?: (v: number) => string;
  /** The number meant by a text; null for one that does not count. */
  read: (text: string) => number | null;
  set: (v: number) => void;
};

/** A number that counts once Enter or an arrow key is pressed or the field is left. */
export default function NumberField({ value, show = String, read, set, ...props }: Props) {
  // Another value from outside: what is typed is of the past.
  const [typed, setTyped] = useState<{ text: string; over: number } | null>(null);
  const text = typed?.over === value ? typed.text : null;
  const take = (text: string | null) => {
    setTyped(null);
    const v = text === null ? null : read(text);
    if (v !== null && v !== value) set(v);
  };
  return (
    <NumberInput
      {...props}
      value={text ?? show(value)}
      onText={(text, byKey) => (byKey ? take(text) : setTyped({ text, over: value }))}
      onBlur={() => take(text)}
      onKeyDown={(e) => {
        if (e.key === "Enter") take(text);
        if (e.key === "Escape") setTyped(null);
      }}
    />
  );
}
