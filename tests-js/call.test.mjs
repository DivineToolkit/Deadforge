import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { call, CallError, showError, through } from "../src/lib/call.ts";

const sent = [];
let answer = async () => null;
const toasts = [];
globalThis.window = {
  __TAURI_INTERNALS__: { invoke: (cmd, args, options) => (sent.push([cmd, args, options]), answer()) },
  dispatchEvent: (e) => toasts.push(e.detail),
};

const failing = (e) => () => Promise.reject(e);
const caught = (p) => p.then(() => assert.fail("did not fail"), (e) => e);

test("the name, arguments and reply are passed as they are", async () => {
  answer = async () => 7;
  assert.equal(await call("vfx_scan", { path: "a" }), 7);
  assert.deepEqual(sent.at(-1).slice(0, 2), ["vfx_scan", { path: "a" }]);
  const options = { headers: { "x-ext": "wav" } };
  await call("voice_stage_file", new ArrayBuffer(1), options);
  assert.equal(sent.at(-1)[2], options);
});

test("an error reads as the backend's text, word for word", async () => {
  answer = failing("No archive is open.");
  const e = await caught(call("list_dir"));
  assert.ok(e instanceof CallError && e instanceof Error);
  assert.deepEqual([String(e), `${e}`, "Error: " + e, e.message, e.kind], ["No archive is open.", "No archive is open.", "Error: No archive is open.", "No archive is open.", null]);
});

test("a kind sent with the text is kept", async () => {
  answer = failing({ message: "Gone.", kind: "not_found" });
  const e = await caught(call("list_dir"));
  assert.deepEqual([String(e), e.kind], ["Gone.", "not_found"]);
});

test("what is not the backend's text passes unchanged", async () => {
  for (const thrown of [new Error("boom"), undefined, { said: "no" }]) {
    assert.equal(await caught(through(failing(thrown))("x")), thrown);
  }
});

test("showing an error", () => {
  showError(new CallError("No such file."));
  showError(new CallError("No such file."), "Could not save");
  assert.deepEqual(toasts, ["No such file.", "Could not save: No such file."]);
});

test("no argument is added that the caller did not give", async () => {
  const given = [];
  const run = through(async (...all) => void given.push(all.length));
  await run("a");
  await run("b", {});
  await run("c", {}, { headers: {} });
  assert.deepEqual(given, [1, 2, 3]);
});

test("only the call module reaches the backend by itself", () => {
  const src = new URL("../src/", import.meta.url);
  const raw = readdirSync(src, { recursive: true })
    .map((f) => f.replaceAll("\\", "/"))
    .filter((f) => /\.tsx?$/.test(f) && f !== "lib/call.ts")
    .filter((f) => /import \{[^}]*\binvoke\b[^}]*\} from "@tauri-apps\/api\/core"/.test(readFileSync(new URL(f, src), "utf8")));
  assert.deepEqual(raw, []);
});
