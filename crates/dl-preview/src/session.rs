//! A loaded model for the viewer window: the static mesh, every animation clip
//! it can play, and the materials it uses.
//!
//! Clips come from two places:
//! * **embedded** in the `.vmdl_c` (older heroes), and
//! * **loose** `.vnmclip_c` files in the `clips/` folder next to the model (newer heroes).
//!
//! Clips are sent to the viewer one at a time as tiny skeleton-only GLBs, so
//! opening a hero with hundreds of clips stays fast.

use std::collections::BTreeSet;

use morphic::model::{decode_nm_clip, decode_nm_skeleton, nm_clip_to_clip, Clip, Model, NmClip, NmSkeleton, Skeleton};
use serde::{Deserialize, Serialize};

use crate::guard::{check_file, check_model, contained};
use crate::{clip_motion, glb_from_model, model_stats, FileResolver, ModelStats, PreviewError};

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

pub struct ModelSession {
    /// The model with its embedded clips moved out into `embedded`.
    model: Model,
    embedded: Vec<Clip>,
    movement: clip_motion::Movements,
    loose: Vec<LooseClip>,
    model_dir: String,
    model_stem: String,
    stats: ModelStats,
    constraints: Vec<crate::constraints::BoneConstraint>,
}

/// Appends `_c` to a source resource path unless it is already compiled.
fn compiled(path: &str) -> String {
    if path.ends_with("_c") {
        path.to_string()
    } else {
        format!("{path}_c")
    }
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

/// Map the decoded NM tracks onto the model and make the result playable in isolation.
fn nm_preview(nm: &NmClip, skel: &NmSkeleton, skeleton: &Skeleton, name: &str) -> (Clip, bool) {
    let mut clip = nm_clip_to_clip(nm, skel, skeleton, name);
    if nm.additive {
        clip_motion::compose_additive(&mut clip, skeleton);
    }
    (clip, nm.additive)
}

/// Wrap one clip in a GLB that holds only the skeleton and that animation. Bone
/// node names match the model GLB, which is how the viewer attaches it.
fn clip_to_glb(skeleton: &Skeleton, clip: Clip) -> Result<Vec<u8>, PreviewError> {
    if clip.tracks.is_empty() {
        return Err(PreviewError::Decode(format!("clip {} animates none of this model's bones", clip.name)));
    }
    let holder = Model { skeleton: skeleton.clone(), meshes: Vec::new(), animations: vec![clip], cloth: None };
    morphic::model::to_glb(&holder).map_err(|e| PreviewError::Decode(e.to_string()))
}

fn embedded_info(index: usize, c: &Clip) -> ClipInfo {
    let fps = if c.fps > 0.0 { c.fps } else { 30.0 };
    ClipInfo {
        index,
        name: c.name.clone(),
        kind: ClipKind::Embedded,
        frames: Some(c.frame_count),
        fps: Some(fps),
        duration: Some(c.frame_count.saturating_sub(1) as f32 / fps),
        looping: Some(c.looping),
        additive: Some(false),
        root_motion: vec![],
    }
}

/// What the material panel shows of one material file.
#[derive(Debug, PartialEq)]
pub(crate) struct MaterialParts {
    shader: String,
    /// `F_*` int params that are not 0, by name.
    features: Vec<String>,
    /// Texture slot and `.vtex` path, by slot.
    textures: Vec<(String, String)>,
}

pub(crate) fn material_parts(bytes: &[u8]) -> Option<MaterialParts> {
    use s2_material::{Kind, Value};
    use std::collections::BTreeMap;
    let m = s2_material::Material::parse(bytes).ok()?;
    // By name, the last of a name winning, as the panel always listed them.
    let ints: BTreeMap<&str, i32> = m.params(Kind::Int).filter_map(|p| if let Value::Int(v) = p.value { Some((p.name, v)) } else { None }).collect();
    let textures: BTreeMap<&str, &str> = m.textures().collect();
    Some(MaterialParts {
        shader: m.shader().to_string(),
        features: ints.into_iter().filter(|(k, v)| k.starts_with("F_") && *v != 0).map(|(k, _)| k.to_string()).collect(),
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
        check_model(vmdl_c, max_heap)?;
        contained(|| {
            let model = morphic::model::decode(vmdl_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
            let names: Vec<String> = model.skeleton.bones.iter().map(|b| b.name.clone()).collect();
            let mut session = Self::from_model(model, model_path, src);
            session.constraints = crate::constraints::model_constraints_with(vmdl_c, &names, max_heap);
            if !session.embedded.is_empty() {
                session.movement = clip_motion::embedded(vmdl_c, max_heap).unwrap_or_default();
            }
            Ok(session)
        })
    }

    pub fn from_model(mut model: Model, model_path: &str, src: &dyn ResourceSource) -> Self {
        let embedded = std::mem::take(&mut model.animations);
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

        let stats = model_stats(&model, embedded.len() + loose.len());
        Self { model, embedded, movement: Default::default(), loose, model_dir: dir.to_string(), model_stem: stem.to_string(), stats, constraints: Vec::new() }
    }

    pub fn stats(&self) -> &ModelStats {
        &self.stats
    }

    /// Every playable clip: embedded ones first, then loose ones by name.
    pub fn clips(&self) -> Vec<ClipInfo> {
        let n = self.embedded.len();
        let mut out: Vec<ClipInfo> = self.embedded.iter().enumerate().map(|(i, c)| embedded_info(i, c)).collect();
        out.extend(self.loose.iter().enumerate().map(|(i, l)| ClipInfo {
            index: n + i,
            name: l.name.clone(),
            kind: ClipKind::Loose,
            frames: None,
            fps: None,
            duration: None,
            looping: None,
            additive: None,
            root_motion: vec![],
        }));
        out
    }

    /// The textured mesh in bind pose (no clips).
    pub fn glb(&self, src: &dyn ResourceSource, max_texture_edge: u32) -> Result<Vec<u8>, PreviewError> {
        contained(|| Ok(glb_from_model(self.model.clone(), src, max_texture_edge)?.glb))
    }

    /// One clip as a skeleton-only GLB, plus its now-known details.
    pub fn clip_glb(&self, index: usize, src: &dyn ResourceSource) -> Result<ClipGlb, PreviewError> {
        contained(|| self.clip(index, src))
    }

    fn clip(&self, index: usize, src: &dyn ResourceSource) -> Result<ClipGlb, PreviewError> {
        let n = self.embedded.len();
        let (clip, additive, kind, root_motion) = if let Some(c) = self.embedded.get(index) {
            let motion = clip_motion::samples(&self.movement, c);
            (c.clone(), false, ClipKind::Embedded, motion)
        } else {
            let l = self.loose.get(index.wrapping_sub(n)).ok_or_else(|| PreviewError::Decode(format!("no clip number {index}")))?;
            let bytes = src.resolve(&l.path).ok_or_else(|| PreviewError::Decode(format!("clip file not found: {}", l.path)))?;
            check_file(&bytes)?;
            let nm = decode_nm_clip(&bytes).map_err(|e| PreviewError::Decode(format!("clip {}: {e}", l.name)))?;
            let skel_path = nm_skeleton_path(&nm.skeleton_ref, &self.model_dir, &self.model_stem);
            let skel_bytes = src.resolve(&skel_path).ok_or_else(|| PreviewError::Decode(format!("animation skeleton not found: {skel_path}")))?;
            check_file(&skel_bytes)?;
            let skel = decode_nm_skeleton(&skel_bytes).map_err(|e| PreviewError::Decode(format!("skeleton {skel_path}: {e}")))?;
            let (clip, additive) = nm_preview(&nm, &skel, &self.model.skeleton, &l.name);
            let motion = clip_motion::loose(&bytes, clip.frame_count).unwrap_or_default();
            (clip, additive, ClipKind::Loose, motion)
        };

        let fps = if clip.fps > 0.0 { clip.fps } else { 30.0 };
        let info = ClipInfo {
            index,
            name: clip.name.clone(),
            kind,
            frames: Some(clip.frame_count),
            fps: Some(fps),
            duration: Some(clip.frame_count.saturating_sub(1) as f32 / fps),
            looping: Some(clip.looping),
            additive: Some(additive),
            root_motion,
        };
        let glb = clip_to_glb(&self.model.skeleton, clip)?;
        Ok(ClipGlb { glb, info })
    }

    /// Materials the model uses, with their shader, feature flags and textures.
    pub fn materials(&self, src: &dyn ResourceSource) -> Vec<MaterialInfo> {
        let paths: BTreeSet<&str> = self.model.meshes.iter().flat_map(|m| &m.primitives).map(|p| p.material.as_str()).collect();

        paths
            .into_iter()
            .map(|path| {
                let file = compiled(path);
                match src.resolve(&file).and_then(|b| material_parts(&b)) {
                    Some(m) => MaterialInfo {
                        path: path.to_string(),
                        file,
                        found: true,
                        shader: m.shader,
                        features: m.features,
                        textures: m
                            .textures
                            .into_iter()
                            .map(|(slot, p)| TextureRef { slot, file: compiled(&p), found: src.contains(&compiled(&p)), path: p })
                            .collect(),
                    },
                    None => MaterialInfo { path: path.to_string(), file, found: false, shader: String::new(), features: Vec::new(), textures: Vec::new() },
                }
            })
            .collect()
    }

    pub fn summary(&self, src: &dyn ResourceSource) -> SessionSummary {
        SessionSummary { stats: self.stats.clone(), clips: self.clips(), materials: self.materials(src), constraints: self.constraints.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{game_file, sphere_model, Fixtures, Nothing};

    #[test]
    #[ignore = "reads every material of the installed game"]
    fn the_material_panel_reads_every_game_material_as_before() {
        let corpus = s2_testkit::Corpus::open().expect("the game");
        let vpk = s2_vpk::VpkArchive::open(corpus.install().game_vpk()).unwrap();
        let (mut n, mut found, mut newly) = (0, 0, Vec::new());
        for e in vpk.entries().iter().filter(|e| e.path().ends_with(".vmat_c")) {
            let b = vpk.read(e).unwrap();
            let old = morphic::material::parse(&b).ok().map(|m| MaterialParts {
                shader: m.shader_name.clone(),
                features: m.int_params.iter().filter(|(k, v)| k.starts_with("F_") && **v != 0).map(|(k, _)| k.clone()).collect(),
                textures: m.texture_params.into_iter().collect(),
            });
            found += usize::from(old.is_some());
            let new = material_parts(&b);
            match &old {
                Some(_) => assert_eq!(new, old, "{}", e.path()),
                // The old read refused these game files; the panel now lists them.
                None => newly.push((e.path().to_string(), new.is_some())),
            }
            n += 1;
        }
        eprintln!("{found} of {n} materials read before, {} more now", newly.iter().filter(|(_, now)| *now).count());
        assert!(found > 1000);
        assert!(newly.iter().all(|(_, now)| *now), "{newly:?}");
    }
    use morphic::model::{BoneTrack, Quat, Vec3};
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

    /// Root bone bobs up and spins one full turn over `frames` frames.
    pub(crate) fn bob_and_spin(name: &str, frames: usize, fps: f32) -> Clip {
        let t = |i: usize| i as f32 / (frames - 1) as f32;
        let translations = (0..frames).map(|i| Vec3 { x: 0.0, y: 0.0, z: 25.0 * (t(i) * std::f32::consts::TAU).sin() }).collect();
        let rotations = (0..frames)
            .map(|i| {
                let a = t(i) * std::f32::consts::TAU;
                Quat { x: 0.0, y: 0.0, z: (a / 2.0).sin(), w: (a / 2.0).cos() }
            })
            .collect();
        Clip {
            name: name.to_string(),
            fps,
            frame_count: frames,
            looping: true,
            tracks: vec![BoneTrack { bone: 0, translations: Some(translations), rotations: Some(rotations), scales: None }],
        }
    }

    pub(crate) fn animated_sphere() -> Model {
        let mut m = sphere_model(12, 16);
        m.animations = vec![bob_and_spin("bob", 31, 30.0), bob_and_spin("spin", 61, 30.0)];
        m
    }

    fn node_names(glb: &[u8]) -> Set<String> {
        let g = gltf::Gltf::from_slice(glb).unwrap();
        g.document.nodes().filter_map(|n| n.name().map(str::to_string)).collect()
    }

    #[test]
    fn clips_list_embedded_then_loose_by_name() {
        let src =
            Listing(vec!["models/h/clips/walk.vnmclip_c", "models/h/clips/idle.vnmclip_c", "models/h/clips/readme.txt", "models/other/clips/nope.vnmclip_c"]);
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &src);
        let clips = s.clips();
        let names: Vec<_> = clips.iter().map(|c| (c.index, c.name.as_str(), c.kind)).collect();
        assert_eq!(names, vec![(0, "bob", ClipKind::Embedded), (1, "spin", ClipKind::Embedded), (2, "idle", ClipKind::Loose), (3, "walk", ClipKind::Loose),]);
        assert_eq!(s.stats().clips, 4);
        assert_eq!(clips[0].duration, Some(1.0)); // 30 intervals at 30 fps
        assert_eq!(clips[2].duration, None); // unknown until played
    }

    #[test]
    fn additive_pose_uses_local_rest_then_delta_and_restores_unit_scale() {
        let mut model = animated_sphere();
        model.skeleton.bones[0].position.x = 7.0;
        model.skeleton.bones[0].rotation = Quat { x: 1.0, ..Quat::default() };
        let clip = &mut model.animations[0];
        let t = &mut clip.tracks[0];
        t.translations.as_mut().unwrap()[0].x = -2.0;
        t.rotations.as_mut().unwrap()[0] = Quat { y: 1.0, ..Quat::default() };
        t.scales = Some(vec![0.0; clip.frame_count]);
        clip_motion::compose_additive(clip, &model.skeleton);
        let t = &clip.tracks[0];
        assert_eq!(t.translations.as_ref().unwrap()[0].x, 5.0);
        assert_eq!(t.rotations.as_ref().unwrap()[0], Quat { z: 1.0, ..Quat::default() });
        assert_eq!(t.scales.as_ref().unwrap()[0], 1.0);
    }

    #[test]
    fn movement_is_separate_from_root_bone_channels_and_only_sent_on_playback() {
        let mut s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &Fixtures);
        let original = s.clip_glb(0, &Fixtures).unwrap();
        s.movement.insert("bob".to_owned(), vec![(10, [5.0, 0.0, 0.0, 0.0]), (30, [25.0, 4.0, 0.0, 1.0])]);
        assert!(serde_json::to_value(s.clips()).unwrap()[0].get("root_motion").is_none());
        let played = s.clip_glb(0, &Fixtures).unwrap();
        assert_eq!(original.glb, played.glb);
        let path = played.info.root_motion;
        assert_eq!(path.len(), 31);
        assert_eq!(path[0], [0.0; 4]);
        assert_eq!(path[10], [5.0, 0.0, 0.0, 0.0]);
        assert_eq!(path[20], [15.0, 2.0, 0.0, 0.5]);
        assert_eq!(path[30], [25.0, 4.0, 0.0, 1.0]);
    }

    #[test]
    fn embedded_turn_crosses_signed_boundary_without_spinning_backwards() {
        let mut s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &Fixtures);
        let keys = [(0, 179f32), (10, -179.), (20, -175.)];
        s.movement.insert("bob".to_owned(), keys.map(|(i, a)| (i, [0., 0., 0., a.to_radians()])).to_vec());
        let path = s.clip_glb(0, &Fixtures).unwrap().info.root_motion;
        for (i, expected) in [(5, 180.), (15, 183.), (30, 185.)] {
            assert!((path[i][3].to_degrees() - expected).abs() < 0.001);
        }
    }

    #[test]
    fn model_glb_has_no_animations_but_clip_glb_has_exactly_one() {
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &Fixtures);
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
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &Fixtures);
        let model_nodes = node_names(&s.glb(&Fixtures, 512).unwrap());
        let clip_nodes = node_names(&s.clip_glb(0, &Fixtures).unwrap().glb);
        assert!(clip_nodes.contains("root"));
        assert!(clip_nodes.is_subset(&model_nodes), "{clip_nodes:?} vs {model_nodes:?}");
    }

    #[test]
    fn bad_clip_requests_are_errors_not_panics() {
        let src = Listing(vec!["models/h/clips/idle.vnmclip_c"]);
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &src);
        assert!(s.clip_glb(99, &src).is_err(), "out of range");
        let e = s.clip_glb(2, &src).unwrap_err().to_string();
        assert!(e.contains("not found"), "{e}");
    }

    const GAME_CLIP: &str = "models/heroes_wip/yamato/clips/reload_idle_quick.vnmclip_c";

    #[test]
    #[ignore = "reads the installed game"]
    fn real_loose_clip_decodes_and_maps_onto_a_skeleton() {
        use morphic::model::{Bone, Mat4};
        let Some(bytes) = game_file(GAME_CLIP) else { return };
        let nm = decode_nm_clip(&bytes).expect("real NM clip decodes");
        let n = nm.tracks.len();
        assert!(n > 0 && nm.frame_count > 1 && nm.duration > 0.0, "{n} tracks");

        // Stand-in skeleton with one bone per track (the real .vnmskel isn't a fixture).
        let names: Vec<String> = (0..n).map(|i| format!("b{i}")).collect();
        let bone = |i: usize| Bone {
            name: names[i].clone(),
            parent: i.checked_sub(1),
            flags: 0,
            position: Vec3::default(),
            rotation: Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
            local_bind: Mat4::IDENTITY,
            global_bind: Mat4::IDENTITY,
            inverse_bind: Mat4::IDENTITY,
        };
        let skeleton = Skeleton { bones: (0..n).map(bone).collect() };
        let nm_skel = NmSkeleton { bone_names: names };

        let (clip, additive) = nm_preview(&nm, &nm_skel, &skeleton, "reload");
        assert_eq!(clip.tracks.len(), n);
        assert_eq!(clip.frame_count as u32, nm.frame_count);
        assert!((clip.fps - nm.fps()).abs() < 1e-3, "fps carried over");
        assert_eq!(additive, nm.additive, "additive flag carried over");

        let glb = clip_to_glb(&skeleton, clip).unwrap();
        let g = gltf::Gltf::from_slice(&glb).unwrap();
        assert_eq!(g.document.animations().count(), 1);
        assert!(g.document.animations().next().unwrap().channels().count() >= n);
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn clip_that_matches_no_bones_is_reported() {
        use morphic::model::{Bone, Mat4};
        let Some(bytes) = game_file(GAME_CLIP) else { return };
        let nm_skel = NmSkeleton { bone_names: vec!["no_such_bone".into(); 400] };
        let skeleton = Skeleton {
            bones: vec![Bone {
                name: "root".into(),
                parent: None,
                flags: 0,
                position: Vec3::default(),
                rotation: Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
                local_bind: Mat4::IDENTITY,
                global_bind: Mat4::IDENTITY,
                inverse_bind: Mat4::IDENTITY,
            }],
        };
        let (clip, _) = nm_preview(&decode_nm_clip(&bytes).unwrap(), &nm_skel, &skeleton, "x");
        let e = clip_to_glb(&skeleton, clip).unwrap_err().to_string();
        assert!(e.contains("none of this model's bones"), "{e}");
    }

    #[test]
    fn materials_report_shader_features_and_textures() {
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &Fixtures);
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
    fn summary_serializes_to_json_the_ui_can_read() {
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &Fixtures);
        let j = serde_json::to_value(s.summary(&Fixtures)).unwrap();
        assert_eq!(j["clips"][0]["kind"], "embedded");
        assert_eq!(j["stats"]["clips"], 2);
        assert!(j["materials"][0]["textures"][0]["slot"].is_string());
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
        let s = ModelSession::from_model(animated_sphere(), "models/h/h.vmdl_c", &src);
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
}
