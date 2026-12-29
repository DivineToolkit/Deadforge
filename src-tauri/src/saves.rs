//! Saved edits: one entry per edit with the fields it keeps, the blob of each path it writes,
//! named by its content, and what each of those paths held below it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dl_workspace::{Blob, BlobStore, Kind};
use s2_vpk::{Layers, VpkArchive};
use serde::{Deserialize, Serialize};

use super::particle_edit::{Look, Own, VfxEdit};
use super::physics::{PhysEdit, PhysSettings};
use super::{ability_data, AnimEdit, Edits, MatEdit, ModelEdit, TexEdit};

/// The format this build writes and reads.
pub const FORMAT: u64 = 2;

/// CRC-32 and length of a path's bytes.
pub type Fingerprint = (u32, usize);

/// The blobs of the last save with their names, by where their bytes are. A blob kept here keeps
/// its bytes, so the same address and length are the same bytes and are not hashed again.
#[derive(Default)]
pub struct Names(BTreeMap<(usize, usize), (Blob, String)>);

#[derive(Serialize, Deserialize)]
struct Save {
    format: u64,
    /// The app version that wrote it.
    app: String,
    /// The game build it was made on, when the game was found.
    game_build: Option<u64>,
    vpk: String,
    /// What was in that file (`backups::content_of`).
    #[serde(default, rename = "mod", skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    edits: Vec<Entry>,
}

/// The file a save is made on.
#[derive(Default)]
pub struct MadeOn {
    pub vpk: String,
    pub content: Option<String>,
    pub game_build: Option<u64>,
}

/// One edit: its kind and fields, the blob of each path it writes, and the fingerprint of what
/// each of those paths held below it when it was saved.
#[derive(Serialize, Deserialize)]
struct Entry {
    id: u64,
    #[serde(flatten)]
    edit: Saved,
    out: BTreeMap<String, String>,
    input: BTreeMap<String, Fingerprint>,
}

/// What each kind of edit keeps besides its bytes.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "edit", rename_all = "snake_case")]
enum Saved {
    Voice {
        path: String,
        muted: bool,
    },
    Particle {
        path: String,
        changed: usize,
        skipped: usize,
        hidden: bool,
        /// How the recolor page made it; a save from before the effect editor does not say.
        #[serde(default, skip_serializing_if = "Look::is_none")]
        look: Look,
        /// The effect editor's changes. The file they start from and the one they give are under names of their own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        changes: Option<Arc<dl_effect_edit::Saved>>,
    },
    ModelSwap {
        target: String,
        source: String,
        model: String,
        missing: Vec<String>,
    },
    Texture {
        path: String,
        transparent: f32,
        #[serde(default)]
        alpha: bool,
        /// Its colours come from the file under [`picture_of`].
        #[serde(default)]
        picture: bool,
        /// Each material whose picture it holds, and that material's colour texture.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        given: BTreeMap<String, String>,
    },
    Material {
        path: String,
        textures: BTreeSet<String>,
    },
    Graph {
        path: String,
        swaps: BTreeMap<String, String>,
        loops: Vec<(usize, bool)>,
    },
    Clip {
        path: String,
        soft: bool,
        embedded: Option<String>,
        placed: Option<(String, String, String)>,
    },
    Physics {
        path: String,
        settings: PhysSettings,
        skipped: usize,
    },
    Data {
        path: String,
        names: ability_data::Names,
    },
}

impl Saved {
    /// What the edit is of: a save holds one edit of each.
    fn of(&self) -> (&'static str, &str) {
        match self {
            Saved::Voice { path, .. } => ("voice", path),
            Saved::Particle { path, .. } => ("particle", path),
            Saved::ModelSwap { target, .. } => ("model swap", target),
            Saved::Texture { path, .. } => ("texture", path),
            Saved::Material { path, .. } => ("material", path),
            Saved::Graph { path, .. } => ("animation graph", path),
            Saved::Clip { path, .. } => ("animation clip", path),
            Saved::Physics { path, .. } => ("physics", path),
            Saved::Data { path, .. } => ("ability data", path),
        }
    }
}

/// Where a save keeps the image file given to the texture at `path`: no path of the game.
fn picture_of(path: &str) -> String {
    format!("{path}{PICTURE}")
}

const PICTURE: &str = "#picture";
/// The files the effect editor began with and made, before the recolor.
const START: &str = "#start";
const EDITED: &str = "#edited";

/// The build of the game under `layers`, when it is an install Steam keeps.
pub fn game_build(layers: &Layers) -> Option<u64> {
    let root = layers.base()?.dir_path().ancestors().nth(3)?;
    dl_game::GameInstall::at(root).ok()?.build_id()
}

/// Writes `e` into `dir`: the blobs not there yet, then the manifest in one rename, then the
/// blobs it no longer names. `below` gives what a path holds under a kind.
pub fn write(dir: &Path, on: MadeOn, e: &Edits, below: &dyn Fn(Kind, &str) -> Option<Fingerprint>, names: &mut Names) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    let store = BlobStore::new(dir.join("blobs"));
    std::fs::create_dir_all(dir.join("blobs")).map_err(err)?;
    let mut now = BTreeMap::new();
    let edits = entries(
        e,
        &mut |b| {
            let at = (b.as_ptr() as usize, b.len());
            let n = names.0.get(&at).map_or_else(|| BlobStore::name(b), |(_, n)| n.clone());
            store.put_as(&n, b).map_err(err)?;
            now.insert(at, (b.clone(), n.clone()));
            Ok(n)
        },
        below,
    )?;
    let m = Save { format: FORMAT, app: env!("CARGO_PKG_VERSION").to_string(), game_build: on.game_build, vpk: on.vpk, content: on.content, edits };
    unreadable(&m)?;
    let text = serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?;
    let tmp = dir.join("manifest.json.writing");
    let mut f = std::fs::File::create(&tmp).map_err(err)?;
    f.write_all(&text).and_then(|()| f.sync_all()).map_err(err)?;
    drop(f);
    std::fs::rename(&tmp, dir.join("manifest.json")).map_err(err)?;
    // Blobs no edit uses now, left by an earlier save.
    let _ = store.keep_only(&now.values().map(|(_, n)| n.clone()).collect());
    names.0 = now;
    Ok(())
}

/// Refuses an edit that would be written and could not be read back (a number that is not finite).
fn unreadable(m: &Save) -> Result<(), String> {
    let v = serde_json::to_value(m).map_err(|e| e.to_string())?;
    for x in v["edits"].as_array().into_iter().flatten() {
        if let Err(e) = serde_json::from_value::<Entry>(x.clone()) {
            let at = x["edit"]["path"].as_str().or_else(|| x["edit"]["target"].as_str()).unwrap_or("?");
            return Err(format!("cannot save {} edit of {at}: {e}", x["kind"].as_str().unwrap_or("?")));
        }
    }
    Ok(())
}

/// Moves the save in `dir` to a name of its own beside it. Returns where the work is then.
pub fn set_aside(dir: &Path) -> Result<PathBuf, String> {
    move_aside(dir, dir)
}

/// Moves the save in `from` to the next free name beside the save folder `dir`. When the same work lies there already, that copy stays the only one.
pub fn move_aside(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    let there = asides(dir);
    let fail = |e: std::io::Error| format!("the changes you saved before could not be moved aside: {e}");
    if let Some(same) = there.iter().rev().find(|a| is_copy(a, from)) {
        super::backups::join_notes(from, same)?;
        std::fs::remove_dir_all(from).map_err(fail)?;
        return Ok(same.clone());
    }
    let last = there.last().and_then(|p| aside_no(dir, p)).unwrap_or(0);
    let to = dir.with_file_name(format!("{}{ASIDE}{}", name_of(dir), last + 1));
    std::fs::rename(from, &to).map_err(fail)?;
    Ok(to)
}

/// What is saved in `dir` and on which mod, whatever its place then and the app that wrote it.
fn work(dir: &Path) -> Option<serde_json::Value> {
    let mut m: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).ok()?).ok()?;
    Some([m["mod"].take(), m["edits"].take()].into_iter().collect())
}

/// A checksum of the work saved in `dir`.
pub fn sum(dir: &Path) -> Option<u32> {
    work(dir).map(|w| crc32fast::hash(w.to_string().as_bytes()))
}

/// Whether the save in `aside` can be read and holds the same work as the one in `dir`.
fn is_copy(aside: &Path, dir: &Path) -> bool {
    work(dir).is_some_and(|w| work(aside) == Some(w)) && read(aside).is_ok()
}

const ASIDE: &str = ".aside";

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn aside_no(dir: &Path, aside: &Path) -> Option<u32> {
    name_of(aside).strip_prefix(&name_of(dir))?.strip_prefix(ASIDE)?.parse().ok()
}

/// The saves that were set aside for the save folder `dir`, oldest first.
pub fn asides(dir: &Path) -> Vec<PathBuf> {
    let all = dir.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let mut found: Vec<(u32, PathBuf)> = all.filter_map(|p| Some((aside_no(dir, &p)?, p))).collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

/// The files the edits saved in `dir` write, as a pack names them, and the blob of each.
fn files_of(dir: &Path) -> BTreeMap<String, String> {
    let m = std::fs::read(dir.join("manifest.json")).ok().and_then(|b| serde_json::from_slice::<Save>(&b).ok());
    // The last edit of a path is the one that is packed.
    let files = m.into_iter().flat_map(|m| m.edits).flat_map(|e| e.out).filter(|(p, _)| ![PICTURE, START, EDITED].iter().any(|x| p.ends_with(x)));
    files.map(|(p, name)| (super::packing::game_path(&p), name)).collect()
}

/// Whether `v` is `original` with edits saved in `dir` packed over it, and nothing else.
pub fn packed_in(dir: &Path, v: &VpkArchive, original: &VpkArchive) -> bool {
    let files = files_of(dir);
    let mut edited = false;
    let ours = v.entries().iter().all(|e| {
        if original.get(e.path()).is_some_and(|o| (o.size(), o.crc()) == (e.size(), e.crc())) {
            return true;
        }
        edited = true;
        files.get(&super::packing::game_path(e.path())).is_some_and(|name| v.read(e).is_ok_and(|b| BlobStore::name(&b) == *name))
    });
    ours && edited
}

/// Whether every file the edits saved in `dir` write is in `v`.
pub fn all_in(dir: &Path, v: &VpkArchive) -> bool {
    files_of(dir).iter().all(|(p, name)| v.get(p).is_some_and(|e| v.read(e).is_ok_and(|b| BlobStore::name(&b) == *name)))
}

/// How many edits the save in `dir` holds; 0 without a save, None when it can't be read.
pub fn count(dir: &Path) -> Option<usize> {
    #[derive(Deserialize)]
    struct Head {
        edits: Vec<serde::de::IgnoredAny>,
    }
    match std::fs::read(dir.join("manifest.json")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
        r => Some(serde_json::from_slice::<Head>(&r.ok()?).ok()?.edits.len()),
    }
}

/// What was in the file the save in `dir` was made on; an older save does not say.
pub fn made_on(dir: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Head {
        #[serde(rename = "mod")]
        content: Option<String>,
    }
    serde_json::from_slice::<Head>(&std::fs::read(dir.join("manifest.json")).ok()?).ok()?.content
}

const OLD_NAMES: &str = "The saved changes were made by an older version of Deadforge, which kept an ability's own effects in another way. This one cannot open them. Nothing was changed. Make the changes again; when you save, choose \"Keep both\" and the old save stays on disk.";
const OLDER: &str = "The saved changes were made by an older version of Deadforge, and this one cannot open them. Nothing was changed. Make the changes again; when you save, choose \"Keep both\" and the old save stays on disk.";
const NEWER: &str = "The saved changes were made by a newer version of Deadforge. Update Deadforge to open them. Nothing was changed.";

/// Why a manifest that is whole, but not as this version writes it, cannot be read; `None` for one that is cut off or garbled.
fn of_another_version(manifest: &[u8]) -> Option<&'static str> {
    let v: serde_json::Value = serde_json::from_slice(manifest).ok()?;
    let v = v.as_object()?;
    let number = |t: &str| t.split(['.', '-']).take(3).map(|n| n.parse().unwrap_or(0)).collect::<Vec<u64>>();
    let newer_app = v.get("app").and_then(|a| a.as_str()).is_some_and(|a| number(a) > number(env!("CARGO_PKG_VERSION")));
    let newer_format = v.get("format").and_then(serde_json::Value::as_u64).is_some_and(|f| f > FORMAT);
    Some(match () {
        _ if newer_app || newer_format => NEWER,
        _ if of_old_names(manifest) => OLD_NAMES,
        _ => OLDER,
    })
}

/// Whether the save holds ability data as Deadforge once wrote it: the names alone.
fn of_old_names(manifest: &[u8]) -> bool {
    let v: serde_json::Value = serde_json::from_slice(manifest).unwrap_or_default();
    let data = v["edits"].as_array().into_iter().flatten().filter(|x| x["kind"] == "data");
    data.filter_map(|x| x["edit"]["names"].as_object()).flat_map(|n| n.values()).filter_map(|f| f.as_object()).flat_map(|f| f.values()).any(|n| n.is_string())
}

/// The edits saved in `dir`.
pub fn read(dir: &Path) -> Result<Edits, String> {
    let bytes = std::fs::read(dir.join("manifest.json")).map_err(|_| "nothing saved for this VPK")?;
    #[derive(Deserialize)]
    struct Head {
        format: Option<u64>,
    }
    if let Some(f) = serde_json::from_slice::<Head>(&bytes).ok().and_then(|h| h.format).filter(|f| *f != FORMAT) {
        return Err(if f < FORMAT { OLDER } else { NEWER }.into());
    }
    let m: Save = serde_json::from_slice(&bytes).map_err(|e| of_another_version(&bytes).map_or_else(|| format!("the save is damaged: {e}"), str::to_string))?;
    let mut seen = BTreeSet::new();
    if let Some((kind, at)) = m.edits.iter().map(|x| x.edit.of()).find(|x| !seen.insert(*x)) {
        return Err(format!("the save is damaged: it holds two {kind} edits of {at}. Nothing was changed."));
    }
    let store = BlobStore::new(dir.join("blobs"));
    edits_of(m.edits, &mut |n| store.get(n).map_err(|e| format!("blobs/{n}.bin: {e}")))
}

/// `e` as entries, in the order a pack applies them; `put` stores a blob and names it.
fn entries(e: &Edits, put: &mut dyn FnMut(&Blob) -> Result<String, String>, below: &dyn Fn(Kind, &str) -> Option<Fingerprint>) -> Result<Vec<Entry>, String> {
    let mut list = Vec::new();
    let mut add = |kind: Kind, edit: Saved, files: Vec<(&String, &Blob)>| -> Result<(), String> {
        let (mut out, mut input) = (BTreeMap::new(), BTreeMap::new());
        for (p, b) in files {
            out.insert(p.clone(), put(b)?);
            // A swap's bytes come from a file outside the mod: what lies below is not its input.
            let under = if kind == Kind::ModelSwap { None } else { below(kind, p) };
            if let Some(f) = under {
                input.insert(p.clone(), f);
            }
        }
        let id = list.len() as u64 + 1;
        list.push(Entry { id, edit, out, input });
        Ok(())
    };
    let voice: BTreeSet<&String> = e.voice_edits.keys().chain(e.voice_muted.iter()).collect();
    for p in voice {
        add(Kind::Voice, Saved::Voice { path: p.clone(), muted: e.voice_muted.contains(p) }, e.voice_edits.get_key_value(p).into_iter().collect())?;
    }
    for (p, x) in e.vfx_edits.iter() {
        let changes = x.own.as_ref().map(|o| o.changes.clone());
        let particle = Saved::Particle { path: p.clone(), changed: x.changed, skipped: x.skipped, hidden: x.look.hidden, look: x.look.clone(), changes };
        let (start, edited) = (format!("{p}{START}"), format!("{p}{EDITED}"));
        let own = x.own.iter().flat_map(|o| [(&start, &o.start), (&edited, &o.bytes)]);
        add(Kind::Particle, particle, std::iter::once((p, &x.bytes)).chain(own).collect())?;
    }
    for (t, x) in e.model_edits.iter() {
        let swap = Saved::ModelSwap { target: t.clone(), source: x.source.clone(), model: x.model.clone(), missing: x.missing.clone() };
        add(Kind::ModelSwap, swap, x.files.iter().collect())?;
    }
    for (p, x) in e.tex_edits.iter() {
        let at = picture_of(p);
        let tex = Saved::Texture { path: p.clone(), transparent: x.transparent, alpha: x.alpha, picture: x.picture.is_some(), given: x.given.clone() };
        add(Kind::Texture, tex, std::iter::once((p, &x.bytes)).chain(x.picture.as_ref().map(|b| (&at, b))).collect())?;
    }
    for (p, x) in e.mat_edits.iter() {
        add(Kind::Texture, Saved::Material { path: p.clone(), textures: x.textures.clone() }, vec![(p, &x.bytes)])?;
    }
    for (p, x) in e.anim_edits.iter() {
        let graph = Saved::Graph { path: p.clone(), swaps: x.swaps.clone(), loops: x.loops.iter().map(|(k, v)| (*k, *v)).collect() };
        add(Kind::Graph, graph, vec![(p, &x.bytes)])?;
    }
    let clips: BTreeSet<&String> = e.clip_edits.keys().chain(e.soft_clips.iter()).chain(e.converted.keys()).chain(e.placed_clips.keys()).collect();
    for p in clips {
        let clip =
            Saved::Clip { path: p.clone(), soft: e.soft_clips.contains(p), embedded: e.converted.get(p).cloned(), placed: e.placed_clips.get(p).cloned() };
        add(Kind::Clip, clip, e.clip_edits.get_key_value(p).into_iter().collect())?;
    }
    for (p, x) in e.phys_edits.iter() {
        add(Kind::Physics, Saved::Physics { path: p.clone(), settings: x.settings.clone(), skipped: x.skipped }, vec![(p, &x.bytes)])?;
    }
    for (p, x) in e.data_edits.iter() {
        add(Kind::Script, Saved::Data { path: p.clone(), names: x.names.clone() }, vec![(p, &x.bytes)])?;
    }
    Ok(list)
}

/// The edits `entries` describe; `get` reads a blob by name, once per name.
fn edits_of(entries: Vec<Entry>, get: &mut dyn FnMut(&str) -> Result<Blob, String>) -> Result<Edits, String> {
    let mut seen: BTreeMap<String, Blob> = BTreeMap::new();
    let mut blob = |n: &String| -> Result<Blob, String> {
        if let Some(b) = seen.get(n) {
            return Ok(b.clone());
        }
        let b = get(n)?;
        seen.insert(n.clone(), b.clone());
        Ok(b)
    };
    let mut e = Edits::default();
    for x in entries {
        let one = |path: &str| x.out.get(path).ok_or_else(|| format!("the save is damaged: edit {} has no blob for {path}", x.id));
        match x.edit {
            Saved::Voice { path, muted } => {
                if let Some(n) = x.out.get(&path) {
                    e.voice_edits.insert(path.clone(), blob(n)?);
                }
                if muted {
                    e.voice_muted.insert(path);
                }
            }
            Saved::Particle { path, changed, skipped, hidden, mut look, changes } => {
                let bytes = blob(one(&path)?)?;
                let own = match changes {
                    Some(changes) => Some(Own { start: blob(one(&format!("{path}{START}"))?)?, bytes: blob(one(&format!("{path}{EDITED}"))?)?, changes }),
                    None => None,
                };
                look.hidden |= hidden;
                e.vfx_edits.insert(path, VfxEdit { bytes, changed, skipped, look, own });
            }
            Saved::ModelSwap { target, source, model, missing } => {
                let mut files = BTreeMap::new();
                for (p, n) in &x.out {
                    files.insert(p.clone(), blob(n)?);
                }
                e.model_edits.insert(target, ModelEdit { source, model, files, missing });
            }
            Saved::Texture { path, transparent, alpha, picture, given } => {
                let bytes = blob(one(&path)?)?;
                let picture = if picture { Some(blob(one(&picture_of(&path))?)?) } else { None };
                e.tex_edits.insert(path, TexEdit { bytes, transparent, picture, alpha, given });
            }
            Saved::Material { path, textures } => {
                let bytes = blob(one(&path)?)?;
                e.mat_edits.insert(path, MatEdit { bytes, textures });
            }
            Saved::Graph { path, swaps, loops } => {
                let bytes = blob(one(&path)?)?;
                e.anim_edits.insert(path, AnimEdit { swaps, loops: loops.into_iter().collect(), bytes });
            }
            Saved::Clip { path, soft, embedded, placed } => {
                if let Some(n) = x.out.get(&path) {
                    e.clip_edits.insert(path.clone(), blob(n)?);
                }
                if soft {
                    e.soft_clips.insert(path.clone());
                }
                if let Some(name) = embedded {
                    e.converted.insert(path.clone(), name);
                }
                if let Some(p) = placed {
                    e.placed_clips.insert(path, p);
                }
            }
            Saved::Physics { path, settings, skipped } => {
                let bytes = blob(one(&path)?)?;
                e.phys_edits.insert(path, PhysEdit { bytes, settings, skipped });
            }
            Saved::Data { path, names } => {
                let bytes = blob(one(&path)?)?;
                e.data_edits.insert(path, ability_data::DataEdit { bytes, names });
            }
        }
    }
    for (p, m) in e.mat_edits.iter() {
        if let Some(t) = m.textures.iter().find(|t| !e.tex_edits.contains_key(*t)) {
            return Err(format!("the save is damaged: material {p} names {t}, which the save does not hold"));
        }
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("df-saves-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Every field of every edit, each blob by its name.
    fn digest(e: &Edits) -> Value {
        serde_json::to_value(entries(e, &mut |b| Ok(BlobStore::name(b)), &|_, _| None).unwrap()).unwrap()
    }

    fn b(s: &str) -> Blob {
        Blob::from(s.as_bytes().to_vec())
    }

    fn none(_: Kind, _: &str) -> Option<Fingerprint> {
        None
    }

    /// An edit of every kind, with what a map may also hold: a muted path without its file, a clip
    /// that is only a template, two paths with the same bytes, a rebuilt events file (not saved).
    fn every_kind() -> Edits {
        let mut e = Edits::default();
        e.voice_edits.insert("sounds/a.vsnd_c".into(), b("voice a"));
        e.voice_edits.insert("sounds/b.vsnd_c".into(), b("silence"));
        e.voice_muted.insert("sounds/b.vsnd_c".into());
        e.voice_muted.insert("sounds/c.vsnd_c".into());
        e.voice_events.insert("soundevents/vo/a.vsndevts_c".into(), b("events"));
        e.vfx_edits.insert(
            "particles/p.vpcf_c".into(),
            VfxEdit { bytes: b("recolored"), changed: 3, skipped: 1, look: Look { hidden: true, ..Default::default() }, own: None },
        );
        let files = BTreeMap::from([("models/t.vmdl_c".to_string(), b("model")), ("models/m.vtex_c".to_string(), b("shared"))]);
        let swap = ModelEdit { source: "C:/src_dir.vpk".into(), model: "models/s.vmdl_c".into(), files, missing: vec!["models/gone.vmat_c".into()] };
        e.model_edits.insert("models/t.vmdl_c".into(), swap);
        e.tex_edits.insert("panorama/i.vtex_c".into(), TexEdit::new(b("shared"), 0.3));
        e.mat_edits.insert("models/a.vmat_c".into(), MatEdit { bytes: b("material"), textures: ["panorama/i.vtex_c".to_string()].into() });
        let swaps = BTreeMap::from([("x".to_string(), "y".to_string())]);
        e.anim_edits.insert("models/g.vnmgraph_c".into(), AnimEdit { swaps, loops: BTreeMap::from([(2, true), (5, false)]), bytes: b("graph") });
        e.clip_edits.insert("models/c.vnmclip_c".into(), b("clip"));
        e.soft_clips.insert("models/c.vnmclip_c".into());
        e.converted.insert("models/t.vnmclip_c".into(), "t".into());
        e.placed_clips.insert("models/c.vnmclip_c".into(), ("a".into(), "b".into(), "skel".into()));
        let settings = PhysSettings { loose: 0.25, ..Default::default() };
        e.phys_edits.insert("models/t.vmdl_c".into(), PhysEdit { bytes: b("physics"), settings, skipped: 2 });
        let named = ability_data::Named { name: "particles/p.vpcf".into(), was: "particles/q.vpcf".into(), class: "a".into() };
        let names = BTreeMap::from([("ability_a".to_string(), BTreeMap::from([("m_previewParticle".to_string(), named)]))]);
        e.data_edits.insert("scripts/abilities.vdata_c".into(), ability_data::DataEdit { bytes: b("data"), names });
        e
    }

    fn blobs(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir.join("blobs")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn every_kind_comes_back_as_it_was() {
        let dir = scratch("every-kind");
        let e = every_kind();
        let mut names = Names::default();
        write(&dir, MadeOn { vpk: "C:/mods/pak99_dir.vpk".into(), content: Some("9-1f".into()), game_build: Some(27334807) }, &e, &none, &mut names).unwrap();
        let back = read(&dir).unwrap();
        assert_eq!(digest(&back), digest(&e));
        assert_eq!(back.tex_edits["panorama/i.vtex_c"].bytes, b("shared"));
        assert_eq!(made_on(&dir).as_deref(), Some("9-1f"));
        let m: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!((&m["format"], &m["game_build"], &m["vpk"]), (&json!(2), &json!(27334807), &json!("C:/mods/pak99_dir.vpk")));
        let kinds: Vec<&str> = m["edits"].as_array().unwrap().iter().map(|x| x["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["voice", "voice", "voice", "particle", "model_swap", "texture", "material", "graph", "clip", "clip", "physics", "data"]);
        assert!(back.voice_events.is_empty());
        assert_eq!(back.mat_edits["models/a.vmat_c"].textures, ["panorama/i.vtex_c".to_string()].into());
        assert_eq!(blobs(&dir).len(), 10, "one blob per content");
        assert_eq!(names.0.len(), 11, "one name per blob the edits hold");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A changed and recolored effect.
    fn changed_effect() -> VfxEdit {
        let changes = json!({ "start": "x", "changes": [{ "op": "set", "at": { "on": "system", "path": ["m_flA"] }, "value": { "kind": "float", "value": 0.1 }, "was": { "state": "unset" } }] });
        let own = Own { start: b("start"), bytes: b("changed"), changes: Arc::new(serde_json::from_value(changes).unwrap()) };
        let look = serde_json::from_value(
            json!({ "recolor": { "mode": "shift", "t": { "hue": 0.1, "sat": 1.7, "val": 0.30000000000000004 } }, "heat": [{ "pos": 0.7, "rgb": [1, 2, 3] }] }),
        )
        .unwrap();
        VfxEdit { bytes: b("changed and recolored"), changed: 2, skipped: 0, look, own: Some(own) }
    }

    #[test]
    fn a_changed_effect_comes_back_with_its_list_and_its_look() {
        let dir = scratch("effect");
        let mut e = Edits::default();
        e.vfx_edits.insert("particles/p.vpcf_c".into(), changed_effect());
        write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap();
        let back = read(&dir).unwrap();
        assert_eq!(digest(&back), digest(&e));
        let (x, was) = (&back.vfx_edits["particles/p.vpcf_c"], changed_effect());
        let (own, before) = (x.own.as_ref().unwrap(), was.own.unwrap());
        assert_eq!((&own.start, &own.bytes, &own.changes), (&before.start, &before.bytes, &before.changes));
        assert!(x.look == was.look && x.bytes == was.bytes);
        assert_eq!(files_of(&dir).keys().collect::<Vec<_>>(), ["particles/p.vpcf_c"], "the others are not packed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_without_the_list_opens_and_one_with_an_unreadable_list_is_refused() {
        let dir = scratch("effect-old");
        let mut e = Edits::default();
        e.vfx_edits.insert("particles/p.vpcf_c".into(), changed_effect());
        write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap();
        let new: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        let put = |m: &Value| std::fs::write(dir.join("manifest.json"), serde_json::to_vec(m).unwrap()).unwrap();
        // As it was written before the effect editor.
        let mut old = new.clone();
        let fields = old["edits"][0]["edit"].as_object_mut().unwrap();
        assert!(fields.remove("look").is_some() && fields.remove("changes").is_some());
        fields["hidden"] = json!(true);
        old["edits"][0]["out"].as_object_mut().unwrap().retain(|p, _| !p.contains('#'));
        put(&old);
        let back = read(&dir).unwrap();
        let x = &back.vfx_edits["particles/p.vpcf_c"];
        assert!(x.own.is_none() && x.look.hidden && x.look.recolor.is_none() && x.bytes == b("changed and recolored"));
        for (at, bad) in [("changes", json!(5)), ("changes", json!({ "start": "x", "changes": [{ "op": "fly" }] })), ("look", json!("red"))] {
            let mut m = new.clone();
            m["edits"][0]["edit"][at] = bad;
            put(&m);
            let why = read(&dir).err().unwrap();
            assert!(why.contains("save"), "{why}");
        }
        let mut m = new;
        m["edits"][0]["out"].as_object_mut().unwrap().remove("particles/p.vpcf_c#start");
        put(&m);
        assert_eq!(read(&dir).err().unwrap(), "the save is damaged: edit 1 has no blob for particles/p.vpcf_c#start");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_writes_only_new_blobs_and_removes_the_rest() {
        let dir = scratch("again");
        std::fs::create_dir_all(dir.join("blobs")).unwrap();
        std::fs::write(dir.join("blobs").join("1.bin"), b"left by an older save").unwrap();
        let mut e = every_kind();
        let mut names = Names::default();
        write(&dir, MadeOn::default(), &e, &none, &mut names).unwrap();
        let graph = dir.join("blobs").join(format!("{}.bin", BlobStore::name(b"graph")));
        let first = std::fs::metadata(&graph).unwrap().modified().unwrap();
        e.tex_edits.insert("panorama/i.vtex_c".into(), TexEdit::new(b("new picture"), 0.0));
        write(&dir, MadeOn::default(), &e, &none, &mut names).unwrap();
        let mut want: Vec<String> = ["voice a", "silence", "recolored", "model", "shared", "material", "graph", "clip", "physics", "data", "new picture"]
            .iter()
            .map(|s| format!("{}.bin", BlobStore::name(s.as_bytes())))
            .collect();
        want.sort();
        assert_eq!(blobs(&dir), want);
        assert_eq!(std::fs::metadata(&graph).unwrap().modified().unwrap(), first, "a blob already there is not written again");
        assert!(!dir.join("manifest.json.writing").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_manifest_with_the_same_edit_twice_is_refused_and_left_alone() {
        let dir = scratch("twice");
        write(&dir, MadeOn::default(), &every_kind(), &none, &mut Names::default()).unwrap();
        let manifest = dir.join("manifest.json");
        let mut m: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        let edits = m["edits"].as_array_mut().unwrap();
        let again = edits.iter().find(|x| x["kind"] == "texture").unwrap().clone();
        edits.push(again);
        let text = serde_json::to_vec(&m).unwrap();
        std::fs::write(&manifest, &text).unwrap();
        let e = read(&dir).err().expect("a damaged save loaded");
        assert!(e.starts_with("the save is damaged: it holds two texture edits of panorama/"), "{e}");
        assert_eq!(std::fs::read(&manifest).unwrap(), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_blob_or_entry_is_refused() {
        let dir = scratch("damaged");
        write(&dir, MadeOn::default(), &every_kind(), &none, &mut Names::default()).unwrap();
        let text = std::fs::read(dir.join("manifest.json")).unwrap();
        let graph = BlobStore::name(b"graph");
        std::fs::write(dir.join("blobs").join(format!("{graph}.bin")), b"grapH").unwrap();
        assert_eq!(read(&dir).err().unwrap(), format!("blobs/{graph}.bin: the bytes do not match the name: the blob is damaged"));
        for (at, want) in
            [(3, "edit 4 has no blob for particles/p.vpcf_c"), (5, "edit 6 has no blob for panorama/i.vtex_c"), (6, "edit 7 has no blob for models/a.vmat_c")]
        {
            let mut m: Value = serde_json::from_slice(&text).unwrap();
            m["edits"][at]["out"] = json!({});
            std::fs::write(dir.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
            assert_eq!(read(&dir).err().unwrap(), format!("the save is damaged: {want}"));
        }
        // A material naming a texture the save does not hold.
        std::fs::write(dir.join("blobs").join(format!("{graph}.bin")), b"graph").unwrap();
        let mut m: Value = serde_json::from_slice(&text).unwrap();
        m["edits"].as_array_mut().unwrap().remove(5);
        std::fs::write(dir.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!(read(&dir).err().unwrap(), "the save is damaged: material models/a.vmat_c names panorama/i.vtex_c, which the save does not hold");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_replaces_a_truncated_blob() {
        let dir = scratch("truncated");
        let e = every_kind();
        let mut names = Names::default();
        write(&dir, MadeOn::default(), &e, &none, &mut names).unwrap();
        for cut in [2, 0] {
            let file = dir.join("blobs").join(format!("{}.bin", BlobStore::name(b"graph")));
            std::fs::write(&file, &b"graph"[..cut]).unwrap();
            write(&dir, MadeOn::default(), &e, &none, &mut names).unwrap();
            assert_eq!(digest(&read(&dir).unwrap()), digest(&e), "cut to {cut}");
            assert_eq!(read(&dir).unwrap().anim_edits["models/g.vnmgraph_c"].bytes, b("graph"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_number_that_is_not_finite_is_refused_and_the_old_save_stays() {
        let dir = scratch("nan");
        let mut e = every_kind();
        write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap();
        e.phys_edits.get_mut("models/t.vmdl_c").unwrap().settings.loose = f64::NAN;
        let err = write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap_err();
        assert!(err.starts_with("cannot save physics edit of models/t.vmdl_c"), "{err}");
        e.phys_edits.get_mut("models/t.vmdl_c").unwrap().settings.loose = 0.25;
        assert_eq!(digest(&read(&dir).unwrap()), digest(&e));
        e.tex_edits.get_mut("panorama/i.vtex_c").unwrap().transparent = f32::INFINITY;
        let err = write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap_err();
        assert!(err.starts_with("cannot save texture edit of panorama/i.vtex_c"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_manifest_write_that_fails_leaves_the_old_save_loadable() {
        let dir = scratch("failed-manifest");
        let mut e = every_kind();
        write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap();
        let before = digest(&e);
        // The temporary manifest cannot be created: a folder holds its name.
        std::fs::create_dir(dir.join("manifest.json.writing")).unwrap();
        e.tex_edits.insert("panorama/i.vtex_c".into(), TexEdit::new(b("new picture"), 0.0));
        assert!(write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).is_err());
        assert_eq!(digest(&read(&dir).unwrap()), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn blobs_are_cleaned_up_only_after_the_new_manifest_is_in_place() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("late-cleanup");
        let mut e = every_kind();
        write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).unwrap();
        let before = digest(&e);
        e.anim_edits.get_mut("models/g.vnmgraph_c").unwrap().bytes = b("a new graph");
        // A reader that does not share deletes makes the rename over the old manifest fail.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(dir.join("manifest.json")).unwrap();
        assert!(write(&dir, MadeOn::default(), &e, &none, &mut Names::default()).is_err());
        drop(held);
        assert_eq!(digest(&read(&dir).unwrap()), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_damaged_or_other_format_save_is_refused() {
        let dir = scratch("refused");
        assert_eq!(read(&dir).err().unwrap(), "nothing saved for this VPK");
        let refused = |text: &str| {
            std::fs::write(dir.join("manifest.json"), text).unwrap();
            read(&dir).err().unwrap()
        };
        assert_eq!(refused(r#"{"vpk": "#), "the save is damaged: EOF while parsing a value at line 1 column 8");
        assert_eq!(refused(r#"{"format": 3, "edits": []}"#), NEWER);
        assert_eq!(refused(r#"{"format": 1, "edits": []}"#), OLDER);
        // Whole, but not as this version writes it: by its shape, older; by its app's number, newer.
        assert_eq!(refused(r#"{"vpk": "x", "voice": []}"#), OLDER);
        assert_eq!(refused(r#"{"format": 2, "edits": []}"#), OLDER);
        assert_eq!(refused(r#"{"format": 2, "app": "99.0.0", "edits": []}"#), NEWER);
        write(&dir, MadeOn::default(), &every_kind(), &none, &mut Names::default()).unwrap();
        let mut m: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        let data = m["edits"].as_array_mut().unwrap().iter_mut().find(|x| x["kind"] == "data").unwrap();
        data["edit"]["names"] = json!({ "ice": { "m_previewParticle": "particles/a.vpcf" } });
        assert_eq!(refused(&m.to_string()), OLD_NAMES);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
