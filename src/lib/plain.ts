// The words of the system and of the archive reader, as a creator is told them. Every reply and event goes through here.

const NOT_HELD = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";
const GONE = "it is not there any more. Check that it was not moved or deleted.";
const IN_USE = "another program is using it. Close that program and try again.";
const FULL = "the disk is full. Free some space and try again.";
const SYSTEM: Record<number, string> = { 2: GONE, 3: GONE, 5: "Windows did not allow it. Check that the file is not read-only or open in another program.", 32: IN_USE, 33: IN_USE, 39: FULL, 112: FULL };

const capital = (s: string) => s[0].toUpperCase() + s.slice(1);

/** A file that is not held, whose name may have brackets of its own. */
const ARCHIVE = /io error: not in archive: ((?:\([^()\n]*\)|[^)\n])+?)(\. |\.$|\)|$)/gm;

// The system's sentence starts the text, or follows ": ", "(" or a sentence of the app's; it has no brackets.
const SAID = /(^|: |\(|\. )(?:io error: )?(?:(?!\. (?!\(os error ))[^:\n()])*? \(os error (\d+)\)\.?/g;

export function plain(text: string): string {
  return (
    text
      .replace(ARCHIVE, (_, path, end) => (end === ")" ? `${path} ${NOT_HELD.slice(0, -1)})` : `${path} ${NOT_HELD}${end === ". " ? " " : ""}`))
      // The file may be named already, before its own sentence.
      .replace(new RegExp(`([^\\n]+?): \\1(?= ${NOT_HELD.slice(0, 20)})`, "g"), "$1")
      // In whatever language Windows speaks: its sentence stands before its number.
      .replace(SAID, (_, lead, code) => {
        const words = SYSTEM[Number(code)] ?? `Windows refused it (error ${code}).`;
        // Inside brackets the app's own sentence goes on after them.
        if (lead === "(") return lead + words.slice(0, -1);
        return lead + (lead === ": " ? words : capital(words));
      })
      .replace(/ \(os error (\d+)\)/g, " (error $1)")
      .replace(/\bio error: /g, "the file could not be read: ")
  );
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
