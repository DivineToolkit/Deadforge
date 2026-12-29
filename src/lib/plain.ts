// The words of the system and of the archive reader, as a creator is told them. Every reply and event goes through here.

const NOT_HELD = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";
const GONE = "it is not there any more. Check that it was not moved or deleted.";
const IN_USE = "another program is using it. Close that program and try again.";
const FULL = "the disk is full. Free some space and try again.";
const SYSTEM: Record<number, string> = { 2: GONE, 3: GONE, 5: "Windows did not allow it. Check that the file is not read-only or open in another program.", 32: IN_USE, 33: IN_USE, 39: FULL, 112: FULL };

const capital = (s: string) => s[0].toUpperCase() + s.slice(1);

// No pattern here may start over along a line: a long text would hold the page for seconds.

/** A file that is not held, whose name may have brackets of its own. */
const ARCHIVE = /io error: not in archive: ((?:\([^()\n]*\)|[^)\n])+?)(\. |\.$|; |\)|$)/gm;

const TWICE = ` ${NOT_HELD.slice(0, 20)}`;
/** The longest name, and the longest sentence of the system, that is looked back for. */
const BACK = 400;
/** A longer text is no message: it stays as it is. */
const LONGEST = 200_000;

/** `text` with a name that stands twice before its sentence told once. */
function once(text: string): string {
  let out = "";
  let from = 0;
  for (let p = text.indexOf(TWICE); p >= 0; p = text.indexOf(TWICE, p + 1)) {
    for (let n = Math.min(BACK, (p - from - 2) >> 1); n > 0; n--) {
      const q = p - n;
      if (text[q - 2] !== ":" || text[q - 1] !== " ") continue;
      const name = text.slice(q, p);
      if (name.includes("\n") || !text.startsWith(name, q - 2 - n)) continue;
      out += text.slice(from, q - 2 - n);
      from = q;
      break;
    }
  }
  return out + text.slice(from);
}

/** Whether a sentence may begin at `at`: at the start, or after ": ", "(" or a sentence of the app's. */
const opens = (text: string, at: number) => at === 0 || text[at - 1] === "(" || (text[at - 1] === " " && (text[at - 2] === ":" || text[at - 2] === "."));

/** Where the system's sentence that ends at `end` begins, or -1. It has no colon and no brackets. */
function begins(text: string, end: number): number {
  for (let i = end - 1; i >= Math.max(0, end - BACK); i--) {
    const c = text[i];
    if (c === "(") return i + 1;
    if (c === ":") return text[i + 1] === " " ? i + 2 : -1;
    if (c === ")" || c === "\n") return -1;
    if (c === "." && text[i + 1] === " " && !text.startsWith("(os error ", i + 2)) return i + 2;
  }
  return end <= BACK ? 0 : -1;
}

/** The system's sentences, each found from its number. In whatever language Windows speaks, it stands before it. */
function system(text: string): string {
  let out = "";
  let from = 0;
  for (const m of text.matchAll(/ \(os error (\d+)\)\.?/g)) {
    let at = begins(text, m.index);
    if (at < from) continue;
    const io = at - "io error: ".length;
    if (io >= from && text.startsWith("io error: ", io) && opens(text, io)) at = io;
    const words = SYSTEM[Number(m[1])] ?? `Windows refused it (error ${m[1]}).`;
    // Inside brackets the app's own sentence goes on after them.
    const said = text[at - 1] === "(" ? words.slice(0, -1) : text[at - 2] === ":" ? words : capital(words);
    out += text.slice(from, at) + said;
    from = m.index + m[0].length;
  }
  return out + text.slice(from);
}

export function plain(text: string): string {
  if (text.length > LONGEST) return text;
  // The file may be named already, before its own sentence.
  const held = once(
    text.replace(ARCHIVE, (_, path, end) => {
      const cut = end === ")" || end === "; ";
      return `${path} ${cut ? NOT_HELD.slice(0, -1) + end : NOT_HELD + (end === ". " ? " " : "")}`;
    }),
  );
  return system(held)
    .replace(/ \(os error (\d+)\)/g, " (error $1)")
    .replace(/\bio error: /g, "the file could not be read: ");
}

/** Whether a text holds words a creator is not to read. */
const RAW = /io error: |\(os error \d+\)/;

/** Commands whose replies are long lists with no words of a failure: they are not walked. A test holds them to that. */
export const QUIET = new Set(["effect_index", "effect_list", "list_dir", "search_vpk", "open_vpk", "dir_samples", "extractor_models", "image_list", "voice_search", "voice_tree"]);

const word = (v: unknown) => (typeof v === "string" ? (RAW.test(v) ? plain(v) : v) : plainReply(v));

/** `reply`, with such words made plain where it stands, in whatever field they are. */
export function plainReply<T>(reply: T): T {
  if (Array.isArray(reply)) {
    // A list of numbers holds no text.
    if (typeof reply[0] !== "number") for (let i = 0; i < reply.length; i++) reply[i] = word(reply[i]);
  } else if (reply && Object.getPrototypeOf(reply) === Object.prototype) {
    const fields = reply as Record<string, unknown>;
    for (const name in fields) fields[name] = word(fields[name]);
  }
  return reply;
}
