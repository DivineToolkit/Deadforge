// Text of a field that counts once Enter is pressed or the field is left.

export type Typed<T> = {
  text: string;
  /** What the effect has, as the field shows it. */
  shown: string;
  /** The text on its way into the effect. */
  sent: string | null;
  read: (text: string) => T | null;
  show: (v: T) => string;
  put: (v: T) => Promise<unknown> | void;
};

/** A number as the field shows it: all of what the file holds of it, and no more. */
export const exact = (v: number) => String(Number.isInteger(v) ? v : Number(v.toPrecision(7)));

/** Puts the text into the effect. In the end the field shows what the effect has. Fails when it is no value, or refused. */
export async function commit<T>(now: Typed<T>, write: (text: string) => void, setBad: (bad: boolean) => void): Promise<void> {
  const { text, shown, sent, read, show, put } = now;
  // Pressing Enter and leaving is one change.
  if (text === shown || text === sent) return;
  const v = read(text);
  setBad(v == null);
  // Saving stops here too: it would leave this out without a word.
  if (v == null) throw `"${text}" cannot be put into the effect. Correct it first.`;
  // The same value in other words is no change.
  if (show(v) === shown) return write(shown);
  now.sent = text;
  try {
    await put(v);
    // The effect may hold it a little differently. More may be typed by now.
    if (now.text === text) write(now.shown);
  } catch (e) {
    // Refused: what the effect has stays.
    write(shown);
    throw e;
  } finally {
    now.sent = null;
  }
}
