use super::{
    clear_for_swap, drop_built_on, follow_voice_events, load_saved, material_patch, opaque_users_refusal, physics::PhysEdit, resync_dropped, revert_textures,
    store_patch, sync_voice_events, view_of, AnimEdit, Blob, Edits, EventsMap, Kind, Layers, MatEdit, ModelEdit, TexEdit, VfxEdit, VpkArchive,
};
use dl_voice::testdata::{clip, events};
use s2_kv3::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const EVENTS: &str = "soundevents/vo/hero_a.vsndevts_c";
const A: &str = "sounds/vo/a/a_01.vsnd_c";
const B: &str = "sounds/vo/a/b_01.vsnd_c";

/// An events file with a line for `A` (1 s) and one for `B` (2 s).
fn hero_events() -> Vec<u8> {
    hero_events_with(2.0)
}

fn hero_events_with(b: f64) -> Vec<u8> {
    let line = |clip: &str, secs: f64| Value::Object(vec![("vsnd_files".into(), Value::String(clip.into())), ("vsnd_duration".into(), Value::Double(secs))]);
    events(vec![("a_line", line("sounds/vo/a/a_01.vsnd", 1.0)), ("b_line", line("sounds/vo/a/b_01.vsnd", b))])
}

struct Game(std::path::PathBuf);

impl Drop for Game {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A game holding `extra` besides the clips `A` and `B`.
fn game_with(tag: &str, extra: Vec<(String, Vec<u8>)>) -> (Game, Arc<Layers>) {
    let dir = Game(std::env::temp_dir().join(format!("df-voice-events-{}-{tag}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let vpk = dir.0.join("pak01_dir.vpk");
    let mut files = vec![(A.to_string(), clip(1, 44100, -1)), (B.to_string(), clip(1, 88200, -1))];
    files.extend(extra);
    s2_vpk::write_vpk(&vpk, &files).unwrap();
    let layers = Arc::new(Layers::new(VpkArchive::open(&vpk).unwrap(), None));
    (dir, layers)
}

/// A game holding `stored` as the events file and the clips `A` and `B`, and its events map.
fn voice_game(tag: &str, stored: &[u8]) -> (Game, Arc<Layers>, EventsMap) {
    let (dir, layers) = game_with(tag, vec![(EVENTS.to_string(), stored.to_vec())]);
    let map = EventsMap::build(&layers);
    (dir, layers, map)
}

fn durations(file: &[u8]) -> Vec<(String, Option<f64>)> {
    dl_voice::lines_from_soundevents(file, EVENTS).into_iter().map(|l| (l.event, l.duration)).collect()
}

fn tex() -> TexEdit {
    TexEdit::new(Blob::from_static(b"t"), 0.0)
}

fn phys() -> PhysEdit {
    PhysEdit { bytes: Blob::from_static(b"p"), settings: Default::default(), skipped: 0 }
}

#[test]
fn physics_that_no_longer_tunes_is_dropped_with_a_note() {
    let (_dir, layers) = game_with("retune", vec![("models/x.vmdl_c".into(), b"not a model".to_vec())]);
    let state = super::AppState::default();
    *super::held(&state.vpk) = Some(layers);
    let settings = serde_json::from_value(serde_json::json!({ "added": [{ "bones": ["a", "b"] }] })).unwrap();
    super::held(&state.store).phys_edits.insert("models/x.vmdl_c".into(), PhysEdit { bytes: Blob::from_static(b"p"), settings, skipped: 0 });
    let notes = super::retune_physics(&state, 0, &["models/x.vmdl_c".into()]);
    assert!(state.edits().phys_edits.is_empty());
    assert!(notes.len() == 1 && notes[0].contains("models/x.vmdl_c"), "{notes:?}");
    // A model that cannot be read says nothing about the settings, so they stay.
    let settings = serde_json::from_value(serde_json::json!({ "loose": 1.0 })).unwrap();
    super::held(&state.store).phys_edits.insert("models/gone.vmdl_c".into(), PhysEdit { bytes: Blob::from_static(b"p"), settings, skipped: 0 });
    let notes = super::retune_physics(&state, 0, &["models/gone.vmdl_c".into()]);
    assert!(state.edits().phys_edits.contains_key("models/gone.vmdl_c"));
    assert!(notes.len() == 1 && notes[0].contains("not tuned again"), "{notes:?}");
}

#[test]
fn physics_whose_settings_change_nothing_any_more_is_dropped_with_a_note() {
    let (_dir, layers) = game_with("retune-none", vec![("models/x.vmdl_c".into(), dl_model::phys_add::testdata::small_model(1))]);
    let state = super::AppState::default();
    *super::held(&state.vpk) = Some(layers);
    let settings = serde_json::from_value(serde_json::json!({ "groups": { "b:gone": { "stiffness": 0.5 } } })).unwrap();
    super::held(&state.store).phys_edits.insert("models/x.vmdl_c".into(), PhysEdit { bytes: Blob::from_static(b"p"), settings, skipped: 0 });
    let notes = super::retune_physics(&state, 0, &["models/x.vmdl_c".into()]);
    assert!(notes.len() == 1 && notes[0].contains("models/x.vmdl_c"), "{notes:?}");
    assert!(state.edits().phys_edits.is_empty() && super::has_unsaved(&state));
}

#[test]
fn edits_built_on_a_swapped_file_go_with_it() {
    let mut e = Edits::default();
    e.tex_edits.insert("m/a.vtex_c".into(), tex());
    e.tex_edits.insert("m/b.vtex_c".into(), tex());
    e.clip_edits.insert("m/x.vmdl_c".into(), Blob::from_static(b"c"));
    e.clip_edits.insert("m/c.vnmclip_c".into(), Blob::from_static(b"c"));
    e.phys_edits.insert("m/x.vmdl_c".into(), phys());
    e.phys_edits.insert("m/y.vmdl_c".into(), phys());
    let kept = e.clone();
    let paths = ["m/a.vtex_c", "m/x.vmdl_c"].map(String::from).into();
    let dropped = drop_built_on(&mut e, &paths, &Default::default());
    let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
    assert_eq!(gone, [("texture", "m/a.vtex_c"), ("clip", "m/x.vmdl_c"), ("physics", "m/x.vmdl_c")]);
    assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/b.vtex_c"]);
    assert_eq!(e.clip_edits.keys().collect::<Vec<_>>(), ["m/c.vnmclip_c"]);
    assert_eq!(e.phys_edits.keys().collect::<Vec<_>>(), ["m/y.vmdl_c"]);
    assert_eq!((kept.tex_edits.len(), kept.clip_edits.len(), kept.phys_edits.len()), (2, 2, 2));
}

#[test]
fn slots_with_clips_of_one_name_get_their_own_copies() {
    let copy = |slot: &str| super::placed_copy_name(slot, "m/clips/wave.vnmclip");
    assert_eq!(copy("m/clips/idle.vnmclip"), "m/clips/wave__at_idle.vnmclip");
    assert_eq!(copy("m/dmx/animation/idle.vnmclip"), "m/clips/wave__at_animation_idle.vnmclip");
}

#[test]
fn graphs_and_clip_entries_on_a_swapped_file_go_with_it() {
    let mut e = Edits::default();
    let graph = || AnimEdit { swaps: Default::default(), loops: Default::default(), bytes: Blob::from_static(b"g") };
    e.anim_edits.insert("m/g.vnmgraph_c".into(), graph());
    e.anim_edits.insert("m/h.vnmgraph_c".into(), graph());
    for c in ["m/c.vnmclip_c", "m/d.vnmclip_c"] {
        e.clip_edits.insert(c.into(), Blob::from_static(b"c"));
        e.soft_clips.insert(c.into());
        e.converted.insert(c.into(), "slot".into());
    }
    e.placed_clips.insert("m/c.vnmclip_c".into(), ("a".into(), "b".into(), "skel".into()));
    e.placed_clips.insert("m/p.vnmclip_c".into(), ("a".into(), "b".into(), "skel".into()));
    let paths = ["m/g.vnmgraph_c", "m/c.vnmclip_c", "m/p.vnmclip_c"].map(String::from).into();
    let dropped = drop_built_on(&mut e, &paths, &Default::default());
    let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
    assert_eq!(gone, [("graph", "m/g.vnmgraph_c"), ("clip", "m/c.vnmclip_c"), ("clip", "m/p.vnmclip_c")]);
    assert_eq!(e.anim_edits.keys().collect::<Vec<_>>(), ["m/h.vnmgraph_c"]);
    assert_eq!(e.clip_edits.keys().collect::<Vec<_>>(), ["m/d.vnmclip_c"]);
    assert_eq!(e.soft_clips.iter().collect::<Vec<_>>(), ["m/d.vnmclip_c"]);
    assert_eq!(e.converted.keys().collect::<Vec<_>>(), ["m/d.vnmclip_c"]);
    assert!(e.placed_clips.is_empty());
}

#[test]
fn voice_and_particles_go_where_the_new_swap_brings_a_file() {
    let mut e = Edits::default();
    e.voice_edits.insert("s/a.vsnd_c".into(), Blob::from_static(b"v"));
    e.voice_edits.insert("s/c.vsnd_c".into(), Blob::from_static(b"v"));
    e.voice_muted.insert("s/a.vsnd_c".into());
    e.voice_muted.insert("s/b.vsnd_c".into());
    e.vfx_edits.insert("p/a.vpcf_c".into(), VfxEdit { bytes: Blob::from_static(b"f"), changed: 1, skipped: 0, look: Default::default(), own: None });
    e.vfx_edits.insert("p/b.vpcf_c".into(), VfxEdit { bytes: Blob::from_static(b"f"), changed: 1, skipped: 0, look: Default::default(), own: None });
    let paths: std::collections::BTreeSet<String> = ["s/a.vsnd_c", "s/b.vsnd_c", "p/a.vpcf_c"].map(String::from).into();
    // A revert unhides them.
    let kept = e.clone();
    assert!(drop_built_on(&mut e, &paths, &Default::default()).is_empty());
    assert!(e.same_as(&kept));
    let dropped = drop_built_on(&mut e, &paths, &paths);
    let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
    assert_eq!(gone, [("voice", "s/a.vsnd_c"), ("voice", "s/b.vsnd_c"), ("particle", "p/a.vpcf_c")]);
    assert_eq!(e.voice_edits.keys().collect::<Vec<_>>(), ["s/c.vsnd_c"]);
    assert!(e.voice_muted.is_empty());
    assert_eq!(e.vfx_edits.keys().collect::<Vec<_>>(), ["p/b.vpcf_c"]);
}

fn files(bytes: &'static [u8], paths: &[&str]) -> BTreeMap<String, Blob> {
    paths.iter().map(|f| (f.to_string(), Blob::from_static(bytes))).collect()
}

fn swap(paths: &[&str]) -> ModelEdit {
    ModelEdit { source: "s.vpk".into(), model: "m".into(), files: files(b"m", paths), missing: vec![] }
}

#[test]
fn a_swap_bringing_a_file_of_an_older_swap_drops_it_and_undo_brings_it_back() {
    let mut e = Edits::default();
    e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/shared.vtex_c", "m/a.vtex_c"]));
    e.model_edits.insert("m/c.vmdl_c".into(), swap(&["m/c.vmdl_c", "m/c.vtex_c"]));
    e.tex_edits.insert("m/a.vtex_c".into(), tex());
    e.tex_edits.insert("m/c.vtex_c".into(), tex());
    let mut history = dl_workspace::History::new(30);
    history.checkpoint("replace model".into(), e.clone());
    let dropped = clear_for_swap(&mut e, "m/b.vmdl_c", &files(b"other", &["m/b.vmdl_c", "m/shared.vtex_c"]));
    e.model_edits.insert("m/b.vmdl_c".into(), swap(&["m/b.vmdl_c", "m/shared.vtex_c"]));
    let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
    assert_eq!(gone, [("model", "m/a.vmdl_c"), ("texture", "m/a.vtex_c")]);
    assert_eq!(e.model_edits.keys().collect::<Vec<_>>(), ["m/b.vmdl_c", "m/c.vmdl_c"]);
    assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/c.vtex_c"]);
    let after = e.clone();
    let (_, back) = history.undo(e).unwrap();
    assert_eq!(back.model_edits.keys().collect::<Vec<_>>(), ["m/a.vmdl_c", "m/c.vmdl_c"]);
    assert_eq!(back.tex_edits.keys().collect::<Vec<_>>(), ["m/a.vtex_c", "m/c.vtex_c"]);
    let (_, again) = history.redo(back).unwrap();
    assert!(again.same_as(&after));
}

#[test]
fn swaps_that_share_no_file_stay() {
    let mut e = Edits::default();
    e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/a.vtex_c"]));
    e.tex_edits.insert("m/a.vtex_c".into(), tex());
    let kept = e.clone();
    assert!(clear_for_swap(&mut e, "m/b.vmdl_c", &files(b"other", &["m/b.vmdl_c", "m/b.vtex_c"])).is_empty());
    assert!(e.same_as(&kept));
}

fn gone(dropped: &[super::Dropped]) -> Vec<(&str, &str)> {
    dropped.iter().map(|d| (d.kind, d.path.as_str())).collect()
}

#[test]
fn swaps_that_share_a_file_byte_for_byte_stay_with_the_edits_on_it() {
    let mut e = Edits::default();
    e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/shared.vtex_c", "m/a.vtex_c"]));
    for t in ["m/shared.vtex_c", "m/a.vtex_c", "m/b.vtex_c"] {
        e.tex_edits.insert(t.into(), tex());
    }
    let new = files(b"m", &["m/b.vmdl_c", "m/shared.vtex_c", "m/b.vtex_c"]);
    assert_eq!(gone(&clear_for_swap(&mut e, "m/b.vmdl_c", &new)), [("texture", "m/b.vtex_c")]);
    e.model_edits.insert("m/b.vmdl_c".into(), swap(&["m/b.vmdl_c", "m/shared.vtex_c", "m/b.vtex_c"]));
    assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/a.vtex_c", "m/shared.vtex_c"]);
    // Another model for the same target: the other swap still brings the shared file.
    let again = files(b"new", &["m/b.vmdl_c", "m/new.vtex_c"]);
    assert!(clear_for_swap(&mut e, "m/b.vmdl_c", &again).is_empty());
    assert_eq!(e.model_edits.keys().collect::<Vec<_>>(), ["m/a.vmdl_c", "m/b.vmdl_c"]);
    assert!(e.tex_edits.contains_key("m/shared.vtex_c"));
}

#[test]
fn a_swap_drops_every_older_swap_it_disagrees_with_and_every_kind_in_pack_order() {
    let mut e = Edits::default();
    e.model_edits.insert("m/a.vmdl_c".into(), swap(&["m/a.vmdl_c", "m/one.vtex_c"]));
    e.model_edits.insert("m/b.vmdl_c".into(), swap(&["m/b.vmdl_c", "m/two.vtex_c"]));
    e.model_edits.insert("m/c.vmdl_c".into(), swap(&["m/c.vmdl_c", "m/same.vtex_c"]));
    e.voice_edits.insert("s/v.vsnd_c".into(), Blob::from_static(b"v"));
    e.vfx_edits.insert("p/e.vpcf_c".into(), VfxEdit { bytes: Blob::from_static(b"p"), changed: 1, skipped: 0, look: Default::default(), own: None });
    e.tex_edits.insert("m/one.vtex_c".into(), tex());
    e.phys_edits.insert("m/b.vmdl_c".into(), phys());
    let mut new = files(b"other", &["m/d.vmdl_c", "m/one.vtex_c", "m/two.vtex_c", "s/v.vsnd_c", "p/e.vpcf_c"]);
    new.extend(files(b"m", &["m/same.vtex_c"]));
    let want = [
        ("voice", "s/v.vsnd_c"),
        ("particle", "p/e.vpcf_c"),
        ("model", "m/a.vmdl_c"),
        ("model", "m/b.vmdl_c"),
        ("texture", "m/one.vtex_c"),
        ("physics", "m/b.vmdl_c"),
    ];
    assert_eq!(gone(&clear_for_swap(&mut e, "m/d.vmdl_c", &new)), want);
    assert_eq!(e.model_edits.keys().collect::<Vec<_>>(), ["m/c.vmdl_c"]);
}

fn mat(textures: &[&str]) -> MatEdit {
    MatEdit { bytes: Blob::from_static(b"m"), textures: textures.iter().map(|t| t.to_string()).collect() }
}

#[test]
fn a_material_edit_goes_with_its_textures() {
    let mut e = Edits::default();
    for t in ["m/a.vtex_c", "m/a_metal.vtex_c", "m/b.vtex_c", "m/c.vtex_c"] {
        e.tex_edits.insert(t.into(), tex());
    }
    e.mat_edits.insert("m/a.vmat_c".into(), mat(&["m/a.vtex_c", "m/a_metal.vtex_c"]));
    e.mat_edits.insert("m/c.vmat_c".into(), mat(&["m/c.vtex_c"]));
    // The swap brings the material: the patch goes whole, textures first.
    let dropped = drop_built_on(&mut e.clone(), &["m/a.vmat_c".to_string()].into(), &Default::default());
    let gone: Vec<(&str, &str)> = dropped.iter().map(|d| (d.kind, d.path.as_str())).collect();
    assert_eq!(gone, [("texture", "m/a.vtex_c"), ("texture", "m/a_metal.vtex_c"), ("material", "m/a.vmat_c")]);
    // It brings one of its textures: the same.
    let dropped = drop_built_on(&mut e, &["m/a_metal.vtex_c".to_string()].into(), &Default::default());
    assert_eq!(dropped.len(), 3);
    assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/b.vtex_c", "m/c.vtex_c"]);
    assert_eq!(e.mat_edits.keys().collect::<Vec<_>>(), ["m/c.vmat_c"]);
    // Reverting one texture of a patch reverts all of it.
    revert_textures(&mut e, Some(&["m/c.vtex_c".to_string()]), None);
    assert_eq!(e.tex_edits.keys().collect::<Vec<_>>(), ["m/b.vtex_c"]);
    assert!(e.mat_edits.is_empty());
    e.mat_edits.insert("m/a.vmat_c".into(), mat(&["m/b.vtex_c"]));
    revert_textures(&mut e, None, None);
    assert!(e.tex_edits.is_empty() && e.mat_edits.is_empty());
}

#[test]
fn a_material_edit_is_packed_and_undone() {
    let (_game, layers) = game_with("material", vec![("m/a.vmat_c".into(), b"old".to_vec())]);
    let mut e = Edits::default();
    let mut history = dl_workspace::History::new(30);
    history.checkpoint("add transparency".into(), e.clone());
    e.mat_edits.insert("m/a.vmat_c".into(), mat(&[]));
    assert_eq!(view_of(layers.clone(), &e).current("m/a.vmat_c").unwrap(), Blob::from_static(b"m"));
    assert_eq!(view_of(layers.clone(), &e).below(Kind::Texture, "m/a.vmat_c").unwrap(), Blob::from_static(b"old"));
    assert!(view_of(layers.clone(), &e).edits().contains_key("m/a.vmat_c"));
    let after = e.clone();
    let (_, back) = history.undo(e).unwrap();
    assert!(back.mat_edits.is_empty() && !back.same_as(&after));
    let (_, again) = history.redo(back).unwrap();
    assert!(again.same_as(&after));
}

const HEAD: &str = "m/head.vmat_c";
const INVIS: &str = "m/invis.vmat_c";
const SHARED: &str = "m/shared.vtex_c";
const MASK: &str = "m/mask.vtex_c";

fn png_of(img: &image::RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

// A 16x16 picture whose left half is clear.
fn cut() -> Vec<u8> {
    png_of(&image::RgbaImage::from_fn(16, 16, |x, _| image::Rgba([90, 160, 40, if x < 8 { 0 } else { 255 }])))
}

// An opaque pbr material naming the shared colour texture and outline mask.
fn pbr_material(name: &str) -> Vec<u8> {
    use s2_kv3::{Compression, Document, Guid, Header, Node, Version};
    let item = |n: &str, t: &str| Value::Object(vec![("m_name".into(), Value::String(n.into())), ("m_pValue".into(), Value::String(t.into()))]);
    let v = Value::Object(vec![
        ("m_materialName".into(), Value::String(name.into())),
        ("m_shaderName".into(), Value::String("pbr.vfx".into())),
        ("m_intParams".into(), Value::Array(vec![])),
        ("m_floatParams".into(), Value::Array(vec![])),
        ("m_textureParams".into(), Value::Array(vec![item("g_tColor", "m/shared.vtex"), item("g_tNprOutlineMask", "m/mask.vtex")])),
    ]);
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let mut buf = s2_resource::ResourceBuf::new(1);
    buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap()).unwrap();
    buf.encode()
}

// Two opaque materials sharing a colour texture (metalness 200 in its alpha) and an outline mask, and `extra`.
fn shared_game(tag: &str, extra: &[&str]) -> (Game, Arc<Layers>) {
    let texture =
        |a: u8| s2_texture::png_texture_from(&png_of(&image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 20, 30, a]))), s2_texture::Flags(0)).unwrap();
    let mask = s2_texture::ati1n_texture(&s2_texture::Image::rgba8(16, 16, [255, 0, 0, 255].repeat(256)).unwrap()).unwrap();
    let mut files =
        vec![(HEAD.into(), pbr_material("m/head.vmat")), (INVIS.into(), pbr_material("m/invis.vmat")), (SHARED.into(), texture(200)), (MASK.into(), mask)];
    files.extend(extra.iter().map(|p| (p.to_string(), texture(255))));
    game_with(tag, files)
}

// A patch as `texture_alpha` makes it: the colour texture and outline mask its reply names.
fn alpha(layers: &Arc<Layers>, e: &mut Edits, path: &str) -> Vec<String> {
    let mp = material_patch(&view_of(layers.clone(), e), e, path, dl_preview::ColorInput::Alpha { png: &cut(), picture: None }, true).unwrap();
    let reply = std::iter::once(mp.color_path.clone()).chain(mp.outline.as_ref().map(|o| o.0.clone())).collect();
    store_patch(e, path, mp, None, vec![]);
    reply
}

fn pixel(vtex_c: &[u8], x: usize) -> [u8; 4] {
    let s2_texture::Pixels::Rgba8(px) = s2_texture::Texture::parse(vtex_c).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
    px.as_chunks().0[x]
}

fn alpha_at(vtex_c: &[u8], x: usize) -> u8 {
    pixel(vtex_c, x)[3]
}

fn red_at(vtex_c: &[u8], x: usize) -> u8 {
    pixel(vtex_c, x)[0]
}

// Every material names textures whose content is right for it.
fn right(layers: &Arc<Layers>, e: &Edits, step: &str) {
    use s2_material::{Kind as M, Material, Value as V};
    let v = view_of(layers.clone(), e);
    for path in [HEAD, INVIS] {
        let b = v.current(path).unwrap();
        let m = Material::parse(&b).unwrap();
        let tex = |slot: &str| match m.get(M::Texture, slot) {
            Some(V::Texture(t)) => v.current(&format!("{t}_c")).unwrap(),
            _ => panic!("{step}: {path} names no {slot}"),
        };
        if m.get(M::Int, "F_ALPHA_TEST") == Some(V::Int(1)) {
            let color = tex("g_tColor");
            assert_eq!((alpha_at(&color, 0), alpha_at(&color, 15)), (0, 255), "{step}: {path} shows its cut-out");
            assert!(red_at(&tex("g_tMetalness"), 0).abs_diff(200) <= 1, "{step}: {path} metalness");
            let outline = tex("g_tNprOutlineMask");
            assert_eq!((red_at(&outline, 0), red_at(&outline, 15)), (0, 255), "{step}: {path} outline follows the cut-out");
        } else {
            assert_eq!(tex("g_tColor"), v.original(SHARED).unwrap(), "{step}: {path} keeps the game's colour and metalness");
            assert_eq!(tex("g_tNprOutlineMask"), v.original(MASK).unwrap(), "{step}: {path} keeps the game's outline");
        }
    }
}

#[test]
fn a_patch_never_writes_a_texture_another_material_names() {
    for (first, second) in [(HEAD, INVIS), (INVIS, HEAD)] {
        let (_game, layers) = shared_game(&format!("shared-{}", first.len()), &[]);
        let mut e = Edits::default();
        let mut history = dl_workspace::History::new(30);
        history.checkpoint("first".into(), e.clone());
        let undo_first = alpha(&layers, &mut e, first);
        right(&layers, &e, "first patch");
        history.checkpoint("second".into(), e.clone());
        alpha(&layers, &mut e, second);
        right(&layers, &e, "second patch");
        let both = e.clone();
        // History undo and redo of the second.
        let (_, back) = history.undo(e).unwrap();
        right(&layers, &back, "undo");
        let (_, again) = history.redo(back).unwrap();
        right(&layers, &again, "redo");
        // The page's undo of the first.
        let mut e = again;
        revert_textures(&mut e, Some(&undo_first), None);
        right(&layers, &e, "page undo of the first");
        assert!(e.mat_edits.contains_key(second));
        // A swap bringing the first material drops its patch.
        let mut e = both.clone();
        drop_built_on(&mut e, &[first.to_string()].into(), &Default::default());
        right(&layers, &e, "swap over the first");
        assert!(e.mat_edits.contains_key(second) && !e.mat_edits.contains_key(first));
        // Patching the first again after the second.
        let mut e = both;
        alpha(&layers, &mut e, first);
        right(&layers, &e, "first again");
    }
}

#[test]
fn a_transparency_by_path_is_refused_where_opaque_materials_read_the_alpha() {
    let (_game, layers) = shared_game("by-path", &[]);
    let mut e = Edits::default();
    let refusal = opaque_users_refusal(&view_of(layers.clone(), &e), SHARED, None).unwrap_or_default();
    assert!(refusal.contains("m/head.vmat_c, m/invis.vmat_c") && refusal.contains("give the picture to the material"), "{refusal}");
    // Patched, both still read it opaque before the patch.
    alpha(&layers, &mut e, HEAD);
    alpha(&layers, &mut e, INVIS);
    assert!(opaque_users_refusal(&view_of(layers.clone(), &e), SHARED, None).is_some());
    // The mask is no colour texture.
    assert_eq!(opaque_users_refusal(&view_of(layers.clone(), &e), MASK, None), None);
    // A picture given to the material goes through the patch.
    let mp = material_patch(&view_of(layers.clone(), &e), &e, HEAD, dl_preview::ColorInput::Picture(&cut()), true).unwrap();
    store_patch(&mut e, HEAD, mp, None, vec![]);
    right(&layers, &e, "picture on the material");
}

#[test]
fn new_texture_names_go_around_game_mod_and_edit_files() {
    let (_game, layers) = shared_game("names", &["m/head_color.vtex_c"]);
    let mut e = Edits::default();
    e.tex_edits.insert("m/head_metal.vtex_c".into(), tex());
    let mut written = alpha(&layers, &mut e, HEAD);
    written.extend(e.mat_edits[HEAD].textures.iter().cloned());
    written.sort();
    written.dedup();
    assert_eq!(written, ["m/head_color_2.vtex_c", "m/head_metal_2.vtex_c", "m/head_outline.vtex_c"]);
    assert_eq!(e.tex_edits["m/head_metal.vtex_c"].bytes, Blob::from_static(b"t"));
    // Patching it again takes its own names back.
    alpha(&layers, &mut e, HEAD);
    let mut again: Vec<&String> = e.mat_edits[HEAD].textures.iter().collect();
    again.sort();
    assert_eq!(again, ["m/head_color_2.vtex_c", "m/head_metal_2.vtex_c", "m/head_outline.vtex_c"]);
}

#[test]
fn nothing_built_on_them_changes_nothing() {
    let mut e = Edits::default();
    e.phys_edits.insert("m/y.vmdl_c".into(), phys());
    let kept = e.clone();
    assert!(drop_built_on(&mut e, &["m/a.vtex_c".to_string()].into(), &Default::default()).is_empty());
    assert!(dl_workspace::Shared::ptr_eq(&e.phys_edits, &kept.phys_edits));
}

#[test]
fn voice_events_follow_replace_mute_and_revert() {
    let file = hero_events();
    let (_game, layers, index) = voice_game("follow", &file);
    let both: BTreeSet<String> = [A, B].map(String::from).into();
    let mut e = Edits::default();
    e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
    e.voice_edits.insert(B.into(), Blob::from(dl_voice::mint_silent(&clip(1, 88200, -1)).unwrap()));
    e.voice_muted.insert(B.into());
    sync_voice_events(&mut e, &layers, &index, &both).unwrap();
    let silence = f64::from((23040.0f64 / 44100.0) as f32);
    assert_eq!(durations(&e.voice_events[EVENTS]), [("a_line".to_string(), Some(0.5)), ("b_line".to_string(), Some(silence))]);
    // Both reverted: the game's file is what plays, so nothing is kept.
    e.voice_edits.remove(A);
    e.voice_edits.remove(B);
    e.voice_muted.remove(B);
    sync_voice_events(&mut e, &layers, &index, &both).unwrap();
    assert!(e.voice_events.is_empty());
}

#[test]
fn an_events_file_nothing_can_be_read_from_refuses_the_edit() {
    let file = hero_events();
    let (_game, layers, index) = voice_game("damaged", &file[..40]);
    let mut e = Edits::default();
    e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
    let err = sync_voice_events(&mut e, &layers, &index, &[A.to_string()].into()).unwrap_err();
    assert!(err.starts_with("soundevents/vo/hero_a.vsndevts_c in "), "{err}");
    assert!(e.voice_events.is_empty());
}

const OTHER: &str = "soundevents/hero/a.vsndevts_c";

#[test]
fn events_files_outside_the_voice_folder_follow_an_edit() {
    let (_game, layers) = game_with("outside", vec![(EVENTS.to_string(), hero_events()), (OTHER.to_string(), hero_events())]);
    let map = EventsMap::build(&layers);
    let mut e = Edits::default();
    e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
    sync_voice_events(&mut e, &layers, &map, &[A.to_string()].into()).unwrap();
    assert_eq!(e.voice_events.keys().collect::<Vec<_>>(), [OTHER, EVENTS]);
    assert_eq!(durations(&e.voice_events[OTHER]), [("a_line".to_string(), Some(0.5)), ("b_line".to_string(), Some(2.0))]);
}

#[test]
fn a_damaged_events_file_anywhere_refuses_only_the_clips_it_names() {
    let named = |clip: &str| vec![("x", s2_kv3::Value::Object(vec![("vsnd_files".into(), s2_kv3::Value::String(clip.into()))]))];
    let torn = dl_voice::testdata::torn_events(named(B));
    let (_game, layers) = game_with("outside-damaged", vec![(EVENTS.to_string(), hero_events()), (OTHER.to_string(), torn)]);
    let map = EventsMap::build(&layers);
    let edited = |clips: &[&str]| {
        let mut e = Edits::default();
        for c in clips {
            e.voice_edits.insert(c.to_string(), Blob::from(clip(1, 22050, -1)));
        }
        e
    };
    let mut e = edited(&[A]);
    sync_voice_events(&mut e, &layers, &map, &[A.to_string()].into()).unwrap();
    assert_eq!(e.voice_events.keys().collect::<Vec<_>>(), [EVENTS]);
    let mut e = edited(&[B]);
    let err = sync_voice_events(&mut e, &layers, &map, &[B.to_string()].into()).unwrap_err();
    assert!(err.starts_with(OTHER) && e.voice_events.is_empty(), "{err}");
    // Taking edits back goes on, and leaves no rebuilt copy of the damaged file.
    let mut e = edited(&[A, B]);
    e.voice_events.insert(OTHER.into(), Blob::from_static(b"old"));
    assert_eq!(follow_voice_events(&mut e, &layers, &map, &[B.to_string()].into()), [OTHER]);
    assert_eq!(e.voice_events.keys().collect::<Vec<_>>(), [EVENTS]);
}

#[test]
fn a_loaded_save_rebuilds_its_events_files_from_the_game_under_it() {
    let (_old, layers, map) = voice_game("save-old", &hero_events());
    let mut e = Edits::default();
    e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
    sync_voice_events(&mut e, &layers, &map, &[A.to_string()].into()).unwrap();
    let dir = std::env::temp_dir().join(format!("df-voice-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    super::saves::write(&dir, Default::default(), &e, &|_, _| None, &mut Default::default()).unwrap();
    // The game changed an event no edit touches.
    let (_new, layers, map) = voice_game("save-new", &hero_events_with(3.0));
    let (back, notes) = load_saved(&dir, &layers, || Arc::new(map)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(durations(&back.voice_events[EVENTS]), [("a_line".to_string(), Some(0.5)), ("b_line".to_string(), Some(3.0))]);
}

#[test]
fn view_packs_events_with_clips() {
    let file = hero_events();
    let (_game, layers, _) = voice_game("view", &file);
    let mut e = Edits::default();
    e.voice_edits.insert(A.into(), Blob::from_static(b"clip"));
    let kept = e.clone();
    e.voice_events.insert(EVENTS.into(), Blob::from_static(b"events"));
    assert!(!e.same_as(&kept));
    let v = view_of(layers, &e);
    assert_eq!(v.edits().into_keys().collect::<Vec<_>>(), [EVENTS, A]);
    assert_eq!(v.edit(Kind::Voice, EVENTS).unwrap(), "events");
}

#[test]
fn a_swap_that_brings_an_edited_clip_puts_its_events_file_back() {
    let file = hero_events();
    let (_game, layers, index) = voice_game("swap", &file);
    let voice = (layers, Arc::new(index));
    let map = || voice.1.clone();
    let mut e = Edits::default();
    e.voice_edits.insert(A.into(), Blob::from(clip(1, 22050, -1)));
    sync_voice_events(&mut e, &voice.0, &voice.1, &[A.to_string()].into()).unwrap();
    assert_eq!(e.voice_events.len(), 1);
    // A swap that brings another file leaves the events file as it is.
    let other = drop_built_on(&mut e, &Default::default(), &[B.to_string()].into());
    resync_dropped(&mut e, &voice.0, map, &other);
    assert_eq!(e.voice_events.len(), 1);
    let dropped = drop_built_on(&mut e, &Default::default(), &[A.to_string()].into());
    resync_dropped(&mut e, &voice.0, map, &dropped);
    assert_eq!(dropped.iter().map(|d| (d.kind, d.path.as_str())).collect::<Vec<_>>(), [("voice", A)]);
    assert!(e.voice_edits.is_empty() && e.voice_events.is_empty());
}
