// How the app writes numbers: 26,387 and 0.55, whatever the PC's own way is.
const GROUPS = new Intl.NumberFormat("en-US");

export const grouped = (n: number) => GROUPS.format(n);

/** Thousands as the app writes them; none starts with 0, so 0,123 is a decimal. */
const GROUPED = /^\s*-?[1-9]\d{0,2}(,\d{3})+(\.\d*)?\s*$/;

/** The number meant by what is typed: grouped, or with a comma for a point. */
export const typedNumber = (text: string) => (GROUPED.test(text) ? text.replaceAll(",", "") : text.replace(",", "."));

/** The number in a field after an arrow key; null when the text is no number. */
export function stepped(text: string, by: number): string | null {
  const v = Number(text);
  return Number.isFinite(v) ? String(Number((v + by).toPrecision(12))) : null;
}
