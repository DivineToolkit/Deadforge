// Writes src/lib/commands.gen.ts, the types of the backend's commands, from the Rust sources: `node scripts/commands.mjs`.
// With --check it only says whether the file is current.
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "src/lib/commands.gen.ts");
const APP = "app";

/** Types and `with` modules that write themselves in their own way; an entry nothing uses is refused. */
export const HAND = {
  "dl_effect_edit::op::PartData": "string",
  "dl_effect_edit::op::WholeFile": "string",
  "dl_effect_edit::op::list_key": "string",
};

const fail = (at, why) => {
  throw new Error(`${at.file}:${at.line}: ${why}`);
};

// ---- Reading Rust

const TOKEN = /\s+|\/\/[^\n]*|(b?r(#*)"[\s\S]*?"\2)|(b?c?"(?:[^"\\]|\\[\s\S])*")|(b?'(?:[^'\\\n]|\\(?:x[0-9a-fA-F]{2}|u\{[^}]*\}|.))')|('[A-Za-z_]\w*)|((?:r#)?[\p{L}_][\p{L}\p{N}_]*)|(\d(?:\w|\.(?=\d))*)|(::|->|=>|\S)/uy;

function lex(text, file) {
  const out = [];
  let line = 1;
  const pass = (s) => (line += s.split("\n").length - 1);
  for (let i = 0; i < text.length; ) {
    if (text.startsWith("/*", i)) {
      const from = i;
      let depth = 0;
      do {
        if (i >= text.length) fail({ file, line }, "a comment without an end");
        const step = { "/*": 1, "*/": -1 }[text.slice(i, i + 2)] ?? 0;
        depth += step;
        i += step ? 2 : 1;
      } while (depth);
      pass(text.slice(from, i));
      continue;
    }
    TOKEN.lastIndex = i;
    const m = text.match(TOKEN);
    if (!m) fail({ file, line }, "cannot be read");
    const [all, raw, , str, chr, life, id, num, punct] = m;
    const add = (k, v) => out.push({ k, v, file, line });
    if (raw) add("str", raw.replace(/^b?r#*"/, "").replace(/"#*$/, ""));
    else if (str) add("str", str.slice(str.indexOf('"') + 1, -1));
    else if (chr) add("char", chr);
    else if (life) add("life", life);
    else if (id) add("id", id.replace(/^r#/, ""));
    else if (num) add("num", num);
    else if (punct) add("p", punct);
    pass(all);
    i += all.length;
  }
  return out;
}

const OPEN = { "(": ")", "[": "]", "{": "}" };
const CLOSED = new Set([")", "]", "}"]);

class Reader {
  constructor(tokens, { file, line }) {
    this.t = tokens;
    this.i = 0;
    this.end = { k: "end", v: "", file, line: tokens.at(-1)?.line ?? line };
  }
  get now() {
    return this.peek(0);
  }
  peek(n = 1) {
    return this.t[this.i + n] ?? this.end;
  }
  get at() {
    return { file: this.now.file, line: this.now.line };
  }
  is(v) {
    return this.now.v === v && this.now.k !== "str" && this.now.k !== "char";
  }
  eat(v) {
    return this.is(v) && !!++this.i;
  }
  want(v) {
    if (!this.eat(v)) fail(this.now, `expected ${v}, found ${this.now.v || "the end"}`);
  }
  name() {
    if (this.now.k !== "id") fail(this.now, `expected a name, found ${this.now.v || "the end"}`);
    return this.t[this.i++].v;
  }
  get done() {
    return this.i >= this.t.length;
  }
  get opens() {
    return this.now.k === "p" && !!OPEN[this.now.v];
  }
  /** The tokens inside the bracket that starts here. */
  group() {
    const from = this.i;
    if (!this.opens) fail(this.now, `expected a bracket, found ${this.now.v || "the end"}`);
    const stack = [];
    do {
      if (this.done) fail(this.t[from], "a bracket without an end");
      const { k, v } = this.t[this.i++];
      if (k !== "p") continue;
      if (OPEN[v]) stack.push(OPEN[v]);
      else if (CLOSED.has(v) && stack.pop() !== v) fail(this.t[this.i - 1], `${v} closes nothing`);
    } while (stack.length);
    return new Reader(this.t.slice(from + 1, this.i - 1), this.t[from]);
  }
  /** Goes past the angle brackets that start here; the types and numbers they name. */
  generics() {
    const names = [];
    if (!this.eat("<")) return names;
    for (let depth = 1, first = true; depth; ) {
      if (this.done) fail(this.now, "a < without an end");
      if (first && depth === 1 && this.now.k === "id") names.push(this.is("const") ? this.peek().v : this.now.v);
      first = false;
      if (this.opens) {
        this.group();
        continue;
      }
      const { v } = this.t[this.i++];
      if (v === "<") depth++;
      else if (v === ">") depth--;
      else if (v === "," && depth === 1) first = true;
    }
    return names;
  }
  /** Skips to one of `ends` outside of brackets. */
  until(...ends) {
    while (!this.done && !ends.some((e) => this.is(e))) {
      if (this.opens) this.group();
      else this.i++;
    }
  }
}

function attributes(r) {
  const out = [];
  while (r.is("#")) {
    r.i++;
    const inner = r.eat("!");
    const at = r.at;
    const g = r.group();
    if (inner) continue;
    const path = [g.name()];
    while (g.eat("::")) path.push(g.name());
    out.push({ path: path.join("::"), g, text: g.t.map((t) => t.v).join(""), ...at });
  }
  return out;
}

/** `a, b = "x", c(d = "y")` as entries. */
function metas(r) {
  const out = [];
  while (!r.done) {
    const m = { ...r.at, name: r.name() };
    if (r.eat("=")) m.value = r.t[r.i++]?.v;
    else if (r.is("(")) m.list = metas(r.group());
    out.push(m);
    if (!r.done) r.want(",");
  }
  return out;
}

const inside = (attr) => new Reader(attr.g.t.slice(attr.path.split("::").length * 2 - 1), attr);
const onlyInTests = (attrs) => attrs.some((a) => a.text === "cfg(test)");
const derives = (attrs) => attrs.filter((a) => a.path === "derive").flatMap((a) => a.g.t.filter((t) => t.k === "id").map((t) => t.v));

function serde(attrs) {
  const out = [];
  for (const a of attrs) {
    if (a.path === "cfg_attr" && a.g.t.some((t) => ["serde", "Serialize", "Deserialize"].includes(t.v))) fail(a, "serde behind a cfg_attr");
    if (a.path === "serde") out.push(...metas(inside(a).group()));
  }
  return out;
}

function visibility(r) {
  if (r.eat("pub") && r.is("(")) r.group();
}

function type(r) {
  const at = r.at;
  if (r.eat("&")) {
    if (r.now.k === "life") r.i++;
    r.eat("mut");
    return type(r);
  }
  if (r.is("(")) {
    const g = r.group();
    const items = [];
    let comma = false;
    while (!g.done) {
      items.push(type(g));
      comma = g.eat(",");
      if (!comma && !g.done) fail(g.now, `expected , found ${g.now.v}`);
    }
    return items.length === 1 && !comma ? items[0] : { k: "tuple", items, ...at };
  }
  if (r.is("[")) {
    const g = r.group();
    const of = type(g);
    if (!g.eat(";")) return { k: "list", of, ...at };
    const n = g.t.length - g.i === 1 && g.now.k === "num" ? parseInt(g.now.v.replaceAll("_", "")) : NaN;
    return { k: "array", of, n, ...at };
  }
  if (["dyn", "impl", "fn", "for", "unsafe", "extern"].some((w) => r.is(w)) || (r.now.k !== "id" && !r.is("::"))) {
    const from = r.i;
    r.until(",", ">", ";", "=");
    return { k: "other", text: r.t.slice(from, r.i).map((t) => t.v).join(" "), ...at };
  }
  r.eat("::");
  const path = [];
  let args = [];
  do {
    path.push(r.name());
    if (r.is("::") && r.peek().v === "<") r.i++;
    if (r.eat("<")) {
      args = [];
      while (!r.eat(">")) {
        if (r.now.k === "life") r.i++;
        else args.push(type(r));
        if (!r.is(">")) r.want(",");
      }
    }
  } while (r.eat("::"));
  return { k: "path", path, args, ...at };
}

function fields(r, named) {
  const out = [];
  while (!r.done) {
    const attrs = attributes(r);
    visibility(r);
    const at = r.at;
    const name = named ? r.name() : String(out.length);
    if (named) r.want(":");
    const field = { name, type: type(r), attrs, ...at };
    if (!onlyInTests(attrs)) out.push(field);
    if (!r.done) r.want(",");
  }
  return out;
}

/** The body of a struct or variant. */
function body(r) {
  if (r.is("{")) return { shape: "named", fields: fields(r.group(), true) };
  if (r.is("(")) return { shape: "tuple", fields: fields(r.group(), false) };
  return { shape: "unit", fields: [] };
}

function variants(r) {
  const out = [];
  while (!r.done) {
    const attrs = attributes(r);
    const v = { ...r.at, name: r.name(), attrs, ...body(r) };
    if (r.eat("=")) r.until(",");
    if (!onlyInTests(attrs)) out.push(v);
    if (!r.done) r.want(",");
  }
  return out;
}

function useTree(r, prefix, module) {
  const path = [...prefix];
  do {
    if (r.eat("*")) return void module.globs.push(path);
    if (r.is("{")) {
      const g = r.group();
      while (!g.done) {
        useTree(g, path, module);
        if (!g.done) g.want(",");
      }
      return;
    }
    path.push(r.name());
  } while (r.eat("::"));
  if (path.at(-1) === "self") path.pop();
  module.uses.set(r.eat("as") ? r.name() : path.at(-1), path);
}

/** Reads the head of a command, from its name on. */
function command(r, attr, module) {
  const at = r.at;
  const name = r.name();
  let snake = false;
  const options = inside(attr);
  for (const m of options.done ? [] : metas(options.group())) {
    if (m.name === "rename_all" && ["snake_case", "camelCase"].includes(m.value)) snake = m.value === "snake_case";
    else if (m.name !== "async" && m.name !== "root") fail(m, `${name}: #[tauri::command(${m.name})] is not known here`);
  }
  r.generics();
  const g = r.group();
  const args = [];
  while (!g.done) {
    attributes(g);
    g.eat("mut");
    const argAt = g.at;
    if (g.now.k !== "id" || g.peek().v !== ":") fail(g.now, `${name}: an argument that is not a plain name`);
    const arg = g.name();
    g.want(":");
    args.push({ name: arg, type: type(g), ...argAt });
    if (!g.done) g.want(",");
  }
  const reply = r.eat("->") ? type(r) : { k: "tuple", items: [], ...at };
  r.until("{");
  const raw = r.group().t.some((t, i, all) => t.v === "InvokeBody" && all[i + 2]?.v === "Raw");
  module.commands.set(name, { name, args, reply, snake, raw, module, ...at });
}

/** The lists of commands a function hands to the app. */
function handlers(r, module) {
  r.t.forEach((t, i) => {
    if (t.k !== "id" || t.v !== "generate_handler" || r.t[i + 1]?.v !== "!") return;
    const list = new Reader(r.t.slice(i + 2), t).group();
    while (!list.done) {
      const at = list.at;
      if (attributes(list).length) fail(at, "a command that is only sometimes there");
      module.crate.handlers.push({ path: type(list).path, module, ...at });
      if (!list.done) list.want(",");
    }
  });
}

const newModule = (path, parent) => {
  const m = { path, parent, items: new Map(), mods: new Map(), uses: new Map(), globs: [], commands: new Map(), handlers: [] };
  m.crate = parent?.crate ?? m;
  return m;
};

function items(r, module, open) {
  while (!r.done) {
    const attrs = attributes(r);
    if (r.done) break;
    if (r.eat(";")) continue;
    const skip = onlyInTests(attrs);
    visibility(r);
    const start = r.at;
    if (r.now.k === "id" && (r.peek().v === "!" || (r.peek().v === "::" && !r.is("use")))) {
      r.until("!");
      r.want("!");
      if (r.now.k === "id") r.i++;
      r.group();
      continue;
    }
    for (;;) {
      if (r.is("async") || r.is("unsafe") || (r.is("const") && ["fn", "unsafe", "async", "extern"].includes(r.peek().v))) r.i++;
      else if (r.is("extern") && r.peek().k === "str" && r.peek(2).v === "fn") r.i += 2;
      else break;
    }
    if (r.eat("mod")) {
      const name = r.name();
      const sub = newModule([...module.path, name], module);
      const inline = r.is("{") ? r.group() : r.want(";");
      if (skip) continue;
      module.mods.set(name, sub);
      if (attrs.some((a) => a.path === "path")) fail(start, "a module with a path of its own");
      if (inline) items(inline, sub, open);
      else open(sub, start);
    } else if (r.eat("use")) {
      r.eat("::");
      if (skip) r.until(";");
      else useTree(r, [], module);
      r.want(";");
    } else if (r.is("struct") || r.is("enum")) {
      const kind = r.name();
      const item = { ...r.at, kind, name: r.name(), module, attrs };
      item.generics = r.generics();
      if (r.is("where")) r.until("{", ";");
      if (kind === "enum") item.variants = variants(r.group());
      else Object.assign(item, body(r));
      if (kind === "struct" && item.shape !== "named") {
        r.until(";");
        r.want(";");
      }
      if (!skip) module.items.set(item.name, item);
    } else if (r.eat("type")) {
      const item = { ...r.at, kind: "alias", name: r.name(), module };
      item.generics = r.generics();
      r.want("=");
      // Read when it is used: most are private.
      const from = r.i;
      r.until(";");
      const own = r.t.slice(from, r.i);
      item.type = () => type(new Reader(own, start));
      r.want(";");
      if (!skip) module.items.set(item.name, item);
    } else if (r.eat("fn")) {
      const attr = attrs.find((a) => a.path === "tauri::command" || a.path === "command");
      if (attr && !skip) {
        const from = r.i;
        command(r, attr, module);
        r.i = from;
      }
      r.until("{", ";");
      if (r.is("{")) {
        const inner = r.group();
        if (!skip) handlers(inner, module);
      }
    } else if (r.is("const") || r.is("static") || (r.is("extern") && r.peek().v === "crate")) {
      r.until(";");
      r.want(";");
    } else if (["impl", "trait", "union", "extern"].some((w) => r.is(w))) {
      r.until("{", ";");
      if (r.is("{")) r.group();
    } else fail(start, `cannot read what starts with ${r.now.v}`);
  }
}

/** One crate, from its root file on. `read` gives the text of a file, or null. */
export function crate(name, root, read) {
  const top = newModule([name], null);
  const load = (file, module, dir) => {
    const text = read(file);
    if (text === null) throw new Error(`${file}: not there`);
    items(new Reader(lex(text.replace(/^\uFEFF/, ""), file), { file, line: 1 }), module, (sub, at) => {
      const mod = sub.path.slice(module.path.length).join("/");
      const here = [`${dir}/${mod}.rs`, `${dir}/${mod}/mod.rs`].find((f) => read(f) !== null);
      if (!here) fail(at, `the file of the module ${sub.path.at(-1)} is not there`);
      load(here, sub, `${dir}/${mod}`);
    });
  };
  load(root, top, dirname(root));
  return top;
}

// ---- What a name means

/** The item, module or command a path leads to; `outside` for one of a crate that is not read here. */
function find(path, module, crates, seen = new Set()) {
  const step = `${module.path.join("::")}>${path.join("::")}`;
  if (seen.has(step)) return null;
  seen.add(step);
  const [first, ...rest] = path;
  if (first === "crate") return within(module.crate, rest, crates, seen);
  if (first === "self") return within(module, rest, crates, seen);
  if (first === "super") return module.parent && within(module.parent, rest, crates, seen);
  const own = member(module, first, rest, crates, seen);
  if (own) return own;
  return crates.has(first) ? within(crates.get(first)(), rest, crates, seen) : null;
}

const within = (module, [name, ...rest], crates, seen) => (name === undefined ? { module } : name === "super" ? module.parent && within(module.parent, rest, crates, seen) : member(module, name, rest, crates, seen));

function member(module, name, rest, crates, seen) {
  if (!rest.length && module.items.has(name)) return { item: module.items.get(name) };
  if (!rest.length && module.commands.has(name)) return { command: module.commands.get(name) };
  if (module.mods.has(name)) return within(module.mods.get(name), rest, crates, seen);
  if (module.uses.has(name)) {
    const to = module.uses.get(name);
    const got = find([...to, ...rest], module, crates, seen);
    if (got) return got;
    const ours = ["crate", "self", "super"].includes(to[0]) || crates.has(to[0]) || module.mods.has(to[0]);
    return ours ? null : { outside: [...to, ...rest].join("::") };
  }
  for (const g of module.globs) {
    const got = find([...g, name, ...rest], module, crates, seen);
    if (got) return got;
  }
  return null;
}

// ---- Writing TypeScript

const PLAIN = { bool: "boolean", char: "string", str: "string", f32: "number", f64: "number" };
for (const n of ["8", "16", "32", "64", "128", "size"]) PLAIN[`u${n}`] = PLAIN[`i${n}`] = "number";
const PRELUDE = { String: "std::string::String", Vec: "std::vec::Vec", Option: "std::option::Option", Box: "std::boxed::Box", Result: "std::result::Result" };
const TEXT = new Set(["std::string::String", "std::path::PathBuf", "std::path::Path"]);
const SAME = new Set(["std::boxed::Box", "std::sync::Arc", "std::rc::Rc", "std::borrow::Cow"]);
const LIST = new Set(["std::vec::Vec", "std::collections::VecDeque", "std::collections::BTreeSet", "std::collections::HashSet"]);
const MAP = new Set(["std::collections::BTreeMap", "std::collections::HashMap"]);
const REQUEST = "tauri::ipc::Request";
/** Arguments the page does not send. */
const GIVEN = new Set(["tauri::State", "tauri::AppHandle", "tauri::Window", "tauri::WebviewWindow", "tauri::Webview", REQUEST]);
/** Names the written file needs for itself. */
const TAKEN = new Set(["Commands", "Record", "Partial", "ArrayBuffer", "Uint8Array", "RawBody"]);

const quoted = (s) => JSON.stringify(s);
const key = (s) => (/^[A-Za-z_$][\w$]*$/.test(s) ? s : quoted(s));
const upper = (s) => s.slice(0, 1).toUpperCase() + s.slice(1);
const lower = (s) => s.slice(0, 1).toLowerCase() + s.slice(1);
const pascal = (s) => s.split("_").map(upper).join("");
const snaked = (s) => s.replace(/(?!^)[A-Z]/g, "_$&").toLowerCase();

/** For fields, and for variants. */
const CASES = {
  lowercase: [(f) => f, (v) => v.toLowerCase()],
  UPPERCASE: [(f) => f.toUpperCase(), (v) => v.toUpperCase()],
  PascalCase: [pascal, (v) => v],
  camelCase: [(f) => lower(pascal(f)), lower],
  snake_case: [(f) => f, snaked],
  SCREAMING_SNAKE_CASE: [(f) => f.toUpperCase(), (v) => snaked(v).toUpperCase()],
  "kebab-case": [(f) => f.replaceAll("_", "-"), (v) => snaked(v).replaceAll("_", "-")],
  "SCREAMING-KEBAB-CASE": [(f) => f.toUpperCase().replaceAll("_", "-"), (v) => snaked(v).toUpperCase().replaceAll("_", "-")],
};

/** `s` cut at each `mark` outside of brackets and texts. */
function split(s, mark) {
  const out = [""];
  let depth = 0;
  for (const [m] of s.matchAll(/"(?:[^"\\]|\\.)*"|[\s\S]/g)) {
    if ("({[<".includes(m)) depth++;
    else if (")}]>".includes(m)) depth--;
    if (!depth && m === mark) out.push("");
    else out[out.length - 1] += m;
  }
  return out.map((p) => p.trim());
}
const loose = (s, mark) => split(s, mark).length > 1;
const list = (s) => (loose(s, "|") || loose(s, "&") ? `(${s})[]` : `${s}[]`);
const both = (parts) => (parts.length === 1 ? parts[0] : parts.map((s) => (loose(s, "|") ? `(${s})` : s)).join(" & "));
const orNull = (s) => (s === "unknown" || split(s, "|").includes("null") ? s : `${s} | null`);
const object = (props) => (props.length ? `{ ${props.join("; ")} }` : "{}");

/** Long types over several lines, so that a change shows as one line. */
function lines(s) {
  if (s.length < 100) return s;
  if (loose(s, "|")) return split(s, "|").map((p) => `\n  | ${p}`).join("");
  if (!s.startsWith("{ ")) return s;
  const [first, ...rest] = split(s, "&");
  return [`{\n${split(first.slice(2, -2), ";").map((p) => `  ${p};\n`).join("")}}`, ...rest].join(" & ");
}

/** The serde attributes named in `known`, for one direction; any other is refused. */
function settings(attrs, known, dir, what) {
  const out = {};
  for (const m of serde(attrs)) {
    if (!known.includes(m.name)) fail(m, `${what}: serde(${m.name}) is not known here`);
    if (m.list) {
      if (!m.name.startsWith("rename")) fail(m, `${what}: serde(${m.name}(...)) is not known here`);
      const way = m.list.find((x) => x.name === (dir === "out" ? "serialize" : "deserialize"));
      if (way) out[m.name] = way.value;
    } else out[m.name] = m.value ?? true;
    if (m.name.startsWith("rename_all") && out[m.name] && !CASES[out[m.name]]) fail(m, `${what}: the case ${out[m.name]} is not known here`);
  }
  out.gone = out.skip || out[dir === "out" ? "skip_serializing" : "skip_deserializing"];
  return out;
}

const ANY = ["crate", "bound", "deny_unknown_fields", "expecting", "rename", "rename_all", "tag"];
const STRUCT = [...ANY, "default", "transparent"];
const ENUM = [...ANY, "rename_all_fields", "content", "untagged"];
const SKIPS = ["skip", "skip_serializing", "skip_deserializing"];
const FIELD = [...SKIPS, "rename", "alias", "default", "flatten", "skip_serializing_if", "with", "borrow", "bound"];
const PLACE = ["borrow", "bound"];
const VARIANT = [...SKIPS, "rename", "alias", "rename_all", "untagged"];

/** The text of the generated file for `crates` (by name, a function that gives each; the app's is `app`), and what it covers. */
export function generate(crates, hand = {}) {
  const app = crates.get(APP)();
  const known = new Map();
  const queue = [];
  const usedHand = new Set();
  const unknowns = [];

  const byHand = (id) => (Object.hasOwn(hand, id) ? (usedHand.add(id), hand[id]) : null);
  const idOf = (item) => [...item.module.path, item.name].join("::");
  const always = (attrs, what) => {
    const cfg = attrs.find((a) => a.path === "cfg");
    if (cfg) fail(cfg, `${what} is only sometimes there`);
  };

  /** A mark for the type, replaced by its name once all names are known. */
  function ref(item, dir) {
    const id = idOf(item);
    if (!known.has(id)) known.set(id, { id, item });
    const entry = known.get(id);
    if (!(dir in entry)) {
      entry[dir] = "";
      queue.push([entry, dir]);
    }
    return `«${id}/${dir}»`;
  }

  function meaning(t, module) {
    if (t.k !== "path") return {};
    const [name] = t.path;
    if (t.path.length === 1 && module.own?.includes(name)) return { param: name };
    return find(t.path, module, crates) ?? { outside: t.path.length === 1 ? (PRELUDE[name] ?? name) : t.path.join("::") };
  }

  function convert(t, module, dir) {
    if (t.k === "tuple") return t.items.length ? `[${t.items.map((x) => convert(x, module, dir)).join(", ")}]` : "null";
    if (t.k === "list") return list(convert(t.of, module, dir));
    if (t.k === "array") {
      const of = convert(t.of, module, dir);
      return t.n <= 16 ? `[${Array(t.n).fill(of).join(", ")}]` : list(of);
    }
    if (t.k !== "path") fail(t, `the type ${t.text} is not known here`);
    const { item, outside, param } = meaning(t, module);
    if (param) return param;
    if (item) {
      const own = byHand(idOf(item));
      if (own) return own;
      if (item.kind === "alias") return item.generics.length ? fail(t, `${item.name} is another name with types of its own`) : convert(item.type(), item.module, dir);
      if (item.generics.length !== t.args.length) fail(t, `${item.name} takes ${item.generics.length} types, not ${t.args.length}`);
      return ref(item, dir) + (t.args.length ? `<${t.args.map((a) => convert(a, module, dir)).join(", ")}>` : "");
    }
    if (!outside) fail(t, `${t.path.join("::")} is not a type`);
    if (Object.hasOwn(PLAIN, outside)) return PLAIN[outside];
    if (TEXT.has(outside)) return "string";
    const arg = (i) => (t.args[i] ? convert(t.args[i], module, dir) : fail(t, `${t.path.join("::")} without its types`));
    if (SAME.has(outside)) return arg(0);
    if (outside === "std::option::Option") return orNull(arg(0));
    if (LIST.has(outside)) return list(arg(0));
    if (MAP.has(outside)) {
      const k = arg(0);
      if (k === "string" || k === "number") return `Record<string, ${arg(1)}>`;
      const names = meaning(t.args[0], module).item;
      if (names?.kind !== "enum" || names.variants.some((v) => v.shape !== "unit") || serde(names.attrs).some((m) => ["tag", "untagged"].includes(m.name))) fail(t, "a map whose keys are not text");
      return `Partial<Record<${k}, ${arg(1)}>>`;
    }
    if (outside === "serde_json::Value") {
      unknowns.push(`${t.file}:${t.line}: any JSON`);
      return "unknown";
    }
    fail(t, `the type ${outside} is not known here`);
  }

  const isOption = (t, module) => meaning(t, module).outside === "std::option::Option";

  /** The properties of named fields, and the types flattened into them. */
  function members(fs, module, dir, { rename, optional, what }) {
    const props = [];
    const flat = [];
    for (const f of fs) {
      const at = `${what}.${f.name}`;
      always(f.attrs, at);
      const s = settings(f.attrs, FIELD, dir, at);
      if (s.gone) continue;
      const option = !s.with && isOption(f.type, module);
      if (s.flatten) {
        const t = convert(option ? f.type.args[0] : f.type, module, dir);
        if (!t.startsWith("«") && !module.own?.includes(t)) fail(f, `${at}: flattens something that is no struct or enum`);
        flat.push(option ? `${t} | {}` : t);
        continue;
      }
      let t;
      if (s.with) {
        const id = find(s.with.split("::"), module, crates)?.module?.path.join("::") ?? s.with;
        t = byHand(id) ?? fail(f, `${at} is written by ${id}: it needs an entry by hand`);
      } else if (dir === "out" && option && s.skip_serializing_if === "Option::is_none") t = convert(f.type.args[0], module, dir);
      else t = convert(f.type, module, dir);
      const open = dir === "out" ? s.skip_serializing_if : s.default || optional || option;
      props.push(`${key(s.rename ?? (rename ? CASES[rename][0](f.name) : f.name))}${open ? "?" : ""}: ${t}`);
    }
    return { props, flat };
  }

  const joined = ({ props, flat }) => both([...(props.length || !flat.length ? [object(props)] : []), ...flat]);

  function tuple(fs, module, dir, what) {
    const types = fs.map((f) => {
      always(f.attrs, `${what}.${f.name}`);
      settings(f.attrs, PLACE, dir, `${what}.${f.name}`);
      return convert(f.type, module, dir);
    });
    return types.length === 1 ? types[0] : `[${types.join(", ")}]`;
  }

  function structure({ name, module, attrs, shape, fields: fs }, dir) {
    const s = settings(attrs, STRUCT, dir, name);
    if (s.transparent) {
      const left = fs.filter((f) => !serde(f.attrs).some((m) => m.name === "skip"));
      return tuple(left, module, dir, name);
    }
    const tag = s.tag ? [`${key(s.tag)}: ${quoted(s.rename ?? name)}`] : [];
    if (shape === "unit") return tag.length ? object(tag) : "null";
    if (shape === "tuple") return tuple(fs, module, dir, name);
    const got = members(fs, module, dir, { rename: s.rename_all, optional: !!s.default, what: name });
    return joined({ props: [...tag, ...got.props], flat: got.flat });
  }

  function choice({ name, module, attrs, variants: all }, dir) {
    const s = settings(attrs, ENUM, dir, name);
    const parts = new Set();
    for (const v of all) {
      const what = `${name}::${v.name}`;
      always(v.attrs, what);
      const own = settings(v.attrs, VARIANT, dir, what);
      if (own.gone) continue;
      const label = own.rename ?? (s.rename_all ? CASES[s.rename_all][1](v.name) : v.name);
      const unit = v.shape === "unit";
      const inner = v.shape === "named" ? members(v.fields, module, dir, { rename: own.rename_all ?? s.rename_all_fields, what }) : null;
      const held = inner ? joined(inner) : unit ? "null" : tuple(v.fields, module, dir, what);
      const mark = s.tag && `${key(s.tag)}: ${quoted(label)}`;
      if (s.untagged || own.untagged) parts.add(held);
      else if (s.tag && s.content) parts.add(object(unit ? [mark] : [mark, `${key(s.content)}: ${held}`]));
      else if (s.tag && inner) parts.add(joined({ props: [mark, ...inner.props], flat: inner.flat }));
      else if (s.tag && v.fields.length > 1) fail(v, `${what}: a tuple cannot carry a tag`);
      else if (s.tag) parts.add(unit ? object([mark]) : both([object([mark]), held]));
      else parts.add(unit ? quoted(label) : object([`${key(label)}: ${held}`]));
    }
    return [...parts].join(" | ") || "never";
  }

  function written(item, dir) {
    const trait = dir === "out" ? "Serialize" : "Deserialize";
    if (!derives(item.attrs).includes(trait)) fail(item, `${item.name} does not derive ${trait}: it needs an entry by hand`);
    const scoped = { ...item, module: { ...item.module, own: item.generics } };
    return item.kind === "struct" ? structure(scoped, dir) : choice(scoped, dir);
  }

  function signature(c) {
    const args = [];
    let raw = false;
    for (const a of c.args) {
      const { outside } = meaning(a.type, c.module);
      if (outside === REQUEST && !c.raw) fail(a, `${c.name} takes the whole request, but not as bytes`);
      raw ||= outside === REQUEST;
      if (GIVEN.has(outside)) continue;
      const name = c.snake ? a.name : lower(a.name.split("_").filter(Boolean).map(upper).join(""));
      args.push(`${key(name)}${isOption(a.type, c.module) ? "?" : ""}: ${convert(a.type, c.module, "in")}`);
    }
    if (raw && args.length) fail(c, `${c.name} takes bytes and arguments`);
    const reply = meaning(c.reply, c.module).outside === "std::result::Result" ? c.reply.args[0] : c.reply;
    const bytes = meaning(reply, c.module).outside === "tauri::ipc::Response";
    return {
      name: c.name,
      args: raw ? "RawBody" : args.length ? object(args) : "Record<string, never>",
      reply: bytes ? "ArrayBuffer" : convert(reply, c.module, "out"),
    };
  }

  const listed = new Map();
  for (const h of app.handlers) {
    const got = find(h.path, h.module, crates)?.command;
    if (!got) fail(h, `${h.path.join("::")} is no #[tauri::command]`);
    if (listed.has(got.name)) fail(h, `the command ${got.name} is there twice`);
    listed.set(got.name, got);
  }
  const every = (m) => [...m.commands.values(), ...[...m.mods.values()].flatMap(every)];
  for (const c of every(app)) if (listed.get(c.name) !== c) fail(c, `the command ${c.name} is not in the app's list`);
  const byName = ([a], [b]) => (a < b ? -1 : a > b ? 1 : 0);
  const commands = [...listed].sort(byName).map(([, c]) => signature(c));

  while (queue.length) {
    const [entry, dir] = queue.pop();
    entry[dir] = written(entry.item, dir);
  }
  const unused = Object.keys(hand).filter((k) => !usedHand.has(k));
  if (unused.length) throw new Error(`${unused.join(", ")}: an entry by hand in scripts/commands.mjs that no command needs`);

  // A type that goes both ways is written twice where the ways differ.
  const REF = /«([^/»]+)\/(in|out)»/g;
  const types = [...known.values()];
  const twice = new Set();
  const differs = (e) => {
    const plain = (s) => s.replace(REF, "«$1»");
    return plain(e.in) !== plain(e.out) || [...e.in.matchAll(REF)].some(([, id]) => twice.has(id));
  };
  const bothWays = types.filter((e) => "in" in e && "out" in e);
  for (let before = -1; before !== twice.size; ) {
    before = twice.size;
    for (const e of bothWays) if (differs(e)) twice.add(e.id);
  }

  const count = new Map();
  for (const { item } of types) count.set(item.name, (count.get(item.name) ?? 0) + 1);
  const names = new Set(TAKEN);
  const rows = [];
  for (const e of types) {
    const { name, module } = e.item;
    e.name = count.get(name) > 1 || TAKEN.has(name) ? pascal(module.path.at(-1)) + name : name;
    const ways = twice.has(e.id) ? [[e.name, e.out], [`${e.name}Arg`, e.in]] : [[e.name, e.out ?? e.in]];
    for (const [n] of ways) {
      if (names.has(n)) fail(e.item, `the name ${n} is there twice`);
      names.add(n);
    }
    rows.push(...ways.map((w) => [...w, e.item.generics]));
  }
  const final = (s) => s.replace(REF, (_, id, dir) => known.get(id).name + (dir === "in" && twice.has(id) ? "Arg" : ""));

  const text = [
    "// Written by scripts/commands.mjs from the Rust sources: do not edit.",
    "// A number that is not finite arrives as null.",
    "",
    "/** Bytes sent as they are; what else is needed goes in headers. */",
    "export type RawBody = ArrayBuffer | Uint8Array | number[];",
    "",
    ...rows.sort(byName).map(([name, s, of]) => `export type ${name}${of.length ? `<${of.join(", ")}>` : ""} = ${lines(final(s))};`.replace("= \n", "=\n")),
    "",
    "export interface Commands {",
    ...commands.map((c) => `  ${c.name}: { args: ${final(c.args)}; reply: ${final(c.reply)} };`),
    "}",
    "",
  ].join("\n");
  return { text, commands: commands.length, types: types.length, twice: twice.size, byHand: [...usedHand].sort(), unknowns };
}

/** The app's crates and the toolkit's, each read when it is first named. */
function sources() {
  const crates = new Map();
  const read = (f) => (existsSync(join(ROOT, f)) ? readFileSync(join(ROOT, f), "utf8") : null);
  const add = (name, root) => {
    let got;
    crates.set(name, () => (got ??= crate(name, root, read)));
  };
  add(APP, "src-tauri/src/main.rs");
  for (const dir of ["crates", "../DTK/deadlock-toolkit/crates"]) {
    for (const d of existsSync(join(ROOT, dir)) ? readdirSync(join(ROOT, dir)).sort() : []) {
      const root = `${dir}/${d}/src/lib.rs`;
      if (existsSync(join(ROOT, root))) add(d.replaceAll("-", "_"), root);
    }
  }
  return crates;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const made = generate(sources(), HAND);
  if (!process.argv.includes("--check")) {
    writeFileSync(OUT, made.text);
    console.log(`${relative(ROOT, OUT)}: ${made.commands} commands, ${made.types} types (${made.twice} differ by direction), ${made.byHand.length} by hand, ${made.unknowns.length} unknown`);
    for (const l of [...made.byHand.map((h) => `by hand: ${h}`), ...made.unknowns.map((u) => `unknown: ${u}`)]) console.log(`  ${l}`);
  } else if (!existsSync(OUT) || readFileSync(OUT, "utf8").replaceAll("\r\n", "\n") !== made.text) {
    console.error("src/lib/commands.gen.ts is out of date: run `node scripts/commands.mjs`.");
    process.exit(1);
  }
}
