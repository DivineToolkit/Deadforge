import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { registerHooks } from "node:module";

// The app's own imports leave out the extension; `useSyncExternalStore` gives what a page would show, and nothing is drawn.
const made = (code) => ({ url: `data:text/javascript,${encodeURIComponent(code)}`, shortCircuit: true });
const hooks = registerHooks({
  resolve: (name, context, next) => {
    if (name === "react") return made("export const useSyncExternalStore = (_, now) => now();");
    if (name.endsWith("/modelThumb")) return made("export const drawModel = async () => '';");
    return name.startsWith(".") && existsSync(new URL(`${name}.ts`, context.parentURL)) ? next(`${name}.ts`, context) : next(name, context);
  },
});

const info = { mode: "all", folder: "C:\\x", bytes: 5, free: null, game: true, running: false, done: 0, total: 0, time: null, a_minute: null, busy: false, error: null };
const sent = [];
const waiting = {};
globalThis.CustomEvent ??= class extends Event {};
globalThis.window = Object.assign(new EventTarget(), {
  __TAURI_INTERNALS__: {
    transformCallback: () => 0,
    invoke: (cmd) => {
      sent.push(cmd);
      if (cmd === "cache_info") return Promise.resolve(info);
      return cmd.startsWith("cache_") ? new Promise((done) => (waiting[cmd] = () => done(info))) : Promise.resolve(0);
    },
  },
});
const cache = await import("../src/lib/gameCache.ts");
hooks.deregister();

const settle = async () => {
  for (let i = 0; i < 50; i++) await Promise.resolve();
};

/** The app starts, and four seconds later it looks at what is there. */
async function launch(t) {
  sent.length = 0;
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const begun = cache.beginCache();
  await settle();
  assert.equal(cache.useDoing(), "checking");
  return begun;
}

test("the end of the check leaves what was asked for meanwhile", async (t) => {
  const begun = launch(t);
  await settle();
  t.mock.timers.tick(4000);
  await settle();
  assert.equal(sent.at(-1), "cache_start");
  const deleted = cache.deleteCache();
  waiting.cache_start();
  await begun;
  await settle();
  assert.equal(cache.useDoing(), "deleting");
  waiting.cache_delete();
  await deleted;
  assert.equal(cache.useDoing(), null);
});

test("the check starts nothing once something else was asked for", async (t) => {
  for (const [ask, cmd, says] of [[cache.deleteCache, "cache_delete", "deleting"], [cache.turnOffCache, "cache_start", "turning off"]]) {
    for (const over of [false, true]) {
      const begun = launch(t);
      await settle();
      const asked = ask();
      if (over) {
        waiting[cmd]();
        await asked;
      }
      t.mock.timers.tick(4000);
      await settle();
      assert.deepEqual([cache.useDoing(), sent.filter((s) => s === "cache_start").length], [over ? null : says, cmd === "cache_start" ? 1 : 0]);
      waiting[cmd]();
      await Promise.all([asked, begun]);
      assert.equal(cache.useDoing(), null);
      t.mock.timers.reset();
    }
  }
});
