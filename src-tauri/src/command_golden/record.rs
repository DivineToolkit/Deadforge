//! One scenario's recording: each call as a numbered file, then the files it wrote.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::harness::{Harness, Reply};
use super::normalise::{aside_names, import_name, to_text, Normaliser};

/// The undo labels of `src/lib/edits.ts`: the page saves a checkpoint before these.
const EDIT_LABELS: [(&str, &str); 35] = [
    ("voice_replace", "replace voiceline"),
    ("voice_revert", "restore voicelines"),
    ("voice_mute_clips", "delete voicelines"),
    ("voice_mute_matching", "delete voicelines"),
    ("voice_revert_matching", "restore voicelines"),
    ("voice_replace_spread", "replace voicelines"),
    ("vfx_apply", "recolor"),
    ("vfx_revert", "undo recolor"),
    ("vfx_hide", "hide effect"),
    ("vfx_heat", "recolor"),
    ("effect_edit_apply", "change effect"),
    ("effect_edit_revert", "undo effect changes"),
    ("effect_edit_own", "make an emitter this effect's own"),
    ("effect_edit_duplicate", "duplicate an emitter"),
    ("effect_edit_borrow", "add an emitter"),
    ("effect_edit_replay", "bring changes to the new version"),
    ("effect_new", "new effect"),
    ("effect_delete", "delete an effect"),
    ("effect_put", "put an effect in the place of another"),
    ("effect_put_alone", "put an effect in an ability"),
    ("ability_effect_own", "give an ability its own effect"),
    ("ability_effect_set", "change an ability's effect"),
    ("texture_alpha", "add transparency"),
    ("texture_image", "replace image"),
    ("texture_revert", "undo texture"),
    ("hero_title_set", "change title"),
    ("hero_name_set", "rename hero"),
    ("anim_swap", "swap animation"),
    ("anim_revert", "undo animations"),
    ("anim_soften", "soften neck"),
    ("anim_loop", "change looping"),
    ("model_replace", "replace model"),
    ("model_revert", "undo model"),
    ("phys_apply", "tune physics"),
    ("phys_revert", "undo physics"),
];

/// The undo label the page uses for `cmd`.
fn edit_label(cmd: &str) -> Option<&'static str> {
    EDIT_LABELS.iter().find(|(c, _)| *c == cmd).map(|(_, l)| *l)
}

/// One scenario's recording: every call as a numbered file, then the files it wrote.
pub struct Scenario<'a> {
    pub h: &'a Harness,
    pub norm: &'a Normaliser,
    pub dir: PathBuf,
    seq: usize,
    /// Keys whose values change from run to run (timing, free disk space), shown as `<varies>`.
    mask: &'static [&'static str],
    /// Events kept for one `events.json` instead of per call, when they arrive on their own time.
    held: Option<Vec<Value>>,
    /// Events left out: several threads send them, in any order.
    deaf: &'static [&'static str],
    /// Set once `finish` has run, so ending twice checks once.
    ended: bool,
}

impl<'a> Scenario<'a> {
    pub fn new(h: &'a Harness, norm: &'a Normaliser, dir: PathBuf) -> Scenario<'a> {
        std::fs::create_dir_all(&dir).unwrap();
        let left = h.take_events();
        assert!(left.is_empty(), "scenario {}: events were left over before it started: {left:?}", name_of(&dir));
        Scenario { h, norm, dir, seq: 0, mask: &[], held: None, deaf: &[], ended: false }
    }

    /// For work that runs on its own threads: `mask` keys hidden, events gathered by `close`.
    pub fn volatile(mut self, mask: &'static [&'static str]) -> Self {
        self.mask = mask;
        self.held = Some(Vec::new());
        self
    }

    /// `mask` keys hidden, in the replies and in the files it writes.
    pub fn varying(mut self, mask: &'static [&'static str]) -> Self {
        self.mask = mask;
        self
    }

    /// Without the events `names`.
    pub fn deaf_to(mut self, names: &'static [&'static str]) -> Self {
        self.deaf = names;
        self
    }

    fn heard(&self) -> Vec<(String, Value)> {
        self.h.take_events().into_iter().filter(|(n, _)| !self.deaf.contains(&n.as_str())).collect()
    }

    /// Waits up to 60 s for an event that `done` accepts (one held already counts).
    pub fn wait_for(&mut self, name: &str, done: impl Fn(&Value) -> bool) {
        for _ in 0..600 {
            let got = self.heard();
            self.hold(got);
            if self.held.iter().flatten().any(|e| e["event"] == name && done(&e["payload"])) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("no {name} event");
    }

    fn hold(&mut self, events: Vec<(String, Value)>) {
        let mut side = Vec::new();
        let shown: Vec<Value> = events.iter().map(|(n, p)| json!({ "event": n, "payload": masked(&self.norm.value(p, &mut side), self.mask) })).collect();
        if let Some(h) = self.held.as_mut() {
            for e in shown {
                // The same progress report many times is one line.
                if h.last() != Some(&e) {
                    h.push(e);
                }
            }
        }
    }

    /// Ends the scenario: a volatile one writes its events, any other must have none left.
    pub fn finish(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        if self.held.is_some() {
            let rest = self.heard();
            self.hold(rest);
            if let Some(h) = self.held.take() {
                std::fs::write(self.dir.join("events.json"), to_text(&Value::Array(h))).unwrap();
            }
        } else {
            let left = self.heard();
            assert!(left.is_empty(), "scenario {}: events arrived after its last reply: {left:?}", name_of(&self.dir));
        }
    }

    /// Ends the scenario (see `finish`).
    pub fn close(mut self) {
        self.finish();
    }

    /// A call, recorded.
    pub fn call(&mut self, cmd: &str, args: Value) -> Reply {
        self.call_kept(cmd, args, Value::clone)
    }

    /// A call of whose JSON reply only what `keep` picks is recorded.
    pub fn call_kept(&mut self, cmd: &str, args: Value, keep: impl Fn(&Value) -> Value) -> Reply {
        let r = self.h.call(cmd, args.clone());
        let kept = if let Reply::Json(v) = &r { Reply::Json(drawn(&keep(v), &|url| self.h.picture(url))) } else { r.clone() };
        self.record(cmd, &args, &kept);
        r
    }

    /// A call with raw bytes, recorded (the bytes as their length).
    pub fn call_bytes(&mut self, cmd: &str, body: Vec<u8>, headers: &[(&str, &str)]) -> Reply {
        let shown = json!({ "body_len": body.len(), "headers": headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>() });
        let r = self.h.call_bytes(cmd, body, headers);
        self.record(cmd, &shown, &r);
        r
    }

    /// A call as the page's `invoke` wrapper makes it: a checkpoint first, discarded on failure.
    pub fn edit(&mut self, cmd: &str, args: Value) -> Reply {
        let label = edit_label(cmd).unwrap_or_else(|| panic!("{cmd} has no undo label"));
        self.step(label, cmd, args)
    }

    /// The same under a label the page gives.
    pub fn step(&mut self, label: &str, cmd: &str, args: Value) -> Reply {
        self.call("undo_checkpoint", json!({ "label": label }));
        let r = self.call(cmd, args);
        if matches!(r, Reply::Err(_)) {
            self.call("undo_discard", json!({}));
        }
        r
    }

    /// A note that a step was not run, so a comparison shows it.
    pub fn skipped(&mut self, what: &str, why: &str) {
        self.seq += 1;
        std::fs::write(self.dir.join(format!("{:03}_{what}.skipped", self.seq)), format!("{why}\n")).unwrap();
    }

    fn record(&mut self, cmd: &str, args: &Value, r: &Reply) {
        self.seq += 1;
        let stem = format!("{:03}_{cmd}", self.seq);
        let mut side = Vec::new();
        let mut out = serde_json::Map::new();
        out.insert("args".into(), self.norm.value(args, &mut side));
        match r {
            Reply::Json(v) => {
                out.insert("ok".into(), masked(&self.norm.value(v, &mut side), self.mask));
            }
            Reply::Err(v) => {
                // A job's number is no part of the answer: recordings stay comparable without it.
                let mut said = v.clone();
                if said.as_object_mut().is_some_and(|e| e.remove("job").is_some() && e.len() == 1) {
                    said = said["message"].take();
                }
                out.insert("err".into(), self.norm.value(&said, &mut side));
            }
            Reply::Raw(b) => {
                std::fs::write(self.dir.join(format!("{stem}.bin")), b).unwrap();
                out.insert("raw".into(), json!({ "file": format!("{stem}.bin"), "len": b.len() }));
            }
        }
        if self.held.is_some() {
            let got = self.heard();
            self.hold(got);
        } else {
            let events: Vec<Value> = self.heard().iter().map(|(n, p)| json!({ "event": n, "payload": self.norm.value(p, &mut side) })).collect();
            if !events.is_empty() {
                out.insert("events".into(), Value::Array(events));
            }
        }
        for (i, bytes) in side.iter().enumerate() {
            std::fs::write(self.dir.join(format!("{stem}.{}.png", i + 1)), bytes).unwrap();
        }
        std::fs::write(self.dir.join(format!("{stem}.json")), to_text(&Value::Object(out))).unwrap();
    }

    /// Copies what the scenario wrote into `files/`, JSON normalised, save folder names made stable.
    pub fn keep_written(&self, root: &Path, places: &[PathBuf]) {
        let mut seen = HashMap::new();
        for p in places {
            copy_tree(root, p, &self.dir.join("files"), self.norm, self.mask, &mut seen);
        }
    }
}

impl Drop for Scenario<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.finish();
        }
    }
}

fn name_of(dir: &Path) -> String {
    dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// `v` with each picture's URL replaced by the picture `get` finds there, as a data URL.
fn drawn(v: &Value, get: &dyn Fn(&str) -> Option<String>) -> Value {
    match v {
        Value::String(s) => get(s).map_or_else(|| v.clone(), Value::String),
        Value::Array(a) => Value::Array(a.iter().map(|x| drawn(x, get)).collect()),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), drawn(x, get))).collect()),
        other => other.clone(),
    }
}

/// `v` with the values of `keys` replaced, at any depth.
fn masked(v: &Value, keys: &[&str]) -> Value {
    match v {
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, x)| (k.clone(), if keys.contains(&k.as_str()) { json!("<varies>") } else { masked(x, keys) })).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| masked(x, keys)).collect()),
        other => other.clone(),
    }
}

// `seen` maps each target to the source it came from, so two sources never share one.
fn copy_tree(root: &Path, dir: &Path, to: &Path, norm: &Normaliser, mask: &[&str], seen: &mut HashMap<PathBuf, PathBuf>) {
    let rd = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()));
    let mut items: Vec<_> = rd.map(|e| e.unwrap_or_else(|e| panic!("cannot read an entry of {}: {e}", dir.display())).path()).collect();
    items.sort();
    let mut drops = 0;
    for p in items {
        // The app holds these for as long as a mod is open.
        if p.is_dir() && p.ends_with("Deadforge/locks") {
            continue;
        }
        let mut rel: Vec<String> = p.strip_prefix(root).unwrap().components().map(|c| stable_name(&c.as_os_str().to_string_lossy())).collect();
        if let Some(i) = rel.iter().position(|c| c == "imports").map(|i| i + 1).filter(|i| *i < rel.len()) {
            rel[i] = import_name(&rel[i]);
        }
        if let Some(ext) = rel.last().and_then(|n| drop_ext(n)) {
            // Clock-named, so numbered in the order they were staged.
            drops += 1;
            *rel.last_mut().unwrap() = format!("drop-{drops}{ext}");
        }
        let dest = rel.iter().fold(to.to_path_buf(), |d, c| d.join(c));
        if let Some(other) = seen.insert(dest.clone(), p.clone()) {
            panic!("{} and {} would both be kept as {}", other.display(), p.display(), dest.display());
        }
        if p.is_dir() {
            copy_tree(root, &p, to, norm, mask, seen);
            continue;
        }
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
        if p.extension().is_some_and(|e| e == "json") {
            let v: Value = serde_json::from_slice(&bytes).unwrap();
            std::fs::write(dest, to_text(&masked(&norm.value(&v, &mut Vec::new()), mask))).unwrap();
        } else {
            std::fs::write(dest, bytes).unwrap();
        }
    }
}

/// A save folder is `<stem>_<16 hex digits of its VPK's path>`: the digits change with the machine.
fn stable_name(c: &str) -> String {
    let c = &aside_names(c);
    match c.rsplit_once('_') {
        Some((stem, h)) if h.len() == 16 && h.chars().all(|x| x.is_ascii_hexdigit()) => format!("{stem}_HASH"),
        _ => c.to_string(),
    }
}

/// The extension of a staged file `drop-<nanos>.ext` (with its dot), if `c` is one.
fn drop_ext(c: &str) -> Option<&str> {
    let rest = c.strip_prefix("drop-")?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    (digits > 0 && (rest.len() == digits || rest[digits..].starts_with('.'))).then(|| &rest[digits..])
}

#[test]
fn staged_files_are_numbered_in_order() {
    let dir = scratch("drops");
    let d = dir.join("temp").join("deadlock-tool-drops");
    std::fs::create_dir_all(&d).unwrap();
    for n in ["drop-1734567890123456789.mp3", "drop-1734567890123456700.wav", "dropped.txt"] {
        std::fs::write(d.join(n), n).unwrap();
    }
    let held = dir.join("temp").join("Deadforge").join("locks");
    std::fs::create_dir_all(&held).unwrap();
    std::fs::write(held.join("mod_dir.lock"), "").unwrap();
    copy_tree(&dir, &dir.join("temp"), &dir.join("to"), &Normaliser::new(&[]), &[], &mut HashMap::new());
    assert!(!dir.join("to").join("temp").join("Deadforge").exists(), "locks are no output");
    let kept = dir.join("to").join("temp").join("deadlock-tool-drops");
    assert_eq!(std::fs::read_to_string(kept.join("drop-1.wav")).unwrap(), "drop-1734567890123456700.wav");
    assert_eq!(std::fs::read_to_string(kept.join("drop-2.mp3")).unwrap(), "drop-1734567890123456789.mp3");
    assert!(kept.join("dropped.txt").is_file());
    assert_eq!(drop_ext("drop-12"), Some(""));
    assert_eq!(drop_ext("drop-x.wav"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn masked_values_hide_at_any_depth() {
    let v = json!({ "free": 5, "a": [{ "done": 1, "keep": 2 }] });
    assert_eq!(masked(&v, &["free", "done"]), json!({ "free": "<varies>", "a": [{ "done": "<varies>", "keep": 2 }] }));
}

#[test]
fn a_picture_url_is_recorded_as_its_picture() {
    let get = |s: &str| s.strip_prefix("url ").map(|p| format!("data:image/png;base64,{p}"));
    let v = json!({ "data_url": "url AAE=", "more": ["url AAI=", "text", 3] });
    let mut side = Vec::new();
    let shown = Normaliser::new(&[]).value(&drawn(&v, &get), &mut side);
    assert_eq!(shown, json!({ "data_url": "data-url #1", "more": ["data-url #2", "text", 3] }));
    assert_eq!(side, [[0, 1], [0, 2]]);
}

#[test]
fn save_folder_names_lose_their_hash() {
    assert_eq!(stable_name("pak99_dir_00ab12cd34ef5678"), "pak99_dir_HASH");
    assert_eq!(stable_name("pak99_dir.vpk"), "pak99_dir.vpk");
    assert_eq!(stable_name("1.bin"), "1.bin");
    assert_eq!(stable_name("pak05_dir_00ab12cd34ef5678.aside2"), "pak05_dir_HASH.aside2");
}

#[test]
fn the_undo_labels_are_those_of_the_page() {
    let page = include_str!("../../../src/lib/edits.ts").split("const EDIT_LABELS").nth(1).and_then(|s| s.split("};").next()).unwrap();
    let one = |l: &str| Some((l.split_once(':')?.0.trim().to_owned(), l.split('"').nth(1)?.to_owned()));
    let mut page: Vec<(String, String)> = page.lines().filter_map(one).collect();
    let mut ours: Vec<(String, String)> = EDIT_LABELS.iter().map(|(c, l)| ((*c).to_owned(), (*l).to_owned())).collect();
    page.sort();
    ours.sort();
    assert!(page.len() > 30, "{page:?}");
    assert_eq!(ours, page);
}

#[test]
fn what_varies_is_hidden_in_files_and_an_event_can_be_left_out() {
    let dir = scratch("varying");
    let h = Harness::new();
    let norm = Normaliser::new(&[]);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::write(dir.join("in").join("a.json"), r#"{"at": 5, "b": 1}"#).unwrap();
    let mut s = Scenario::new(&h, &norm, dir.join("s")).varying(&["at"]).deaf_to(&["textures-changed"]);
    s.call("texture_revert", json!({ "paths": null }));
    s.finish();
    s.keep_written(&dir, &[dir.join("in")]);
    assert_eq!(read_json(&dir.join("s"), "001_texture_revert.json").get("events"), None);
    assert_eq!(read_json(&dir.join("s").join("files").join("in"), "a.json"), json!({ "at": "<varies>", "b": 1 }));
    let _ = std::fs::remove_dir_all(&dir);
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("df-record-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn read_json(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}

#[test]
fn a_recording_keeps_each_call_and_the_page_wrapper_steps() {
    let dir = scratch("steps");
    let h = Harness::new();
    let norm = Normaliser::new(&[(dir.as_path(), "<sandbox>")]);
    let mut s = Scenario::new(&h, &norm, dir.clone());
    let shift = json!({ "mode": "shift", "t": { "hue": 1.0, "sat": 1.0, "val": 1.0 } });
    s.edit("vfx_apply", json!({ "paths": ["particles/x.vpcf_c"], "recolor": shift }));
    s.call("texture_revert", json!({ "paths": null }));
    s.skipped("voice_replace_wav", "the input is missing");
    s.call_bytes("edit_state", vec![1, 2, 3], &[("x-ext", "wav")]);
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "001_undo_checkpoint.json",
            "002_vfx_apply.json",
            "003_undo_discard.json",
            "004_texture_revert.json",
            "005_voice_replace_wav.skipped",
            "006_edit_state.json"
        ]
    );
    assert_eq!(read_json(&dir, "001_undo_checkpoint.json"), json!({ "args": { "label": "recolor" }, "ok": null }));
    assert_eq!(read_json(&dir, "002_vfx_apply.json")["err"], "no VPK open");
    assert_eq!(read_json(&dir, "004_texture_revert.json")["events"], json!([{ "event": "textures-changed", "payload": null }]));
    assert_eq!(read_json(&dir, "006_edit_state.json")["args"], json!({ "body_len": 3, "headers": [["x-ext", "wav"]] }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_volatile_recording_masks_keys_and_gathers_events_once() {
    let dir = scratch("volatile");
    let h = Harness::new();
    let norm = Normaliser::new(&[(dir.as_path(), "<sandbox>")]);
    let mut s = Scenario::new(&h, &norm, dir.clone()).volatile(&["dirty"]);
    s.call("edit_state", json!({}));
    s.call("texture_revert", json!({ "paths": null }));
    s.call("texture_revert", json!({ "paths": null }));
    s.wait_for("textures-changed", Value::is_null);
    s.close();
    assert_eq!(read_json(&dir, "001_edit_state.json")["ok"]["dirty"], "<varies>");
    assert_eq!(read_json(&dir, "002_texture_revert.json").get("events"), None);
    assert_eq!(read_json(&dir, "events.json"), json!([{ "event": "textures-changed", "payload": null }]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[should_panic(expected = "events were left over before it started: [(\"textures-changed\"")]
fn a_scenario_refuses_to_start_with_events_waiting() {
    let h = Harness::new();
    let norm = Normaliser::new(&[]);
    h.call("texture_revert", json!({ "paths": null }));
    Scenario::new(&h, &norm, scratch("leftover-start"));
}

#[test]
#[should_panic(expected = "scenario leftover-end: events arrived after its last reply")]
fn a_scenario_refuses_to_end_with_events_waiting() {
    let h = Harness::new();
    let norm = Normaliser::new(&[]);
    let mut s = Scenario::new(&h, &norm, scratch("leftover-end").join("leftover-end"));
    h.call("texture_revert", json!({ "paths": null }));
    s.finish();
}

#[test]
fn a_volatile_scenario_writes_its_events_however_it_ends() {
    let dir = scratch("volatile-end");
    let h = Harness::new();
    let norm = Normaliser::new(&[]);
    {
        let mut s = Scenario::new(&h, &norm, dir.join("a")).volatile(&[]);
        h.call("texture_revert", json!({ "paths": null }));
        s.finish();
    }
    assert_eq!(read_json(&dir.join("a"), "events.json"), json!([{ "event": "textures-changed", "payload": null }]));
    {
        let mut s = Scenario::new(&h, &norm, dir.join("b")).volatile(&[]);
        h.call("texture_revert", json!({ "paths": null }));
        s.call("edit_state", json!({}));
    }
    assert_eq!(read_json(&dir.join("b"), "events.json"), json!([{ "event": "textures-changed", "payload": null }]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[should_panic(expected = "cannot read")]
fn copy_tree_names_a_folder_it_cannot_read() {
    let dir = scratch("copy-missing");
    copy_tree(&dir, &dir.join("nope"), &dir.join("to"), &Normaliser::new(&[]), &[], &mut HashMap::new());
}

#[test]
fn copy_tree_refuses_two_save_folders_with_one_target() {
    let dir = scratch("copy-clash");
    for hash in ["0123456789abcdef", "fedcba9876543210"] {
        std::fs::create_dir_all(dir.join("saves").join(format!("pak_{hash}"))).unwrap();
        std::fs::write(dir.join("saves").join(format!("pak_{hash}")).join("x.bin"), [1]).unwrap();
    }
    let r = std::panic::catch_unwind(|| copy_tree(&dir, &dir.join("saves"), &dir.join("to"), &Normaliser::new(&[]), &[], &mut HashMap::new()));
    let msg = *r.unwrap_err().downcast::<String>().unwrap();
    assert!(msg.contains("pak_0123456789abcdef") && msg.contains("pak_fedcba9876543210") && msg.contains("pak_HASH"), "{msg}");
    let _ = std::fs::remove_dir_all(&dir);
}
