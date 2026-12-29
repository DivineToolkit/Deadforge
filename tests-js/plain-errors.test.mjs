import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { through } from "../src/lib/call.ts";
import { plain } from "../src/lib/plain.ts";

const RAW = /io error|os error|not in archive/i;
const NOT_HELD = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";
const GONE = "it is not there any more. Check that it was not moved or deleted.";
const OS = "The system cannot find the file specified. (os error 2)";

// Every way the backend words these: alone, behind a name, inside a sentence of its own.
const CASES = {
  "io error: not in archive: a/b.vtex_c": `a/b.vtex_c ${NOT_HELD}`,
  "a/b.vtex_c: io error: not in archive: a/b.vtex_c": `a/b.vtex_c ${NOT_HELD}`,
  "a/m.vmat_c: io error: not in archive: a/b.vtex_c": `a/m.vmat_c: a/b.vtex_c ${NOT_HELD}`,
  "The ability data cannot be read (io error: not in archive: scripts/a.vdata_c). So nothing changed.": `The ability data cannot be read (scripts/a.vdata_c ${NOT_HELD}). So nothing changed.`,
  [OS]: "It is not there any more. Check that it was not moved or deleted.",
  [`C:/x.vpk: ${OS}`]: `C:/x.vpk: ${GONE}`,
  [`The mod was not saved: ${OS}.`]: `The mod was not saved: ${GONE}`,
  [`io error: ${OS}`]: "It is not there any more. Check that it was not moved or deleted.",
  "a.vpk: Zugriff verweigert (os error 5)": "a.vpk: Windows did not allow it. Check that the file is not read-only or open in another program.",
  "a.vpk: Something odd. (os error 1234)": "a.vpk: Windows refused it (error 1234).",
  "a.vpk: io error: failed to fill whole buffer": "a.vpk: the file could not be read: failed to fill whole buffer",
  "No archive is open.": "No archive is open.",
};

test("the system's and the archive reader's words are made plain", () => {
  for (const [raw, said] of Object.entries(CASES)) {
    assert.equal(plain(raw), said);
    assert.doesNotMatch(plain(raw), RAW);
  }
});

test("no command's failure or report reaches a page in raw words", async () => {
  const raw = `a/b.vtex_c: io error: not in archive: a/b.vtex_c`;
  for (const thrown of [raw, { message: raw, job: 3 }, { said: raw, detail: null, reopen: false }]) {
    const e = await through(() => Promise.reject(thrown))("any").catch((x) => x);
    assert.doesNotMatch(e.message ?? e.said, RAW);
  }
  const reply = { notes: [raw], rows: [{ path: "a", error: OS, skipped: 2 }], report: { skipped: [raw], unread: [{ error: raw }], fault: raw } };
  const got = await through(async () => reply)("any");
  assert.doesNotMatch(JSON.stringify(got), RAW);
  assert.equal(got.rows[0].skipped, 2);
});

test("the page and the backend say the same of a file that is not held", () => {
  const error = readFileSync(new URL("../src-tauri/src/error.rs", import.meta.url), "utf8");
  assert.ok(error.includes(`"${NOT_HELD}"`));
});
