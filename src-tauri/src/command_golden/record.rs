//! One scenario's recording: each call as a numbered file, then the files it wrote.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::harness::{Harness, Reply};
use super::normalise::{to_text, Normaliser};

/// The undo labels of `src/lib/edits.ts`: the page saves a checkpoint before these.
const EDIT_LABELS: [(&str, &str); 23] = [
    ("voice_replace", "replace voiceline"),
    ("voice_revert", "undo voiceline"),
    ("voice_mute_clips", "mute voicelines"),
    ("voice_mute_matching", "mute voicelines"),
    ("voice_revert_matching", "reset voicelines"),
    ("voice_replace_spread", "replace voicelines"),
    ("vfx_apply", "recolor"),
    ("vfx_revert", "undo recolor"),
    ("vfx_hide", "hide effect"),
    ("vfx_heat", "recolor"),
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
}

impl<'a> Scenario<'a> {
    pub fn new(h: &'a Harness, norm: &'a Normaliser, dir: PathBuf) -> Scenario<'a> {
        std::fs::create_dir_all(&dir).unwrap();
        h.take_events();
        Scenario { h, norm, dir, seq: 0, mask: &[], held: None }
    }

    /// For work that runs on its own threads: `mask` keys hidden, events gathered by `close`.
    pub fn volatile(mut self, mask: &'static [&'static str]) -> Self {
        self.mask = mask;
        self.held = Some(Vec::new());
        self
    }

    /// Waits up to 60 s for an event that `done` accepts (one held already counts).
    pub fn wait_for(&mut self, name: &str, done: impl Fn(&Value) -> bool) {
        for _ in 0..600 {
            let got = self.h.take_events();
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

    /// Writes the gathered events of a volatile scenario.
    pub fn close(mut self) {
        let rest = self.h.take_events();
        self.hold(rest);
        if let Some(h) = self.held.take() {
            std::fs::write(self.dir.join("events.json"), to_text(&Value::Array(h))).unwrap();
        }
    }

    /// A call, recorded.
    pub fn call(&mut self, cmd: &str, args: Value) -> Reply {
        let r = self.h.call(cmd, args.clone());
        self.record(cmd, &args, &r);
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
                out.insert("err".into(), self.norm.value(v, &mut side));
            }
            Reply::Raw(b) => {
                std::fs::write(self.dir.join(format!("{stem}.bin")), b).unwrap();
                out.insert("raw".into(), json!({ "file": format!("{stem}.bin"), "len": b.len() }));
            }
        }
        if self.held.is_some() {
            let got = self.h.take_events();
            self.hold(got);
        } else {
            let events: Vec<Value> = self.h.take_events().iter().map(|(n, p)| json!({ "event": n, "payload": self.norm.value(p, &mut side) })).collect();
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
        for p in places {
            copy_tree(root, p, &self.dir.join("files"), self.norm);
        }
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

fn copy_tree(root: &Path, dir: &Path, to: &Path, norm: &Normaliser) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            copy_tree(root, &p, to, norm);
            continue;
        }
        let rel: Vec<String> = p.strip_prefix(root).unwrap().components().map(|c| stable_name(&c.as_os_str().to_string_lossy())).collect();
        let dest = rel.iter().fold(to.to_path_buf(), |d, c| d.join(c));
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        if p.extension().is_some_and(|e| e == "json") {
            let v: Value = serde_json::from_slice(&bytes).unwrap();
            std::fs::write(dest, to_text(&norm.value(&v, &mut Vec::new()))).unwrap();
        } else {
            std::fs::write(dest, bytes).unwrap();
        }
    }
}

/// A save folder is `<stem>_<16 hex digits of its VPK's path>`: the digits change with the machine.
fn stable_name(c: &str) -> String {
    match c.rsplit_once('_') {
        Some((stem, h)) if h.len() == 16 && h.chars().all(|x| x.is_ascii_hexdigit()) => format!("{stem}_HASH"),
        _ => c.to_string(),
    }
}

#[test]
fn masked_values_hide_at_any_depth() {
    let v = json!({ "free": 5, "a": [{ "done": 1, "keep": 2 }] });
    assert_eq!(masked(&v, &["free", "done"]), json!({ "free": "<varies>", "a": [{ "done": "<varies>", "keep": 2 }] }));
}

#[test]
fn save_folder_names_lose_their_hash() {
    assert_eq!(stable_name("pak99_dir_00ab12cd34ef5678"), "pak99_dir_HASH");
    assert_eq!(stable_name("pak99_dir.vpk"), "pak99_dir.vpk");
    assert_eq!(stable_name("1.bin"), "1.bin");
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
    s.skipped("voice_replace_wav", "ffmpeg is not on PATH");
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
