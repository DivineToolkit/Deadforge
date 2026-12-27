import test from "node:test";
import assert from "node:assert/strict";

const sent = [];
globalThis.window = { __TAURI_INTERNALS__: { invoke: async (cmd, args) => (sent.push([cmd, args]), "http://df.localhost/mod?v=1") } };
const asked = [];
globalThis.Image = class {
  set src(url) {
    asked.push(url);
    queueMicrotask(() => (url.includes("bad") ? this.onerror() : this.onload()));
  }
};
const { loaded, pictureUrl } = await import("../src/lib/picture.ts");

test("a picture's address comes from the backend", async () => {
  assert.equal(await pictureUrl("a.vtex_c", 96), "http://df.localhost/mod?v=1");
  assert.deepEqual(sent, [["picture_url", { path: "a.vtex_c", max: 96, opaque: false }]]);
});

test("a picture is waited for, and one that is not there fails", async () => {
  assert.equal(await loaded("http://df.localhost/ok"), "http://df.localhost/ok");
  await assert.rejects(loaded("http://df.localhost/bad"));
  assert.equal(asked.length, 2);
});

test("what the page already has is not asked for", async () => {
  asked.length = 0;
  assert.equal(await loaded(""), "");
  assert.equal(await loaded("data:image/png;base64,AA=="), "data:image/png;base64,AA==");
  assert.equal(asked.length, 0);
});
