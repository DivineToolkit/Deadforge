// How the app writes numbers: 26,387 and 0.55, whatever the PC's own way is.
const GROUPS = new Intl.NumberFormat("en-US");

export const grouped = (n: number) => GROUPS.format(n);

/** What is typed into a number field, with a comma for a point. */
export const typedNumber = (text: string) => text.replace(",", ".");

/** The number in a field after an arrow key; null when the text is no number. */
export function stepped(text: string, by: number): string | null {
  const v = Number(text);
  return Number.isFinite(v) ? String(Number((v + by).toPrecision(12))) : null;
}
