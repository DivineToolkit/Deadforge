//! The Voicelines page's commands, and the voice edits kept until packed. The work is in `dl_voice`.

use dl_voice::{EventsMap, LineTakes, Prepared, Rebuilt, VoiceFilter, VoiceIndex, VoiceInfo, VoicePage};
use dl_workspace::Kind;
use s2_vpk::Layers;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, Runtime, State};

use super::error::AppError;
use super::jobs::{self, run_blocking, Progress};

#[cfg(test)]
use super::seams;
use super::{ability_data, held, open_archive, saves, select, view, AppState, Edits, Voices};

const NO_VOICE: &str = "voicelines not loaded";

/// Runs `f` off the threads that answer the page.
async fn with<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    f: impl FnOnce(&State<AppState>) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    run_blocking(move || f(&app.state())).await
}

/// The voicelines the page lists.
fn shown_voices(state: &AppState) -> Result<Arc<VoiceIndex>, AppError> {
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

fn voice_info(state: &State<AppState>) -> Result<VoiceInfo, AppError> {
    let Voices { full, shown: Some(shown), scope } = held(&state.voice).clone().ok_or(NO_VOICE)? else { return Err(NO_VOICE.into()) };
    let layers = open_archive(state)?;
    Ok(VoiceInfo::new(&full, &shown, scope, &playable(state, full.heroes()), &layers))
}

/// Those of `heroes` the hero select screen shows; all of them when it cannot be read.
pub(crate) fn playable(state: &State<AppState>, heroes: Vec<String>) -> Vec<String> {
    let known: std::collections::BTreeSet<String> = select::hero_codes(state);
    heroes.into_iter().filter(|h| known.is_empty() || known.contains(h)).collect()
}

/// Build (or reuse) the voiceline index. A mod VPK shows voicelines only for the
/// heroes it is for (found from its files; changeable with `voice_set_scope`).
#[tauri::command]
pub(crate) async fn voice_open<R: Runtime>(app: AppHandle<R>) -> Result<VoiceInfo, AppError> {
    let is_read = {
        let state = app.state::<AppState>();
        open_archive(&state)?;
        shown_voices(&state).is_ok()
    };
    if is_read {
        return with(app, voice_info).await;
    }
    jobs::run(app, "voice_open", |state, job| {
        read_voices(state, job)?;
        voice_info(state)
    })
    .await
}

fn read_voices(state: &State<AppState>, job: &dyn Progress) -> Result<(), AppError> {
    let layers = open_archive(state)?;
    let full = Arc::new(VoiceIndex::build_telling(&layers, |done, total, file| job.go_on(done, total, file))?);
    let shown = full.shown_for(&layers, &playable(state, full.heroes()));
    if !keep_voices(state, &layers, Voices { full, shown: Some(shown), scope: None }) {
        return Err("The opened files changed while the voicelines were read. Open the page again.".into());
    }
    Ok(())
}

/// Choose which heroes' voicelines are shown (mod VPKs only).
#[tauri::command]
pub(crate) async fn voice_set_scope<R: Runtime>(app: AppHandle<R>, heroes: Vec<String>) -> Result<VoiceInfo, AppError> {
    with(app, move |state| {
        {
            let mut voice = held(&state.voice);
            let v = voice.as_mut().ok_or(NO_VOICE)?;
            v.shown = Some(Arc::new(v.full.only_heroes(&heroes)));
            v.scope = Some(heroes);
        }
        voice_info(state)
    })
    .await
}

/// One page of voice events that pass the filter; one of no rows tells what a change of them all touches,
/// or of the takes of `line`.
#[tauri::command]
pub(crate) async fn voice_search<R: Runtime>(
    app: AppHandle<R>,
    filter: VoiceFilter,
    offset: usize,
    limit: usize,
    line: Option<LineTakes>,
) -> Result<VoicePage, AppError> {
    with(app, move |state| {
        let shown = shown_voices(state)?;
        let filter = with_edit_sets(filter, state);
        let mut page = shown.page(&filter, offset, limit);
        if limit == 0 {
            let full = held(&state.voice).as_ref().map(|v| v.full.clone()).ok_or(NO_VOICE)?;
            page.touched = Some(line.map_or_else(|| shown.touched(&filter, &full), |l| full.touched_by(&l)));
        }
        Ok(page)
    })
    .await
}

/// MP3 bytes of one clip (`.vsnd_c` path from a voice row), for an `<audio>` element.
/// Plays the user's replacement if there is one.
#[tauri::command]
pub(crate) async fn voice_audio<R: Runtime>(app: AppHandle<R>, clip: String) -> Result<Response, AppError> {
    with(app, move |state| Ok(Response::new(mp3_of(state, &clip)?))).await
}

fn mp3_of(state: &AppState, clip: &str) -> Result<Vec<u8>, String> {
    // What is not held is named by its own words.
    let said = |e: s2_vpk::VpkError| if crate::error::not_held(&e).is_some() { crate::error::vpk_words(&e) } else { format!("{clip}: {e}") };
    let bytes = view(state)?.current(clip).map_err(said)?;
    dl_voice::clip_mp3(&bytes).map_err(|e| format!("{clip}: {e}"))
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

/// Keeps the rebuilt events files, so each event's `vsnd_duration` is its clips' length; one that is as the
/// original is not kept.
fn put_events(e: &mut Edits, files: Rebuilt) {
    for (file, now) in files {
        match now {
            Some(bytes) => drop(e.voice_events.insert(file, bytes.into())),
            None if e.voice_events.contains_key(&file) => drop(e.voice_events.remove(&file)),
            None => {}
        }
    }
}

/// Rebuilds the events files that name any of `clips`; refuses when one of them cannot be read or rebuilt.
pub(crate) fn sync_voice_events(e: &mut Edits, layers: &Layers, map: &EventsMap, clips: &Clips) -> Result<(), String> {
    let files = map.follow(layers, clips, &*e.voice_edits).map_err(|e| e.to_string())?;
    put_events(e, files);
    Ok(())
}

/// The same for taking edits back, which nothing may stop: a file that cannot be rebuilt goes back to the original.
/// Returns those files.
pub(crate) fn follow_voice_events(e: &mut Edits, layers: &Layers, map: &EventsMap, clips: &Clips) -> Vec<String> {
    let (files, left) = map.follow_back(layers, clips, &*e.voice_edits);
    put_events(e, files);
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
#[tauri::command]
pub(crate) async fn voice_replace<R: Runtime>(app: AppHandle<R>, clips: Vec<String>, audio_path: String) -> Result<ReplaceInfo, AppError> {
    with(app, move |state| replace(state, clips, &audio_path)).await
}

fn replace(state: &State<AppState>, clips: Vec<String>, audio_path: &str) -> Result<ReplaceInfo, AppError> {
    if clips.is_empty() {
        return Err("no clip to replace".into());
    }
    let of = state.mod_no();
    let audio = [dl_voice::load_audio(Path::new(audio_path))?];
    let v = view(state)?;
    // Each clip as it stands now is the template.
    let plan = clips.into_iter().map(|c| (c, 0)).collect();
    let made = dl_voice::mint_plan(plan, &audio, |c| v.upto(Kind::Voice, c), |done, total, clip| ().go_on(done, total, clip))?;
    keep_clips(state, of, made.clips, false)?;
    let info = made.last.ok_or("no clip to replace")?;
    Ok(ReplaceInfo { duration: info.duration, rate: info.rate, channels: info.channels, reencoded: audio[0].reencoded })
}

/// Keeps the new files of clips, silent ones or the user's own sounds. Returns how many there are.
fn keep_clips(state: &AppState, of: u64, clips: dl_voice::NewClips, is_silent: bool) -> Result<usize, String> {
    let n = clips.len();
    let changed = clips.iter().map(|(c, _)| c.clone()).collect();
    write_voice(state, of, &changed, false, |e| {
        for (clip, bytes) in clips {
            if is_silent {
                e.voice_muted.insert(clip.clone());
            } else {
                e.voice_muted.remove(&clip);
            }
            e.voice_edits.insert(clip, bytes.into());
        }
    })?;
    Ok(n)
}

/// Undo a replacement or a mute.
#[tauri::command]
pub(crate) async fn voice_revert<R: Runtime>(app: AppHandle<R>, clip: String) -> Result<(), AppError> {
    with(app, move |state| {
        put_back(state, state.mod_no(), vec![clip])?;
        Ok(())
    })
    .await
}

/// Puts clips back to the original. Returns how many were edited.
fn put_back(state: &AppState, of: u64, clips: Vec<String>) -> Result<usize, String> {
    let changed = clips.iter().cloned().collect();
    write_voice(state, of, &changed, true, |e| {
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

/// Takes the silence off clips; those that hold the user's own audio are left alone. Returns how many changed.
fn unmute(state: &AppState, of: u64, clips: Vec<String>) -> Result<usize, String> {
    let changed = clips.iter().cloned().collect();
    write_voice(state, of, &changed, true, |e| {
        let mut n = 0;
        for c in clips {
            if e.voice_muted.remove(&c) {
                e.voice_edits.remove(&c);
                n += 1;
            }
        }
        n
    })
}

/// Makes clips silent. Returns how many changed.
fn mute(state: &State<AppState>, job: &dyn Progress, of: u64, mut clips: Vec<String>) -> Result<usize, AppError> {
    let layers = open_archive(state)?;
    let already = state.edits().voice_muted;
    clips.retain(|c| !already.contains(c));
    // The VPK's own clip is the template, so muting a replaced clip works too.
    let made = dl_voice::mint_silence(clips, |c| layers.read(c), |done, total, clip| job.go_on(done, total, clip))?;
    Ok(keep_clips(state, of, made, true)?)
}

/// Mute or unmute the given clips (one line, or one take).
#[tauri::command]
pub(crate) async fn voice_mute_clips<R: Runtime>(app: AppHandle<R>, clips: Vec<String>, mute: bool) -> Result<usize, AppError> {
    with(app, move |state| {
        let of = state.mod_no();
        if mute {
            self::mute(state, &(), of, clips)
        } else {
            Ok(unmute(state, of, clips)?)
        }
    })
    .await
}

/// Mute or unmute every clip of every line that passes the filter (a whole tree branch).
#[tauri::command]
pub(crate) async fn voice_mute_matching<R: Runtime>(app: AppHandle<R>, filter: VoiceFilter, mute: bool) -> Result<usize, AppError> {
    if !mute {
        return with(app, move |state| Ok(unmute(state, state.mod_no(), clips_matching(state, filter)?)?)).await;
    }
    jobs::run(app, "voice_mute", move |state, job| {
        let of = state.mod_no();
        self::mute(state, job, of, clips_matching(state, filter)?)
    })
    .await
}

/// Every clip of the lines that pass the filter.
fn clips_matching(state: &State<AppState>, filter: VoiceFilter) -> Result<Vec<String>, AppError> {
    Ok(shown_voices(state)?.clips_matching(&with_edit_sets(filter, state)))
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
/// = its extension. Drops older than an hour are cleaned up on the way. A large
/// file comes in parts: with header `x-to`, the name of the file an earlier part
/// made, the bytes go to its end.
#[tauri::command]
pub(crate) async fn voice_stage_file(request: Request<'_>) -> Result<String, AppError> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let ext: String =
        request.headers().get("x-ext").and_then(|v| v.to_str().ok()).unwrap_or("bin").chars().filter(char::is_ascii_alphanumeric).take(5).collect();
    let to = request.headers().get("x-to").and_then(|v| v.to_str().ok()).map(str::to_owned);
    let bytes = bytes.clone();
    run_blocking(move || to.map_or_else(|| stage(&ext, &bytes), |to| stage_more(&to, &bytes))).await
}

fn drops() -> PathBuf {
    std::env::temp_dir().join("deadlock-tool-drops")
}

/// The file `name` that [`stage`] made.
fn staged(name: &str) -> Option<PathBuf> {
    let ours = name.strip_prefix("drop-").is_some_and(|r| r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.'));
    Some(drops().join(name)).filter(|p| ours && p.is_file())
}

fn stage_more(name: &str, bytes: &[u8]) -> Result<String, String> {
    let path = staged(name).ok_or("the first part of the dropped file is gone: drop it again")?;
    let put = std::fs::File::options().append(true).open(&path).and_then(|mut f| std::io::Write::write_all(&mut f, bytes));
    put.map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Deletes the file at `path` when it is only the copy of something dropped on the page.
pub(crate) fn unstage(path: &Path) {
    let ours = path.file_name().and_then(|n| staged(&n.to_string_lossy()));
    if let Some(p) = ours.filter(|p| p == path) {
        let _ = std::fs::remove_file(p);
    }
}

fn stage(ext: &str, bytes: &[u8]) -> Result<String, String> {
    let dir = drops();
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
    let path = dir.join(format!("drop-{n}.{}", if ext.is_empty() { "bin" } else { ext }));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Put every edit of the lines that pass the filter back to the original (a whole tree branch).
#[tauri::command]
pub(crate) async fn voice_revert_matching<R: Runtime>(app: AppHandle<R>, filter: VoiceFilter) -> Result<usize, AppError> {
    with(app, move |state| {
        let of = state.mod_no();
        Ok(put_back(state, of, clips_matching(state, filter)?)?)
    })
    .await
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
#[tauri::command]
pub(crate) async fn voice_replace_spread<R: Runtime>(
    app: AppHandle<R>,
    clips: Option<Vec<String>>,
    filter: Option<VoiceFilter>,
    audio_paths: Vec<String>,
) -> Result<SpreadInfo, AppError> {
    jobs::run(app, "voice_replace", move |state, job| spread(state, job, clips, filter, &audio_paths)).await
}

fn spread(
    state: &State<AppState>,
    job: &dyn Progress,
    clips: Option<Vec<String>>,
    filter: Option<VoiceFilter>,
    audio_paths: &[String],
) -> Result<SpreadInfo, AppError> {
    if audio_paths.is_empty() {
        return Err("no sound files".into());
    }
    let of = state.mod_no();
    let lines: Vec<Vec<String>> = match (clips, filter) {
        (Some(c), _) => vec![c],
        (None, Some(f)) => {
            let f = with_edit_sets(f, state);
            shown_voices(state)?.lines_matching(&f).into_iter().map(|l| l.clips.clone()).collect()
        }
        (None, None) => return Err("nothing to replace".into()),
    };
    let load = |p: &String| -> Result<Prepared, AppError> {
        // How many clips there are is known after the sounds.
        job.go_on(0, 0, p)?;
        // A file that could not be read is named already.
        let named = |e: String| if e.starts_with(p.as_str()) { e } else { format!("{p}: {e}") };
        Ok(dl_voice::load_audio(Path::new(p)).map_err(|e| named(e.to_string()))?)
    };
    let audio = audio_paths.iter().map(load).collect::<Result<Vec<_>, _>>()?;
    let plan = dl_voice::spread_files(&lines, audio.len(), spread_seed());
    if plan.is_empty() {
        return Err("those lines have no clips".into());
    }
    let layers = open_archive(state)?;
    // The VPK's own clip is the template, so a branch can be re-dealt any number of times.
    let made = dl_voice::mint_plan(plan, &audio, |c| layers.read(c), |done, total, clip| job.go_on(done, total, clip))?;
    let clips = keep_clips(state, of, made.clips, false)?;
    let reencoded = audio.iter().filter(|a| a.reencoded).count();
    Ok(SpreadInfo { clips, files: audio.len(), max_uses: made.max_uses, reencoded })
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
pub(crate) async fn voice_tree<R: Runtime>(app: AppHandle<R>, filter: VoiceFilter) -> Result<Vec<dl_voice::TreeGroup>, AppError> {
    with(app, move |state| Ok(shown_voices(state)?.tree(&with_edit_sets(filter, state)))).await
}

/// Save a clip's audio (the replacement if there is one) as an `.mp3` file.
#[tauri::command]
pub(crate) async fn voice_save_clip<R: Runtime>(app: AppHandle<R>, clip: String, out_path: String) -> Result<(), AppError> {
    with(app, move |state| {
        let mp3 = mp3_of(state, &clip)?;
        std::fs::write(&out_path, mp3).map_err(|e| AppError::internal(format!("{out_path}: {e}")))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, error, open, Files};
    use dl_voice::testdata::{clip, events, wav};
    use s2_kv3::Value as V;
    use serde_json::{json, Value};
    use std::sync::Mutex;
    use tauri::Listener;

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
    fn what_a_branch_would_change_is_counted_as_the_command_changes_it() {
        let (f, h) = opened();
        h.call("voice_open", json!({})).ok();
        h.call("voice_set_scope", json!({ "heroes": ["a", "b", dl_voice::NO_HERO] })).ok();
        let tone = sound(&f, "tone.wav", 4410);
        let no_hero = dl_voice::NO_HERO;
        for (filter, lines, clips, speakers) in [
            (json!({}), 4, 5, vec![no_hero, "a", "b"]),
            (json!({ "hero": "a" }), 2, 3, vec!["a"]),
            (json!({ "text": "kill" }), 1, 1, vec!["a"]),
            (json!({ "group": "power1" }), 2, 3, vec!["a", "b"]),
            (json!({ "group": "power1", "hero": "b" }), 1, 1, vec!["b"]),
            (json!({ "text": "nothing" }), 0, 0, vec![]),
        ] {
            let page = h.call("voice_search", json!({ "filter": filter, "offset": 0, "limit": 0 })).ok().clone();
            assert_eq!(page["touched"], json!({ "lines": lines, "clips": clips, "speakers": speakers, "also": [] }), "{filter}");
            if clips > 0 {
                let r = edit(&h, "voice_replace_spread", json!({ "filter": filter, "audioPaths": [tone] })).ok().clone();
                assert_eq!((&r["clips"], edited(&h).len()), (&json!(clips), clips), "{filter}");
                edit(&h, "voice_revert_matching", json!({ "filter": {} })).ok();
            }
            assert_eq!(edit(&h, "voice_mute_matching", json!({ "filter": filter, "mute": true })).ok(), &json!(clips), "{filter}");
            edit(&h, "voice_revert_matching", json!({ "filter": {} })).ok();
        }
        let page = h.call("voice_search", json!({ "filter": {}, "offset": 0, "limit": 1 })).ok().clone();
        assert!(page.get("touched").is_none());
    }

    #[test]
    fn lines_outside_a_branch_that_share_its_takes_are_told_and_change_too() {
        let f = Files::new();
        let mut game: Vec<(String, Vec<u8>)> = [A1, A2, A3].iter().map(|c| (c.to_string(), clip(1, 4410, -1))).collect();
        game.push((EVENTS_A.into(), events(vec![("a_self_power1_use_01", line(&[A1, A2])), ("a_ally_kill_01", line(&[A2, A3]))])));
        // Hero b is not among the lines the page shows.
        game.push(("soundevents/vo/generated_vo_hero_b.vsndevts_c".into(), events(vec![("b_self_power1_use_01", line(&[A1]))])));
        f.game(game);
        let path = f.0.join("mods").join("one_dir.vpk");
        s2_vpk::write_vpk(&path, &[("models/heroes_staging/a/a.txt".to_string(), b"mod".to_vec())]).unwrap();
        let h = Harness::new();
        open(&h, &f, &path);
        h.call("voice_open", json!({})).ok();
        let touched = |filter: &Value| h.call("voice_search", json!({ "filter": filter, "offset": 0, "limit": 0 })).ok()["touched"].clone();
        // The takes each line plays now, by who says it.
        let lines = [
            (json!({ "speaker": "a", "label": "ally kill" }), vec![A2, A3]),
            (json!({ "speaker": "a", "label": "self power1 use" }), vec![A1, A2]),
            (json!({ "speaker": "b", "label": "self power1 use" }), vec![A1]),
        ];
        let tone = sound(&f, "tone.wav", 4410);
        for (filter, inside) in [(json!({ "group": "power1" }), vec![1]), (json!({ "group": "kill" }), vec![0]), (json!({}), vec![0, 1])] {
            let said = touched(&filter)["also"].as_array().unwrap().clone();
            for (cmd, args) in [
                ("voice_replace_spread", json!({ "filter": filter, "audioPaths": [tone] })),
                ("voice_mute_matching", json!({ "filter": filter, "mute": true })),
            ] {
                edit(&h, cmd, args).ok();
                let now = edited(&h);
                let changed = lines.iter().enumerate().filter(|(i, (_, takes))| !inside.contains(i) && now.iter().any(|(c, _)| takes.contains(&c.as_str())));
                assert_eq!(said, changed.map(|(_, (who, _))| who.clone()).collect::<Vec<_>>(), "{cmd} {filter}");
                edit(&h, "voice_revert_matching", json!({ "filter": {} })).ok();
            }
        }
        assert_eq!(touched(&json!({ "group": "power1" }))["also"].as_array().unwrap().len(), 2);

        // One line from its row: all its takes, or one of them.
        for (takes, others) in [(vec![A1, A2], vec![0, 2]), (vec![A1], vec![2]), (vec![A2], vec![0])] {
            let row = json!({ "event": "a_self_power1_use_01", "source": EVENTS_A, "clips": takes });
            let page = h.call("voice_search", json!({ "filter": {}, "offset": 0, "limit": 0, "line": row })).ok().clone();
            let also: Vec<_> = others.iter().map(|i: &usize| lines[*i].0.clone()).collect();
            assert_eq!(page["touched"], json!({ "lines": 1, "clips": takes.len(), "speakers": ["a"], "also": also }), "{takes:?}");
            for (cmd, args) in [("voice_replace", json!({ "clips": takes, "audioPath": tone })), ("voice_mute_clips", json!({ "clips": takes, "mute": true }))]
            {
                edit(&h, cmd, args).ok();
                let now = edited(&h);
                let changed: Vec<usize> = [0, 2].into_iter().filter(|i| now.iter().any(|(c, _)| lines[*i].1.contains(&c.as_str()))).collect();
                assert_eq!(changed, others, "{cmd} {takes:?}");
                edit(&h, "voice_revert_matching", json!({ "filter": {} })).ok();
            }
        }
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
        assert_eq!(
            error(h.call("voice_open", json!({}))),
            "Neither your mod nor the linked game has voicelines. Link the game's pak01_dir.vpk in the VPK Browser."
        );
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

    #[test]
    fn a_large_dropped_file_comes_in_parts() {
        let h = Harness::new();
        let path = PathBuf::from(h.call_bytes("voice_stage_file", b"one ".to_vec(), &[("x-ext", "vpk")]).ok().as_str().unwrap());
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(h.call_bytes("voice_stage_file", b"two".to_vec(), &[("x-to", name)]).ok().as_str(), path.to_str());
        assert_eq!(std::fs::read(&path).unwrap(), b"one two");
        for other in ["drop-1.vpk", "../drop-1.vpk", "notes.txt"] {
            assert!(
                matches!(h.call_bytes("voice_stage_file", b"x".to_vec(), &[("x-to", other)]), Reply::Err(e) if e == "the first part of the dropped file is gone: drop it again"),
                "{other}"
            );
        }
        let mine = std::env::temp_dir().join(name);
        std::fs::write(&mine, "mine").unwrap();
        super::unstage(&mine);
        super::unstage(&path);
        assert!(mine.is_file() && !path.exists(), "only what was dropped is deleted");
        std::fs::remove_file(mine).unwrap();
    }

    /// Calls `cmd` and gives its reply and the `job` events; with `cancel` the page cancels at the first.
    fn job_of(h: &Harness, cmd: &str, args: Value, cancel: bool) -> (Reply, Vec<Value>) {
        let events: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (sink, app) = (events.clone(), h.window());
        let id = h.window().listen_any("job", move |e| {
            let e: Value = serde_json::from_str(e.payload()).unwrap();
            if cancel {
                app.state::<jobs::Jobs>().cancel(e["id"].as_u64().unwrap());
            }
            held(&sink).push(e);
        });
        let reply = h.call(cmd, args);
        h.window().unlisten(id);
        let events = std::mem::take(&mut *held(&events));
        (reply, events)
    }

    /// The kind of a job, how far it came and how it ended.
    fn ended(events: &[Value]) -> (&str, u64, u64, &str) {
        let e = events.last().unwrap();
        (e["kind"].as_str().unwrap(), e["done"].as_u64().unwrap(), e["total"].as_u64().unwrap(), e["outcome"].as_str().unwrap())
    }

    #[test]
    fn long_work_is_a_job_that_can_be_stopped() {
        let (f, h) = opened();
        let (r, events) = job_of(&h, "voice_open", json!({}), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", ("voice_open", 0, 3, "cancelled")));
        assert!(held(&h.state().voice).is_none());
        let (r, events) = job_of(&h, "voice_open", json!({}), false);
        assert_eq!((r.ok()["facets"]["total"].as_u64(), ended(&events)), (Some(2), ("voice_open", 3, 3, "done")));
        assert!(job_of(&h, "voice_open", json!({}), false).1.is_empty(), "read already");

        let before = h.state().edits();
        let mute = json!({ "filter": {}, "mute": true });
        let deal = json!({ "filter": {}, "audioPaths": [sound(&f, "tone.wav", 4410)] });
        let (r, events) = job_of(&h, "voice_mute_matching", mute.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", ("voice_mute", 0, 3, "cancelled")));
        let (r, events) = job_of(&h, "voice_replace_spread", deal.clone(), true);
        assert_eq!((error(r).as_str(), ended(&events)), ("Cancelled.", ("voice_replace", 0, 0, "cancelled")));
        assert!(h.state().edits().same_as(&before));

        let (r, events) = job_of(&h, "voice_mute_matching", mute, false);
        assert_eq!((r.ok(), ended(&events)), (&json!(3), ("voice_mute", 3, 3, "done")));
        let (r, events) = job_of(&h, "voice_replace_spread", deal, false);
        assert_eq!((r.ok()["clips"].as_u64(), ended(&events)), (Some(3), ("voice_replace", 3, 3, "done")));
        let unmute = json!({ "filter": {}, "mute": false });
        assert!(job_of(&h, "voice_mute_matching", unmute, false).1.is_empty(), "taking silence off is quick");
    }

    /// Stops the work when this many clips are done.
    struct StopAt(usize);

    impl Progress for StopAt {
        fn step(&self, done: usize, total: usize, _: &str) -> std::ops::ControlFlow<()> {
            if total > 0 && done == self.0 {
                std::ops::ControlFlow::Break(())
            } else {
                std::ops::ControlFlow::Continue(())
            }
        }
    }

    #[test]
    fn stopped_at_any_clip_nothing_is_kept() {
        let (f, h) = opened();
        h.call("voice_open", json!({})).ok();
        let (state, tone) = (h.state(), [sound(&f, "tone.wav", 4410)]);
        let before = state.edits();
        let all = || vec![A1.to_string(), A2.into(), A3.into()];
        for n in 0..=3 {
            assert_eq!(mute(&state, &StopAt(n), state.mod_no(), all()).unwrap_err(), AppError::cancelled(), "mute {n}");
            let e = spread(&state, &StopAt(n), Some(all()), None, &tone).err().unwrap();
            assert_eq!(e, AppError::cancelled(), "spread {n}");
        }
        assert!(state.edits().same_as(&before));
    }
}
