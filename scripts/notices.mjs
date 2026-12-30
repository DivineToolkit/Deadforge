// Writes THIRD-PARTY-NOTICES.txt: `node scripts/notices.mjs`. With --check it only says whether the file is current,
// with --build (before a release build) a failure keeps the file as it is.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const HAND = join(ROOT, "scripts/notices");
const OUT = join(ROOT, "THIRD-PARTY-NOTICES.txt");
const OWN = "Apache-2.0";
const RULE = "=".repeat(80);

const clean = (t) => t.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(/[ \t\f]+$/gm, "").replace(/^\n+|\n+$/g, "");
const sameText = (t) => t.replace(/\s+/g, " ").trim();
const covers = (key, name) => (key.endsWith("*") ? name.startsWith(key.slice(0, -1)) : key === name);

/** Each package with its notes and licence texts. Fails on a package without a text, and on a hand entry nothing uses. */
export function collect(packages, hand, handText) {
  const wrong = [];
  const used = new Set();
  const own = (p) => (p.license === OWN ? [] : [`${p.name}: its licence is not set to ${OWN}`]);
  packages.filter((p) => p.own).forEach((p) => wrong.push(...own(p)));
  const others = packages.filter((p) => !p.own);
  const out = others.map((p) => {
    const key = Object.keys(hand.packages).find((k) => covers(k, p.name));
    const entry = key ? hand.packages[key] : {};
    if (key) used.add(key);
    const texts = [...p.texts, ...(entry.files ?? []).map((f) => p.read(f)), ...(entry.texts ?? []).map(handText)];
    if (entry.like) texts.push(...(others.find((x) => x.name === entry.like)?.texts ?? []));
    if (!texts.length) wrong.push(`${p.name} ${p.version}: no licence file, and no entry in scripts/notices/hand.json`);
    if (!p.license) wrong.push(`${p.name} ${p.version}: names no licence`);
    return { ...p, note: entry.note, texts: texts.map(clean) };
  });
  for (const k of Object.keys(hand.packages)) if (!used.has(k)) wrong.push(`${k}: in scripts/notices/hand.json, but not part of the app`);
  if (wrong.length) throw new Error(wrong.join("\n"));
  return out;
}

export function render(intro, packages, parts) {
  const lines = [clean(intro), "", RULE, "Software in Deadforge", RULE, ""];
  const texts = new Map();
  const add = (user, text) => {
    const key = sameText(text);
    if (!texts.has(key)) texts.set(key, { text, users: [] });
    const { users } = texts.get(key);
    if (!users.includes(user)) users.push(user);
  };
  for (const p of packages) {
    lines.push(`${p.name} ${p.version}: ${p.license}. ${p.url}`);
    if (p.note) lines.push(`    ${p.note}`);
    for (const t of p.texts) add(`${p.name} ${p.version}`, t);
  }
  for (const part of parts) {
    lines.push(part.title);
    for (const t of part.texts) add(part.title, clean(t));
  }
  for (const { text, users } of texts.values()) lines.push("", RULE, `For ${users.join(", ")}:`, RULE, "", text);
  return lines.join("\n") + "\n";
}

const licenceFiles = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(f.name) && !f.name.endsWith(".spdx"))
    .map((f) => f.name)
    .sort()
    .map((f) => readFileSync(join(dir, f), "utf8"));

const byName = (a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1);

/** The crates linked into the app, and the app's and toolkit's own. */
function crates() {
  const cargo = (...a) => execFileSync("cargo", a, { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] });
  const target = "x86_64-pc-windows-msvc";
  const meta = JSON.parse(cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", target));
  const tree = cargo("tree", "--locked", "-p", "deadlock-tool", "-e", "no-proc-macro,normal", "--target", target, "--prefix", "none", "--format", "{p}", "--features", "tauri/custom-protocol");
  const linked = new Set(tree.split(/\r?\n/).map((l) => l.split(" ").slice(0, 2).join(" ").trim()).filter(Boolean));
  return meta.packages
    .filter((p) => linked.has(`${p.name} v${p.version}`) || meta.workspace_members.includes(p.id))
    .map((p) => {
      const dir = dirname(p.manifest_path);
      const own = p.source === null;
      const url = p.source?.startsWith("registry") ? `https://crates.io/crates/${p.name}/${p.version}` : (p.repository ?? "");
      return { name: p.name, version: p.version, license: p.license, url, own, dir, texts: own ? [] : licenceFiles(dir), read: (f) => readFileSync(join(dir, f), "utf8") };
    })
    .sort(byName);
}

/** The npm packages built into the page: the app's dependencies and theirs. */
function npm() {
  const found = new Map();
  const visit = (name, from) => {
    let at = from;
    while (!existsSync(join(at, "node_modules", name, "package.json"))) {
      if (dirname(at) === at) throw new Error(`${name}: not installed`);
      at = dirname(at);
    }
    const dir = realpathSync(join(at, "node_modules", name));
    if (found.has(dir)) return;
    const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    found.set(dir, { name, version: p.version, license: p.license, url: `https://www.npmjs.com/package/${name}/v/${p.version}`, texts: licenceFiles(dir), read: (f) => readFileSync(join(dir, f), "utf8") });
    for (const d of Object.keys(p.dependencies ?? {})) visit(d, dir);
  };
  const app = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8"));
  for (const d of Object.keys(app.dependencies)) visit(d, ROOT);
  return [{ name: `${app.name} (package.json)`, version: app.version, license: app.license, own: true }, ...[...found.values()].sort(byName)];
}

/** The line that says what this copy was built from; `commit` is the toolkit's, null outside a git checkout. */
export const builtFrom = (version, toolkit, commit) => {
  const head = `This copy is Deadforge v${version}, built with deadlock-toolkit v${toolkit}`;
  return commit
    ? `${head}: commit ${commit}.`
    : `${head}. It was built outside a git checkout, so the toolkit commit is not recorded here: use the toolkit's tag v${toolkit}.`;
};

/** `text` without the toolkit commit, which changes while the rest does not. */
export const uncommitted = (text) => text.replace(/^(This copy is Deadforge v[\w.-]*\w, built with deadlock-toolkit v[\w.-]*\w).*$/m, "$1");

function headOf(dir) {
  if (!dir || !existsSync(join(dir, ".git"))) return null;
  try {
    return execFileSync("git", ["-C", dir, "rev-parse", "HEAD"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return null;
  }
}

export function notices() {
  const handText = (f) => readFileSync(join(HAND, f), "utf8");
  const hand = JSON.parse(handText("hand.json"));
  const all = [...crates(), ...npm()];
  const toolkit = all.find((p) => p.own && p.dir && relative(ROOT, p.dir).startsWith(".."));
  const { version } = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8"));
  const intro = handText("intro.txt")
    .replace("{built-from}", builtFrom(version, toolkit?.version, headOf(toolkit && resolve(toolkit.dir, "../.."))))
    .replaceAll("{app-tag}", `v${version}`)
    .replaceAll("{toolkit-tag}", `v${toolkit?.version}`);
  // What the own crates of other folders ask to pass on.
  const passed = [...new Set(all.filter((p) => p.own && p.dir).map((p) => resolve(p.dir, "../../NOTICE")))].filter(existsSync);
  const parts = hand.parts.map((p) => ({ title: p.title, texts: p.texts.map(handText) }));
  parts.push(...passed.map((f) => ({ title: "deadlock-toolkit (Apache-2.0, https://github.com/DivineToolkit/deadlock-toolkit)", texts: [readFileSync(f, "utf8")] })));
  return render(intro, collect(all, hand, handText), parts);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const text = notices();
    if (!process.argv.includes("--check")) writeFileSync(OUT, text);
    else if (!existsSync(OUT) || uncommitted(clean(readFileSync(OUT, "utf8"))) !== uncommitted(clean(text))) {
      console.error("THIRD-PARTY-NOTICES.txt is out of date: run `node scripts/notices.mjs`.");
      process.exit(1);
    }
  } catch (e) {
    if (!process.argv.includes("--build")) throw e;
    console.warn(`THIRD-PARTY-NOTICES.txt was not written again: ${e.message}`);
  }
}
