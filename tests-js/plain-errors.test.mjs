import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { through } from "../src/lib/call.ts";
import { plain, plainReply, QUIET } from "../src/lib/plain.ts";

// The names a reply gives to words of a failure. A reply that is not walked may hold none of them.
const TELLS = new Set(["error", "fault", "uses_fault", "notes", "skipped", "unread", "lost", "left", "why", "said", "refused", "torn"]);

// The backend reaches a page in two ways: a command's answer or failure, through lib/call.ts, and an event, through
// lib/listen.ts. Both rewrite. The one other listener, of effects/api.ts, hears two numbers. Tests below hold this.

const RAW = /io error|os error|not in archive/i;
const NOT_HELD = "is not in the mod or in the game's files. Open the mod that has it, or pick another file.";
const GONE = "it is not there any more. Check that it was not moved or deleted.";
const OS = "The system cannot find the file specified. (os error 2)";

// Every way the backend words these: alone, behind a name, inside a sentence of its own.
const CASES = {
  "io error: not in archive: a/b.vtex_c": `a/b.vtex_c ${NOT_HELD}`,
  "a/b.vtex_c: io error: not in archive: a/b.vtex_c": `a/b.vtex_c ${NOT_HELD}`,
  "a/m.vmat_c: io error: not in archive: a/b.vtex_c": `a/m.vmat_c: a/b.vtex_c ${NOT_HELD}`,
  "The ability data cannot be read (io error: not in archive: scripts/a.vdata_c). So nothing changed.": `The ability data cannot be read (scripts/a.vdata_c ${NOT_HELD.slice(0, -1)}). So nothing changed.`,
  "io error: not in archive: sounds/a (1).vsnd_c": `sounds/a (1).vsnd_c ${NOT_HELD}`,
  "sounds/a (1).vsnd_c: io error: not in archive: sounds/a (1).vsnd_c": `sounds/a (1).vsnd_c ${NOT_HELD}`,
  // The system's words inside brackets, after words of the app's.
  "old_backup.vpk (The process cannot access the file because it is being used by another process. (os error 32))":
    "old_backup.vpk (another program is using it. Close that program and try again)",
  "The ability data cannot be read (Access is denied. (os error 5)). So your abilities play the game's own effects again, not your copies.":
    "The ability data cannot be read (Windows did not allow it. Check that it is not read-only or open in another program). So your abilities play the game's own effects again, not your copies.",
  "Deadforge cannot write here safely, because this drive does not let it lock a file (Incorrect function. (os error 1)). Choose a folder on another drive":
    "Deadforge cannot write here safely, because this drive does not let it lock a file (Windows refused it (error 1)). Choose a folder on another drive",
  "D:/x/pak02_000.vpk was found, but could not be read (io error: Access is denied. (os error 5))":
    "D:/x/pak02_000.vpk was found, but could not be read (Windows did not allow it. Check that it is not read-only or open in another program)",
  "my mod (old).vpk: Access is denied. (os error 5)": "my mod (old).vpk: Windows did not allow it. Check that it is not read-only or open in another program.",
  "Nothing was written. There is not enough space on the disk. (os error 112)": "Nothing was written. The disk is full. Free some space and try again.",
  "a (1).vpk could not be opened (os error 2)": "a (1).vpk could not be opened (error 2)",
  [OS]: "It is not there any more. Check that it was not moved or deleted.",
  [`C:/x.vpk: ${OS}`]: `C:/x.vpk: ${GONE}`,
  [`The mod was not saved: ${OS}.`]: `The mod was not saved: ${GONE}`,
  [`io error: ${OS}`]: "It is not there any more. Check that it was not moved or deleted.",
  "a.vpk: Zugriff verweigert (os error 5)": "a.vpk: Windows did not allow it. Check that it is not read-only or open in another program.",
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

test("the preload's own error is told once, and in plain words", async () => {
  const hooks = registerHooks({
    resolve: (name, context, next) => {
      if (name.endsWith("/modelThumb")) return { url: "data:text/javascript,export const drawModel = () => {};", shortCircuit: true };
      const ts = name.startsWith(".") && context.parentURL?.includes("/src/") && existsSync(fileURLToPath(new URL(`${name}.ts`, context.parentURL)));
      return next(ts ? `${name}.ts` : name, context);
    },
  });
  const info = { mode: "off", game: true, running: false, paused: false, done: 3, total: 9, error: null };
  const full = { ...info, error: "There is not enough space on the disk. (os error 112)" };
  const toasts = [];
  let event;
  globalThis.window = {
    dispatchEvent: (e) => toasts.push(e.detail),
    __TAURI_INTERNALS__: {
      transformCallback: (f) => f,
      invoke: async (name, args) => {
        if (name === "plugin:event|listen") return (event = args.handler), 1;
        return { ...(name === "cache_info" ? info : full) };
      },
    },
  };
  const { beginCache, stopCache } = await import("../src/lib/gameCache.ts");
  hooks.deregister();
  await beginCache();
  event({ payload: { ...full } });
  await stopCache();
  assert.deepEqual(toasts, ["Preloading the game stopped: The disk is full. Free some space and try again."]);
  // A message that begins with the preload is not told to be the preload a second time.
  event({ payload: { ...info, error: "The preload could not be written: full" } });
  assert.equal(toasts[1], "The preload could not be written: full");
});

test("a page hears events only where their words are made plain", () => {
  const src = new URL("../src/", import.meta.url);
  const raw = readdirSync(src, { recursive: true })
    .map((f) => f.replaceAll("\\", "/"))
    .filter((f) => /\.tsx?$/.test(f))
    .filter((f) => /import \{[^}]*\b(listen|once)\b[^}]*\} from "@tauri-apps\/api\/(event|window|webview|webviewWindow)"/.test(readFileSync(new URL(f, src), "utf8")));
  assert.deepEqual(raw.sort(), ["effects/api.ts", "lib/listen.ts"]);
  assert.match(readFileSync(new URL("effects/api.ts", src), "utf8"), /listen<\[number, number\]>\("effect-index"/);
});

test("the replies that are not walked can hold no words of a failure", () => {
  const file = fileURLToPath(new URL("../src/lib/commands.gen.ts", import.meta.url));
  const program = ts.createProgram([file], { strict: true, noEmit: true, allowImportingTsExtensions: true, target: ts.ScriptTarget.ES2022 });
  const checker = program.getTypeChecker();
  const source = program.getSourceFiles().find((f) => f.fileName.endsWith("/commands.gen.ts"));
  const commands = source.statements.find((s) => s.name?.text === "Commands");
  const all = checker.getTypeAtLocation(commands).getProperties();
  const of = (symbol) => checker.getTypeOfSymbolAtLocation(symbol, commands);
  const names = (type, seen = new Set()) => {
    if (seen.has(type)) return [];
    seen.add(type);
    const inner = type.isUnionOrIntersection() ? type.types : [checker.getIndexTypeOfType(type, ts.IndexKind.Number), checker.getIndexTypeOfType(type, ts.IndexKind.String)].filter(Boolean);
    const own = type.flags & ts.TypeFlags.Object && !checker.isArrayType(type) ? type.getProperties() : [];
    return [...inner.flatMap((t) => names(t, seen)), ...own.flatMap((p) => [p.name, ...names(of(p), seen)])];
  };
  for (const name of QUIET) {
    const command = all.find((p) => p.name === name);
    assert.ok(command, `${name} is a command`);
    const reply = of(of(command).getProperty("reply"));
    assert.deepEqual(names(reply).filter((n) => TELLS.has(n)), [], name);
  }
  // The check does see such a field where there is one.
  assert.ok(names(of(of(all.find((p) => p.name === "effect_tree")).getProperty("reply"))).includes("uses_fault"));
});

test("a reply's other words stay, and a torn mod's and an unread graph's are made plain", () => {
  const raw = "io error: not in archive: a.vnmgraph_c";
  const got = plainReply({ rows: [{ text: "os error 5 is what I say", why: raw }], paks: [{ torn: { text: raw, ready: false } }], lost: [{ why: { said: raw } }] });
  assert.equal(got.rows[0].text, "os error 5 is what I say");
  assert.doesNotMatch(got.rows[0].why + got.paks[0].torn.text + got.lost[0].why.said, RAW);
});

test("a raw text is rewritten in whatever field it comes", async () => {
  const sound = "gone_sound.mp3: The system cannot find the file specified. (os error 2)";
  const got = await through(async () => ({ added: 0, refused: [sound], any: { other_name: sound, sizes: [1, 2] } }))("sounds_import");
  const said = `gone_sound.mp3: ${GONE}`;
  assert.deepEqual(got, { added: 0, refused: [said], any: { other_name: said, sizes: [1, 2] } });
});

test("a very long line is rewritten at once", () => {
  const files = (one) => Array.from({ length: 300 }, (_, i) => one(`sounds/vo/line_${i}.mp3`)).join("; ");
  const style = ".a { color: red; } ".repeat(3200);
  const texts = [
    files((f) => `${f}: ${OS}`),
    files((f) => `${f}: io error: not in archive: ${f}`),
    `${style}io error: x`,
    `${"It was read. ".repeat(1600)}${OS}`,
    `${": a".repeat(11000)} (os error 5)`,
    `${"a: ".repeat(2000)}${"a".repeat(20000)} ${NOT_HELD}`,
  ];
  const began = performance.now();
  const [system, held, styled] = texts.map(plain);
  // The slowest of these took over a minute.
  assert.ok(performance.now() - began < 5000, `${Math.round(performance.now() - began)} ms`);
  assert.equal(system, files((f) => `${f}: ${GONE}`));
  assert.equal(held, `${files((f) => `${f} ${NOT_HELD.slice(0, -1)}`)}.`);
  assert.equal(styled, `${style}the file could not be read: x`);
  // Past the guard a text is left alone.
  const huge = `${"x".repeat(200_000)}: ${OS}`;
  assert.equal(plain(huge), huge);
});

test("the page and the backend say the same of a file that is not held", () => {
  const error = readFileSync(new URL("../src-tauri/src/error.rs", import.meta.url), "utf8");
  assert.ok(error.includes(`"${NOT_HELD}"`));
});
