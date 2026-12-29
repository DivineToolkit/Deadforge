import NumberField from "../components/NumberField";

/** The highest number of a cast or a seed. */
export const LAST_CAST = 9999;
const read = (text: string) => {
  const n = Math.round(Number(text));
  return n >= 1 && n <= LAST_CAST ? n : null;
};

/** Which random values an effect gets. */
export default function CastField({ value, disabled, set }: { value: number; disabled: boolean; set: (v: number) => void }) {
  return <NumberField disabled={disabled} value={value} read={read} set={set} />;
}
