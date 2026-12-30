import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync } from "node:fs";
import { rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import { asPicture } from "../src/lib/asPicture.ts";

const root = fileURLToPath(new URL("..", import.meta.url));
const BROWSERS = [process.env.CHROME, "C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"];
const browser = BROWSERS.find((p) => p && existsSync(p));

/** What the page `entry` hands back, drawn by a browser without a window. */
async function drawn(entry) {
  const dir = mkdtempSync(join(tmpdir(), "glass-"));
  const css = { name: "no-css", enforce: "pre", load: (id) => (/\.css$/.test(id) ? "" : undefined) };
  const { output } = await build({
    root, configFile: false, logLevel: "error", publicDir: false, plugins: [css], esbuild: { jsx: "automatic" }, worker: { format: "es" },
    build: { write: false, minify: false, modulePreload: false, rollupOptions: { input: entry, output: { entryFileNames: "page.js", inlineDynamicImports: true } } },
  });
  const files = new Map(output.map((f) => ["/" + f.fileName, f.type === "chunk" ? f.code : f.source]));
  files.set("/", `<!doctype html><style>div{width:400px;height:400px}</style><body><script type="module" src="/page.js"></script>`);
  let child, server, late;
  try {
    return await new Promise((ok, no) => {
      server = createServer(async (q, r) => {
        if (q.method === "POST") {
          const all = [];
          for await (const part of q) all.push(part);
          r.end();
          return ok(JSON.parse(Buffer.concat(all)));
        }
        const file = files.get(q.url);
        r.writeHead(file == null ? 404 : 200, { "content-type": q.url === "/" ? "text/html" : "text/javascript" }).end(file);
      }).listen(0, "127.0.0.1", () => {
        child = spawn(browser, ["--headless=new", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--no-first-run", "--remote-debugging-port=0",
          `--user-data-dir=${dir}`, "--window-size=900,900", `http://127.0.0.1:${server.address().port}/`], { stdio: "ignore" });
        child.on("error", no);
      });
      late = setTimeout(() => no(new Error("the page drew nothing in time")), 150_000);
    });
  } finally {
    clearTimeout(late);
    server?.closeAllConnections();
    server?.close();
    if (child && child.exitCode === null) await new Promise((ok) => (child.once("exit", ok), child.kill()));
    // The browser's crash handler may still write there; what is left of a temp folder fails no test.
    await rm(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 200 }).catch(() => {});
  }
}

test("with the shader off, only what the mask names is clear, wherever a model is drawn", { skip: !browser && !process.env.CI && "no browser here" }, async () => {
  const all = await drawn(join(root, "tests-js/glass-page.tsx"));
  assert.equal(all.failed, undefined);
  for (const [where, { wide, solid, clear }] of Object.entries(all)) {
    assert.ok(wide > 20, `${where}: the solid half is there`);
    assert.ok(solid.alpha > 250, `${where}: what is not glass is solid, ${solid.alpha}`);
    assert.ok(clear.alpha < 200, `${where}: glass is seen through, ${clear.alpha}`);
    assert.ok(clear.light > 5, `${where}: and still seen, ${clear.light}`);
  }
});

test("light without cover stays in a saved picture", () => {
  // Two rows of one pixel, the bottom one first: light alone, then half covered.
  assert.deepEqual([...asPicture(new Uint8Array([51, 102, 0, 0, 64, 0, 0, 128]), 1)], [128, 0, 0, 128, 128, 255, 0, 102]);
  assert.deepEqual([...asPicture(new Uint8Array(4), 1)], [0, 0, 0, 0]);
});
