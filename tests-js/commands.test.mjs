import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { crate, generate } from "../scripts/commands.mjs";

/** Runs the generator on an app made of `files`, with other crates by name. */
function made(files, { hand, others = {} } = {}) {
  const crates = new Map();
  const add = (name, texts, root) => crates.set(name, () => crate(name, root, (f) => texts[f.replace("./", "")] ?? null));
  add("app", files, "main.rs");
  for (const [name, text] of Object.entries(others)) add(name, { "lib.rs": text }, "lib.rs");
  return generate(crates, hand);
}
const squeeze = (s) => s.replace(/\s+/g, " ").trim();
const typeOf = (text, name) => squeeze(text.match(new RegExp(`^export type ${name}(?:<[^=]*>)? =([\\s\\S]*?);\\n(?=export|\\n)`, "m"))[1]);
const commandOf = (text, name) => text.match(new RegExp(`^  ${name}: (.*);$`, "m"))[1];

const HEAD = "use serde::{Deserialize, Serialize};\nuse tauri::State;\n";
const main = (list) => `fn main() { b.invoke_handler(tauri::generate_handler![${list}]); }\n`;
/** The type `T` as a reply and as an argument. */
function ways(rust, options) {
  const { text } = made({ "main.rs": `${HEAD}${rust}\n#[tauri::command]\nfn give() -> T { x }\n#[tauri::command]\nfn take(t: T) {}\n${main("give, take")}` }, options);
  const given = typeOf(text, "T");
  return { given, taken: / t: TArg /.test(text) ? typeOf(text, "TArg") : given, text };
}
const S = "#[derive(Serialize, Deserialize)]\n";
const reply = (rust, options) => ways(rust, options).given;
const refuses = (rust, why) => assert.throws(() => ways(rust), why);

test("the written file is current", () => {
  execFileSync(process.execPath, ["scripts/commands.mjs", "--check"], { cwd: new URL("..", import.meta.url), stdio: ["ignore", "inherit", "inherit"] });
});

test("a command's arguments and reply", () => {
  const rust = `${HEAD}use tauri::ipc::Response;
#[tauri::command]
pub async fn read_it<R: tauri::Runtime>(app: tauri::AppHandle<R>, out_dir: String, most: Option<u32>, state: State<'_, App>) -> Result<Vec<Option<String>>, AppError> where R: Send { x }
#[tauri::command(async)]
fn nothing() {}
#[tauri::command(rename_all = "snake_case")]
fn kept(out_dir: &str) -> Result<(), String> { x }
#[tauri::command]
fn bytes() -> Result<Response, String> { x }
#[tauri::command]
fn sent(request: tauri::ipc::Request<'_>) -> bool { let tauri::ipc::InvokeBody::Raw(b) = request.body() else { return false }; true }
${main("read_it, nothing, kept, bytes, sent")}`;
  const { text, commands } = made({ "main.rs": rust });
  assert.equal(commands, 5);
  assert.equal(commandOf(text, "read_it"), "{ args: { outDir: string; most?: number | null }; reply: (string | null)[] }");
  assert.equal(commandOf(text, "nothing"), "{ args: Record<string, never>; reply: null }");
  assert.equal(commandOf(text, "kept"), "{ args: { out_dir: string }; reply: null }");
  assert.equal(commandOf(text, "bytes"), "{ args: Record<string, never>; reply: ArrayBuffer }");
  assert.equal(commandOf(text, "sent"), "{ args: RawBody; reply: boolean }");
});

test("plain types", () => {
  const rust = `use std::{collections::{BTreeMap, HashSet}, sync::Arc};
type Pair = (u8, String);
${S}pub struct T { a: [f32; 3], b: Pair, c: BTreeMap<u32, Vec<bool>>, d: Arc<HashSet<char>>, e: Option<Box<i64>>, f: std::path::PathBuf, g: (), r#type: &'static str, h: [u8; MANY] }`;
  assert.equal(reply(rust), "{ a: [number, number, number]; b: [number, string]; c: Record<string, boolean[]>; d: string[]; e: number | null; f: string; g: null; type: string; h: number[]; }");
});

test("rename and rename_all", () => {
  assert.equal(reply(`${S}#[serde(rename_all = "camelCase")] struct T { out_dir: u8, #[serde(rename = "a-b")] c: u8 }`), '{ outDir: number; "a-b": number }');
  assert.equal(reply(`${S}#[serde(rename_all = "snake_case")] enum T { OneTwo, #[serde(rename = "3")] Three }`), '"one_two" | "3"');
  assert.equal(reply(`${S}#[serde(rename_all = "kebab-case")] enum T { OneTwo, Three }`), '"one-two" | "three"');
  assert.equal(reply(`${S}#[serde(rename_all = "lowercase")] enum T { OneTwo }`), '"onetwo"');
  const { given, taken } = ways(`${S}struct T { #[serde(rename(serialize = "x", deserialize = "y"))] a: u8 }`);
  assert.deepEqual([given, taken], ["{ x: number }", "{ y: number }"]);
});

test("every way an enum is written", () => {
  const all = "{ One, TwoWords(u8), Pair(u8, bool), Held { in_it: u8 } }";
  assert.equal(reply(`${S}enum T ${all}`), '"One" | { TwoWords: number } | { Pair: [number, boolean] } | { Held: { in_it: number } }');
  assert.equal(reply(`${S}#[serde(untagged)] enum T ${all}`), "null | number | [number, boolean] | { in_it: number }");
  assert.equal(reply(`${S}#[serde(tag = "k", content = "c")] enum T ${all}`), '| { k: "One" } | { k: "TwoWords"; c: number } | { k: "Pair"; c: [number, boolean] } | { k: "Held"; c: { in_it: number } }');
  assert.equal(reply(`${S}struct In { a: u8 }\n${S}#[serde(tag = "k", rename_all = "snake_case")] enum T { One, TwoWords(In), Held { in_it: u8 } }`), '{ k: "one" } | { k: "two_words" } & In | { k: "held"; in_it: number }');
  assert.equal(reply(`${S}#[serde(rename_all_fields = "camelCase")] enum T { Held { in_it: u8 } }`), "{ Held: { inIt: number } }");
  refuses(`${S}#[serde(tag = "k")] enum T { Pair(u8, u8) }`, /main\.rs:4: T::Pair: a tuple cannot carry a tag/);
});

test("fields that may be missing depend on the way", () => {
  const { given, taken } = ways(`${S}struct T { a: Option<u8>, #[serde(default)] b: u8, #[serde(skip_serializing_if = "Option::is_none")] c: Option<u8>, #[serde(skip_serializing_if = "Vec::is_empty")] d: Vec<u8>, #[serde(default = "one")] e: u8 }`);
  assert.equal(given, "{ a: number | null; b: number; c?: number; d?: number[]; e: number }");
  assert.equal(taken, "{ a?: number | null; b?: number; c?: number | null; d: number[]; e?: number }");
  assert.equal(ways(`#[derive(Default, Serialize, Deserialize)]\n#[serde(default)] struct T { a: u8 }`).taken, "{ a?: number }");
});

test("a type is written twice when one inside it differs by direction", () => {
  const { text } = ways(`${S}struct T { deep: Vec<In> }\n${S}struct In { #[serde(default)] a: u8 }`);
  assert.equal(typeOf(text, "T"), "{ deep: In[] }");
  assert.equal(typeOf(text, "TArg"), "{ deep: InArg[] }");
});

test("skip, flatten, transparent and struct tags", () => {
  const { given, taken } = ways(`${S}struct T { #[serde(skip)] a: Unknown, #[serde(skip_serializing)] b: u8, #[serde(skip_deserializing)] c: u8 }`);
  assert.deepEqual([given, taken], ["{ c: number }", "{ b: number }"]);
  assert.equal(reply(`${S}struct In { x: u8 }\n${S}struct T { a: u8, #[serde(flatten)] of: In }`), "{ a: number } & In");
  assert.equal(reply(`${S}struct In { x: u8 }\n${S}struct T { a: u8, #[serde(flatten)] of: Option<In> }`), "{ a: number } & (In | {})");
  refuses(`${S}struct T { #[serde(flatten)] of: Vec<u8> }`, /T\.of: flattens something/);
  assert.equal(reply(`${S}#[serde(transparent)] struct T { a: u8 }`), "number");
  assert.equal(reply(`${S}struct T(u8);`), "number");
  assert.equal(reply(`${S}struct T(u8, bool);`), "[number, boolean]");
  assert.equal(reply(`${S}struct T;`), "null");
  assert.equal(reply(`${S}#[serde(tag = "k")] struct T { a: u8 }`), '{ k: "T"; a: number }');
});

test("maps by the names of an enum, and types with types of their own", () => {
  assert.equal(reply(`${S}enum Key { A, B }\n${S}struct T { m: std::collections::HashMap<Key, u8> }`), "{ m: Partial<Record<Key, number>> }");
  refuses(`${S}struct T { m: std::collections::HashMap<(u8, u8), u8> }`, /main\.rs:4: a map whose keys are not text/);
  const { text } = ways(`${S}struct Of<U> { a: Vec<U>, #[serde(flatten)] b: U }\n${S}struct In { x: u8 }\n${S}struct T { of: Of<In> }`);
  assert.equal(typeOf(text, "Of"), "{ a: U[] } & U");
  assert.equal(typeOf(text, "T"), "{ of: Of<In> }");
});

test("any JSON is unknown, and reported", () => {
  const { given, text } = ways(`${S}struct T { a: serde_json::Value }`);
  assert.equal(given, "{ a: unknown }");
  assert.match(text, /unknown/);
  const got = made({ "main.rs": `${HEAD}#[tauri::command]\nfn any() -> serde_json::Value { x }\n${main("any")}` });
  assert.deepEqual(got.unknowns, ["main.rs:4: any JSON"]);
});

test("what is not understood is refused with its place", () => {
  refuses(`${S}struct T { a: std::time::Duration }`, /main\.rs:4: the type std::time::Duration is not known here/);
  refuses(`${S}struct T { a: Missing }`, /main\.rs:4: the type Missing is not known here/);
  refuses(`${S}struct T { a: Box<dyn Fn(u8) -> u8> }`, /main\.rs:4: the type dyn/);
  refuses(`${S}#[serde(into = "u8")] struct T { a: u8 }`, /main\.rs:4: T: serde\(into\) is not known here/);
  refuses(`${S}struct T { #[serde(serialize_with = "f")] a: u8 }`, /T\.a: serde\(serialize_with\)/);
  refuses(`${S}struct T { #[cfg(windows)] a: u8 }`, /T\.a is only sometimes there/);
  refuses(`#[cfg_attr(x, derive(Serialize))]\nstruct T { a: u8 }`, /T does not derive|cfg_attr/);
  refuses(`#[derive(Serialize)]\nstruct T { a: u8 }`, /T does not derive Deserialize/);
});

test("entries by hand", () => {
  const rust = `mod as_text {}\nstruct Own;\n${S}struct T { own: Own, #[serde(with = "as_text")] n: Odd }`;
  refuses(rust, /Own does not derive|written by app::as_text/);
  assert.equal(reply(rust, { hand: { "app::Own": "string", "app::as_text": "string" } }), "{ own: string; n: string }");
  assert.throws(() => reply(`${S}struct T { a: u8 }`, { hand: { "app::Gone": "string" } }), /app::Gone: an entry by hand .* no command needs/);
});

test("names are followed through files, uses and crates", () => {
  const files = {
    "main.rs": `mod a;\nmod b;\n#[cfg(test)]\nmod tests;\nuse b::*;\n${main("a::one, two")}`,
    "a.rs": `pub mod deep;\nuse deep::Set as Mine;\nuse crate::b::Row;\n#[tauri::command]\npub fn one() -> (Mine, Row, dl_x::Set, dl_x::Again) { x }`,
    "a/deep.rs": `#[derive(serde::Serialize)]\npub struct Set { a: super::super::b::Row }`,
    "b/mod.rs": `#[derive(serde::Serialize)]\npub struct Row { b: u8 }\n#[tauri::command]\npub fn two() -> Row { x }`,
  };
  const lib = `pub use inner::Again;\nmod inner { #[derive(serde::Serialize)] pub struct Again; }\n#[derive(serde::Serialize)] pub struct Set(u8);`;
  const { text } = made(files, { others: { dl_x: lib } });
  assert.equal(commandOf(text, "one"), "{ args: Record<string, never>; reply: [DeepSet, Row, DlXSet, Again] }");
  assert.equal(typeOf(text, "DeepSet"), "{ a: Row }");
  assert.equal(typeOf(text, "DlXSet"), "number");
});

test("the list of the app and its commands must agree", () => {
  const one = "#[tauri::command]\nfn one() {}\n";
  assert.throws(() => made({ "main.rs": one + main("") }), /main\.rs:2: the command one is not in the app's list/);
  assert.throws(() => made({ "main.rs": one + main("one, two") }), /two is no #\[tauri::command\]/);
  // One for tests alone is not the app's.
  const inTests = `#[cfg(test)]\nmod tests { #[tauri::command] fn t() {} fn f() { tauri::generate_handler![t]; } }\n`;
  assert.equal(made({ "main.rs": one + inTests + main("one") }).commands, 1);
});

test("comments, texts and marks do not confuse the reader", () => {
  const rust = `/* a /* nested */ struct T { */
const A: &str = "struct T { \\" }"; const B: &str = r#"} "quoted" {"#; const C: char = '{'; const D: char = '\\''; static E: &'static [u8] = b"}";
macro_rules! m { ($a:tt) => { struct X; } }
impl<'a> Iterator for X<'a> { type Item = (); fn next(&mut self) -> Option<()> { if a < b { '}' } else { "{" } } }
/// A doc with a { in it.
${S}pub(crate) struct T { /** one { */ pub a: u8, // two }
}`;
  assert.equal(reply(rust), "{ a: number }");
});
