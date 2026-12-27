import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";

// The app's own imports leave out the extension.
const hooks = registerHooks({
  resolve: (name, context, next) =>
    name.startsWith(".") && existsSync(new URL(`${name}.ts`, context.parentURL)) ? next(`${name}.ts`, context) : next(name, context),
});

const sent = [];
let dirty = false;
globalThis.CustomEvent ??= class extends Event {};
globalThis.window = Object.assign(new EventTarget(), {
  __TAURI_INTERNALS__: {
    invoke: async (cmd, args) => {
      sent.push(cmd);
      if (cmd === "edit_state") return { dirty };
      return cmd === "pack_unplayed" ? null : { changed: true, args };
    },
  },
});

const { editCall } = await import("../src/lib/editCall.ts");
hooks.deregister();

test("an edit made through editCall is one undo step", async () => {
  sent.length = 0;
  await editCall("vfx_apply", { path: "a" });
  assert.deepEqual(sent, ["undo_checkpoint", "vfx_apply"]);
});

test("a pack is refused while changes are unsaved, and asks about effects otherwise", async () => {
  dirty = true;
  sent.length = 0;
  await assert.rejects(editCall("pack_vpk", { output: "x_dir.vpk", onlyEdits: false }), /Save your changes first/);
  assert.ok(!sent.includes("pack_vpk"));
  dirty = false;
  sent.length = 0;
  await editCall("pack_vpk", { output: "x_dir.vpk", onlyEdits: false });
  assert.deepEqual(sent.slice(-2), ["pack_unplayed", "pack_vpk"]);
});

test("every place that packs the mod goes through editCall", () => {
  const src = new URL("../src/", import.meta.url);
  const packs = [];
  for (const file of readdirSync(src, { recursive: true }).filter((f) => /\.tsx?$/.test(f))) {
    const text = readFileSync(new URL(file.replaceAll("\\", "/"), src), "utf8");
    for (const [, by, cmd] of text.matchAll(/\b(\w+)(?:<[^()]*>)?\(\s*"(pack_vpk|test_in_game|export_dmm)"/g)) packs.push([file.replaceAll("\\", "/"), cmd, by]);
  }
  assert.ok(packs.length >= 4, String(packs));
  assert.deepEqual(packs.filter(([, , by]) => by !== "editCall"), []);
});
