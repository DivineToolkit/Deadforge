//! A loaded model for the viewer window: the static mesh, every animation clip
//! it can play, and the materials it uses.
//!
//! Clips come from two places:
//! * **embedded** in the `.vmdl_c` (older heroes), and
//! * **loose** `.vnmclip_c` files in the `clips/` folder next to the model (newer heroes).
//!
//! Clips are sent to the viewer one at a time as tiny skeleton-only GLBs, so
//! opening a hero with hundreds of clips stays fast.

use std::collections::BTreeMap;

use s2_anim::{EmbeddedAnimation, EmbeddedAnimations};
use serde::{Deserialize, Serialize};

use crate::guard::{check_model, contained};
use crate::motion::{self, read_file, Motion};
use crate::scene::Scene;
use crate::{compiled, FileResolver, ModelStats, PreviewError};

/// What the session needs from the game files: read a file, check one exists,
/// and list a folder.
pub trait ResourceSource: FileResolver {
    /// Paths of files directly inside `dir` whose name ends with `suffix`.
    fn list_files(&self, dir: &str, suffix: &str) -> Vec<String>;
    fn contains(&self, path: &str) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    Embedded,
    Loose,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipInfo {
    /// Stable id for this session; pass it to [`ModelSession::clip_glb`].
    pub index: usize,
    pub name: String,
    pub kind: ClipKind,
    /// Known up front for embedded clips; loose clips are only read when played.
    pub frames: Option<usize>,
    pub fps: Option<f32>,
    pub duration: Option<f32>,
    pub looping: Option<bool>,
    /// Additive clips are shown over the bind pose for standalone playback.
    pub additive: Option<bool>,
    /// Only populated on playback. Per frame: Source XYZ inches, then yaw in radians.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub root_motion: Vec<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureRef {
    /// Shader slot, e.g. `g_tColor`.
    pub slot: String,
    /// Source path (`.vtex`).
    pub path: String,
    /// Compiled file inside the game (`.vtex_c`); pass this to the texture preview.
    pub file: String,
    pub found: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialInfo {
    pub path: String,
    pub file: String,
    pub found: bool,
    /// Shader name, e.g. `pbr.vfx`. Empty when the material file was not found.
    pub shader: String,
    /// Shader feature flags that are switched on (`F_*`).
    pub features: Vec<String>,
    /// Those of the features that the engine turns off, and why.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub off: BTreeMap<String, String>,
    /// Values only the running game sets, and the names it sets them by. Here they stay as stored.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_game: BTreeMap<String, Vec<String>>,
    /// Values that change over time in the game only; true where their average counts here, else what is stored.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub over_time: BTreeMap<String, bool>,
    pub textures: Vec<TextureRef>,
}

/// Everything the viewer window needs to draw its side panels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub stats: ModelStats,
    pub clips: Vec<ClipInfo>,
    pub materials: Vec<MaterialInfo>,
    /// Bones that copy other bones in game (see [`crate::constraints`]); the viewer applies them.
    pub constraints: Vec<crate::constraints::BoneConstraint>,
    /// What the hero select plays on this model, when its animation graph says so.
    #[serde(default)]
    pub opening: Option<Opening>,
}

/// The clip a model is first shown in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    /// Its file, as in the archive.
    pub file: String,
    /// Starts over at its end; else its last frame stays.
    pub looping: bool,
    /// Its number in the clip list.
    pub index: Option<usize>,
}

/// The slot of an animation graph that stands a hero in the hero select.
const HERO_SELECT: &str = "Hero_UI/Hero_Select/ui_hero_select";

fn opening_of(graph: &[u8]) -> Option<Opening> {
    let info = dl_model::anim::graph_info(graph).ok()?;
    let slot = info.slots.into_iter().find(|s| !s.clip.is_empty() && s.used_by.iter().any(|u| u == HERO_SELECT))?;
    Some(Opening { file: format!("{}_c", slot.clip.to_lowercase()), looping: slot.looping, index: None })
}

#[derive(Debug, Clone)]
pub struct ClipGlb {
    pub glb: Vec<u8>,
    pub info: ClipInfo,
}

#[derive(Debug, Clone)]
struct LooseClip {
    name: String,
    path: String,
}

fn loose_info(index: usize, name: &str) -> ClipInfo {
    ClipInfo {
        index,
        name: name.to_string(),
        kind: ClipKind::Loose,
        frames: None,
        fps: None,
        duration: None,
        looping: None,
        additive: None,
        root_motion: vec![],
    }
}

fn folder_and_stem(path: &str) -> (&str, &str) {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    (dir, file.trim_end_matches("_c").trim_end_matches(".vnmclip"))
}

/// Names for the clips of a model that lie elsewhere than beside it: a name that is taken gets the clip's folder.
pub fn clips_elsewhere<'a>(model_path: &str, taken: impl IntoIterator<Item = String>, clips: &'a [String]) -> Vec<(String, &'a str)> {
    let beside = format!("{}/clips", model_path.rsplit_once('/').map_or("", |(d, _)| d));
    let mut taken: std::collections::BTreeSet<String> = taken.into_iter().collect();
    let mut out: Vec<(String, &str)> = clips
        .iter()
        .map(|p| (folder_and_stem(p), p.as_str()))
        .filter(|((dir, _), _)| *dir != beside)
        .map(|((dir, stem), p)| {
            let own = taken.insert(stem.to_string());
            (if own { stem.to_string() } else { format!("{stem} ({})", dir.rsplit('/').next().unwrap_or(dir)) }, p)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

impl SessionSummary {
    /// As [`ModelSession::add_clips`], for a summary that was kept without them.
    pub fn add_clips(&mut self, model_path: &str, clips: &[String]) {
        let taken = self.clips.iter().filter(|c| c.kind == ClipKind::Loose).map(|c| c.name.clone());
        let more = clips_elsewhere(model_path, taken.collect::<Vec<_>>(), clips);
        self.stats.clips += more.len();
        for (name, path) in more {
            if let Some(o) = self.opening.as_mut().filter(|o| o.file == path) {
                o.index = Some(self.clips.len());
            }
            self.clips.push(loose_info(self.clips.len(), &name));
        }
    }
}

pub struct ModelSession {
    scene: Scene,
    embedded: Option<EmbeddedAnimations>,
    /// Which stored clips add to a pose.
    additive: Vec<bool>,
    loose: Vec<LooseClip>,
    opening: Option<Opening>,
    model_dir: String,
    model_stem: String,
    stats: ModelStats,
    constraints: Vec<crate::constraints::BoneConstraint>,
}

/// Where a loose clip's skeleton lives: its own `m_skeleton` reference, else the
/// conventional `<model dir>/<model name>.vnmskel_c`.
fn nm_skeleton_path(skeleton_ref: &str, dir: &str, stem: &str) -> String {
    if skeleton_ref.is_empty() {
        format!("{dir}/{stem}.vnmskel_c")
    } else {
        compiled(skeleton_ref)
    }
}

fn embedded_info(index: usize, a: &EmbeddedAnimation, additive: bool) -> ClipInfo {
    let (fps, frames) = (motion::shown_fps(a), a.frame_count as usize);
    ClipInfo {
        index,
        name: motion::shown_name(a).to_string(),
        kind: ClipKind::Embedded,
        frames: Some(frames),
        fps: Some(fps),
        duration: Some(frames.saturating_sub(1) as f32 / fps),
        looping: Some(a.looping),
        additive: Some(additive),
        root_motion: vec![],
    }
}

/// What the material panel shows of one material file.
#[derive(Debug, PartialEq)]
pub(crate) struct MaterialParts {
    shader: String,
    /// `F_*` int params that are not 0, by name.
    features: Vec<String>,
    off: BTreeMap<String, String>,
    unplayed: crate::surface::Unplayed,
    /// Texture slot and `.vtex` path, by slot.
    textures: Vec<(String, String)>,
}

pub(crate) fn material_parts(bytes: &[u8]) -> Option<MaterialParts> {
    use s2_material::{Kind, Value};
    let m = s2_material::Material::parse(bytes).ok()?;
    let mut settled = m.clone();
    let off = dl_material::settle(&mut settled).unwrap_or_default();
    // By name, the last of a name winning, as the panel always listed them.
    let ints: BTreeMap<&str, i32> = m.params(Kind::Int).filter_map(|p| if let Value::Int(v) = p.value { Some((p.name, v)) } else { None }).collect();
    let textures: BTreeMap<&str, &str> = m.textures().collect();
    Some(MaterialParts {
        shader: m.shader().to_string(),
        features: ints.into_iter().filter(|(k, v)| k.starts_with("F_") && *v != 0).map(|(k, _)| k.to_string()).collect(),
        off: off.into_iter().map(|(f, why)| (f.to_string(), why.to_string())).collect(),
        unplayed: crate::surface::unplayed(&settled),
        textures: textures.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
    })
}

impl ModelSession {
    /// Decode a `.vmdl_c` and find its clips. `model_path` is its path inside the game.
    pub fn open(vmdl_c: &[u8], model_path: &str, src: &dyn ResourceSource) -> Result<Self, PreviewError> {
        Self::open_with(vmdl_c, model_path, src, None)
    }

    /// Like `open`, with a KV3 decode heap limit for callers that open many models at once.
    pub fn open_with(vmdl_c: &[u8], model_path: &str, src: &dyn ResourceSource, max_heap: Option<u64>) -> Result<Self, PreviewError> {
        let model = check_model(vmdl_c, max_heap)?;
        contained(|| {
            let scene = Scene::read(&model)?;
            let names: Vec<String> = scene.rig.bones.iter().map(|b| b.name.clone()).collect();
            // Clips that do not read leave a model that still shows.
            let embedded = EmbeddedAnimations::parse_with(vmdl_c, max_heap.map_or_else(Default::default, s2_anim::Limits::new)).ok().flatten();
            let mut session = Self::from_parts(scene, embedded, model_path, src);
            let graphs = model.anim_graphs().unwrap_or_default();
            session.opening = graphs.iter().find_map(|g| opening_of(&src.resolve(&compiled(&g.graph.to_lowercase()))?));
            session.constraints = crate::constraints::model_constraints_with(vmdl_c, &names, max_heap);
            Ok(session)
        })
    }

    fn from_parts(scene: Scene, embedded: Option<EmbeddedAnimations>, model_path: &str, src: &dyn ResourceSource) -> Self {
        let (dir, file) = model_path.rsplit_once('/').unwrap_or(("", model_path));
        let stem = file.strip_suffix(".vmdl_c").unwrap_or(file);

        let mut loose: Vec<LooseClip> = src
            .list_files(&format!("{dir}/clips"), ".vnmclip_c")
            .into_iter()
            .map(|path| {
                let file = path.rsplit_once('/').map_or(path.as_str(), |(_, f)| f);
                let name = file.strip_suffix(".vnmclip_c").unwrap_or(file).to_string();
                LooseClip { name, path }
            })
            .collect();
        loose.sort_by(|a, b| a.name.cmp(&b.name));

        let stats = scene.stats(embedded.as_ref().map_or(0, |e| e.animations().len()) + loose.len());
        let additive = embedded
            .as_ref()
            .map_or_else(Vec::new, |all| all.animations().iter().enumerate().map(|(i, a)| a.delta || dl_model::anim::holds_offsets(all, i)).collect());
        Self { scene, embedded, additive, loose, opening: None, model_dir: dir.to_string(), model_stem: stem.to_string(), stats, constraints: Vec::new() }
    }

    /// Also play these clip files of the model's skeleton, wherever they lie. They go last, so the
    /// numbers of the others stay.
    pub fn add_clips(&mut self, clips: &[String]) {
        let model = format!("{}/{}", self.model_dir, self.model_stem);
        let more = clips_elsewhere(&model, self.loose.iter().map(|l| l.name.clone()).collect::<Vec<_>>(), clips);
        self.stats.clips += more.len();
        self.loose.extend(more.into_iter().map(|(name, path)| LooseClip { name, path: path.to_string() }));
    }

    pub fn stats(&self) -> &ModelStats {
        &self.stats
    }

    fn stored(&self) -> &[EmbeddedAnimation] {
        self.embedded.as_ref().map_or(&[], |e| e.animations())
    }

    /// Every playable clip: embedded ones first, then loose ones by name.
    pub fn clips(&self) -> Vec<ClipInfo> {
        let n = self.stored().len();
        let mut out: Vec<ClipInfo> = self.stored().iter().zip(&self.additive).enumerate().map(|(i, (c, &additive))| embedded_info(i, c, additive)).collect();
        out.extend(self.loose.iter().enumerate().map(|(i, l)| loose_info(n + i, &l.name)));
        out
    }

    /// The textured mesh in bind pose (no clips).
    pub fn glb(&self, src: &dyn ResourceSource, max_texture_edge: u32) -> Result<Vec<u8>, PreviewError> {
        contained(|| self.scene.glb(src, max_texture_edge))
    }

    /// One clip as a skeleton-only GLB, plus its now-known details.
    pub fn clip_glb(&self, index: usize, src: &dyn ResourceSource) -> Result<ClipGlb, PreviewError> {
        contained(|| self.clip(index, src))
    }

    fn clip(&self, index: usize, src: &dyn ResourceSource) -> Result<ClipGlb, PreviewError> {
        let (m, kind) = match &self.embedded {
            Some(all) if index < all.animations().len() => (motion::from_embedded(all, index, &self.scene.rig)?, ClipKind::Embedded),
            _ => (self.loose(index, src)?, ClipKind::Loose),
        };
        let glb = motion::clip_glb(&self.scene.rig, &m)?;
        let info = ClipInfo {
            index,
            name: m.name,
            kind,
            frames: Some(m.frames),
            fps: Some(m.fps),
            duration: Some(m.frames.saturating_sub(1) as f32 / m.fps),
            looping: Some(m.looping),
            additive: Some(m.additive),
            root_motion: m.movement,
        };
        Ok(ClipGlb { glb, info })
    }

    fn loose(&self, index: usize, src: &dyn ResourceSource) -> Result<Motion, PreviewError> {
        let l =
            index.checked_sub(self.stored().len()).and_then(|i| self.loose.get(i)).ok_or_else(|| PreviewError::Decode(format!("no clip number {index}")))?;
        let bytes = src.resolve(&l.path).ok_or_else(|| PreviewError::Decode(format!("clip file not found: {}", l.path)))?;
        let clip = read_file(&bytes, s2_anim::Clip::parse).map_err(|e| PreviewError::Decode(format!("clip {}: {e}", l.name)))?;
        let path = nm_skeleton_path(clip.skeleton(), &self.model_dir, &self.model_stem);
        let bytes = src.resolve(&path).ok_or_else(|| PreviewError::Decode(format!("animation skeleton not found: {path}")))?;
        let skel = read_file(&bytes, s2_anim::Skeleton::parse).map_err(|e| PreviewError::Decode(format!("skeleton {path}: {e}")))?;
        motion::from_loose(&clip, &skel, &self.scene.rig, &l.name)
    }

    /// Materials the model uses, with their shader, feature flags and textures.
    pub fn materials(&self, src: &dyn ResourceSource) -> Vec<MaterialInfo> {
        self.scene
            .materials
            .iter()
            .map(|path| {
                let file = compiled(path);
                match src.resolve(&file).and_then(|b| material_parts(&b)) {
                    Some(m) => MaterialInfo {
                        path: path.clone(),
                        file,
                        found: true,
                        shader: m.shader,
                        features: m.features,
                        off: m.off,
                        by_game: m.unplayed.by_game,
                        over_time: m.unplayed.over_time,
                        textures: m
                            .textures
                            .into_iter()
                            .map(|(slot, p)| TextureRef { slot, file: compiled(&p), found: src.contains(&compiled(&p)), path: p })
                            .collect(),
                    },
                    None => MaterialInfo {
                        path: path.clone(),
                        file,
                        found: false,
                        shader: String::new(),
                        features: Vec::new(),
                        off: BTreeMap::new(),
                        by_game: BTreeMap::new(),
                        over_time: BTreeMap::new(),
                        textures: Vec::new(),
                    },
                }
            })
            .collect()
    }

    /// The clip the hero select shows this model in, with its number when the file is there.
    pub fn opening(&self) -> Option<Opening> {
        let o = self.opening.clone()?;
        let index = self.loose.iter().position(|l| l.path == o.file).map(|i| self.stored().len() + i);
        Some(Opening { index, ..o })
    }

    pub fn summary(&self, src: &dyn ResourceSource) -> SessionSummary {
        SessionSummary {
            stats: self.stats.clone(),
            clips: self.clips(),
            materials: self.materials(src),
            constraints: self.constraints.clone(),
            opening: self.opening(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{anim, animations, ball, bob_and_spin, model, stored, triangle};
    use crate::tests::{Fixtures, Nothing};

    /// The values of the named materials were written by another reader.
    #[test]
    #[ignore = "reads every material of the installed game"]
    fn the_material_panel_reads_every_game_material() {
        let Some(corpus) = s2_testkit::Corpus::open() else { return };
        let vpk = s2_vpk::VpkArchive::open(corpus.install().game_vpk()).unwrap();
        let pins: serde_json::Value = serde_json::from_str(include_str!("../tests/pins/materials.json")).unwrap();
        let mut pins = pins.as_object().unwrap().clone();
        let (mut n, mut left) = (0, [0; 2]);
        for e in vpk.entries().iter().filter(|e| e.path().ends_with(".vmat_c")) {
            let m = material_parts(&vpk.read(e).unwrap()).unwrap_or_else(|| panic!("{}", e.path()));
            n += 1;
            left[0] += usize::from(!m.unplayed.by_game.is_empty());
            left[1] += usize::from(!m.unplayed.over_time.is_empty());
            if let Some(want) = pins.remove(e.path()) {
                let textures: std::collections::BTreeMap<_, _> = m.textures.into_iter().collect();
                assert_eq!(serde_json::json!({ "features": m.features, "shader": m.shader, "textures": textures }), want, "{}", e.path());
            }
        }
        println!("{n} materials, {left:?} with values of the game and of time");
        assert!(n >= 4_601 && pins.is_empty(), "{n} materials; not found: {pins:?}");
    }
    use std::collections::BTreeSet as Set;

    impl ResourceSource for Fixtures {
        fn list_files(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn contains(&self, _: &str) -> bool {
            true
        }
    }

    /// Nothing found, except a fixed list of loose clip files.
    struct Listing(Vec<&'static str>);
    impl FileResolver for Listing {
        fn resolve(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
    }
    impl ResourceSource for Listing {
        fn list_files(&self, dir: &str, suffix: &str) -> Vec<String> {
            self.0.iter().filter(|p| p.starts_with(dir) && p.ends_with(suffix)).map(|p| (*p).to_string()).collect()
        }
        fn contains(&self, _: &str) -> bool {
            false
        }
    }
    impl ResourceSource for Nothing {
        fn list_files(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn contains(&self, _: &str) -> bool {
            false
        }
    }

    /// A ball with one bone and two clips of its own.
    fn animated(path: &str, src: &dyn ResourceSource) -> ModelSession {
        let clips = animations(&[("root", s2_anim::Transform::IDENTITY)], &[bob_and_spin("bob", 31, 30.0), bob_and_spin("spin", 61, 30.0)]);
        ModelSession::from_parts(ball(12, 16), Some(clips), path, src)
    }

    fn node_names(glb: &[u8]) -> Set<String> {
        let g = gltf::Gltf::from_slice(glb).unwrap();
        g.document.nodes().filter_map(|n| n.name().map(str::to_string)).collect()
    }

    #[test]
    fn a_stored_clip_keeps_its_rate_and_says_whether_it_adds() {
        let bent = s2_anim::Transform { rotation: [1.0, 0.0, 0.0, 0.0], ..s2_anim::Transform::IDENTITY };
        let pose = |p| anim(p, 24.0, vec![vec![bent]; 3]);
        let add = anim("add", 24.0, vec![vec![s2_anim::Transform::IDENTITY]; 3]);
        let clips = animations(&[("root", bent)], &[pose("whole"), add]);
        let s = ModelSession::from_parts(ball(4, 4), Some(clips), "models/h/h.vmdl_c", &Fixtures);
        let listed: Vec<_> = s.clips().iter().take(2).map(|c| (c.fps, c.duration, c.additive)).collect();
        assert_eq!(listed, [(Some(24.0), Some(2.0 / 24.0), Some(false)), (Some(24.0), Some(2.0 / 24.0), Some(true))]);
        let played = s.clip_glb(0, &Fixtures).unwrap();
        let file = gltf::Gltf::from_slice(&played.glb).unwrap();
        let times = file.document.animations().next().unwrap().samplers().next().unwrap().input();
        assert_eq!((played.info.fps, times.max()), (Some(24.0), Some(serde_json::json!([2.0f32 / 24.0]))));
    }

    #[test]
    fn clips_list_embedded_then_loose_by_name() {
        let src =
            Listing(vec!["models/h/clips/walk.vnmclip_c", "models/h/clips/idle.vnmclip_c", "models/h/clips/readme.txt", "models/other/clips/nope.vnmclip_c"]);
        let s = animated("models/h/h.vmdl_c", &src);
        let clips = s.clips();
        let names: Vec<_> = clips.iter().map(|c| (c.index, c.name.as_str(), c.kind)).collect();
        assert_eq!(names, vec![(0, "bob", ClipKind::Embedded), (1, "spin", ClipKind::Embedded), (2, "idle", ClipKind::Loose), (3, "walk", ClipKind::Loose),]);
        assert_eq!(s.stats().clips, 4);
        assert_eq!(clips[0].duration, Some(1.0)); // 30 intervals at 30 fps
        assert_eq!(clips[2].duration, None); // unknown until played
    }

    #[test]
    fn model_glb_has_no_animations_but_clip_glb_has_exactly_one() {
        let s = animated("models/h/h.vmdl_c", &Fixtures);
        let model_glb = s.glb(&Fixtures, 512).unwrap();
        let g = gltf::Gltf::from_slice(&model_glb).unwrap();
        assert_eq!(g.document.animations().count(), 0, "static model carries no clips");
        assert_eq!(g.document.meshes().count(), 1);

        let c = s.clip_glb(1, &Fixtures).unwrap();
        let g = gltf::Gltf::from_slice(&c.glb).unwrap();
        assert_eq!(g.document.meshes().count(), 0, "clip file has no mesh");
        assert_eq!(g.document.animations().count(), 1);
        let anim = g.document.animations().next().unwrap();
        assert_eq!(anim.name(), Some("spin"));
        assert_eq!(anim.channels().count(), 2, "translation + rotation");
        assert_eq!((c.info.frames, c.info.duration), (Some(61), Some(2.0)));
    }

    #[test]
    fn clip_bone_names_match_model_bone_names() {
        // The viewer attaches a clip to the model by node name, so they must agree.
        let s = animated("models/h/h.vmdl_c", &Fixtures);
        let model_nodes = node_names(&s.glb(&Fixtures, 512).unwrap());
        let clip_nodes = node_names(&s.clip_glb(0, &Fixtures).unwrap().glb);
        assert!(clip_nodes.contains("root"));
        assert!(clip_nodes.is_subset(&model_nodes), "{clip_nodes:?} vs {model_nodes:?}");
    }

    #[test]
    fn bad_clip_requests_are_errors_not_panics() {
        let src = Listing(vec!["models/h/clips/idle.vnmclip_c"]);
        let s = animated("models/h/h.vmdl_c", &src);
        assert!(s.clip_glb(99, &src).is_err(), "out of range");
        let e = s.clip_glb(2, &src).unwrap_err().to_string();
        assert!(e.contains("not found"), "{e}");
    }

    #[test]
    fn materials_report_shader_features_and_textures() {
        let s = animated("models/h/h.vmdl_c", &Fixtures);
        let mats = s.materials(&Fixtures);
        assert_eq!(mats.len(), 1);
        let m = &mats[0];
        assert!(m.found);
        assert_eq!(m.file, "test/sphere.vmat_c");
        assert!(m.shader.ends_with(".vfx"), "shader: {:?}", m.shader);
        assert!(!m.textures.is_empty());
        assert!(m.textures.iter().all(|t| t.file.ends_with("_c") && t.found));

        let missing = s.materials(&Nothing);
        assert!(!missing[0].found && missing[0].textures.is_empty());
    }

    #[test]
    fn a_feature_that_the_engine_turns_off_says_why() {
        let parts = |ints: &[(&str, i64)]| material_parts(&crate::testing::material("pbr.vfx", ints, &[], &[], &[])).unwrap();
        let m = parts(&[("F_SELF_ILLUM", 1), ("F_UNLIT", 1)]);
        assert_eq!(m.features, ["F_SELF_ILLUM", "F_UNLIT"], "the file's");
        assert_eq!(m.off, BTreeMap::from([("F_SELF_ILLUM".to_owned(), "the shader does not allow it with F_UNLIT".to_owned())]));
        assert_eq!(parts(&[("F_ADDITIVE_BLEND", 1)]).off["F_ADDITIVE_BLEND"], "the shader allows it only with F_TRANSLUCENT");
        assert!(parts(&[("F_SELF_ILLUM", 1)]).off.is_empty());
    }

    #[test]
    fn values_only_the_game_sets_are_named() {
        use s2_material::expr::{attribute_hash, Expr, Function, Op};
        let float2 = Op::Func(Function::by_name("float2").unwrap());
        let of = |ops: &[Op]| {
            let code = Expr::from_ops(ops.iter().copied()).encode();
            material_parts(&crate::testing::moving("pbr.vfx", &[], &[], &[], &[], &[("g_vX", &code)])).unwrap().unplayed.by_game
        };
        let [offset, other, clock] = ["$OFFSET", "$OTHER", "time"].map(|n| Op::Attribute(attribute_hash(n)));
        let named = |by: &[String]| BTreeMap::from([("g_vX".to_owned(), by.to_vec())]);
        assert_eq!(of(&[Op::Float(0.0), offset, float2, Op::End]), named(&["$OFFSET".to_owned()]));
        // The clock runs here too.
        assert!(of(&[clock, Op::End]).is_empty() && of(&[Op::Float(1.0), Op::End]).is_empty());
        assert_eq!(of(&[clock, offset, Op::Mul, Op::End]), named(&["$OFFSET".to_owned()]));
        // A name the file does not list shows as its number.
        assert_eq!(of(&[other, Op::End]), named(&[format!("#{:08x}", attribute_hash("$OTHER"))]));
    }

    #[test]
    fn summary_serializes_to_json_the_ui_can_read() {
        let s = animated("models/h/h.vmdl_c", &Fixtures);
        let j = serde_json::to_value(s.summary(&Fixtures)).unwrap();
        assert_eq!(j["clips"][0]["kind"], "embedded");
        assert_eq!(j["stats"]["clips"], 2);
        assert!(j["materials"][0]["textures"][0]["slot"].is_string());
    }

    #[test]
    fn a_model_opens_in_the_hero_select_clip_of_its_graph() {
        use crate::testing::{file, list, obj, s as text};
        let slot = |i: i64| obj(vec![("m_nDataSlotIdx", s2_kv3::Value::Int(i)), ("m_bAllowLooping", s2_kv3::Value::Bool(i == 1))]);
        let graph = |second: &'static str| {
            let data = obj(vec![
                ("m_variationID", text("h")),
                ("m_skeleton", text("models/h/h.vnmskel")),
                ("m_resources", list(["models/h/clips/walk.vnmclip", "models/Else/ui_hero_select.vnmclip"], text)),
                ("m_nodePaths", list(["Hero_UI/Hero_Shop/ui_shop", second], text)),
                ("m_nodes", list([0, 1], slot)),
            ]);
            file(&[(s2_resource::FourCC::DATA, &data)])
        };
        let opening = opening_of(&graph(HERO_SELECT)).unwrap();
        assert_eq!(opening, Opening { file: "models/else/ui_hero_select.vnmclip_c".into(), looping: true, index: None });
        assert_eq!(opening_of(&graph("Move/walk")), None);

        // Known by its file, so a cached list finds it once the clips of other folders are in.
        let mut s = animated("models/h/h.vmdl_c", &Listing(vec!["models/h/clips/walk.vnmclip_c"]));
        s.opening = Some(opening);
        let mut summary = s.summary(&Fixtures);
        assert_eq!(summary.opening.as_ref().unwrap().index, None, "no such file");
        let more = ["models/else/ui_hero_select.vnmclip_c".to_string()];
        summary.add_clips("models/h/h.vmdl_c", &more);
        s.add_clips(&more);
        assert_eq!((summary.opening.unwrap().index, s.opening().unwrap().index), (Some(3), Some(3)));
    }

    /// Writes what the viewer window would receive, so the UI can be tried without the game.
    #[test]
    fn write_viewer_samples() {
        let src = Listing(vec![
            "models/h/clips/idle.vnmclip_c",
            "models/h/clips/run_forward.vnmclip_c",
            "models/h/clips/run_back.vnmclip_c",
            "models/h/clips/jump.vnmclip_c",
        ]);
        let s = animated("models/h/h.vmdl_c", &src);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts/viewer");
        std::fs::create_dir_all(&dir).unwrap();
        // Textures come from the fixtures, shown through a resolver that also lists clips.
        struct Both(Listing);
        impl FileResolver for Both {
            fn resolve(&self, p: &str) -> Option<Vec<u8>> {
                Fixtures.resolve(p)
            }
        }
        impl ResourceSource for Both {
            fn list_files(&self, d: &str, x: &str) -> Vec<String> {
                self.0.list_files(d, x)
            }
            fn contains(&self, _: &str) -> bool {
                true
            }
        }
        let both = Both(src);
        std::fs::write(dir.join("model.glb"), s.glb(&both, 1024).unwrap()).unwrap();
        for i in 0..2 {
            std::fs::write(dir.join(format!("clip_{i}.glb")), s.clip_glb(i, &both).unwrap().glb).unwrap();
        }
        std::fs::write(dir.join("session.json"), serde_json::to_vec_pretty(&s.summary(&both)).unwrap()).unwrap();
    }

    #[test]
    fn open_garbage_is_an_error() {
        assert!(ModelSession::open(&[1, 2, 3], "m/m.vmdl_c", &Nothing).is_err());
    }

    #[test]
    fn a_model_opens_without_clips_that_do_not_read() {
        let bones = [("root", -1, [0.0; 3])];
        let one = [triangle("body", "m/a.vmat", 0)];
        let whole = stored(&[("root", s2_anim::Transform::IDENTITY)], &[bob_and_spin("bob", 3, 30.0)]);
        let opened = |blocks: &[_]| ModelSession::open(&model(&bones, &one, blocks), "m/m.vmdl_c", &Nothing).unwrap();
        assert_eq!(opened(&whole).stats().clips, 1);
        // Its bones are in the other block.
        let s = opened(&whole[..1]);
        assert_eq!((s.stats().clips, s.stats().triangles), (0, 1));
        assert!(s.glb(&Nothing, 64).is_ok());
    }

    #[test]
    fn clips_that_lie_elsewhere_go_last() {
        let src = Listing(vec!["models/h/clips/idle.vnmclip_c", "models/h/clips/walk.vnmclip_c"]);
        let mut s = ModelSession::from_parts(ball(4, 6), None, "models/h/h.vmdl_c", &src);
        let mut kept = s.summary(&src);
        let more: Vec<String> =
            ["models/h/clips/idle.vnmclip_c", "models/old/clip/walk.vnmclip_c", "models/old/clip/jump.vnmclip_c"].map(String::from).to_vec();
        s.add_clips(&more);
        kept.add_clips("models/h/h.vmdl_c", &more);
        let names: Vec<_> = s.clips().into_iter().map(|c| (c.index, c.name)).collect();
        assert_eq!(names, [(0, "idle".into()), (1, "walk".into()), (2, "jump".into()), (3, "walk (clip)".into())]);
        assert_eq!((kept.clips, kept.stats), (s.clips(), s.stats().clone()));
        assert!(matches!(s.clip_glb(3, &src), Err(PreviewError::Decode(e)) if e.contains("models/old/clip/walk.vnmclip_c")));
    }
}
