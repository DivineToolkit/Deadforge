import test from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

test("a pack of unsaved changes offers to save before any place is asked for", async () => {
  const hooks = registerHooks({
    resolve: (name, context, next) => {
      if (name === "./ask") return { url: "data:text/javascript,export const ask = async (q) => (globalThis.asked.push(q.title), globalThis.answer);", shortCircuit: true };
      const ts = name.startsWith(".") && context.parentURL?.includes("/src/") && existsSync(fileURLToPath(new URL(`${name}.ts`, context.parentURL)));
      return next(ts ? `${name}.ts` : name, context);
    },
  });
  const calls = [];
  globalThis.asked = [];
  globalThis.answer = "cancel";
  globalThis.window = {
    addEventListener: () => {},
    dispatchEvent: () => {},
    __TAURI_INTERNALS__: {
      invoke: async (name) => {
        calls.push(name);
        return name === "edit_state" ? { dirty: true } : null;
      },
    },
  };
  const { toVpk } = await import("../src/lib/extract.ts");
  hooks.deregister();
  const run = async () => assert.fail("nothing is packed");
  assert.equal(await toVpk("mine", run, "pack"), null);
  assert.deepEqual(asked, ["Save your changes first?"]);
  assert.ok(!calls.includes("plugin:dialog|save"), calls.join());
  // Files taken as they are need nothing saved.
  await toVpk("mine", run);
  assert.equal(asked.length, 1);
  assert.ok(calls.includes("plugin:dialog|save"), calls.join());
});
