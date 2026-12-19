//! Scenario 2 (voice replace, spread, mute, revert) and scenario 10 (the sound library).

use serde_json::{json, Value};

use super::inputs::{has_ffmpeg, pinned, VOICE_LINES};
use super::scenarios::{open, save_then_pack, Ctx};

const SPREAD_SEED: u64 = 7;

/// The Voicelines page's empty filter, narrowed to one hero and group.
fn filter(group: Option<&str>, edited: Option<&str>) -> Value {
    json!({ "hero": "haze", "category": null, "perspective": null, "group": group, "sub": null, "topic": null, "edited": edited,
            "origin": null, "text": "", "min_duration": null, "max_duration": null, "only_with_clips": true })
}

pub fn s02_voice(c: &Ctx) {
    let mut s = c.scenario("02_voice");
    open(c, &mut s);
    s.call("voice_open", json!({}));
    let page = s.call("voice_search", json!({ "filter": filter(Some("power1"), None), "offset": 0, "limit": 200 }));
    let rows = page.ok()["rows"].as_array().unwrap().clone();
    for (i, want) in VOICE_LINES.iter().enumerate() {
        pinned("voice line", &rows[i]["clips"], json!([want]));
    }
    let (line, other) = (rows[0]["clips"].clone(), rows[1]["clips"].clone());
    let first = line[0].as_str().unwrap().to_string();
    // MP3s the game ships, saved by the app itself.
    let mp3 = c.sb.out().join("saved_clip.mp3");
    s.call("voice_save_clip", json!({ "clip": other[0], "outPath": mp3 }));
    let mp3b = c.sb.out().join("saved_clip_2.mp3");
    s.call("voice_save_clip", json!({ "clip": rows[2]["clips"][0], "outPath": mp3b }));
    std::fs::copy(&mp3, c.sb.inputs().join("clip.mp3")).unwrap();
    s.call("voice_audio", json!({ "clip": first }));
    // A dropped WAV is staged here; its ffmpeg step is last, so a skip marker never shifts the numbering.
    let staged = s.call_bytes("voice_stage_file", std::fs::read(&c.inp.wav).unwrap(), &[("x-ext", "wav")]);
    s.edit("voice_replace", json!({ "clips": line, "audioPath": mp3 }));
    s.call("voice_audio", json!({ "clip": first }));
    *crate::seams::SPREAD_SEED.lock().unwrap() = Some(SPREAD_SEED);
    s.edit("voice_replace_spread", json!({ "clips": null, "filter": filter(Some("power2"), None), "audioPaths": [mp3, mp3b] }));
    *crate::seams::SPREAD_SEED.lock().unwrap() = None;
    s.call("voice_edits", json!({}));
    s.edit("voice_mute_clips", json!({ "clips": other, "mute": true }));
    s.call("voice_edits", json!({}));
    s.edit("voice_mute_clips", json!({ "clips": other, "mute": false }));
    s.edit("voice_mute_matching", json!({ "filter": filter(Some("power3"), None), "mute": true }));
    s.call("voice_tree", json!({ "filter": filter(None, Some("any")) }));
    s.call("voice_search", json!({ "filter": filter(None, Some("muted")), "offset": 0, "limit": 200 }));
    s.edit("voice_revert_matching", json!({ "filter": filter(Some("power2"), None) }));
    s.edit("voice_revert", json!({ "clip": first }));
    s.call("voice_edits", json!({}));
    save_then_pack(c, &mut s, "edits_dir.vpk", true, false);
    // Last, so a machine with ffmpeg renumbers nothing before it.
    if has_ffmpeg() {
        s.edit("voice_replace", json!({ "clips": line, "audioPath": staged.ok() }));
    } else {
        s.skipped("voice_replace_wav", "ffmpeg is not on PATH: today's code needs it for a WAV");
    }
    c.done(s);
}

pub fn s10_sounds(c: &Ctx) {
    let mut s = c.scenario("10_sounds_library");
    let mp3 = c.sb.inputs().join("clip.mp3");
    s.call("sounds_list", json!({}));
    s.call("sounds_mkdir", json!({ "path": "Voice" }));
    s.call("sounds_import", json!({ "dir": "Voice", "paths": [mp3] }));
    s.call_bytes("sounds_add", std::fs::read(&mp3).unwrap(), &[("x-name", "drop%20me.mp3"), ("x-dir", "Voice")]);
    s.call("sounds_list", json!({}));
    s.call("sounds_mkdir", json!({ "path": "Old" }));
    s.call("sounds_move", json!({ "path": "Voice/drop me.mp3", "toDir": "Old" }));
    s.call("sounds_rename", json!({ "path": "Old/drop me.mp3", "name": "renamed.mp3" }));
    s.call("sounds_rename", json!({ "path": "Old/renamed.mp3", "name": " " }));
    s.call("sounds_read", json!({ "path": "Old/renamed.mp3" }));
    s.call("sounds_delete", json!({ "path": "Voice" }));
    s.call("sounds_delete", json!({ "path": "../outside" }));
    s.call("sounds_list", json!({}));
    c.done(s);
}
