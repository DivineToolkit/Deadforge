//! Voice lines: listing, playing and replacing them.

use dl_voice::{EventsMap, Facet, Facets, VoiceFilter, VoiceIndex, VoiceLine};
use dl_workspace::Kind;
use s2_vpk::Layers;
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

#[cfg(test)]
use super::seams;
use super::{ability_data, held, open_archive, saves, select, view, AppState, Edits, Voices};

const NO_VOICE: &str = "voicelines not loaded";

/// The voicelines the page lists.
fn shown_voices(state: &AppState) -> Result<Arc<VoiceIndex>, String> {
    held(&state.voice).as_ref().and_then(|v| v.shown.clone()).ok_or_else(|| NO_VOICE.into())
}

/// Keeps `voices` while the files they were read from are still the open ones.
pub(crate) fn keep_voices(state: &AppState, of: &Arc<Layers>, voices: Voices) -> bool {
    let mut kept = held(&state.voice);
    let same = held(&state.vpk).as_ref().is_some_and(|now| Arc::ptr_eq(now, of));
    // A list the page has is not lost to one without.
    if same && (kept.is_none() || voices.shown.is_some()) {
        *kept = Some(voices);
    }
    same
}

pub(crate) fn clear_voice(state: &AppState) {
    *held(&state.voice) = None;
    *held(&state.voice_events_map) = None;
}

#[derive(Serialize)]
pub(crate) struct VoiceInfo {
    /// Filter choices for the lines currently in scope.
    facets: Facets,
    /// Every playable hero that has voice events, to pick more from.
    pub(crate) all_heroes: Vec<Facet>,
    /// The other speakers: shopkeeper, announcers, lines without a hero.
    pub(crate) others: Vec<Facet>,
    /// Heroes in scope; `None` = all (the opened VPK is the game itself).
    pub(crate) scope: Option<Vec<String>>,
    /// Heroes found from the opened VPK's own files.
    pub(crate) detected: Vec<String>,
}

fn voice_info(state: &State<AppState>) -> Result<VoiceInfo, String> {
    let Voices { full, shown: Some(idx), scope } = held(&state.voice).clone().ok_or(NO_VOICE)? else { return Err(NO_VOICE.into()) };
    let vpk = open_archive(state)?;
    let playable = playable(state, full.heroes());
    let detected = if vpk.has_base() { speakers_in(&vpk, &full, &playable) } else { Vec::new() };
    let scope = if vpk.has_base() { Some(scope.unwrap_or(detected.clone())) } else { None };
    let (all_heroes, others) = full.facets().heroes.into_iter().partition(|h| playable.contains(&h.id));
    Ok(VoiceInfo { facets: idx.facets(), all_heroes, others, scope, detected })
}

/// Those of `heroes` the hero select screen shows; all of them when it cannot be read.
pub(crate) fn playable(state: &State<AppState>, heroes: Vec<String>) -> Vec<String> {
    let known: std::collections::BTreeSet<String> = select::hero_codes(state);
    heroes.into_iter().filter(|h| known.is_empty() || known.contains(h)).collect()
}

/// Whose voicelines a mod has: heroes named in its paths, and other speakers it has clips of.
fn speakers_in(vpk: &Layers, full: &VoiceIndex, playable: &[String]) -> Vec<String> {
    let mut found = dl_voice::detect_heroes(vpk.top().entries().iter().map(|e| e.path()), &full.heroes());
    let more = full.other_speakers(playable, |c| vpk.top().get(c).is_some());
    found.extend(more.into_iter().filter(|s| !found.contains(s)).collect::<Vec<_>>());
    found
}

/// Build (or reuse) the voiceline index. A mod VPK shows voicelines only for the
/// heroes it is for (found from its files; changeable with `voice_set_scope`).
#[tauri::command(async)]
pub(crate) fn voice_open(state: State<AppState>) -> Result<VoiceInfo, String> {
    if shown_voices(&state).is_err() {
        let vpk = open_archive(&state)?;
        let full = Arc::new(VoiceIndex::build(&vpk).map_err(|e| e.to_string())?);
        let shown = if vpk.has_base() {
            let det = speakers_in(&vpk, &full, &playable(&state, full.heroes()));
            Arc::new(full.only_heroes(&det))
        } else {
            full.clone()
        };
        if !keep_voices(&state, &vpk, Voices { full, shown: Some(shown), scope: None }) {
            return Err("The opened files changed while the voicelines were read. Open the page again.".into());
        }
    }
    voice_info(&state)
}

/// Choose which heroes' voicelines are shown (mod VPKs only).
#[tauri::command]
pub(crate) fn voice_set_scope(heroes: Vec<String>, state: State<AppState>) -> Result<VoiceInfo, String> {
    {
        let mut voice = held(&state.voice);
        let v = voice.as_mut().ok_or(NO_VOICE)?;
        v.shown = Some(Arc::new(v.full.only_heroes(&heroes)));
        v.scope = Some(heroes);
    }
    voice_info(&state)
}

#[derive(Serialize)]
pub(crate) struct VoicePage {
    pub(crate) matches: usize,
    pub(crate) rows: Vec<VoiceLine>,
}

/// One page of voice events that pass the filter.
#[tauri::command]
pub(crate) fn voice_search(filter: VoiceFilter, offset: usize, limit: usize, state: State<AppState>) -> Result<VoicePage, String> {
    let idx = shown_voices(&state)?;
    let filter = with_edit_sets(filter, &state);
    let mut matches = 0usize;
    let mut rows = Vec::new();
    for l in idx.search(&filter) {
        if matches >= offset && rows.len() < limit.min(1000) {
            rows.push(l.clone());
        }
        matches += 1;
    }
    Ok(VoicePage { matches, rows })
}

/// MP3 bytes of one clip (`.vsnd_c` path from a voice row), for an `<audio>` element.
/// Plays the user's replacement if there is one.
#[tauri::command(async)]
pub(crate) fn voice_audio(clip: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let bytes = view(&state)?.current(&clip).map_err(|e| format!("{clip}: {e}"))?;
    let mp3 = dl_voice::clip_mp3(&bytes).map_err(|e| format!("{clip}: {e}"))?;
    Ok(tauri::ipc::Response::new(mp3))
}

/// Which events files name each clip, built once for these archives.
pub(crate) fn events_map(state: &AppState, layers: &Arc<Layers>) -> Arc<EventsMap> {
    let mut g = held(&state.voice_events_map);
    if let Some((_, map)) = g.as_ref().filter(|(of, _)| Arc::ptr_eq(of, layers)) {
        return map.clone();
    }
    let map = Arc::new(EventsMap::build(layers));
    *g = Some((layers.clone(), map.clone()));
    map
}

pub(crate) type Clips = std::collections::BTreeSet<String>;

/// Rebuilds one events file from its original bytes with every voice edit in `e`, so each event's `vsnd_duration`
/// is its clips' length; a file that comes out unchanged is not kept.
fn rebuild_events(e: &mut Edits, layers: &Layers, file: &str) -> Result<(), String> {
    let original = layers.read(file).map_err(|err| format!("{file}: {err}"))?;
    let read = |p: &str| if layers.contains(p) { layers.read(p).map(Some).map_err(|err| err.to_string()) } else { Ok(None) };
    let rebuilt = dl_voice::update_durations(&original, &*e.voice_edits, &read).map_err(|err| format!("{file}: {err}"))?;
    match rebuilt {
        Some(bytes) => {
            e.voice_events.insert(file.to_string(), bytes.into());
        }
        None if e.voice_events.contains_key(file) => {
            e.voice_events.remove(file);
        }
        None => {}
    }
    Ok(())
}

/// Rebuilds the events files that name any of `clips`; refuses when one of them cannot be read or rebuilt.
pub(crate) fn sync_voice_events(e: &mut Edits, layers: &Layers, map: &EventsMap, clips: &Clips) -> Result<(), String> {
    if let Some(u) = map.unreadable_naming(clips).next() {
        let (of, how) =
            if layers.top().get(&u.file).is_some() { ("the open mod", " Repair that file in the mod, then try again.") } else { ("the game's files", "") };
        return Err(format!("{} in {of} is broken, so this voice change cannot be made. Nothing was changed.{how} ({})", u.file, u.why));
    }
    map.files_naming(clips).into_iter().try_for_each(|file| rebuild_events(e, layers, file))
}

/// The same for taking edits back, which nothing may stop: a file that cannot be rebuilt goes back to the original.
/// Returns those files.
pub(crate) fn follow_voice_events(e: &mut Edits, layers: &Layers, map: &EventsMap, clips: &Clips) -> Vec<String> {
    let mut left: Vec<String> = map.unreadable_naming(clips).map(|u| u.file.clone()).collect();
    left.extend(map.files_naming(clips).into_iter().filter(|f| rebuild_events(e, layers, f).is_err()).map(str::to_string));
    for f in &left {
        if e.voice_events.contains_key(f) {
            e.voice_events.remove(f);
        }
    }
    left
}

/// Every events file built again from the files under it now. Returns those that could not be.
pub(crate) fn rebuild_all_events(e: &mut Edits, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>) -> Vec<String> {
    e.voice_events = Default::default();
    let clips: Clips = e.voice_edits.keys().cloned().collect();
    if clips.is_empty() {
        return Vec::new();
    }
    follow_voice_events(e, layers, &map(), &clips)
}

/// The files under the edits changed: what was built from the old ones is built again.
pub(crate) fn archive_changed(state: &AppState) {
    state.history.archive_changed.store(true, std::sync::atomic::Ordering::Relaxed);
    let Some(layers) = held(&state.vpk).clone() else { return };
    if state.edits().voice_edits.is_empty() {
        return;
    }
    let map = events_map(state, &layers);
    let mut g = held(&state.store);
    if held(&state.vpk).as_ref().is_some_and(|now| Arc::ptr_eq(now, &layers)) {
        rebuild_all_events(&mut g, &layers, || map);
    }
}

/// The edits saved in `dir`, with the events files of their clips rebuilt from the files under them now, and what
/// the creator should know: files that could not be rebuilt, clips the game no longer has.
pub(crate) fn load_saved(dir: &std::path::Path, layers: &Layers, map: impl FnOnce() -> Arc<EventsMap>) -> Result<(Edits, Vec<String>), String> {
    let mut e = saves::read(dir)?;
    let damaged = rebuild_all_events(&mut e, layers, map);
    let mut notes: Vec<String> = damaged.into_iter().map(|f| format!("{f} is damaged, so the lengths of your voicelines in it could not be set.")).collect();
    let there = |c: &str| layers.contains(c) || e.model_edits.values().any(|m| m.files.contains_key(c));
    notes.extend(e.voice_edits.keys().filter(|c| !there(c)).map(|c| format!("{c} is no longer in the game, so your sound for it will not play.")));
    notes.extend(ability_data::put_again(&mut e, layers));
    Ok((e, notes))
}

/// Changes the voice edits with `change` and rebuilds the event files of `clips`, in one step under the store's lock.
/// Taking edits back (`back`) always works; for a new edit nothing is kept when a rebuild fails.
fn write_voice<R>(state: &AppState, of: u64, clips: &Clips, back: bool, change: impl FnOnce(&mut Edits) -> R) -> Result<R, String> {
    loop {
        let layers = held(&state.vpk).clone().ok_or("no VPK open")?;
        let map = events_map(state, &layers);
        let mut g = state.edits_of(of)?;
        // Read again by the watcher meanwhile: build from the new files.
        if !held(&state.vpk).as_ref().is_some_and(|now| Arc::ptr_eq(now, &layers)) {
            continue;
        }
        let mut next = g.clone();
        let out = change(&mut next);
        if back {
            follow_voice_events(&mut next, &layers, &map, clips);
        } else {
            sync_voice_events(&mut next, &layers, &map, clips)?;
        }
        *g = next;
        held(&state.history.steps).edited();
        return Ok(out);
    }
}

#[derive(Serialize)]
pub(crate) struct ReplaceInfo {
    pub(crate) duration: f64,
    pub(crate) rate: u32,
    channels: u32,
    /// The user's MP3 was not in the game's shape and was encoded again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    reencoded: bool,
}

/// Replace clips with the user's sound file (MP3, WAV, OGG, FLAC or M4A).
/// Give every take of a line to make the whole line say the new audio. Each
/// clip being replaced is the template for its new `.vsnd_c`. All or nothing.
#[tauri::command(async)]
pub(crate) fn voice_replace(clips: Vec<String>, audio_path: String, state: State<AppState>) -> Result<ReplaceInfo, String> {
    if clips.is_empty() {
        return Err("no clip to replace".into());
    }
    let of = state.mod_no();
    let audio = dl_voice::load_audio(std::path::Path::new(&audio_path)).map_err(|e| e.to_string())?;
    let mut minted = Vec::with_capacity(clips.len());
    let mut last = None;
    let v = view(&state)?;
    for clip in clips {
        // The clip as it stands now is the template.
        let donor = v.upto(Kind::Voice, &clip).map_err(|e| format!("{clip}: {e}"))?;
        let (compiled, info) = dl_voice::mint_clip(&donor, &audio).map_err(|e| format!("{clip}: {e}"))?;
        last = Some(info);
        minted.push((clip, compiled));
    }
    let changed = minted.iter().map(|(c, _)| c.clone()).collect();
    write_voice(&state, of, &changed, false, |e| {
        for (clip, compiled) in minted {
            e.voice_muted.remove(&clip);
            e.voice_edits.insert(clip, compiled.into());
        }
    })?;
    let info = last.ok_or("no clip to replace")?;
    Ok(ReplaceInfo { duration: info.duration, rate: info.rate, channels: info.channels, reencoded: audio.reencoded })
}

/// Undo a replacement or a mute.
#[tauri::command(async)]
pub(crate) fn voice_revert(clip: String, state: State<AppState>) -> Result<(), String> {
    write_voice(&state, state.mod_no(), &[clip.clone()].into(), true, |e| {
        e.voice_edits.remove(&clip);
        e.voice_muted.remove(&clip);
    })
}

#[derive(Serialize)]
pub(crate) struct EditInfo {
    pub(crate) clip: String,
    /// `true` = silenced, `false` = the user's own audio.
    pub(crate) muted: bool,
}

/// Clips edited so far.
#[tauri::command]
pub(crate) fn voice_edits(state: State<AppState>) -> Vec<EditInfo> {
    let e = state.edits();
    e.voice_edits.keys().map(|c| EditInfo { clip: c.clone(), muted: e.voice_muted.contains(c) }).collect()
}

/// Make clips silent (`mute`), or take the silence off again. Unmuting leaves
/// clips that hold the user's own audio alone. Returns how many changed.
fn set_muted(of: u64, clips: Vec<String>, mute: bool, state: &State<AppState>) -> Result<usize, String> {
    if !mute {
        let changed = clips.iter().cloned().collect();
        return write_voice(state, of, &changed, true, |e| {
            let mut n = 0;
            for c in clips {
                if e.voice_muted.remove(&c) {
                    e.voice_edits.remove(&c);
                    n += 1;
                }
            }
            n
        });
    }
    let vpk = open_archive(state)?;
    let already = state.edits().voice_muted;
    let mut minted = Vec::new();
    for clip in clips.into_iter().filter(|c| !already.contains(c)) {
        // Template from the VPK's own clip, so muting a replaced clip works too.
        let donor = vpk.read(&clip).map_err(|e| format!("{clip}: {e}"))?;
        let silent = dl_voice::mint_silent(&donor).map_err(|e| format!("{clip}: {e}"))?;
        minted.push((clip, silent));
    }
    let n = minted.len();
    let changed = minted.iter().map(|(c, _)| c.clone()).collect();
    write_voice(state, of, &changed, false, |e| {
        for (clip, b) in minted {
            e.voice_muted.insert(clip.clone());
            e.voice_edits.insert(clip, b.into());
        }
    })?;
    Ok(n)
}

/// Mute or unmute the given clips (one line, or one take).
#[tauri::command(async)]
pub(crate) fn voice_mute_clips(clips: Vec<String>, mute: bool, state: State<AppState>) -> Result<usize, String> {
    set_muted(state.mod_no(), clips, mute, &state)
}

/// Mute or unmute every clip of every line that passes the filter (a whole tree branch).
#[tauri::command(async)]
pub(crate) fn voice_mute_matching(filter: VoiceFilter, mute: bool, state: State<AppState>) -> Result<usize, String> {
    let of = state.mod_no();
    let idx = shown_voices(&state)?;
    set_muted(of, idx.clips_matching(&with_edit_sets(filter, &state)), mute, &state)
}

/// The filter, with the edited/muted clip sets its `edited` field looks at.
fn with_edit_sets(mut f: VoiceFilter, state: &State<AppState>) -> VoiceFilter {
    if f.edited.is_some() {
        let e = state.edits();
        f.edited_clips = Arc::new(e.voice_edits.keys().cloned().collect());
        f.muted_clips = Arc::new((*e.voice_muted).clone());
    }
    f
}

/// Save the bytes of a file dropped on the page (the page cannot see its
/// path) to a temp file and return that path. Body = the file; header `x-ext`
/// = its extension. Drops older than an hour are cleaned up on the way.
#[tauri::command]
pub(crate) fn voice_stage_file(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let ext: String =
        request.headers().get("x-ext").and_then(|v| v.to_str().ok()).unwrap_or("bin").chars().filter(char::is_ascii_alphanumeric).take(5).collect();
    let dir = std::env::temp_dir().join("deadlock-tool-drops");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
            if old.is_some_and(|d| d.as_secs() > 3600) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("drop-{n}.{}", if ext.is_empty() { "bin" } else { &ext }));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Put every edit of the lines that pass the filter back to the original (a whole tree branch).
#[tauri::command(async)]
pub(crate) fn voice_revert_matching(filter: VoiceFilter, state: State<AppState>) -> Result<usize, String> {
    let of = state.mod_no();
    let idx = shown_voices(&state)?;
    let clips = idx.clips_matching(&with_edit_sets(filter, &state));
    let changed = clips.iter().cloned().collect();
    write_voice(&state, of, &changed, true, |e| {
        let mut n = 0;
        for c in clips {
            e.voice_muted.remove(&c);
            if e.voice_edits.remove(&c).is_some() {
                n += 1;
            }
        }
        n
    })
}

#[derive(Serialize)]
pub(crate) struct SpreadInfo {
    pub(crate) clips: usize,
    pub(crate) files: usize,
    /// Most times one file was used.
    max_uses: usize,
    /// How many of the user's MP3s were not in the game's shape and were encoded again.
    #[serde(skip_serializing_if = "is_zero")]
    reencoded: usize,
}

pub(crate) fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Replace many clips from several sound files at once: the files are dealt out
/// in shuffled order so each is used about equally and a line's takes differ.
/// `clips` = the takes of one line; else every line that passes `filter`.
#[tauri::command(async)]
pub(crate) fn voice_replace_spread(
    clips: Option<Vec<String>>,
    filter: Option<VoiceFilter>,
    audio_paths: Vec<String>,
    state: State<AppState>,
) -> Result<SpreadInfo, String> {
    if audio_paths.is_empty() {
        return Err("no sound files".into());
    }
    let of = state.mod_no();
    let lines: Vec<Vec<String>> = match (clips, filter) {
        (Some(c), _) => vec![c],
        (None, Some(f)) => {
            let idx = shown_voices(&state)?;
            let f = with_edit_sets(f, &state);
            idx.lines_matching(&f).into_iter().map(|l| l.clips.clone()).collect()
        }
        (None, None) => return Err("nothing to replace".into()),
    };
    let mut mp3s = Vec::with_capacity(audio_paths.len());
    for p in &audio_paths {
        let m = dl_voice::load_audio(std::path::Path::new(p)).map_err(|e| format!("{p}: {e}"))?;
        mp3s.push(m);
    }
    let seed = spread_seed();
    let plan = dl_voice::spread_files(&lines, mp3s.len(), seed);
    if plan.is_empty() {
        return Err("those lines have no clips".into());
    }
    let vpk = open_archive(&state)?;
    let mut minted = Vec::with_capacity(plan.len());
    let mut uses = vec![0usize; mp3s.len()];
    for (clip, f) in plan {
        // the VPK's own clip is the template, so a branch can be re-dealt any number of times
        let donor = vpk.read(&clip).map_err(|e| format!("{clip}: {e}"))?;
        let (b, _) = dl_voice::mint_clip(&donor, &mp3s[f]).map_err(|e| format!("{clip}: {e}"))?;
        uses[f] += 1;
        minted.push((clip, b));
    }
    let n = minted.len();
    let changed = minted.iter().map(|(c, _)| c.clone()).collect();
    write_voice(&state, of, &changed, false, |e| {
        for (clip, b) in minted {
            e.voice_muted.remove(&clip);
            e.voice_edits.insert(clip, b.into());
        }
    })?;
    let reencoded = mp3s.iter().filter(|m| m.reencoded).count();
    Ok(SpreadInfo { clips: n, files: mp3s.len(), max_uses: uses.into_iter().max().unwrap_or(0), reencoded })
}

/// The shuffle seed of `voice_replace_spread`: the clock.
pub(crate) fn spread_seed() -> u64 {
    #[cfg(test)]
    if let Some(s) = seams::SPREAD_SEED.lock().ok().and_then(|g| *g) {
        return s;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

/// The lines that pass the filter, as groups (power1, power2, ..., kill, ...) and topics.
#[tauri::command]
pub(crate) fn voice_tree(filter: VoiceFilter, state: State<AppState>) -> Result<Vec<dl_voice::TreeGroup>, String> {
    let idx = shown_voices(&state)?;
    Ok(idx.tree(&with_edit_sets(filter, &state)))
}

/// Save a clip's audio (the replacement if there is one) as an `.mp3` file.
#[tauri::command(async)]
pub(crate) fn voice_save_clip(clip: String, out_path: String, state: State<AppState>) -> Result<(), String> {
    let bytes = view(&state)?.current(&clip).map_err(|e| format!("{clip}: {e}"))?;
    let mp3 = dl_voice::clip_mp3(&bytes).map_err(|e| format!("{clip}: {e}"))?;
    std::fs::write(&out_path, mp3).map_err(|e| format!("{out_path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, error, open, Files};
    use dl_voice::testdata::{clip, events, wav};
    use s2_kv3::Value as V;
    use serde_json::{json, Value};

    const A1: &str = "sounds/vo/a/power_01.vsnd_c";
    const A2: &str = "sounds/vo/a/power_02.vsnd_c";
    const A3: &str = "sounds/vo/a/kill_01.vsnd_c";
    const B1: &str = "sounds/vo/b/power_01.vsnd_c";
    const N1: &str = "sounds/vo/npc/welcome_01.vsnd_c";
    const EVENTS_A: &str = "soundevents/vo/generated_vo_hero_a.vsndevts_c";

    fn line(clips: &[&str]) -> V {
        let files = clips.iter().map(|c| V::String(c.trim_end_matches("_c").into())).collect();
        V::Object(vec![("vsnd_files".into(), V::Array(files)), ("vsnd_duration".into(), V::Double(1.0))])
    }

    /// Two heroes and one line no hero says, under a mod for hero `a`.
    fn opened() -> (Files, Harness) {
        let f = Files::new();
        let mut game: Vec<(String, Vec<u8>)> = [A1, A2, A3, B1, N1].iter().map(|c| (c.to_string(), clip(1, 4410, -1))).collect();
        game.push((EVENTS_A.into(), events(vec![("a_self_power1_use_01", line(&[A1, A2])), ("a_ally_kill_01", line(&[A3]))])));
        game.push(("soundevents/vo/generated_vo_hero_b.vsndevts_c".into(), events(vec![("b_self_power1_use_01", line(&[B1]))])));
        game.push(("soundevents/vo/shop.vsndevts_c".into(), events(vec![("welcome_01", line(&[N1]))])));
        f.game(game);
        let path = f.0.join("mods").join("one_dir.vpk");
        s2_vpk::write_vpk(&path, &[("models/heroes_staging/a/a.txt".to_string(), b"mod".to_vec())]).unwrap();
        let h = Harness::new();
        open(&h, &f, &path);
        (f, h)
    }

    /// A sound file of `frames` at 44.1 kHz.
    fn sound(f: &Files, name: &str, frames: u32) -> String {
        let p = f.0.join(name);
        std::fs::write(&p, wav(44100, 1, frames)).unwrap();
        p.to_str().unwrap().to_owned()
    }

    fn ids(v: &Value) -> Vec<&str> {
        v.as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect()
    }

    /// The edited clips, and which of them are muted.
    fn edited(h: &Harness) -> Vec<(String, bool)> {
        let all = h.call("voice_edits", json!({})).ok().clone();
        all.as_array().unwrap().iter().map(|e| (e["clip"].as_str().unwrap().to_owned(), e["muted"] == true)).collect()
    }

    fn clips(all: &[(&str, bool)]) -> Vec<(String, bool)> {
        all.iter().map(|(c, m)| (c.to_string(), *m)).collect()
    }

    #[test]
    fn a_mod_shows_the_lines_of_its_heroes_until_others_are_chosen() {
        let (f, h) = opened();
        let info = h.call("voice_open", json!({})).ok().clone();
        assert_eq!((ids(&info["all_heroes"]), ids(&info["others"])), (vec!["a", "b"], vec![dl_voice::NO_HERO]));
        assert_eq!((&info["scope"], &info["detected"], &info["facets"]["total"]), (&json!(["a"]), &json!(["a"]), &json!(2)));
        let other = h.call("voice_set_scope", json!({ "heroes": ["b", dl_voice::NO_HERO] })).ok().clone();
        assert_eq!((&other["scope"], &other["detected"], &other["facets"]["total"]), (&json!(["b", dl_voice::NO_HERO]), &json!(["a"]), &json!(2)));
        assert_eq!(h.call("voice_open", json!({})).ok(), &other, "the choice is kept");

        // The game itself has no choice to make.
        let state = h.state();
        *held(&state.vpk) = Some(Arc::new(Layers::new(s2_vpk::VpkArchive::open(f.game_vpk()).unwrap(), None)));
        clear_voice(&state);
        let all = h.call("voice_open", json!({})).ok().clone();
        assert_eq!((&all["scope"], &all["detected"], &all["facets"]["total"]), (&Value::Null, &json!([]), &json!(4)));
    }

    #[test]
    fn lines_come_page_by_page_and_as_a_tree() {
        let (_f, h) = opened();
        h.call("voice_open", json!({})).ok();
        let page = |filter: Value, offset: usize, limit: usize| {
            let p = h.call("voice_search", json!({ "filter": filter, "offset": offset, "limit": limit })).ok().clone();
            let rows = p["rows"].as_array().unwrap().iter().map(|r| r["event"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
            (p["matches"].as_u64().unwrap(), rows)
        };
        let (kill, power) = ("a_ally_kill_01".to_string(), "a_self_power1_use_01".to_string());
        assert_eq!(page(json!({}), 0, 200), (2, vec![kill.clone(), power.clone()]));
        assert_eq!(page(json!({}), 1, 1), (2, vec![power.clone()]));
        assert_eq!(page(json!({}), 0, 0), (2, vec![]));
        assert_eq!(page(json!({}), 5, 10), (2, vec![]));
        let tree = h.call("voice_tree", json!({ "filter": {} })).ok().clone();
        assert_eq!(ids(&tree), ["power1", "kill"]);
        edit(&h, "voice_mute_clips", json!({ "clips": [A3], "mute": true })).ok();
        assert_eq!(page(json!({ "edited": "muted" }), 0, 200), (1, vec![kill]));
        assert_eq!(page(json!({ "edited": "replaced" }), 0, 200), (0, vec![]));
        assert_eq!(ids(h.call("voice_tree", json!({ "filter": { "edited": "any" } })).ok()), ["kill"]);
    }

    #[test]
    fn a_line_is_replaced_heard_saved_and_put_back() {
        let (f, h) = opened();
        h.call("voice_open", json!({})).ok();
        assert_eq!(error(h.call("voice_audio", json!({ "clip": A1 }))), format!("{A1}: the clip holds PCM16 audio, not MP3"));
        let r = edit(&h, "voice_replace", json!({ "clips": [A1, A2], "audioPath": sound(&f, "tone.wav", 4410) })).ok().clone();
        assert!((r["duration"].as_f64().unwrap() - 0.1).abs() < 1e-6, "{r}");
        assert_eq!((&r["rate"], &r["channels"], r.get("reencoded")), (&json!(44100), &json!(1), None));
        assert_eq!(edited(&h), clips(&[(A1, false), (A2, false)]));
        assert!(h.state().edits().voice_events.contains_key(EVENTS_A));
        let mp3 = h.call("voice_audio", json!({ "clip": A1 })).raw().to_vec();
        let out = f.0.join("a.mp3");
        h.call("voice_save_clip", json!({ "clip": A1, "outPath": out })).ok();
        assert!(!mp3.is_empty() && std::fs::read(&out).unwrap() == mp3);
        let nowhere = f.0.join("none").join("a.mp3");
        assert!(error(h.call("voice_save_clip", json!({ "clip": A1, "outPath": nowhere }))).starts_with(&format!("{}: ", nowhere.display())));
        edit(&h, "voice_revert", json!({ "clip": A1 })).ok();
        assert_eq!(edited(&h), clips(&[(A2, false)]));
        assert_eq!(edit(&h, "voice_revert_matching", json!({ "filter": { "group": "power1" } })).ok(), &json!(1));
        assert!(edited(&h).is_empty() && h.state().edits().voice_events.is_empty());
    }

    #[test]
    fn a_branch_is_muted_and_only_its_silence_is_taken_off() {
        let (f, h) = opened();
        h.call("voice_open", json!({})).ok();
        edit(&h, "voice_replace", json!({ "clips": [A1], "audioPath": sound(&f, "tone.wav", 4410) })).ok();
        let set = |mute: bool, group: Option<&str>| edit(&h, "voice_mute_matching", json!({ "filter": { "group": group }, "mute": mute })).ok().clone();
        assert_eq!(set(false, None), json!(0), "a sound of the user's own stays");
        assert_eq!(edited(&h), clips(&[(A1, false)]));
        assert_eq!(set(true, None), json!(3));
        assert_eq!(set(true, None), json!(0), "they are silent already");
        assert_eq!(edited(&h), clips(&[(A3, true), (A1, true), (A2, true)]));
        assert_eq!(set(false, Some("power1")), json!(2));
        assert_eq!(edited(&h), clips(&[(A3, true)]));
        assert_eq!(edit(&h, "voice_mute_clips", json!({ "clips": [A3, A1], "mute": false })).ok(), &json!(1));
        assert!(edited(&h).is_empty());
    }

    #[test]
    fn several_sounds_are_dealt_out_over_a_branch() {
        let (f, h) = opened();
        h.call("voice_open", json!({})).ok();
        let (one, two) = (sound(&f, "one.wav", 4410), sound(&f, "two.wav", 8820));
        let r = edit(&h, "voice_replace_spread", json!({ "clips": null, "filter": {}, "audioPaths": [one, two] })).ok().clone();
        assert_eq!(r, json!({ "clips": 3, "files": 2, "max_uses": 2 }));
        assert_eq!(edited(&h), clips(&[(A3, false), (A1, false), (A2, false)]));
        let e = h.state().edits();
        assert_ne!(e.voice_edits[A1], e.voice_edits[A2], "two takes of a line get two sounds");
        // The takes of one line win over a filter.
        let r = edit(&h, "voice_replace_spread", json!({ "clips": [B1], "filter": {}, "audioPaths": [one] })).ok().clone();
        assert_eq!(r, json!({ "clips": 1, "files": 1, "max_uses": 1 }));
    }

    #[test]
    fn an_edit_that_fails_halfway_changes_nothing() {
        let (f, h) = opened();
        h.call("voice_open", json!({})).ok();
        let tone = sound(&f, "tone.wav", 4410);
        let gone = "sounds/vo/a/gone.vsnd_c";
        let before = h.state().edits();
        let calls = [
            ("voice_replace", json!({ "clips": [A1, gone], "audioPath": tone })),
            ("voice_replace_spread", json!({ "clips": [A1, gone], "audioPaths": [tone] })),
            ("voice_mute_clips", json!({ "clips": [A1, gone], "mute": true })),
        ];
        for (cmd, args) in calls {
            let e = error(edit(&h, cmd, args));
            assert!(e.starts_with(&format!("{gone}: ")), "{cmd}: {e}");
            assert!(h.state().edits().same_as(&before), "{cmd}");
        }
        let missing = f.0.join("none.wav");
        for (cmd, args) in [
            ("voice_replace", json!({ "clips": [A1], "audioPath": missing })),
            ("voice_replace_spread", json!({ "clips": [A1], "audioPaths": [tone, missing] })),
        ] {
            let e = error(edit(&h, cmd, args));
            assert!(e.starts_with(&format!("{}: ", missing.display())), "{cmd}: {e}");
        }
    }

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        let h = Harness::new();
        let tone = sound(&f, "tone.wav", 4410);
        let calls = [
            ("voice_open", json!({}), "no VPK open"),
            ("voice_set_scope", json!({ "heroes": [] }), NO_VOICE),
            ("voice_search", json!({ "filter": {}, "offset": 0, "limit": 1 }), NO_VOICE),
            ("voice_tree", json!({ "filter": {} }), NO_VOICE),
            ("voice_audio", json!({ "clip": A1 }), "no VPK open"),
            ("voice_save_clip", json!({ "clip": A1, "outPath": "x.mp3" }), "no VPK open"),
            ("voice_replace", json!({ "clips": [], "audioPath": "" }), "no clip to replace"),
            ("voice_replace", json!({ "clips": [A1], "audioPath": tone }), "no VPK open"),
            ("voice_revert", json!({ "clip": A1 }), "no VPK open"),
            ("voice_mute_clips", json!({ "clips": [A1], "mute": true }), "no VPK open"),
            ("voice_mute_matching", json!({ "filter": {}, "mute": true }), NO_VOICE),
            ("voice_revert_matching", json!({ "filter": {} }), NO_VOICE),
            ("voice_replace_spread", json!({ "audioPaths": [] }), "no sound files"),
            ("voice_replace_spread", json!({ "audioPaths": [tone] }), "nothing to replace"),
            ("voice_replace_spread", json!({ "filter": {}, "audioPaths": [tone] }), NO_VOICE),
            ("voice_replace_spread", json!({ "clips": [], "audioPaths": [tone] }), "those lines have no clips"),
            ("voice_replace_spread", json!({ "clips": [A1], "audioPaths": [tone] }), "no VPK open"),
        ];
        for (cmd, args, why) in calls {
            assert_eq!(error(h.call(cmd, args)), why, "{cmd}");
        }
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        assert!(error(h.call("voice_open", json!({}))).starts_with("no voice files (soundevents/vo/*.vsndevts_c)"));
    }

    #[test]
    fn a_dropped_file_is_kept_with_its_ending() {
        let h = Harness::new();
        let ends = |headers: &[(&str, &str)]| {
            let path = h.call_bytes("voice_stage_file", b"sound".to_vec(), headers).ok().as_str().unwrap().to_owned();
            assert_eq!(std::fs::read(&path).unwrap(), b"sound");
            std::fs::remove_file(&path).unwrap();
            path.rsplit_once('.').unwrap().1.to_owned()
        };
        assert_eq!(ends(&[("x-ext", "wav")]), "wav");
        assert_eq!(ends(&[("x-ext", "../M4a.exe")]), "M4aex", "only letters and digits, five at most");
        assert_eq!((ends(&[("x-ext", "..")]), ends(&[])), ("bin".into(), "bin".into()));
        assert!(matches!(h.call("voice_stage_file", json!({})), Reply::Err(e) if e == "expected the file's bytes"));
    }
}
