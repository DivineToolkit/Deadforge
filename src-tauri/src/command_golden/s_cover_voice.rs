//! Scenario 21 (voice scope, dropped files, errors, line revert) and 22 (sound library name clashes).

use std::path::Path;

use serde_json::{json, Value};

use super::inputs::{has_ffmpeg, VOICE_LINES};
use super::record::Scenario;
use super::scenarios::{open, Ctx};

/// The Voicelines page's filter once a scope is set (hero cleared), narrowed to one group.
fn filter(group: Option<&str>) -> Value {
    json!({ "hero": null, "category": null, "perspective": null, "group": group, "sub": null, "topic": null, "edited": null,
            "origin": null, "text": "", "min_duration": null, "max_duration": null, "only_with_clips": true })
}

pub fn s21_voice_drops(c: &Ctx) {
    let mut s = c.scenario("21_voice_drops_and_errors");
    open(c, &mut s);
    s.call("voice_open", json!({}));
    s.call("voice_set_scope", json!({ "heroes": ["haze"] }));
    s.call("voice_search", json!({ "filter": filter(Some("power1")), "offset": 0, "limit": 200 }));
    let (a, b) = (c.sb.out().join("a.mp3"), c.sb.out().join("b.mp3"));
    s.call("voice_save_clip", json!({ "clip": VOICE_LINES[1], "outPath": a }));
    s.call("voice_save_clip", json!({ "clip": VOICE_LINES[2], "outPath": b }));
    // Dropped files are staged first, then used by their staged path.
    let stage = |s: &mut Scenario, p: &Path, ext: &str| s.call_bytes("voice_stage_file", std::fs::read(p).unwrap(), &[("x-ext", ext)]).ok().clone();
    let staged = stage(&mut s, &a, "mp3");
    stage(&mut s, &b, "mp3");
    // Two files on a line of one take: the page uses the first.
    s.edit("voice_replace", json!({ "clips": [VOICE_LINES[0]], "audioPath": staged }));
    s.call("voice_edits", json!({}));
    s.edit("voice_replace", json!({ "clips": [VOICE_LINES[1]], "audioPath": c.sb.out().join("missing.mp3") }));
    s.call("voice_audio", json!({ "clip": "sounds/vo/haze/haze_not_a_line_01.vsnd_c" }));
    let wav = stage(&mut s, &c.inp.wav, "wav");
    // The page refuses to pack while unsaved; the user saves, then packs again.
    s.call("edit_state", json!({}));
    s.call("edits_save", json!({}));
    s.call("edit_state", json!({}));
    s.call("pack_vpk", json!({ "output": c.sb.out().join("voice_dir.vpk"), "onlyEdits": true }));
    // Reset on a line puts back each of its takes (every line has one today).
    s.edit("voice_revert", json!({ "clip": VOICE_LINES[0] }));
    s.call("voice_edits", json!({}));
    // Last, so a skip marker never shifts the numbering of the steps before it.
    if has_ffmpeg() {
        s.skipped("voice_replace_wav", "ffmpeg is on PATH: the WAV is converted, not refused");
    } else {
        s.edit("voice_replace", json!({ "clips": [VOICE_LINES[2]], "audioPath": wav }));
    }
    c.done(s);
}

pub fn s22_sound_names(c: &Ctx) {
    let mut s = c.scenario("22_sound_library_names");
    let mp3 = c.sb.inputs().join("clip.mp3");
    s.call("sounds_import", json!({ "dir": "", "paths": [mp3] }));
    s.call("sounds_import", json!({ "dir": "", "paths": [mp3] }));
    s.call_bytes("sounds_add", std::fs::read(&mp3).unwrap(), &[("x-name", "clip.mp3"), ("x-dir", "")]);
    s.call("sounds_mkdir", json!({ "path": "Folder" }));
    s.call("sounds_import", json!({ "dir": "Folder", "paths": [mp3] }));
    s.call("sounds_move", json!({ "path": "clip.mp3", "toDir": "Folder" }));
    s.call("sounds_list", json!({}));
    c.done(s);
}
