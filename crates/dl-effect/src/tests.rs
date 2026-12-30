use std::sync::Arc;

use s2_kv3::{Node, Val, WireType};

use crate::driving::{Ends, Kind, Set, Use};
use crate::info::{Cut, Draws, EffectInfo, Origin, Part, PartState, Plays, Probe, Runs, Shown, TableState};
use crate::order::MEASURED_IN;
use crate::testutil::*;
use crate::{read_entries, tree, Camera, Cast, Change, Changed, Effect, Ending, Files, Index, Joint, Off, Placed, Role, Stop, Tables};

fn open(files: Arc<Memory>) -> Effect {
    Effect::open(PATH, files, Some(Tables::stand_in()), None, Role::default()).unwrap()
}

fn states(e: &Effect) -> Vec<(&str, PartState)> {
    e.info.lists.iter().flat_map(|l| &l.parts).map(|p| (p.class.as_str(), p.state)).collect()
}

#[test]
fn an_effect_opens_plays_and_closes() {
    let mut e = open(files(burst(5, GLOW)));
    assert!(states(&e).iter().all(|(_, s)| *s == PartState::Exact), "{:?}", e.info.lists);
    // The numbers are not the game's.
    assert_eq!((e.info.exact, e.info.table.state, e.info.max_particles), (false, TableState::Missing, 5));
    assert_eq!(e.info.textures[0].error, None);
    let s = e.play().unwrap().unwrap();
    let p = e.info.probe.unwrap();
    assert_eq!((p.most_alive, p.most_drawn, p.lit), (5, 5, true));
    assert!((0.4..0.6).contains(&p.ends.unwrap()) && p.reach > 5.0 && p.distance >= p.reach, "{p:?}");
    let (generation, frames) = read(&s.frames(0, 3).unwrap());
    assert_eq!((generation, frames.iter().map(|f| f.tick).collect::<Vec<_>>()), (0, vec![0, 1, 2]));
    assert_eq!((&frames[0].alive, &frames[1].alive, &frames[1].batches), (&vec![0], &vec![5], &vec![(0, 5)]));
    assert!((frames[2].seconds - 2.0 / 60.0).abs() < 1e-6);
    let late = read(&s.frames(40, 1).unwrap()).1;
    assert!(late[0].ended && late[0].alive == [0]);
}

/// A burst whose sprite has more fields.
fn sprite(more: Vec<(&'static str, Node)>) -> Vec<(&'static str, Node)> {
    let mut members = burst(3, GLOW);
    members.retain(|(k, _)| *k != "m_Renderers");
    let mut all = vec![("m_vecTexturesInput", arr(vec![obj(vec![("m_hTexture", res(GLOW))])]))];
    all.extend(more);
    members.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", all)])));
    members
}

#[test]
fn an_effect_that_a_map_lights_is_not_exact() {
    let played = |more| {
        let files = files(sprite(more));
        let mut e = Effect::open(PATH, files.clone(), Some(Tables::as_if_checked()), None, Role::default()).unwrap();
        let mut j = Joint::open(PATH, files, Some(Tables::as_if_checked()), None, Role::default()).unwrap();
        assert!(e.info.exact && j.info.exact, "{:?}", e.info.lists[6]);
        assert!(e.play().unwrap().is_some() && j.play().unwrap().is_some());
        let (one, all) = (e.info.probe.unwrap(), j.info.probe.unwrap());
        assert_eq!((e.info.exact, one.lit), (j.info.exact, all.lit));
        (e.info.exact, one.lit)
    };
    let add = || ("m_nOutputBlendMode", int(1));
    assert_eq!(played(vec![add(), ("m_flDiffuseAmount", num(0.0))]), (true, false));
    assert_eq!(played(vec![add()]), (false, true), "the usual amount is 1");
    // It may be unlit when it begins.
    let later = obj(vec![("m_nType", s("PF_TYPE_COLLECTION_AGE"))]);
    assert_eq!(played(vec![add(), ("m_flDiffuseAmount", later)]), (false, true));
}

#[test]
fn a_map_of_normals_is_no_layer() {
    let opened_as = |bump: Option<Vec<u8>>, diffuse: f64, blend: &str| {
        let entry = |name: &str, kind: &str| obj(vec![("m_hTexture", res(name)), ("m_nTextureType", s(kind))]);
        let entries = [("materials/bump.vtex", "NORMALMAP"), (GLOW, "DIFFUSE")].map(|(n, k)| entry(n, &format!("SPRITECARD_TEXTURE_{k}")));
        let mut members = burst(3, GLOW);
        members.retain(|(k, _)| *k != "m_Renderers");
        let all = vec![
            ("m_vecTexturesInput", arr(entries.into())),
            ("m_flBumpStrength", num(0.5)),
            ("m_flDiffuseAmount", num(diffuse)),
            ("m_nOutputBlendMode", s(blend)),
        ];
        members.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", all)])));
        let mut files = Memory(files(members).0.clone());
        files.0.extend(bump.map(|b| ("materials/bump.vtex_c".to_owned(), b)));
        let mut info = open(Arc::new(files)).info;
        let r = info.renderers.swap_remove(0);
        assert_eq!(r.textures.iter().map(|t| info.textures[t.texture.unwrap()].name.as_str()).collect::<Vec<_>>(), ["materials/glow.vtex_c"]);
        let relief = r.relief.map(|m| (info.textures[m.texture].name.clone(), m.strength));
        let said = info.lists[6].parts[0].reasons.join("; ");
        (relief, said.contains("relief"), said.contains("lies on each sprite"), said.contains("bump.vtex_c is not drawn"), r.lit)
    };
    let opened = |bump, diffuse| {
        let (relief, about, whole, gone, _) = opened_as(bump, diffuse, "PARTICLE_OUTPUT_BLEND_MODE_ALPHA");
        (relief, about, whole, gone)
    };
    let bent = || Some(("materials/bump.vtex_c".to_owned(), 0.5));
    assert_eq!(opened(Some(texture()), 1.0), (bent(), true, true, false));
    assert_eq!(opened(Some(sheet(&[1.0])), 1.0), (bent(), true, false, false), "its place is known");
    assert_eq!(opened(Some(texture()), 0.0), (bent(), false, false, false), "nothing lights it");
    assert_eq!(opened(None, 1.0), (None, false, false, true));
    let multiplied = |bump, diffuse| opened_as(bump, diffuse, "PARTICLE_OUTPUT_BLEND_MODE_MOD2X").4;
    assert_eq!((multiplied(Some(texture()), 1.0), multiplied(Some(texture()), 0.0), multiplied(None, 1.0)), (true, false, false));
}

#[test]
fn a_gradient_stands_for_a_map_of_normals() {
    let stop = |at: f64, c: [i64; 3]| obj(vec![("m_flPosition", num(at)), ("m_Color", arr(c.map(int).to_vec()))]);
    let gradient = obj(vec![("m_Stops", arr(vec![stop(0.0, [128, 128, 255]), stop(1.0, [255, 128, 128])]))]);
    let bump = obj(vec![("m_bReplaceTextureWithGradient", yes()), ("m_nTextureType", s("SPRITECARD_TEXTURE_NORMALMAP")), ("m_Gradient", gradient)]);
    let mut m = burst(3, GLOW);
    m.retain(|(k, _)| *k != "m_Renderers");
    let entries = vec![obj(vec![("m_hTexture", res(GLOW))]), bump];
    m.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", vec![("m_vecTexturesInput", arr(entries)), ("m_flBumpStrength", num(0.5))])])));
    let info = open(files(m)).info;
    let relief = info.renderers[0].relief.unwrap();
    let t = &info.textures[relief.texture];
    assert_eq!((t.width, t.error.is_none(), relief.strength, info.renderers[0].textures.len()), (64, true, 0.5, 1));
    let said = info.lists[6].parts[0].reasons.join("; ");
    assert!(!said.contains("not drawn") && !said.contains("Gradient"), "{said}");
}

#[test]
fn a_reversed_depth_test_shows_what_is_behind() {
    let of = |more: Vec<(&'static str, Node)>| {
        let info = open(files(sprite(more))).info;
        let said = info.lists[6].parts[0].reasons.iter().any(|r| r.contains("something solid stands before it"));
        (info.renderers[0].depth_test, info.renderers[0].behind, said)
    };
    let behind = || ("m_bReverseZBuffering", yes());
    assert_eq!([of(vec![]), of(vec![behind()])], [(true, false, false), (true, true, true)]);
    assert_eq!(of(vec![behind(), ("m_bDisableZBuffering", yes())]), (false, false, false));
    assert_eq!(of(vec![behind(), ("m_nOutputBlendMode", s("PARTICLE_OUTPUT_BLEND_MODE_LIGHTEN"))]), (true, false, false));
}

#[test]
fn what_bends_the_picture_behind_it_is_no_picture() {
    let opened = |more: Vec<(&'static str, Node)>| {
        let mut e = open(files(sprite([vec![("m_bRefract", yes())], more].concat())));
        let r = &e.info.renderers[0];
        let said = e.info.lists[6].parts[0].reasons.join("\n");
        assert!(!r.lit && !said.contains("m_bRefract") && !said.contains("time") && !said.contains("lur"), "{said}");
        assert!(
            said.contains("only some of its pixels")
                && said.contains("at the very same place")
                && !said.contains("shows nothing")
                && said.contains("only darken"),
            "{said}"
        );
        let solid = r.refract.unwrap().solid;
        let s = e.play().unwrap().unwrap();
        let bends = [0, 2].map(|at| frame(&s, at).bends[0]);
        (solid, bends)
    };
    let age = || obj(vec![("m_nType", s("PF_TYPE_COLLECTION_AGE"))]);
    assert_eq!(opened(vec![]), (false, [1.0; 2]), "the usual amount");
    assert_eq!(opened(vec![("m_flRefractAmount", num(0.0)), ("m_bRefractSolid", yes())]), (true, [0.0; 2]));
    let (_, [begin, later]) = opened(vec![("m_flRefractAmount", age()), ("m_nRefractBlurRadius", int(3))]);
    assert!(later > begin, "{begin} {later}");
    assert_eq!(open(files(sprite(vec![]))).info.renderers[0].refract, None);
    let bumps = obj(vec![("m_hTexture", res("materials/bump.vtex")), ("m_nTextureType", int(5))]);
    let entries = arr(vec![obj(vec![("m_hTexture", res(GLOW))]), bumps]);
    let mut both = burst(3, GLOW);
    both.retain(|(k, _)| *k != "m_Renderers");
    both.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", vec![("m_bRefract", yes()), ("m_vecTexturesInput", entries)])])));
    let info = open(files(both)).info;
    let said = info.lists[6].parts[0].reasons.join("\n");
    assert!(info.renderers[0].refract.is_none() && info.renderers[0].as_stored && !said.contains("bends") && !said.contains("m_bRefract"), "{said}");
}

#[test]
fn an_outline_and_soft_edges_go_to_the_page() {
    let opened = |more: Vec<(&'static str, Node)>| {
        let info = open(files(sprite(more))).info;
        let said = info.lists[6].parts[0].reasons.join("\n");
        assert!(!said.contains("m_bOutline") && !said.contains("m_bDistanceAlpha") && !said.contains("m_bSoftEdges"), "{said}");
        let r = &info.renderers[0];
        assert!(!r.as_stored);
        (r.outline.map(|o| (o.color, [o.alpha, o.start0, o.start1, o.end0, o.end1])), r.soft_edges.map(|e| [e.start, e.end]))
    };
    let color = arr([0, 255, 0].map(int).into());
    let lined = || vec![("m_bOutline", yes()), ("m_OutlineColor", color.clone()), ("m_nOutlineAlpha", int(51)), ("m_flOutlineEnd1", num(0.75))];
    let soft = || vec![("m_bDistanceAlpha", yes()), ("m_bSoftEdges", yes()), ("m_flEdgeSoftnessEnd", num(0.25))];
    assert_eq!(opened(vec![]), (None, None));
    assert_eq!(opened([lined(), soft()].concat()), (Some(([0.0, 1.0, 0.0], [0.2, 0.5, 0.6, 0.7, 0.75])), Some([0.6, 0.25])));
    let cut = vec![("m_nPerParticleAlphaReference", s("SPRITECARD_TEXTURE_PP_SCALE_PARTICLE_AGE"))];
    assert_eq!(opened([lined(), soft(), cut].concat()), (None, None));
}

#[test]
fn a_wide_trail_is_seen_from_where_it_does_not_fade() {
    let from = |fades: Node| {
        let mut all = burst(1, GLOW);
        all.retain(|(k, _)| *k != "m_Renderers");
        let sizes = [("m_flStartFadeSize", num(0.01)), ("m_flEndFadeSize", num(0.02))];
        let trail = [vec![("m_bEnableFadingAndClamping", fades)], sizes.to_vec()].concat();
        all.push(("m_Renderers", arr(vec![class("C_OP_RenderTrails", trail)])));
        for (k, list) in &mut all {
            if *k == "m_Initializers" {
                let speed = vec![("m_fSpeedMin", num(100.0)), ("m_fSpeedMax", num(100.0))];
                *list = arr(vec![class("C_INIT_CreateWithinSphereTransform", vec![]), class("C_INIT_VelocityRandom", speed)]);
            }
        }
        let mut e = open(files(all));
        e.play().unwrap().unwrap();
        let p = e.info.probe.unwrap();
        assert!(p.most_drawn > 0, "{p:?}");
        p.distance
    };
    let no = Node::new(s2_kv3::WireType::False, s2_kv3::Val::None);
    let (near, far) = (from(no), from(yes()));
    assert!(far > 2.0 * near, "{near} {far}");
}

#[test]
fn a_sprite_drawn_far_before_its_place_is_seen() {
    let from = |bias: f64| {
        let mut all = burst(1, GLOW);
        all.retain(|(k, _)| *k != "m_Renderers");
        all.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", vec![("m_flDepthBias", num(bias))])])));
        let mut e = open(files(all));
        e.play().unwrap().unwrap();
        e.info.probe.unwrap().distance
    };
    let (plain, biased) = (from(0.0), from(300.0));
    assert!(plain < 300.0 && biased > 300.0, "{plain} {biased}");
}

#[test]
fn sprites_move_to_the_camera_and_a_point_is_only_watched_when_named() {
    let opened = |class_name: &str, inputs: Vec<(&'static str, Node)>| {
        let mut all = burst(1, GLOW);
        all.retain(|(k, _)| *k != "m_Renderers");
        all.push(("m_Renderers", arr(vec![class(class_name, vec![("VisibilityInputs", obj(inputs))])])));
        let info = open(files(all)).info;
        let told = info.lists[6].parts[0].reasons.iter().any(|r| r.contains("VisibilityInputs"));
        (info.renderers.first().map(|r| r.pull), told)
    };
    let sprites = |inputs| opened("C_OP_RenderSprites", inputs);
    let bias = || ("m_flCameraBias", num(24.0));
    assert_eq!(sprites(vec![bias(), ("m_flProxyRadius", num(9.0))]), (Some(24.0), false));
    assert_eq!(sprites(vec![bias(), ("m_nCPin", int(0))]), (Some(24.0), false));
    assert_eq!(sprites(vec![("m_flRadiusScaleFOVBase", num(90.0))]), (Some(0.0), true));
    assert_eq!(opened("C_OP_RenderTrails", vec![bias()]), (Some(0.0), false));
    assert!(!opened("C_OP_RenderModels", vec![bias()]).1);
    assert!(!opened("C_OP_RenderModels", vec![("m_flAlphaScaleMin", num(1.0))]).1);
}

#[test]
fn a_point_that_could_be_hidden_is_told() {
    let of = |class_name: &str, inputs: Vec<(&'static str, Node)>| {
        let mut all = burst(1, GLOW);
        all.retain(|(k, _)| *k != "m_Renderers");
        all.push(("m_Renderers", arr(vec![class(class_name, vec![("VisibilityInputs", obj(inputs))])])));
        let p = open(files(all)).info.lists.swap_remove(6).parts.swap_remove(0);
        p.reasons.iter().any(|r| r.contains("nothing hides that point")).then_some(p.state)
    };
    let sight = |point, to| vec![("m_nCPin", int(point)), ("m_flInputMin", num(0.0)), ("m_flInputMax", num(to))];
    assert_eq!(of("C_OP_RenderSprites", sight(1, 1.0)), Some(PartState::About));
    let without = [of("C_OP_RenderSprites", sight(-1, 1.0)), of("C_OP_RenderSprites", sight(1, 0.0)), of("C_OP_RenderTrails", sight(1, 1.0))];
    assert_eq!(without, [None; 3]);
}

#[test]
fn what_an_older_file_watches_is_read_too() {
    let mut all = burst(1, GLOW);
    all.retain(|(k, _)| *k != "m_Renderers");
    all.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", vec![("VisibilityInputs", obj(vec![("m_flCameraBias", num(24.0))]))])])));
    let held = [(PATH.to_owned(), effect_of(65, all)), (format!("{GLOW}_c"), texture())];
    let info = open(Arc::new(Memory(held.into()))).info;
    assert_eq!(info.renderers[0].pull, 24.0);
    assert!(info.lists[6].parts[0].reasons.iter().all(|r| !r.contains("VisibilityInputs")));
}

#[test]
fn a_frame_says_where_the_effect_counts_as_being() {
    let sort = |more: Vec<(&'static str, Node)>| {
        let s = open(files([burst(3, GLOW), more].concat())).play().unwrap().unwrap();
        frame(&s, 1).sort
    };
    assert_eq!(sort(vec![("m_nSortOverridePositionCP", int(0)), ("m_flDepthSortBias", num(2.5))]), [0.0, 0.0, 0.0, 2.5]);
    assert_eq!(sort(vec![])[3], 0.0);
}

#[test]
fn what_is_not_proven_of_one_that_multiplies_is_told() {
    let said = |mode, bends: bool| {
        let more = [vec![("m_nOutputBlendMode", int(mode))], if bends { vec![("m_bRefract", yes())] } else { vec![] }].concat();
        let part = open(files(sprite(more))).info.lists[6].parts[0].clone();
        let all = part.reasons.join("\n");
        (part.state != PartState::Exact, ["while refraction is on", "models that are seen through", "no picture of the game"].map(|w| all.contains(w)))
    };
    assert_eq!(said(5, false), (true, [true; 3]));
    assert_eq!((said(1, false).1, said(5, true).1), ([false; 3], [false; 3]));
}

#[test]
fn particles_without_a_hitbox_are_told_of_before_they_come() {
    let told = |follows: bool| {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| !["m_Initializers", "m_Operators", "m_Emitters"].contains(k));
        m.push(("m_Emitters", arr(vec![class("C_OP_InstantaneousEmitter", vec![("m_flStartTime", num(60.0))])])));
        m.push(("m_Initializers", arr(vec![class("C_INIT_CreateOnModel", vec![])])));
        m.push(("m_Operators", arr(if follows { vec![class("C_OP_LockToBone", vec![])] } else { Vec::new() })));
        let files = files(m);
        let mut one = open(files.clone());
        let mut all = Joint::open(PATH, files, Some(Tables::stand_in()), None, Role::default()).unwrap();
        assert!(one.play().unwrap().is_some() && all.play().unwrap().is_some());
        [one.info.system, all.info.system].map(|s| s.iter().filter(|r| r.contains("hitboxes at control point 0")).count())
    };
    assert_eq!((told(true), told(false)), ([1, 1], [0, 0]));
}

#[test]
fn what_a_particle_changes_of_its_textures_is_known() {
    let opened = |controls: Vec<(&'static str, Node)>, more: Vec<(&'static str, Node)>| {
        let mut members = burst(3, GLOW);
        members.retain(|(k, _)| *k != "m_Renderers");
        let first = obj(vec![("m_hTexture", res(GLOW)), ("m_bEnabled", Node::new(WireType::False, Val::None))]);
        let second = obj(vec![("m_hTexture", res(GLOW)), ("m_TextureControls", obj(controls))]);
        let mut all = vec![("m_nOutputBlendMode", int(1)), ("m_flDiffuseAmount", num(0.0)), ("m_vecTexturesInput", arr(vec![first, second]))];
        all.extend(more);
        members.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", all)])));
        let e = open(files(members));
        let p = &e.info.lists[6].parts[0];
        (e.info.renderers[0].textures.iter().map(|t| t.by).collect::<Vec<_>>(), e.info.renderers[0].cut, p.state, p.reasons.clone())
    };
    let controls = vec![("m_nPerParticleScale", int(6)), ("m_nPerParticleDistortion", int(13))];
    assert_eq!(opened(controls, vec![]), (vec![[0, 6, 0, 0, 0, 0, 13]], None, PartState::Exact, vec![]), "an entry that is off does not count");
    let cut = |softness| vec![("m_nPerParticleAlphaReference", int(5)), ("m_nPerParticleAlphaRefWindow", int(3)), ("m_flAlphaReferenceSoftness", softness)];
    let (_, found, state, reasons) = opened(vec![], cut(num(0.25)));
    assert_eq!((found, state, reasons), (Some(Cut { by: 5, window: 3, opaque_texture: false, opaque_particle: false }), PartState::Exact, vec![]));
    let kind =
        |n| opened(vec![], vec![("m_nPerParticleAlphaReference", int(5)), ("m_nAlphaReferenceType", int(n))]).1.map(|c| (c.opaque_texture, c.opaque_particle));
    assert_eq!([0, 1, 2, 3].map(kind), [(false, false), (true, false), (false, true), (true, true)].map(Some));
}

#[test]
fn a_renderer_for_the_glow_alone_is_known() {
    let opened = |more: Vec<(&'static str, Node)>| {
        let mut all = vec![("m_nOutputBlendMode", int(1)), ("m_flDiffuseAmount", num(0.0))];
        all.extend(more);
        let e = open(files(sprite(all)));
        let p = &e.info.lists[6].parts[0];
        (e.info.renderers[0].glow, p.state, p.reasons.clone())
    };
    assert_eq!(opened(vec![]), (false, PartState::Exact, vec![]));
    let (glow, state, reasons) = opened(vec![("m_bOnlyRenderInEffectsBloomPass", yes())]);
    assert_eq!((glow, state), (true, PartState::Unsure));
    assert!(matches!(&reasons[..], [r] if r.contains("glow")), "{reasons:?}");
    let (_, state, reasons) = opened(vec![("m_bOnlyRenderInEffectsBloomPass", yes()), ("m_bRefract", yes())]);
    assert!(state == PartState::About && reasons[0].contains("glow") && reasons.len() > 1, "{reasons:?}");
}

/// The renderer alone, with three particles.
fn only(name: &str, more: Vec<(&'static str, Node)>) -> Effect {
    let mut all = burst(3, GLOW);
    all.retain(|(k, _)| *k != "m_Renderers");
    all.push(("m_Renderers", arr(vec![class(name, more)])));
    open(files(all))
}

#[test]
fn a_light_beam_is_drawn_as_a_line_of_light() {
    let mut e = only("C_OP_RenderLightBeam", vec![]);
    let p = &e.info.lists[6].parts[0];
    assert_eq!((e.info.renderers[0].draws, p.state), (Draws::Lights, PartState::About));
    assert!(p.reasons.iter().any(|r| r.contains("light of a line")) && !p.reasons.iter().any(|r| r.contains("shadows")), "{:?}", p.reasons);
    let frame = e.play().unwrap().unwrap().frames(3, 1).unwrap();
    let last: Vec<f32> = frame[frame.len() - 12..].chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let half = last.iter().map(|v| v * v).sum::<f32>().sqrt();
    assert!(half > 0.5 && half < 40.0, "{last:?}");
    let shaded = only("C_OP_RenderLightBeam", vec![("m_bCastShadows", yes())]).info;
    assert!(shaded.lists[6].parts[0].reasons.iter().any(|r| r.contains("shadows")));
}

#[test]
fn what_the_page_cannot_show_is_said_plainly() {
    for (name, what) in
        [("C_OP_RenderScreenShake", "shakes the camera"), ("C_OP_RenderStatusEffectCitadel", "look of the hero"), ("C_OP_RenderBlobs", "liquid")]
    {
        let p = only(name, vec![]).info.lists[6].parts[0].clone();
        assert_eq!(p.state, PartState::Missing, "{name}");
        assert!(matches!(&p.reasons[..], [r] if r.contains(what)), "{name}: {:?}", p.reasons);
    }
    for (name, what) in [("C_OP_RenderSound", "plays a sound"), ("C_OP_ClientPhysics", "bodies of its physics")] {
        let p = only(name, vec![]).info.lists[6].parts[0].clone();
        assert!(p.state == PartState::About && matches!(&p.reasons[..], [r] if r.contains(what)), "{name}: {p:?}");
    }
    let none = only("C_OP_RenderScreenVelocityRotate", vec![]).info;
    assert_ne!(none.lists[6].parts[0].state, PartState::Missing, "it has nothing to show: {:?}", none.lists[6].parts[0]);
}

#[test]
fn what_goes_by_the_camera_knows_where_it_is() {
    let mut all = burst(3, GLOW);
    all.retain(|(k, _)| *k != "m_Operators");
    all.push(("m_Operators", arr(vec![class("C_OP_DecayOffscreen", vec![("m_flOffscreenTime", num(0.0))])])));
    let mut e = open(files(all));
    assert!(e.info.watches && !open(files(burst(3, GLOW))).info.watches);
    let part = e.info.lists.iter().flat_map(|l| &l.parts).find(|p| p.class == "C_OP_DecayOffscreen").unwrap();
    assert!(part.state == PartState::Unsure && part.reasons.iter().any(|r| r.contains("goes by the camera")) && !e.info.exact, "{part:?}");
    let s = e.play().unwrap().unwrap();
    let alive_at = |tick, forward| {
        s.look(Camera { eye: [200.0, 0.0, 0.0], forward, up: [0.0, 0.0, 1.0], wide: [1.0; 2] });
        read(&s.frames(tick, 1).unwrap()).1[0].alive[0]
    };
    let alive = |forward| alive_at(60, forward);
    let [at, away] = [[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    assert_eq!([alive(at), alive(away), alive(away), alive(at)], [3, 0, 0, 3], "a moment looks the same however it is come to");
    assert_eq!([at, away, at].map(|f| alive_at(5000, f)), [3, 0, 3], "a late one too");
    let sees = |point| only("C_OP_RenderSprites", vec![("VisibilityInputs", obj(vec![("m_nCPin", int(point))]))]).info.watches;
    assert!(sees(0) && !sees(-1));
}

#[test]
fn an_order_that_is_not_proven_is_said() {
    let judged = |more: Vec<(&'static str, Node)>, count| {
        let mut members = sprite(more);
        members.retain(|(k, _)| *k != "m_nMaxParticles");
        members.push(("m_nMaxParticles", int(count)));
        let p = open(files(members)).info.lists[6].parts[0].clone();
        assert_eq!(p.reasons.is_empty(), p.state == PartState::Exact, "{p:?}");
        p.state
    };
    let unsorted = || ("m_nSortMethod", s("PARTICLE_SORTING_CREATION_TIME"));
    assert_eq!(judged(vec![unsorted()], 3), PartState::Unsure);
    assert_eq!(judged(vec![], 3), PartState::Exact, "far to near is proven");
    assert_eq!(judged(vec![unsorted()], 1), PartState::Exact, "one sprite has no order");
    assert_eq!(judged(vec![unsorted(), ("m_nOutputBlendMode", int(1))], 3), PartState::Exact, "nor have sums");
    assert_eq!(
        judged(vec![unsorted(), ("m_nFeatheringMode", s("PARTICLE_DEPTH_FEATHERING_ON_REQUIRED"))], 3),
        PartState::About,
        "a known difference weighs more"
    );
    let joint = |blend| {
        let mut parent = sprite(vec![("m_nOutputBlendMode", int(blend)), ("m_flDiffuseAmount", num(0.0))]);
        let kid = parent.clone();
        parent.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid.vpcf"))])])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/kid.vpcf_c".into(), effect(kid));
        let i = Joint::open(PATH, Arc::new(all), Some(Tables::as_if_checked()), None, Role::default()).unwrap().info;
        (i.exact, i.unproven.len())
    };
    assert_eq!((joint(1), joint(0)), ((true, 0), (false, 1)));
    let guessed = |blends: [i64; 2]| {
        let mut parent = sprite(vec![]);
        let kid = |path| obj(vec![("m_ChildRef", res(path))]);
        parent.push(("m_Children", arr(vec![kid("particles/a.vpcf"), kid("particles/b.vpcf")])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        for (path, blend) in ["particles/a.vpcf_c", "particles/b.vpcf_c"].into_iter().zip(blends) {
            all.0.insert(path.into(), effect(sprite(vec![("m_nOutputBlendMode", int(blend))])));
        }
        let i = Joint::open(PATH, Arc::new(all), Some(Tables::stand_in()), None, Role::default()).unwrap().info;
        i.unproven.iter().any(|u| u.contains("a guess"))
    };
    assert_eq!((guessed([0, 1]), guessed([1, 1])), (true, false), "sums at the same depth have no order");
}

#[test]
fn an_order_measured_in_another_build_is_told() {
    let told = |more: Vec<(&'static str, Node)>, build| {
        let mut parent = burst(1, GLOW);
        let kid = |path| obj(vec![("m_ChildRef", res(path))]);
        parent.push(("m_Children", arr(vec![kid("particles/a.vpcf"), kid("particles/b.vpcf")])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/a.vpcf_c".into(), effect(sprite(vec![])));
        all.0.insert("particles/b.vpcf_c".into(), effect(sprite(more)));
        let i = Joint::open(PATH, Arc::new(all), Some(Tables::as_if_checked().of_build(build)), None, Role::default()).unwrap().info;
        i.unproven.iter().any(|u| u.contains("another build"))
    };
    let other = || vec![("m_bDisableZBuffering", yes())];
    assert!(!told(other(), Some(MEASURED_IN)));
    assert!(told(other(), Some(MEASURED_IN + 1)) && told(other(), None));
    assert!(!told(vec![], Some(MEASURED_IN + 1)), "the same material: the number tells nothing");
}

#[test]
fn what_is_likely_of_a_maximum_and_of_an_added_bend_is_told() {
    let said = |more| open(files(sprite(more))).info.lists[6].parts[0].reasons.join("\n");
    assert!(said(vec![("m_nOutputBlendMode", s("PARTICLE_OUTPUT_BLEND_MODE_LIGHTEN"))]).contains("the brighter of it"));
    assert!(said(vec![("m_nOutputBlendMode", int(1)), ("m_bRefract", yes())]).contains("only adds shows nothing"));
    assert!(!said(vec![]).contains("the brighter of it"));
}

#[test]
fn sprites_that_can_wait_are_drawn_last() {
    let turns = |kid: Vec<Node>| {
        let mut parent = burst(1, GLOW);
        let child = |path| obj(vec![("m_ChildRef", res(path))]);
        parent.push(("m_Children", arr(vec![child("particles/one.vpcf"), child("particles/kid.vpcf")])));
        let mut two = burst(1, GLOW);
        two.retain(|(k, _)| *k != "m_Renderers");
        two.push(("m_Renderers", arr(kid)));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/one.vpcf_c".into(), effect(burst(1, GLOW)));
        all.0.insert("particles/kid.vpcf_c".into(), effect(two));
        let i = Joint::open(PATH, Arc::new(all), Some(Tables::stand_in()), None, Role::default()).unwrap().info;
        i.renderers.iter().map(|r| (r.system, r.turn)).collect::<Vec<_>>()
    };
    let sprites = |blend| class("C_OP_RenderSprites", vec![("m_nOutputBlendMode", int(blend))]);
    let rope = || class("C_OP_RenderRopes", vec![]);
    assert_eq!(turns(vec![sprites(1), sprites(0)]), [(0, 2), (1, 3), (2, 0), (2, 1)], "two that are not both sums cannot wait");
    assert_eq!(turns(vec![sprites(1), sprites(1)]), [(0, 0), (1, 1), (2, 2), (2, 3)]);
    assert_eq!(turns(vec![rope()]), [(0, 1), (1, 2), (2, 0)], "nor can ropes");
}

#[test]
fn what_is_only_about_right_is_said_for_all_that_play() {
    let soft = || sprite(vec![("m_nFeatheringMode", s("PARTICLE_DEPTH_FEATHERING_ON_REQUIRED"))]);
    let family = |mut parent: Vec<(&'static str, Node)>| {
        let kid = || obj(vec![("m_ChildRef", res("particles/kid.vpcf"))]);
        parent.push(("m_Children", arr(vec![kid(), kid()])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/kid.vpcf_c".into(), effect(soft()));
        Arc::new(all)
    };
    let all = family(burst(1, GLOW));
    let t = tree(PATH, &*all).unwrap();
    assert_eq!((t.plays, t.children[0].plays), (Plays::Fully, Plays::Fully), "nothing is missing");
    let i = Joint::open(PATH, all, Some(Tables::stand_in()), None, Role::default()).unwrap().info;
    assert_eq!(i.lowered.iter().map(|l| (l.class.as_str(), l.state, l.parts)).collect::<Vec<_>>(), [("C_OP_RenderSprites", PartState::About, 2)]);
    assert!(i.lowered[0].reason.contains("soft edges"), "{:?}", i.lowered);
    let mut gone = burst(1, GLOW);
    gone.push(("m_ForceGenerators", arr(vec![class("C_OP_NobodyKnowsThis", vec![])])));
    assert_eq!(tree(PATH, &*family(gone)).unwrap().plays, Plays::Partly);
}

#[test]
fn an_effect_with_sprites_without_a_number_is_not_exact() {
    let settled = |broken| {
        let mut exact = true;
        crate::open::settle((&mut exact, &mut Vec::new()), &mut Probe { broken, ..Probe::default() }, &[]);
        exact
    };
    assert_eq!((settled(false), settled(true)), (true, false));
}

#[test]
fn going_back_gives_the_same_frames() {
    let mut members = burst(40, GLOW);
    // Without the decay it goes on for ever.
    members.retain(|(k, _)| *k != "m_Operators");
    let s = open(files(members)).play().unwrap().unwrap();
    let first: Vec<_> = [0, 29, 30, 31, 95, 400].iter().map(|t| s.frames(*t, 2).unwrap()).collect();
    let again: Vec<_> = [400, 95, 31, 30, 29, 0].iter().map(|t| s.frames(*t, 2).unwrap()).collect();
    assert_eq!(first, again.into_iter().rev().collect::<Vec<_>>());
    assert!(s.frames(4_000_000, 1).unwrap_err().contains("too far"));
}

#[test]
fn a_change_starts_over_under_a_new_number() {
    let s = open(files(burst(64, GLOW))).play().unwrap().unwrap();
    let before = s.frames(1, 1).unwrap();
    assert_eq!(s.change(Change { rate: Some(144.0), cast: None, ..Change::default() }).unwrap().generation, 1);
    let (generation, frames) = read(&s.frames(1, 1).unwrap());
    assert_eq!(generation, 1);
    assert!((frames[0].seconds - 1.0 / 144.0).abs() < 1e-6);
    assert_eq!(s.change(Change { rate: Some(60.0), cast: Some(Cast::Game(2)), ..Change::default() }).unwrap().generation, 2);
    assert_ne!(s.frames(1, 1).unwrap()[8..], before[8..]);
    assert_eq!(s.change(Change { rate: Some(60.0), cast: Some(Cast::Game(1)), ..Change::default() }).unwrap().generation, 3);
    assert_eq!(s.frames(1, 1).unwrap()[8..], before[8..]);
    // Larger bursts get their values in groups of four; a seeded effect one particle at a time.
    assert_eq!(s.change(Change { rate: None, cast: Some(Cast::Seeded(1)), ..Change::default() }).unwrap().generation, 4);
    assert!(s.frames(1, 1).unwrap()[8..] != before[8..]);
    // The highest number of either.
    for last in [Cast::Seeded(u32::MAX), Cast::Game(u32::MAX)] {
        s.change(Change { cast: Some(last), ..Change::default() }).unwrap();
        assert!(s.frames(1, 1).unwrap()[8..] != before[8..]);
    }
    for bad in [0.0, f32::NAN, 1e9] {
        assert!(s.change(Change { rate: Some(bad), cast: None, ..Change::default() }).is_err());
    }
}

#[test]
fn a_change_goes_on_from_the_moment_shown_when_that_costs_little() {
    let s = open(files(burst(64, GLOW))).play().unwrap().unwrap();
    let change = |shown: f64, rate: f32| Change { rate: Some(rate), cast: Some(Cast::Game(2)), shown: Some(shown), ..Change::default() };
    assert_eq!(s.change(change(20.0 / 60.0, 60.0)), Ok(Changed { generation: 1, tick: 20, caught_up: true }));
    let late = s.frames(20, 1).unwrap();
    // As if it had been played with the change from its start.
    s.frames(0, 1).unwrap();
    assert_eq!(s.frames(20, 1).unwrap(), late);
    // The same moment at another rate.
    assert_eq!(s.change(change(20.0 / 60.0, 144.0)), Ok(Changed { generation: 2, tick: 48, caught_up: true }));
    // Too far on: from the start, and no refusal.
    assert_eq!(s.change(change(1e9, 60.0)), Ok(Changed { generation: 3, tick: 0, caught_up: false }));
    assert_eq!(read(&s.frames(0, 1).unwrap()).0, 3);
}

#[test]
fn large_replies_stop_early() {
    let s = open(files(burst(4000, GLOW))).play().unwrap().unwrap();
    let r = s.frames(1, 64).unwrap();
    // 4,000 records are 304,000 bytes: more than a reply takes.
    assert_eq!(read(&r).1.len(), 1);
}

#[test]
fn without_numbers_it_is_described_and_does_not_play() {
    let mut e = Effect::open(PATH, files(burst(5, GLOW)), None, Some("no game".into()), Role::default()).unwrap();
    assert_eq!((e.info.table.state, e.info.table.why.as_deref(), e.info.exact), (TableState::Missing, Some("no game"), false));
    assert_eq!(states(&e).len(), 5);
    assert!(e.play().unwrap().is_none() && e.info.probe.is_none());
    assert!(Tables::from_game(b"MZ").is_err());
}

#[test]
fn missing_parts_are_named_and_the_rest_plays() {
    let mut members = burst(3, GLOW);
    members.retain(|(k, _)| *k != "m_Operators");
    let off = class("C_OP_Decay", vec![("m_bDisableOperator", yes())]);
    members.push(("m_Operators", arr(vec![class("C_OP_NobodyKnowsThis", vec![]), off])));
    let children = vec![obj(vec![("m_ChildRef", res("particles/child.vpcf")), ("m_bEndCap", yes()), ("m_flDelay", num(0.5))])];
    members.push(("m_Children", arr(children)));
    let mut e = open(files(members));
    assert_eq!(states(&e)[3..5], [("C_OP_NobodyKnowsThis", PartState::Missing), ("C_OP_Decay", PartState::Off)]);
    assert!(!e.info.lists[3].parts[0].reasons.is_empty());
    // The children are listed on their own.
    assert!(e.info.system.is_empty(), "{:?}", e.info.system);
    let c = &e.info.children[0];
    assert_eq!((c.path.as_str(), c.found, c.end_cap, c.delay), ("particles/child.vpcf_c", false, true, 0.5));
    assert!(e.play().unwrap().is_some());
    assert_eq!(e.info.probe.unwrap().most_drawn, 3);
}

#[test]
fn values_the_game_would_set_are_a_difference() {
    let input = |point| obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(point))]);
    let mut members = burst(3, GLOW);
    let init = |point, more| {
        let mut m = vec![("m_nOutputField", int(3)), ("m_InputValue", input(point))];
        m.extend(more);
        class("C_INIT_InitFloat", m)
    };
    members.retain(|(k, _)| *k != "m_Initializers");
    members.push(("m_Initializers", arr(vec![init(0, vec![]), init(4, vec![]), init(7, vec![("m_bDisableOperator", yes())])])));
    let mut e = open(files(members));
    assert_eq!(numbers(&e.info.points), [4]);
    assert_eq!((e.info.points[0].is_place, e.info.points[0].is_value, e.info.points[0].start), (false, true, [0.0; 3]));
    // It stays at zero, as in the game, and has no size; for a small picture the hint gives one.
    assert_eq!((e.info.points[0].from, e.info.points[0].hint), (Origin::Open, Some([1.0; 3])));
    e.take_hints();
    e.play().unwrap();
    let p = e.info.probe.unwrap();
    assert_eq!((p.most_alive, p.most_drawn), (3, 3));
}

#[test]
fn a_point_the_effect_places_itself_is_no_difference() {
    let points = |placed: Vec<Node>| {
        let mut members = burst(3, GLOW);
        members.retain(|(k, _)| *k != "m_Initializers");
        let place = class("C_INIT_CreateWithinBox", vec![("m_nControlPointNumber", int(1))]);
        let scaled = class("C_INIT_RemapParticleCountToScalar", vec![("m_nScaleControlPoint", int(3)), ("m_nScaleControlPointField", int(2))]);
        members.push(("m_Initializers", arr(vec![place, scaled])));
        members.push(("m_PreEmissionOperators", arr(placed)));
        numbers(&open(files(members)).info.points)
    };
    let puts = |mut m: Vec<(&'static str, Node)>, n| {
        m.push(("m_nCP1", int(n)));
        class("C_OP_SetSingleControlPointPosition", m)
    };
    assert_eq!(points(vec![]), [1, 3]);
    assert_eq!(points(vec![puts(vec![], 1)]), [3]);
    assert_eq!(points(vec![puts(vec![("m_bDisableOperator", yes())], 1)]), [1, 3]);
    assert_eq!(points(vec![class("C_OP_SetControlPointOrientation", vec![("m_nCP", int(1)), ("m_nHeadLocation", int(5))])]), [1, 3, 5]);
}

#[test]
fn a_texture_that_is_not_there_is_a_difference() {
    let e = open(files(burst(1, "materials/gone.vtex")));
    let sprite = &e.info.lists[6].parts[0];
    assert_eq!(sprite.state, PartState::About);
    assert!(sprite.reasons[0].contains("materials/gone.vtex_c"), "{:?}", sprite.reasons);
    assert_eq!(e.info.renderers[0].textures[0].texture, None);
}

/// An effect with this renderer, beside its material `m.vmat`.
fn with_material(renderer: Node, material: Vec<u8>) -> EffectInfo {
    let mut members = burst(3, GLOW);
    members.retain(|(k, _)| *k != "m_Renderers");
    members.push(("m_Renderers", arr(vec![renderer])));
    let mut files = Memory([(PATH.to_owned(), effect(members)), (format!("{GLOW}_c"), texture())].into());
    files.0.insert("m.vmat_c".into(), material);
    Effect::open(PATH, Arc::new(files), Some(Tables::as_if_checked()), None, Role::default()).unwrap().info
}

#[test]
fn a_material_says_what_is_missing_of_it() {
    let cable = |ints: &[(&str, i64)], texture: &str| {
        let renderer = class("C_OP_RenderCables", vec![("m_hMaterial", res("m.vmat"))]);
        let info = with_material(renderer, material("cables.vfx", ints, &[("g_tColor", texture)]));
        (info.exact, info.lists[6].parts[0].clone())
    };
    let unlit = ("F_UNLIT", 1);
    let (exact, whole) = cable(&[unlit], GLOW);
    assert!(exact && whole.state == PartState::Exact, "{whole:?}");
    // A picture that is not there, and what the page does not do.
    for (ints, texture, says) in [
        (vec![unlit], "materials/gone.vtex", "materials/gone.vtex_c"),
        (vec![unlit, ("F_SHEEN", 1)], GLOW, "sheen is not drawn"),
        (vec![unlit, ("F_DETAIL", 1)], GLOW, "details is not drawn"),
        (vec![unlit, ("F_JITTER_VERTICES", 1)], GLOW, "does not shake"),
        (vec![unlit, ("F_SOLID_COLOR_OUTLINE", 1)], GLOW, "outline is not drawn"),
    ] {
        let (exact, part) = cable(&ints, texture);
        assert_eq!((exact, part.state), (false, PartState::About), "{part:?}");
        assert!(part.reasons.iter().any(|r| r.contains(says)), "{part:?}");
    }
    let decal = class("C_OP_RenderProjected", vec![("m_vecProjectedMaterials", arr(vec![obj(vec![("m_hMaterial", res("m.vmat"))])]))]);
    let info = with_material(decal, material("projected_decals.vfx", &[("g_bRipples", 1)], &[("g_tColor", "materials/gone.vtex")]));
    let reasons = info.lists[6].parts[0].reasons.join("; ");
    assert!(reasons.contains("materials/gone.vtex_c") && reasons.contains("ripples"), "{reasons}");
}

#[test]
fn textures_arrive_with_their_pixels() {
    let s = open(files(burst(1, GLOW))).play().unwrap().unwrap();
    let t = s.texture(0, crate::MOST_PIXELS).unwrap();
    let words: Vec<u32> = t[..24].as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    assert_eq!(words, [crate::packet::TEXTURE, 0, 2, 1, 1, 0]);
    assert_eq!(t[24..], [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(s.texture(1, 64).is_err());
    // No smaller picture is stored: the mean of its two texels.
    assert_eq!(s.texture(0, 1).unwrap()[8..], [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 3, 4, 5, 6]);
}

#[test]
fn a_broken_file_is_an_error() {
    let f = Memory([(PATH.to_owned(), b"nonsense".to_vec())].into());
    assert!(!f.has("x"));
    let e = Effect::open(PATH, Arc::new(f), Some(Tables::stand_in()), None, Role::default()).err().unwrap();
    assert!(e.contains(PATH), "{e}");
}

#[test]
fn an_effect_of_a_newer_game_says_so() {
    let unknown = effect_of(u8::MAX, burst(1, GLOW));
    let f = Memory([(PATH.to_owned(), unknown)].into());
    let whole = crate::tree(PATH, &f).unwrap_err();
    let one = Effect::open(PATH, Arc::new(f), Some(Tables::stand_in()), None, Role::default()).err().unwrap();
    assert!(whole == one && one.contains("newer version of the game") && one.contains(PATH), "{whole} {one}");
}

#[test]
fn a_bolt_bends_as_in_the_game() {
    let said = |more: Vec<(&'static str, Node)>| {
        let mut members = burst(1, GLOW);
        members.push(("m_PreEmissionOperators", arr(vec![class("C_OP_LightningSnapshotGenerator", more)])));
        let part = open(files(members)).info.lists[0].parts[0].clone();
        (part.state, part.reasons)
    };
    let path = |more| vec![("m_PathParams", obj(more))];
    for more in [vec![], path(vec![("m_flBulge", num(2.0))]), vec![("m_bSaveOffset", yes())]] {
        assert_eq!(said(more.clone()), (PartState::Exact, vec![]), "{}", more.len());
    }
    // The game fills a pool of more corners up with what is in memory.
    let (state, reasons) = said(vec![("m_bSaveOffset", yes()), ("m_flDedicatedPool", num(9.0))]);
    assert_eq!((state, reasons.len()), (PartState::Unsure, 1), "{reasons:?}");
}

#[test]
fn a_renderer_the_page_cannot_draw_is_missing() {
    let part = |index, state| Part { index, class: "C_OP_RenderNew".into(), state, reasons: Vec::new(), runs: Runs::Always, settings: Vec::new() };
    let mut parts = [part(0, PartState::Exact), part(1, PartState::Exact), part(2, PartState::Off)];
    crate::open::mark_undrawn(&mut parts, |i| i == 0);
    assert_eq!(parts.each_ref().map(|p| p.state), [PartState::Exact, PartState::Missing, PartState::Off]);
    assert!(!parts[1].reasons.is_empty());
}

#[test]
fn sequence_numbers_past_the_sheet_are_the_first() {
    let mut members = burst(1, GLOW);
    members.retain(|(k, _)| *k != "m_Renderers");
    let sprite = class("C_OP_RenderSprites", vec![("m_nSequenceOverride", num(4.0))]);
    members.push(("m_Renderers", arr(vec![sprite])));
    let file = s2_particle::ParticleFile::read(&effect(members)).unwrap();
    let program = crate::sim::Program::build(&file).unwrap();
    let source = crate::sim::Source::One { file: Box::new(file), program, sizes: Default::default() };
    let scene = crate::scene::Scene::new(files(Vec::new()));
    let mut play = crate::sim::Play::new(&source, &Tables::stand_in(), Cast::Game(1), &scene).unwrap();
    play.step(1.0 / 60.0, &[]);
    let sequence = |sheets: crate::sim::Sheets| {
        let mut drawn = crate::sim::Drawn::new(crate::sim::Props { sheets, ..Default::default() });
        play.draw(std::slice::from_mut(&mut drawn));
        drawn.sequences()
    };
    assert_eq!(sequence([].into()), [4.0], "no sheet");
    assert_eq!(sequence([(0, (0..5).collect())].into()), [4.0]);
    assert_eq!(sequence([(0, (0..3).collect())].into()), [0.0]);
}

#[test]
fn a_sheet_can_run_by_the_life_or_by_a_set_place() {
    let ages = |animation: i64, more: Vec<Node>| {
        let mut members = burst(1, GLOW);
        members.retain(|(k, _)| *k != "m_Renderers" && *k != "m_Operators");
        let sprite = class("C_OP_RenderSprites", vec![("m_nAnimationType", int(animation)), ("m_flAnimationRate", num(3.0))]);
        members.extend([("m_Renderers", arr(vec![sprite])), ("m_Operators", arr(more))]);
        let mut e = open(files(members));
        let part = &e.info.lists.last().unwrap().parts[0];
        assert!(!part.reasons.iter().any(|r| r.contains("m_nAnimationType")), "{:?}", part.reasons);
        let rate = e.info.renderers[0].animation_rate;
        let s = e.play().unwrap().unwrap();
        ([15, 30].map(|t| frame(&s, t).ages[0]), rate)
    };
    let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.05);
    let (age, rate) = ages(0, vec![]);
    let (life, same) = ages(1, vec![]);
    assert!(near(life, age.map(|a| a / 0.5)) && age[1] > age[0] && (rate, same) == (3.0, 3.0), "{age:?} {life:?}");
    let place = class("C_OP_SetFloat", vec![("m_nOutputField", int(38)), ("m_InputValue", num(0.25))]);
    assert_eq!(ages(2, vec![place]), ([0.25; 2], 1.0));
}

fn numbers(points: &[crate::info::PointUse]) -> Vec<i64> {
    points.iter().map(|p| p.point).collect()
}

fn frame(s: &crate::Session, tick: u32) -> Frame {
    read(&s.frames(tick, 1).unwrap()).1.remove(0)
}

#[test]
fn a_part_can_be_left_out_without_the_file_changing() {
    let mut e = open(files(burst(3, GLOW)));
    let s = e.play().unwrap().unwrap();
    // Without the operator that ends their life they stay.
    assert_eq!(frame(&s, 60).alive, [0]);
    let off = |list: &str, index| Change { off: Some(vec![Off { system: 0, list: list.into(), index }]), ..Change::default() };
    s.change(off("m_Operators", 0)).unwrap();
    assert_eq!(frame(&s, 60).alive, [3]);
    s.change(Change { off: Some(vec![]), ..Change::default() }).unwrap();
    assert_eq!(frame(&s, 60).alive, [0]);
    assert!(s.change(off("m_Operators", 9)).is_err());
    assert!(s.change(off("m_Nothing", 0)).is_err());
    assert_eq!(frame(&s, 10).alive, [3]);
}

#[test]
fn a_part_is_left_out_only_in_the_system_named() {
    let mut parent = burst(1, GLOW);
    let kid = || obj(vec![("m_ChildRef", res("particles/kid.vpcf"))]);
    parent.push(("m_Children", arr(vec![kid(), kid()])));
    let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
    all.0.insert("particles/kid.vpcf_c".into(), effect(burst(2, GLOW)));
    let s = Joint::open(PATH, Arc::new(all), Some(Tables::stand_in()), None, Role::default()).unwrap().play().unwrap().unwrap();
    let off = |system| Change { off: Some(vec![Off { system, list: "m_Operators".into(), index: 0 }]), ..Change::default() };
    assert_eq!(frame(&s, 60).alive, [0, 0, 0]);
    s.change(off(2)).unwrap();
    assert_eq!(frame(&s, 60).alive, [0, 0, 2]);
    assert!(s.change(off(3)).is_err());
}

#[test]
fn a_point_can_be_placed_by_hand() {
    let mut members = burst(3, GLOW);
    let input = obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(4))]);
    members.retain(|(k, _)| *k != "m_Initializers");
    let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(5.0))]);
    members.push(("m_Initializers", arr(vec![life, class("C_INIT_InitFloat", vec![("m_nOutputField", int(3)), ("m_InputValue", input)])])));
    let s = open(files(members)).play().unwrap().unwrap();
    assert_eq!(frame(&s, 5).sizes, [0.0; 3], "nothing places it");
    let at = |x| Change { points: Some(vec![Placed { point: 4, at: [x, 0.0, 0.0] }]), ..Change::default() };
    s.change(at(9.0)).unwrap();
    assert_eq!(frame(&s, 5).sizes, [9.0; 3]);
}

/// A parent with a child that begins later, one for the end, and one that is off; and itself again.
fn family(in_circles: bool) -> Arc<Memory> {
    let kid = |more: Vec<(&'static str, Node)>| {
        let mut m = vec![("m_ChildRef", res("particles/kid.vpcf"))];
        m.extend(more);
        obj(m)
    };
    let mut parent = burst(2, GLOW);
    let mut kids = vec![kid(vec![("m_flDelay", num(0.25))]), kid(vec![("m_bEndCap", yes())]), kid(vec![("m_bDisableChild", yes())])];
    if in_circles {
        kids.push(obj(vec![("m_ChildRef", res("particles/test.vpcf"))]));
    }
    parent.push(("m_Children", arr(kids)));
    let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
    all.0.insert("particles/kid.vpcf_c".into(), effect(burst(5, GLOW)));
    Arc::new(all)
}

#[test]
fn the_tree_shows_every_system_once_in_its_place() {
    let t = tree(PATH, &*family(true)).unwrap();
    assert_eq!((t.plays, t.counts.exact, t.draws.as_slice()), (Plays::Partly, 5, &["C_OP_RenderSprites".to_owned()][..]));
    let kids: Vec<_> = t.children.iter().map(|c| (c.at.path.as_str(), c.at.found, c.at.end_cap, c.at.disabled, c.at.delay)).collect();
    let kid = "particles/kid.vpcf_c";
    // The file that names itself ends there.
    assert_eq!(kids, [(kid, true, false, false, 0.25), (kid, true, true, false, 0.0), (kid, true, false, true, 0.0), (PATH, false, false, false, 0.0)]);
    assert_eq!(t.children[0].plays, Plays::Alike);
}

#[test]
fn a_parent_plays_together_with_what_it_starts() {
    let mut j = Joint::open(PATH, family(false), Some(Tables::stand_in()), None, Role::default()).unwrap();
    let members: Vec<_> = j.info.members.iter().map(|m| (m.path.as_str(), m.place.clone(), m.delay)).collect();
    let kid = "particles/kid.vpcf_c";
    assert_eq!(members, [(PATH, vec![], 0.0), (kid, vec![0], 0.25), (kid, vec![1], 0.0)]);
    assert_eq!(j.info.members.iter().map(|m| m.at_end).collect::<Vec<_>>(), [false, false, true]);
    // Each tells of its parts and settings what its file alone tells.
    for m in &j.info.members {
        assert_eq!(m.lists, Effect::open(&m.path, family(false), Some(Tables::stand_in()), None, Role::default()).unwrap().info.lists);
        assert!(m.lists.iter().flat_map(|l| &l.parts).any(|p| !p.settings.is_empty()));
    }
    let numbers: Vec<_> = j.info.renderers.iter().map(|r| (r.system, r.index)).collect();
    assert_eq!((numbers.as_slice(), j.info.textures.len()), (&[(0, 0), (1, 1), (2, 2)][..], 1));
    assert_eq!((j.info.counts.exact, j.info.counts.missing, j.info.exact), (15, 0, false));
    assert!(Joint::open(PATH, family(true), Some(Tables::stand_in()), None, Role::default()).is_err());
    let s = j.play().unwrap().unwrap();
    assert_eq!((frame(&s, 10).alive, frame(&s, 10).batches), (vec![2, 0, 0], vec![(0, 2), (1, 0), (2, 0)]));
    assert_eq!((frame(&s, 20).alive, frame(&s, 20).batches), (vec![2, 5, 0], vec![(0, 2), (1, 5), (2, 0)]));
    // The parent ends first; the effect only with its last system. What waits for the end does not hold it.
    let late = frame(&s, 40);
    assert_eq!((late.alive, late.ended), (vec![0, 5, 0], false));
    let end = frame(&s, 60);
    assert_eq!((end.alive, end.ended), (vec![0, 0, 0], true));
    // Back again, and without the child's emitter.
    assert_eq!(frame(&s, 20).alive, [2, 5, 0]);
    s.change(Change { off: Some(vec![Off { system: 1, list: "m_Emitters".into(), index: 0 }]), ..Change::default() }).unwrap();
    assert_eq!(frame(&s, 20).alive, [2, 0, 0]);
}

fn ending(at: u32) -> Option<Stop> {
    Some(Stop { at, how: Ending::Full })
}

#[test]
fn an_effect_that_is_told_to_end_ends() {
    // It emits for ever and nothing lives longer than half a second.
    let mut members = burst(200, GLOW);
    members.retain(|(k, _)| *k != "m_Emitters");
    members.push(("m_Emitters", arr(vec![class("C_OP_ContinuousEmitter", vec![("m_flEmitRate", num(60.0))])])));
    let s = open(files(members)).play().unwrap().unwrap();
    assert!(frame(&s, 200).alive[0] > 20 && !frame(&s, 200).ended);
    let before: Vec<_> = [0, 50, 89].iter().map(|t| s.frames(*t, 1).unwrap()[8..].to_vec()).collect();
    assert_eq!(s.stop(ending(90)), Ok(1));
    assert_eq!(before, [0, 50, 89].iter().map(|t| s.frames(*t, 1).unwrap()[8..].to_vec()).collect::<Vec<_>>());
    assert!(frame(&s, 100).alive[0] > 10 && !frame(&s, 100).ended);
    assert!(frame(&s, 130).alive == [0] && frame(&s, 130).ended);
    // Going back over the end and on again gives the same.
    assert!(frame(&s, 60).alive[0] > 20 && frame(&s, 130).ended);
    s.stop(None).unwrap();
    assert!(!frame(&s, 130).ended);
    // Another frame rate makes frame 90 another moment.
    s.stop(ending(90)).unwrap();
    s.change(Change { rate: Some(144.0), ..Change::default() }).unwrap();
    assert!(!frame(&s, 400).ended);
}

#[test]
fn what_waits_for_the_end_begins_then() {
    let mut j = Joint::open(PATH, family(false), Some(Tables::stand_in()), None, Role::default()).unwrap();
    let s = j.play().unwrap().unwrap();
    s.stop(ending(6)).unwrap();
    assert_eq!(frame(&s, 6).alive, [2, 0, 0]);
    // The child that had not begun is stopped before it emits.
    assert_eq!(frame(&s, 8).alive, [2, 0, 5]);
    assert_eq!((frame(&s, 20).alive, frame(&s, 20).ended), (vec![2, 0, 5], false));
    assert!(frame(&s, 60).ended);
    // Without its ending, it never begins.
    s.stop(Some(Stop { at: 6, how: Ending::Plain })).unwrap();
    assert_eq!(frame(&s, 8).alive, [2, 0, 0]);
    assert!(frame(&s, 60).ended);
}

#[test]
fn a_child_gets_the_points_its_parent_places() {
    let size = obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(2))]);
    let mut kid = burst(1, GLOW);
    kid.retain(|(k, _)| *k != "m_Initializers");
    let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(5.0))]);
    kid.push(("m_Initializers", arr(vec![life, class("C_INIT_InitFloat", vec![("m_nOutputField", int(3)), ("m_InputValue", size)])])));
    let play = |x: f64| {
        let mut parent = burst(1, GLOW);
        let place = class("C_OP_SetSingleControlPointPosition", vec![("m_nCP1", int(2)), ("m_vecCP1Pos", arr(vec![num(x), num(0.0), num(0.0)]))]);
        parent.push(("m_PreEmissionOperators", arr(vec![place])));
        parent.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid.vpcf"))])])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/kid.vpcf_c".into(), effect(kid.clone()));
        let mut j = Joint::open(PATH, Arc::new(all), Some(Tables::stand_in()), None, Role::default()).unwrap();
        assert!(j.info.points.is_empty(), "{:?}", j.info.points);
        frame(&j.play().unwrap().unwrap(), 5).sizes[1]
    };
    assert_eq!((play(8.0), play(2.0)), (8.0, 2.0));
}

#[test]
fn settings_read_as_a_creator_would_say_them() {
    let mut members = burst(1, GLOW);
    let input = |more: Vec<(&'static str, Node)>| {
        let mut m = vec![("m_nOutputField", int(3)), ("m_InputValue", obj(more))];
        m.push(("m_nSetMethod", s("PARTICLE_SET_SCALE_CURRENT_VALUE")));
        class("C_OP_SetFloat", m)
    };
    let random = input(vec![("m_nType", s("PF_TYPE_RANDOM_UNIFORM")), ("m_flRandomMin", num(0.1)), ("m_flRandomMax", num(0.2))]);
    let point = input(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(4)), ("m_nVectorComponent", int(2))]);
    members.push(("m_Operators", arr(vec![random, point])));
    members.remove(3);
    let e = open(files(members));
    let of = |part: usize, field: &str| e.info.lists[3].parts[part].settings.iter().find(|s| s.field == field).unwrap().value.clone();
    assert_eq!(of(0, "m_nOutputField"), Shown::Text { text: "radius".into() });
    assert_eq!(of(0, "m_InputValue"), Shown::Random { min: vec![0.1], max: vec![0.2] });
    assert_eq!(of(1, "m_InputValue"), Shown::Input { from: "control point 4, z".into(), map: None, curve: None, cut: None });
    let Shown::List { items } = &e.info.lists[6].parts[0].settings[1].value else { panic!("{:?}", e.info.lists[6].parts[0].settings) };
    let Shown::Group { fields } = &items[0] else { panic!("{items:?}") };
    assert_eq!(fields[0].value, Shown::File { name: GLOW.into() });
}

#[test]
fn an_index_says_what_uses_what_and_what_plays() {
    let files = family(true);
    let paths: Vec<String> = files.0.keys().filter(|p| p.ends_with(".vpcf_c")).cloned().chain(["particles/gone.vpcf_c".into()]).collect();
    let read = read_entries(&paths, &*files, &|_| {});
    let i = Index::new(paths.into_iter().zip(read).collect(), &Default::default());
    let row = |p: &str| i.files.iter().position(|f| f.path == p).unwrap();
    let (kid, parent, gone) = (row("particles/kid.vpcf_c"), row(PATH), row("particles/gone.vpcf_c"));
    assert_eq!(i.files[parent].children, [kid as u32, kid as u32, parent as u32]);
    assert_eq!((i.files[kid].plays, i.files[parent].plays, i.files[gone].plays), (Plays::Alike, Plays::Alike, Plays::Nothing));
    let names: Vec<&str> = i.files[kid].classes.iter().map(|c| i.classes[*c as usize].as_str()).collect();
    assert!(names.contains(&"C_OP_Decay") && names.contains(&"C_OP_RenderSprites"), "{names:?}");
    let look = &i.files[kid].look;
    assert_eq!((look.kinds.as_slice(), look.burst, look.stream), (&[crate::look::Drawn::Sprites][..], true, false));
    let told = std::sync::Mutex::new(Vec::new());
    read_entries(&vec![PATH.into(); 250], &*files, &|n| told.lock().unwrap().push(n));
    let mut told = told.into_inner().unwrap();
    told.sort_unstable();
    assert_eq!(told, [100, 200]);
    assert!(!i.files[kid].uses.is_empty() && i.files[kid].uses.iter().all(|u| i.uses[*u as usize].starts_with("materials/")), "{:?}", i.uses);
}

#[test]
fn equal_files_are_known_and_points_come_from_what_is_started() {
    let lock = |point: i64| {
        class("C_OP_PositionLock", vec![("m_TransformInput", obj(vec![("m_nType", s("PT_TYPE_CONTROL_POINT")), ("m_nControlPoint", int(point))]))])
    };
    let with = |ops: Vec<Node>, kids: &[&str]| {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Operators");
        m.push(("m_Operators", arr(ops)));
        m.push(("m_Children", arr(kids.iter().map(|k| obj(vec![("m_ChildRef", res(k))])).collect())));
        effect(m)
    };
    let mut all = Arc::try_unwrap(files(burst(1, GLOW))).ok().unwrap();
    let mut put = |path: &str, bytes: Vec<u8>| all.0.insert(path.into(), bytes);
    put("particles/a.vpcf_c", with(vec![lock(7)], &[]));
    put("particles/b.vpcf_c", with(vec![lock(7)], &[]));
    put("particles/up.vpcf_c", with(vec![lock(3)], &["particles/a.vpcf"]));
    let paths = ["a", "b", "up"].map(|n| format!("particles/{n}.vpcf_c"));
    let i = Index::new(paths.iter().cloned().zip(read_entries(&paths, &all, &|_| {})).collect(), &Default::default());
    assert_eq!(i.files.iter().map(|f| f.alike).collect::<Vec<_>>(), [0, 0, 2]);
    assert_eq!(i.files.iter().map(|f| f.look.points.clone()).collect::<Vec<_>>(), [vec![7], vec![7], vec![3, 7]]);
    assert_eq!(tree(&paths[2], &all).unwrap().look.points, [3, 7]);
}

#[test]
fn what_follows_a_model_that_moves_is_only_about_right() {
    let judged = |animated: bool, more: Vec<(&'static str, Node)>| {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Renderers" && *k != "m_Operators");
        m.push(("m_Operators", arr(vec![class("C_OP_SetControlPointsToModelParticles", more), class("C_OP_Decay", vec![])])));
        // What a point names can always move.
        let own = ("m_modelInput", obj(vec![("m_nType", s("PM_TYPE_CONTROL_POINT")), ("m_nControlPoint", int(0))]));
        let model = if animated { vec![("m_bAnimated", yes()), own] } else { vec![("m_bAnimated", yes())] };
        m.push(("m_Renderers", arr(vec![class("C_OP_RenderModels", model)])));
        let parts = open(files(m)).info.lists.swap_remove(3).parts;
        assert_eq!(parts[1].state, PartState::Exact);
        (parts[0].state, parts[0].reasons.iter().any(|r| r.contains("as it was built")))
    };
    let late_with = |model: Vec<(&'static str, Node)>| {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Renderers" && *k != "m_Operators" && *k != "m_Emitters");
        m.push(("m_Emitters", arr(vec![class("C_OP_InstantaneousEmitter", vec![("m_flStartTime", num(60.0))])])));
        m.push(("m_Operators", arr(vec![class("C_OP_SetControlPointsToModelParticles", vec![])])));
        m.push(("m_Renderers", arr(vec![class("C_OP_RenderModels", model)])));
        open(files(m)).info.lists.swap_remove(3).parts.swap_remove(0)
    };
    let late = |list: Vec<Node>| late_with(vec![("m_ModelList", arr(list))]);
    let p = late(vec![obj(vec![("m_model", res("models/gone.vmdl"))])]);
    assert!(p.state == PartState::About && p.reasons.iter().any(|r| r.contains("stays behind")), "said before it is drawn: {p:?}");
    assert!(p.reasons.iter().any(|r| r.contains("cannot be read")), "{p:?}");
    let own = late_with(vec![("m_modelInput", obj(vec![("m_nType", s("PM_TYPE_CONTROL_POINT")), ("m_nControlPoint", int(0))]))]);
    assert!(own.reasons.iter().any(|r| r.contains("stays behind: it is the hero, and none is chosen")), "{own:?}");
    assert_eq!(late(vec![]).state, PartState::Exact);
    assert_eq!(judged(true, vec![]), (PartState::About, true));
    assert_eq!(judged(false, vec![]), (PartState::Exact, false));
    assert_eq!(judged(true, vec![("m_bDisableOperator", yes())]), (PartState::Off, false));
}

#[test]
fn cloth_is_left_out_only_where_a_model_has_some() {
    let said = |models: &[&str], more: Vec<(&'static str, Node)>| {
        let list = models.iter().map(|m| obj(vec![("m_model", res(m))])).collect();
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Renderers");
        let own = [("m_bAnimated", yes()), ("m_bEnableClothSimulation", yes()), ("m_ModelList", arr(list))];
        m.push(("m_Renderers", arr(vec![class("C_OP_RenderModels", own.into_iter().chain(more).collect())])));
        let mut all = Arc::try_unwrap(files(m)).ok().unwrap();
        let null = Node::new(WireType::Null, Val::None);
        // Cloth that cannot be read is still cloth.
        for (name, cloth) in [("bare", null), ("cape", obj(vec![]))] {
            all.0.insert(format!("models/{name}.vmdl_c"), model(cloth));
        }
        let p = open(Arc::new(all)).info.lists.swap_remove(6).parts.swap_remove(0);
        p.reasons.iter().any(|r| r.contains("m_bEnableClothSimulation"))
    };
    let [bare, cape] = ["models/bare.vmdl", "models/cape.vmdl"];
    assert!(!said(&[bare], vec![]));
    assert!(said(&[cape], vec![]) && said(&[bare, cape], vec![]) && said(&["models/gone.vmdl"], vec![]));
    let own = ("m_modelInput", obj(vec![("m_nType", s("PM_TYPE_CONTROL_POINT")), ("m_nControlPoint", int(0))]));
    assert!(said(&[bare], vec![own]), "a control point can name any model");
}

#[test]
fn a_model_has_a_turn_among_sprites_when_it_moves_and_is_seen_through() {
    let settings = |own: Vec<(&'static str, Node)>| {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Renderers");
        m.push(("m_Renderers", arr(vec![class("C_OP_RenderModels", own)])));
        let file = s2_particle::ParticleFile::read(&effect(m)).unwrap();
        crate::sim::Program::build(&file).unwrap().models().swap_remove(0).1
    };
    // Whether it moves and is seen through.
    let turns = |own: Vec<(&'static str, Node)>| {
        let s = settings(own);
        [(false, false), (true, false), (false, true), (true, true)].map(|(moves, clear)| crate::open::has_turn(&s, moves, clear))
    };
    let [among, apart] = ["m_bForceDrawInterlevedWithSiblings", "m_bDoNotDrawInParticlePass"].map(|n| move || (n, yes()));
    let glow = || ("m_bOnlyRenderInEffectsBloomPass", yes());
    assert_eq!(turns(vec![]), [false, false, false, true]);
    assert_eq!(turns(vec![among()]), [false, true, false, true]);
    assert_eq!(turns(vec![among(), glow(), apart()]), [false; 4]);
    assert_eq!(turns(vec![glow()]), [true; 4]);
    assert_eq!(turns(vec![("VisibilityInputs", obj(vec![("m_nCPin", int(0))]))]), [true; 4]);
}

#[test]
fn what_draws_models_and_lights_is_not_listed_as_missing() {
    for (renderer, plays) in [
        ("C_OP_RenderModels", Plays::Fully),
        ("C_OP_RenderStandardLight", Plays::Fully),
        ("C_OP_RenderDeferredLight", Plays::Alike),
        ("C_OP_RenderText", Plays::Nothing),
    ] {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Renderers");
        m.push(("m_Renderers", arr(vec![class(renderer, vec![])])));
        assert_eq!(tree(PATH, &*files(m)).unwrap().plays, plays, "{renderer}");
    }
}

#[test]
fn parts_say_when_they_run() {
    let mut members = burst(1, GLOW);
    members.retain(|(k, _)| *k != "m_Operators");
    let mode = |n| class("C_OP_Decay", vec![("m_nOpEndCapState", s(n))]);
    let waits = class("C_OP_EndCapTimedDecay", vec![]);
    let off = class("C_OP_Decay", vec![("m_nOpEndCapState", s("PARTICLE_ENDCAP_ENDCAP_ON")), ("m_bDisableOperator", yes())]);
    let ops = vec![class("C_OP_Decay", vec![]), mode("PARTICLE_ENDCAP_ENDCAP_OFF"), mode("PARTICLE_ENDCAP_ENDCAP_ON"), waits, off];
    members.push(("m_Operators", arr(ops)));
    let files = files(members);
    let e = open(files.clone());
    let runs: Vec<Runs> = e.info.lists[3].parts.iter().map(|p| p.runs).collect();
    assert_eq!(runs, [Runs::Always, Runs::Before, Runs::After, Runs::After, Runs::After]);
    let n = tree(PATH, &*files).unwrap().counts;
    assert_eq!((n.before_end, n.after_end, n.off), (1, 2, 1));
}

#[test]
fn a_gradient_stands_for_a_texture() {
    let stop = |at: f64, c: [i64; 3]| obj(vec![("m_flPosition", num(at)), ("m_Color", arr(c.map(int).to_vec()))]);
    let gradient = obj(vec![("m_Stops", arr(vec![stop(0.0, [0, 0, 0]), stop(1.0, [255, 0, 0])]))]);
    let mut members = burst(1, GLOW);
    members.retain(|(k, _)| *k != "m_Renderers");
    let entry = obj(vec![("m_hTexture", res(GLOW)), ("m_bReplaceTextureWithGradient", yes()), ("m_Gradient", gradient)]);
    members.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", vec![("m_vecTexturesInput", arr(vec![entry]))])])));
    let mut e = open(files(members));
    assert_eq!(e.info.renderers[0].textures[0].texture, Some(0), "{:?}", e.info.lists[6].parts[0].reasons);
    assert_eq!((e.info.textures[0].width, e.info.textures[0].height), (64, 1));
    let t = e.play().unwrap().unwrap().texture(0, 64).unwrap();
    assert_eq!((t.len(), &t[24..28], &t[24 + 128..24 + 132]), (24 + 256, &[0, 0, 0, 255][..], &[127, 0, 0, 255][..]));
}

#[test]
fn a_texture_that_bends_or_colours_the_others_is_drawn() {
    let entry = |kind| obj(vec![("m_hTexture", res(GLOW)), ("m_nTextureType", int(kind))]);
    let mut members = burst(1, GLOW);
    members.retain(|(k, _)| *k != "m_Renderers");
    let all = (0..5).map(entry).collect();
    members.push(("m_Renderers", arr(vec![class("C_OP_RenderSprites", vec![("m_nOutputBlendMode", int(1)), ("m_vecTexturesInput", arr(all))])])));
    let e = open(files(members));
    let sprite = &e.info.lists[6].parts[0];
    assert_eq!((sprite.state, &sprite.reasons), (PartState::Exact, &vec![]));
    assert_eq!(e.info.renderers[0].textures.iter().map(|t| (t.texture, t.kind)).collect::<Vec<_>>(), [0, 1, 2, 3, 4].map(|k| (Some(0), k)));
}

#[test]
fn a_texture_of_motion_moves_the_first_between_two_frames() {
    let opened = |class_name: &str, base: Vec<u8>, moves: Option<Vec<u8>>, more: Vec<(&'static str, Node)>| {
        let mut members = burst(1, GLOW);
        members.retain(|(k, _)| *k != "m_Renderers");
        let all = [("materials/base.vtex", 0), ("materials/moves.vtex", 6)].map(|(t, kind)| obj(vec![("m_hTexture", res(t)), ("m_nTextureType", int(kind))]));
        members.push(("m_Renderers", arr(vec![class(class_name, [vec![("m_vecTexturesInput", arr(all.into()))], more].concat())])));
        let mut files = Memory(files(members).0.clone());
        files.0.insert("materials/base.vtex_c".into(), base);
        files.0.extend(moves.map(|m| ("materials/moves.vtex_c".to_owned(), m)));
        let info = open(Arc::new(files)).info;
        let part = &info.lists[6].parts[0];
        let r = &info.renderers[0];
        assert_eq!(r.textures.len(), 1, "it is no layer");
        (r.motion.map(|m| (info.textures[m.texture].name.clone(), m.reach)), part.state, part.reasons.join("; "))
    };
    let sprites = "C_OP_RenderSprites";
    let (motion, state, said) = opened(sprites, sheet(&[1.0]), Some(moving(-6)), vec![]);
    assert_eq!((motion, state), (Some(("materials/moves.vtex_c".to_owned(), [-6.0; 2])), PartState::Unsure));
    assert!(said.contains("texture of motion moves its pictures between two frames was not compared"), "{said}");
    let off = vec![("m_bBlendFramesSeq0", Node::new(WireType::False, Val::None))];
    let (motion, state, said) = opened(sprites, sheet(&[1.0]), Some(moving(6)), off);
    assert_eq!((motion.is_some(), state), (true, PartState::Unsure), "it moves where frames do not blend: {said}");
    // Nothing moves without a sheet; it is still not called exact.
    let (motion, state, said) = opened(sprites, texture(), Some(moving(6)), vec![]);
    assert_eq!((motion, state), (None, PartState::Unsure), "{said}");
    let still = vec![("m_flMotionVectorScaleU", num(0.0)), ("m_flMotionVectorScaleV", num(0.0))];
    assert_eq!(opened(sprites, sheet(&[1.0]), Some(moving(6)), still), (None, PartState::Exact, String::new()));
    let (motion, state, said) = opened("C_OP_RenderRopes", sheet(&[1.0]), Some(moving(6)), vec![]);
    assert_eq!((motion, state), (None, PartState::About));
    assert!(said.contains(crate::open::MOVES_NOT), "{said}");
    let (motion, state, said) = opened(sprites, sheet(&[1.0]), None, vec![]);
    assert_eq!((motion, state), (None, PartState::About));
    assert!(said.contains("moves.vtex_c is not drawn"), "{said}");
}

#[test]
fn a_sprite_without_a_number_is_left_out_alone() {
    // Only batches of 16 and more run in the form that does not guard against no length.
    let mut members = burst(16, GLOW);
    members.retain(|(k, _)| *k != "m_Initializers");
    let input = obj(vec![("m_nType", s("PVEC_TYPE_CP_VALUE")), ("m_nControlPoint", int(4)), ("m_vCPValueScale", arr(vec![num(1.0), num(1.0), num(1.0)]))]);
    let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(5.0))]);
    let color = class("C_INIT_InitVec", vec![("m_nOutputField", int(6)), ("m_InputValue", input), ("m_bNormalizedOutput", yes())]);
    members.push(("m_Initializers", arr(vec![life, color])));
    let mut e = open(files(members));
    // It is read as a colour, and white shows something.
    assert_eq!((e.info.points[0].point, e.info.points[0].is_place, e.info.points[0].hint), (4, false, Some([255.0; 3])));
    e.take_hints();
    let s = e.play().unwrap().unwrap();
    assert!(!e.info.probe.unwrap().broken);
    assert_eq!(frame(&s, 5).batches, [(0, 16)]);
    s.change(Change { points: Some(vec![Placed { point: 4, at: [0.0; 3] }]), ..Change::default() }).unwrap();
    let f = frame(&s, 5);
    assert_eq!((f.alive, f.broken, f.batches), (vec![16], 16, vec![(0, 0)]));
}

#[test]
fn points_begin_where_the_file_says() {
    let input = |point| obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(point))]);
    let sized = |point| {
        let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(5.0))]);
        let size = class("C_INIT_InitFloat", vec![("m_nOutputField", int(3)), ("m_InputValue", input(point))]);
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Initializers");
        m.push(("m_Initializers", arr(vec![life, size])));
        m
    };
    let config = |all: Vec<(i64, f64)>| {
        let driver = |(p, x)| {
            obj(vec![("m_iControlPoint", int(p)), ("m_iAttachType", s("PATTACH_WORLDORIGIN")), ("m_vecOffset", arr(vec![num(x), num(0.0), num(0.0)]))])
        };
        ("m_controlPointConfigurations", arr(vec![obj(vec![("m_name", s("preview")), ("m_drivers", arr(all.into_iter().map(driver).collect()))])]))
    };
    let mut kid = sized(2);
    kid.push(config(vec![(2, 30.0)]));
    let family = |own: Vec<(i64, f64)>| {
        let mut parent = sized(1);
        parent.push(config(own));
        parent.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid.vpcf"))])])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/kid.vpcf_c".into(), effect(kid.clone()));
        Arc::new(all)
    };
    let mut e = open(family(vec![(1, 12.0)]));
    assert_eq!((e.info.points[0].start[0], e.info.points[0].from, e.info.stand.from), (12.0, Origin::File, Origin::Open));
    let one = e.play().unwrap().unwrap();
    assert_eq!(frame(&one, 5).sizes, [12.0]);
    // By hand, and back.
    let hand = |points| Change { points: Some(points), ..Change::default() };
    one.change(hand(vec![Placed { point: 1, at: [7.0, 0.0, 0.0] }])).unwrap();
    assert_eq!(frame(&one, 5).sizes, [7.0]);
    one.change(hand(vec![])).unwrap();
    assert_eq!(frame(&one, 5).sizes, [12.0]);
    // What the child's own file says is a hint: the game does not look there.
    let sizes = |own| {
        let mut j = Joint::open(PATH, family(own), Some(Tables::stand_in()), None, Role::default()).unwrap();
        let from: Vec<Origin> = j.info.points.iter().map(|p| p.from).collect();
        (from, frame(&j.play().unwrap().unwrap(), 5).sizes)
    };
    assert_eq!(sizes(vec![(1, 12.0)]), (vec![Origin::File, Origin::Child], vec![12.0, 0.0]));
    // As an ability plays it: over the file, or only where it says nothing.
    let driven = |own, over| {
        let set = |point, x| Set {
            point,
            at: [Some(x), None, None],
            on: None,
            what: "the radius".into(),
            sure: false,
            over,
            written: false,
            chosen: false,
            loose: false,
        };
        let by = Use {
            by: "x".into(),
            field: "y".into(),
            kind: Kind::Other,
            ends: Ends::Alone,
            configuration: None,
            sets: vec![set(1, 5.0), set(2, 6.0)],
            whole: false,
            like: None,
        };
        let mut j = Joint::open(PATH, family(own), Some(Tables::stand_in()), None, Role { by: Some(&by), on: None }).unwrap();
        let one = &j.info.points[0];
        let said = (one.from, one.filed.map(|f| f[0]), one.code.is_some());
        (said, frame(&j.play().unwrap().unwrap(), 5).sizes)
    };
    assert_eq!(driven(vec![(1, 12.0)], true), ((Origin::Code, Some(12.0), true), vec![5.0, 6.0]));
    assert_eq!(driven(vec![(1, 12.0)], false), ((Origin::File, None, false), vec![12.0, 6.0]));
    assert_eq!(sizes(vec![(1, 12.0), (2, 4.0)]), (vec![Origin::File; 2], vec![12.0, 4.0]));
    // Code that writes no other point leaves them at 0, and what the file says stays.
    let by = Use { by: "x".into(), field: "y".into(), kind: Kind::Other, ends: Ends::Alone, configuration: None, sets: Vec::new(), whole: true, like: None };
    let i = Joint::open(PATH, family(vec![(1, 12.0)]), Some(Tables::stand_in()), None, Role { by: Some(&by), on: None }).unwrap().info;
    let said: Vec<_> = i.points.iter().map(|p| (p.from, p.start[0], p.code.as_ref().map(|c| (c.what.is_empty(), c.sure)))).collect();
    assert_eq!(said, [(Origin::File, 12.0, None), (Origin::Code, 0.0, Some((true, true)))]);
}

/// A driver of the configuration `name`.
fn driver(point: i64, kind: &str, x: f64, more: Vec<(&'static str, Node)>) -> Node {
    let mut m = vec![("m_iControlPoint", int(point)), ("m_vecOffset", arr(vec![num(x), num(0.0), num(0.0)]))];
    if !kind.is_empty() {
        m.push(("m_iAttachType", s(kind)));
    }
    m.extend(more);
    obj(m)
}

/// Operators that look at these points.
fn looks(points: &[i64]) -> Vec<(&'static str, Node)> {
    let mut m = burst(1, GLOW);
    m.retain(|(k, _)| *k != "m_Operators");
    let look =
        |p: &i64| class("C_OP_PositionLock", vec![("m_TransformInput", obj(vec![("m_nType", s("PT_TYPE_CONTROL_POINT")), ("m_nControlPoint", int(*p))]))]);
    m.push(("m_Operators", arr(points.iter().map(look).collect())));
    m
}

#[test]
fn a_point_says_what_it_follows() {
    let at = |configs: Vec<(&str, Vec<Node>)>| {
        let mut m = looks(&[1, 2, 3, 4]);
        m.push(("m_controlPointConfigurations", arr(configs.into_iter().map(|(n, d)| obj(vec![("m_name", s(n)), ("m_drivers", arr(d))])).collect())));
        let i = open(files(m)).info;
        i.points.into_iter().filter(|p| p.from == Origin::File).map(|p| (p.point, p.start[0], p.attach, p.follows)).collect::<Vec<_>>()
    };
    let fixed = |x| vec![driver(1, "PATTACH_WORLDORIGIN", x, vec![])];
    assert_eq!(at(vec![("preview", fixed(2.0)), ("GAME", fixed(3.0))]), [(1, 3.0, None, false)], "the game's own goes first");
    assert_eq!(at(vec![("anim", fixed(1.0)), ("Preview", fixed(2.0))]), [(1, 2.0, None, false)]);
    assert_eq!(at(vec![("anim", fixed(1.0))]), []);
    let bone = || vec![("m_attachmentName", s("hand_r"))];
    let all = vec![
        driver(1, "PATTACH_POINT", 5.0, bone()),
        driver(2, "PATTACH_WORLDORIGIN", 5.0, vec![]),
        driver(2, "PATTACH_POINT_FOLLOW", 6.0, bone()),
        driver(3, "", 7.0, vec![("m_entityName", s("parent"))]),
        driver(4, "PATTACH_ROOTBONE_FOLLOW", 8.0, vec![]),
    ];
    let expected = [
        (1, 5.0, "begins at \"hand_r\" on the hero", false),
        (2, 6.0, "follows \"hand_r\" on the hero", true),
        (3, 7.0, "follows the origin of the owner's parent", true),
        (4, 0.0, "follows the root bone of the hero", true),
    ];
    assert_eq!(at(vec![("preview", all)]), expected.map(|(p, x, t, f)| (p, x, Some(t.to_owned()), f)));
}

#[test]
fn what_looks_at_point_0_later_is_named() {
    let stand = |m| open(files(m)).info.stand;
    let (still, moves) = (stand(burst(1, GLOW)), stand(looks(&[0])));
    // The sphere looks once, when all are made.
    assert_eq!((still.classes, still.follows), (vec![], true));
    assert_eq!((moves.classes, moves.attach.as_deref()), (vec!["C_OP_PositionLock".to_owned()], Some("follows what the effect plays on")));
    let mut lasting = burst(1, GLOW);
    lasting.retain(|(k, _)| *k != "m_Emitters");
    lasting.push(("m_Emitters", arr(vec![class("C_OP_ContinuousEmitter", vec![])])));
    assert_eq!(stand(lasting).classes, ["C_INIT_CreateWithinSphereTransform"], "it leaves a trail");
}

#[test]
fn a_point_that_is_set_only_in_part_is_still_asked_for() {
    let asked = |fields: &[i64]| {
        let sets =
            |f: &i64| class("C_OP_RemapSpeedtoCP", vec![("m_nInControlPointNumber", int(0)), ("m_nOutControlPointNumber", int(1)), ("m_nField", int(*f))]);
        let mut m = looks(&[1]);
        m.push(("m_PreEmissionOperators", arr(fields.iter().map(sets).collect())));
        numbers(&open(files(m)).info.points)
    };
    // All three numbers of it are read.
    assert_eq!((asked(&[0]), asked(&[0, 1]), asked(&[0, 1, 2])), (vec![1], vec![1], vec![]));
}

#[test]
fn a_child_is_not_asked_for_what_its_parent_sets_for_it() {
    let asked = |group| {
        let mut parent = burst(1, GLOW);
        parent.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid.vpcf"))])])));
        parent.retain(|(k, _)| *k != "m_Operators");
        let gives =
            class("C_OP_SetPerChildControlPoint", vec![("m_nChildGroupID", int(group)), ("m_nFirstControlPoint", int(2)), ("m_nNumControlPoints", int(1))]);
        parent.push(("m_Operators", arr(vec![gives])));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        all.0.insert("particles/kid.vpcf_c".into(), effect(looks(&[2, 3])));
        numbers(&Joint::open(PATH, Arc::new(all), Some(Tables::stand_in()), None, Role::default()).unwrap().info.points)
    };
    assert_eq!((asked(0), asked(7)), (vec![3], vec![2, 3]));
}

/// Whether what code sets of point 1 is said to be all that `m`, played with `kids`, reads of it; all of it never is.
fn enough(m: Vec<(&'static str, Node)>, at: [Option<f32>; 3], kids: Vec<Vec<(&'static str, Node)>>) -> bool {
    let set = Set { point: 1, at, on: None, what: "a size".into(), sure: true, over: true, written: true, chosen: false, loose: false };
    let by = Use { by: "x".into(), field: "y".into(), kind: Kind::Other, ends: Ends::Alone, configuration: None, sets: vec![set], whole: false, like: None };
    let role = Role { by: Some(&by), on: None };
    let mut all = Arc::try_unwrap(files(m)).ok().unwrap();
    let alone = kids.is_empty();
    for (i, kid) in kids.into_iter().enumerate() {
        all.0.insert(format!("particles/kid{i}.vpcf_c"), effect(kid));
    }
    let all = Arc::new(all);
    let told = |points: &[crate::info::PointUse]| {
        let c = points.iter().find(|p| p.point == 1).and_then(|p| p.code.clone()).unwrap();
        assert!(!c.known);
        c.enough
    };
    let together = told(&Joint::open(PATH, all.clone(), Some(Tables::stand_in()), None, role).unwrap().info.points);
    if alone {
        assert_eq!(told(&Effect::open(PATH, all, Some(Tables::stand_in()), None, role).unwrap().info.points), together);
    }
    together
}

/// Sizes that are these numbers of point 1.
fn reads(components: &[i64]) -> Vec<(&'static str, Node)> {
    let mut m = burst(1, GLOW);
    m.retain(|(k, _)| *k != "m_Operators");
    let number = |c: &i64| obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(1)), ("m_nVectorComponent", int(*c))]);
    m.push(("m_Operators", arr(components.iter().map(|c| class("C_OP_SetFloat", vec![("m_nOutputField", int(3)), ("m_InputValue", number(c))])).collect())));
    m
}

const FIRST: [Option<f32>; 3] = [Some(4.0), None, None];

#[test]
fn a_number_that_nothing_reads_need_not_be_known() {
    assert_eq!([&[0][..], &[1], &[0, 2]].map(|c| enough(reads(c), FIRST, vec![])), [true, false, false]);
    assert!(!enough(looks(&[1]), FIRST, vec![]), "all of it is read");
    assert_eq!([-1, 3].map(|c| enough(reads(&[0, c]), FIRST, vec![])), [false; 2], "no number of the point");
    // The way it is turned, of which nothing is said, alone and beside a number that is known.
    let turn = || ("m_Operators", arr(vec![class("C_OP_RemapControlPointOrientationToRotation", vec![("m_nCP", int(1))])]));
    let mut turned = burst(1, GLOW);
    turned.retain(|(k, _)| *k != "m_Operators");
    turned.push(turn());
    assert!(!enough(turned.clone(), FIRST, vec![]));
    turned.pop();
    turned.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid0.vpcf"))])])));
    assert!(enough(turned.clone(), FIRST, vec![reads(&[0])]));
    turned.push(turn());
    assert!(!enough(turned, FIRST, vec![reads(&[0])]));
}

#[test]
fn a_place_is_not_all_when_its_turn_is_read() {
    let of = |m, loose| {
        let set = Set { point: 1, at: [Some(0.0); 3], on: None, what: "a place".into(), sure: true, over: true, written: true, chosen: false, loose };
        let by =
            Use { by: "x".into(), field: "y".into(), kind: Kind::Other, ends: Ends::Alone, configuration: None, sets: vec![set], whole: false, like: None };
        let info = Effect::open(PATH, files(m), Some(Tables::stand_in()), None, Role { by: Some(&by), on: None }).unwrap().info;
        info.points.iter().find(|p| p.point == 1).and_then(|p| p.code.clone()).map(|c| (c.known, c.enough))
    };
    let turned = |loose| {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Operators");
        m.push(("m_Operators", arr(vec![class("C_OP_RemapControlPointOrientationToRotation", vec![("m_nCP", int(1))])])));
        of(m, loose)
    };
    assert_eq!([turned(true), turned(false)], [Some((true, false)), Some((true, true))], "numbers have no turn");
    assert_eq!(of(reads(&[0, 1, 2]), true), Some((true, true)), "only its place is read");
}

#[test]
fn numbers_of_a_point_do_not_give_its_snapshot() {
    let set = || Set { point: 1, at: [Some(4.0); 3], on: None, what: "a place".into(), sure: true, over: true, written: true, chosen: false, loose: false };
    let by = Use { by: "x".into(), field: "y".into(), kind: Kind::Other, ends: Ends::Alone, configuration: None, sets: vec![set()], whole: false, like: None };
    let from = |also_place: bool| {
        let mut m = if also_place { looks(&[1]) } else { burst(1, GLOW) };
        let Some((_, Node { value: Val::Array(all), .. })) = m.iter_mut().find(|(k, _)| *k == "m_Initializers") else { panic!() };
        all.push(class("C_INIT_InitFromCPSnapshot", vec![("m_nControlPointNumber", int(1))]));
        m
    };
    let own = || [("m_hSnapshot", res("particles/five.vsnap")), ("m_nSnapshotControlPoint", int(1))];
    let told = |m: Vec<(&'static str, Node)>, kid: Option<Vec<(&'static str, Node)>>| {
        let mut all = Arc::try_unwrap(files(m)).ok().unwrap();
        all.0.insert("particles/five.vsnap_c".into(), snapshot(5));
        all.0.extend(kid.map(|k| ("particles/kid.vpcf_c".into(), effect(k))));
        let info = Joint::open(PATH, Arc::new(all), Some(Tables::stand_in()), None, Role { by: Some(&by), on: None }).unwrap().info;
        info.points.iter().find(|p| p.point == 1).and_then(|p| p.code.clone()).map(|c| (c.known, c.enough))
    };
    assert_eq!([false, true].map(|p| told(from(p), None)), [Some((true, false)); 2]);
    assert_eq!(told(looks(&[1]), None), Some((true, true)));
    // One that the system has itself, or one above it.
    assert_eq!([false, true].map(|p| told([from(p), own().to_vec()].concat(), None)), [None, Some((true, true))]);
    let mut above = [looks(&[1]), own().to_vec()].concat();
    above.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid.vpcf"))])])));
    assert_eq!(told(above.clone(), Some(from(true))), Some((true, true)));
    above.retain(|(k, _)| *k != "m_hSnapshot");
    assert_eq!(told(above, Some(from(true))), Some((true, false)));
}

#[test]
fn what_systems_read_of_a_point_adds_up() {
    let parent = |components: &[i64], kids: usize, more: Vec<Node>| {
        let mut m = reads(components);
        m.push(("m_Children", arr((0..kids).map(|i| obj(vec![("m_ChildRef", res(&format!("particles/kid{i}.vpcf")))])).collect())));
        m.push(("m_PreEmissionOperators", arr(more)));
        m
    };
    assert_eq!([0, 1].map(|c| enough(parent(&[0], 1, vec![]), FIRST, vec![reads(&[c])])), [true, false]);
    // The first child gets the point from its parent, its brother does not.
    let brothers = |first: &[i64], second: &[i64]| {
        let gives = class("C_OP_SetPerChildControlPoint", vec![("m_nFirstControlPoint", int(1)), ("m_nNumControlPoints", int(1))]);
        let mut m = parent(&[], 2, vec![]);
        m.retain(|(k, _)| *k != "m_Operators");
        m.push(("m_Operators", arr(vec![gives])));
        let mut other = reads(second);
        other.push(("m_nGroupID", int(7)));
        enough(m, FIRST, vec![reads(first), other])
    };
    assert_eq!((brothers(&[1], &[0]), brothers(&[0], &[1])), (true, false));
}

#[test]
fn point_0_is_known_by_all_of_its_numbers() {
    let set = Set { point: 0, at: FIRST, on: None, what: "a place".into(), sure: true, over: true, written: true, chosen: false, loose: false };
    let by = Use { by: "x".into(), field: "y".into(), kind: Kind::Other, ends: Ends::Alone, configuration: None, sets: vec![set], whole: false, like: None };
    let i = Effect::open(PATH, files(reads(&[0])), None, None, Role { by: Some(&by), on: None }).unwrap().info;
    assert_eq!(i.stand.code.map(|c| (c.known, c.enough)), Some((false, false)));
}

#[test]
fn every_class_that_runs_has_a_plain_name() {
    let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/effects/classes.ts")).unwrap();
    let named = |class: &str| page.contains(&format!("\n  {class}: ["));
    let without: Vec<&str> = s2_particle_sim::REGISTRY.iter().map(|d| d.name).filter(|c| !named(c)).collect();
    assert_eq!(without, Vec::<&str>::new());
}

#[test]
fn an_effect_plays_on_the_hero() {
    let hero = crate::body::made("head", [10.0, 0.0, 70.0], 5.0);
    let mut m = burst(8, GLOW);
    m.retain(|(k, _)| *k != "m_Initializers");
    let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(0.5))]);
    m.push(("m_Initializers", arr(vec![life, class("C_INIT_CreateOnModel", vec![])])));
    let play = |on| {
        let role = Role { by: None, on };
        let mut e = Effect::open(PATH, files(m.clone()), Some(Tables::as_if_checked()), None, role).unwrap();
        let mut j = Joint::open(PATH, files(m.clone()), Some(Tables::as_if_checked()), None, role).unwrap();
        let (one, all) = (e.play().unwrap().unwrap(), j.play().unwrap().unwrap());
        // Another cast plays on the same hero.
        one.change(Change { cast: Some(Cast::Game(2)), ..Change::default() }).unwrap();
        assert_eq!((e.info.on_hero, j.info.on_hero, e.info.exact, j.info.exact), (true, true, false, false));
        [frame(&one, 1).places, frame(&all, 1).places, frame(&one, 1).places]
    };
    let near = |p: &[f32; 3]| (p[0] - 10.0).abs() <= 5.1 && p[1].abs() <= 5.1 && (p[2] - 70.0).abs() <= 5.1;
    for places in play(Some(&hero)) {
        assert!(places.len() == 8 && places.iter().all(near), "{places:?}");
    }
    assert!(play(None).iter().flatten().all(|p| !near(p)));
    // Not where the scene is.
    let mut m = m.clone();
    m.push((
        "m_controlPointConfigurations",
        arr(vec![obj(vec![("m_name", s("game")), ("m_drivers", arr(vec![driver(0, "PATTACH_WORLDORIGIN", 0.0, vec![])]))])]),
    ));
    let i = Effect::open(PATH, files(m), None, None, Role { by: None, on: Some(&hero) }).unwrap().info;
    assert!(!i.on_hero);
}

#[test]
fn particles_that_stay_behind_a_hero_are_told() {
    let hero = crate::body::made("head", [10.0, 0.0, 70.0], 5.0);
    let left = |emitter: &str, more: Vec<Node>| {
        let mut m = burst(8, GLOW);
        m.retain(|(k, _)| !["m_Initializers", "m_Emitters", "m_Operators"].contains(k));
        m.push(("m_Initializers", arr(vec![class("C_INIT_CreateOnModel", vec![])])));
        m.push(("m_Emitters", arr(vec![class(emitter, vec![])])));
        m.push(("m_Operators", arr([vec![class("C_OP_Decay", vec![])], more].concat())));
        let role = Role { by: None, on: Some(&hero) };
        let one = Effect::open(PATH, files(m.clone()), None, None, role).unwrap().info.system;
        let all = Joint::open(PATH, files(m), None, None, role).unwrap().info.system;
        let told = [one, all].map(|asks| asks.iter().any(|a| a.contains("leaves particles behind")));
        assert_eq!(told[0], told[1]);
        told[0]
    };
    let lock = |more| class("C_OP_PositionLock", more);
    let sets = |field| class("C_OP_SetVec", vec![("m_nOutputField", int(field))]);
    assert!(left("C_OP_ContinuousEmitter", vec![]));
    assert!(!left("C_OP_InstantaneousEmitter", vec![]), "one burst makes no trail");
    assert!(!left("C_OP_ContinuousEmitter", vec![lock(vec![])]));
    let early = vec![("m_flStartTime_min", num(0.0)), ("m_flEndTime_min", num(0.2))];
    assert!(left("C_OP_ContinuousEmitter", vec![lock(early)]), "it lets go of them");
    assert_eq!([0, 6].map(|f| left("C_OP_ContinuousEmitter", vec![sets(f)])), [false, true]);
}

#[test]
fn a_point_begins_at_the_attachment() {
    let hero = crate::body::made("head", [10.0, 0.0, 70.0], 5.0);
    let mut m = looks(&[1, 2]);
    let hand = |name| vec![("m_attachmentName", s(name))];
    let drivers = vec![driver(1, "PATTACH_POINT", 2.0, hand("Hand")), driver(2, "PATTACH_POINT", 2.0, hand("tail"))];
    m.push(("m_controlPointConfigurations", arr(vec![obj(vec![("m_name", s("game")), ("m_drivers", arr(drivers))])])));
    let starts = |on| {
        let i = Effect::open(PATH, files(m.clone()), None, None, Role { by: None, on }).unwrap().info;
        (i.on_hero, i.points.iter().map(|p| p.start).collect::<Vec<_>>())
    };
    assert_eq!(starts(None), (true, vec![[2.0, 0.0, 0.0]; 2]));
    assert_eq!(starts(Some(&hero)), (true, vec![[12.0, 0.0, 70.0], [2.0, 0.0, 0.0]]), "without such an attachment at its origin");
    let set = Set {
        point: 1,
        at: [Some(0.0); 3],
        on: Some("hand".into()),
        what: "\"hand\" on the hero".into(),
        sure: true,
        over: true,
        written: true,
        chosen: false,
        loose: false,
    };
    let by = Use { by: "x".into(), field: "y".into(), kind: Kind::Other, ends: Ends::Alone, configuration: None, sets: vec![set], whole: false, like: None };
    let i = Effect::open(PATH, files(looks(&[1])), None, None, Role { by: Some(&by), on: Some(&hero) }).unwrap().info;
    let p = &i.points[0];
    assert_eq!((i.on_hero, p.from, p.start, p.follows), (true, Origin::Code, [10.0, 0.0, 70.0], true), "as code puts it there");
}

#[test]
fn an_effect_starts_from_its_snapshot() {
    let mut members = burst(8, GLOW);
    members.extend([("m_hSnapshot", res("particles/five.vsnap")), ("m_nSnapshotControlPoint", int(2))]);
    let emitter = class("C_OP_InstantaneousEmitter", vec![("m_nSnapshotControlPoint", int(2))]);
    members.iter_mut().filter(|m| m.0 == "m_Emitters").for_each(|m| m.1 = arr(vec![emitter.clone()]));
    let without = files(members);
    let mut with = Memory(without.0.clone());
    with.0.insert("particles/five.vsnap_c".into(), snapshot(5));
    let with = Arc::new(with);
    let drawn = |files: &Arc<Memory>| {
        let mut one = Effect::open(PATH, files.clone(), Some(Tables::stand_in()), None, Role::default()).unwrap();
        let mut all = Joint::open(PATH, files.clone(), Some(Tables::stand_in()), None, Role::default()).unwrap();
        let _kept = (one.play().unwrap(), all.play().unwrap());
        ([one.info.probe.unwrap().most_drawn, all.info.probe.unwrap().most_drawn], one.info.system, all.info.missing)
    };
    assert_eq!(drawn(&with), ([5, 5], vec![], vec![]));
    let (seen, asks, missing) = drawn(&without);
    assert_eq!((seen, asks.len(), missing), ([0, 0], 1, vec!["particles/five.vsnap_c".to_owned()]));
}
