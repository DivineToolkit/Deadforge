import NumberField from "../components/NumberField";

/** The highest number of a cast or a seed: the game keeps both in 32 bits, where 0 stands for no seed. */
export const LAST_CAST = 0xffff_ffff;
const read = (text: string) => {
  const n = text.trim() ? Math.round(Number(text)) : NaN;
  return Number.isNaN(n) ? null : Math.min(Math.max(n, 1), LAST_CAST);
};

/** Which random values an effect gets. */
export default function CastField({ value, disabled, set }: { value: number; disabled: boolean; set: (v: number) => void }) {
  return <NumberField className="efx-cast" disabled={disabled} value={value} read={read} set={set} />;
}
