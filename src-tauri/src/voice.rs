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
