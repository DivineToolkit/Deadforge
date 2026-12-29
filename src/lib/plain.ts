// The words of the system and of the archive reader, as a creator is told them. Every backend call goes through here.

const NOT_HELD = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";
const GONE = "it is not there any more. Check that it was not moved or deleted.";
const IN_USE = "another program is using it. Close that program and try again.";
const FULL = "the disk is full. Free some space and try again.";
const SYSTEM: Record<number, string> = { 2: GONE, 3: GONE, 5: "Windows did not allow it. Check that the file is not read-only or open in another program.", 32: IN_USE, 33: IN_USE, 39: FULL, 112: FULL };

const capital = (s: string) => s[0].toUpperCase() + s.slice(1);

export function plain(text: string): string {
  const held = text.replace(/io error: not in archive: (.+?)(\. |\.$|\)|$)/gm, (_, path, end) => `${path} ${NOT_HELD}${end === ". " ? " " : end === ")" ? ")" : ""}`);
  return (
    held
      // The file may be named already, before its own sentence.
      .replace(new RegExp(`([^\\n]+?): \\1(?= ${NOT_HELD.slice(0, 20)})`, "g"), "$1")
      // The system's sentence stands before its number, in whatever language Windows speaks.
      .replace(/(^|: )(?:io error: )?([^:\n]*?) \(os error (\d+)\)\.?/g, (_, lead, _said, code) => {
        const words = SYSTEM[Number(code)] ?? `Windows refused it (error ${code}).`;
        return lead + (lead ? words : capital(words));
      })
      .replace(/ \(os error (\d+)\)/g, " (error $1)")
      .replace(/\bio error: /g, "the file could not be read: ")
  );
}

/** The fields of a reply that say what went wrong. */
const TELLS = new Set(["error", "fault", "notes", "skipped", "unread", "lost", "left"]);

/** `reply`, with the words in those fields made plain where it stands. */
export function plainReply<T>(reply: T): T {
  if (Array.isArray(reply)) reply.forEach(plainReply);
  else if (reply && Object.getPrototypeOf(reply) === Object.prototype) {
    const fields = reply as Record<string, unknown>;
    for (const [name, v] of Object.entries(fields)) {
      if (TELLS.has(name) && typeof v === "string") fields[name] = plain(v);
      else if (TELLS.has(name) && Array.isArray(v)) fields[name] = v.map((x) => (typeof x === "string" ? plain(x) : plainReply(x)));
      else plainReply(v);
    }
  }
  return reply;
}
