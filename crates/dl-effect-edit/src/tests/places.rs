use std::sync::Arc;

use s2_particle_sim::{Attribute, ControlPoint, Options, Program, Sim, Tables};

use super::*;

const SPHERE: &str = "C_INIT_CreateWithinSphereTransform";
const OFFSET: &str = "C_INIT_PositionOffset";
const THREE: [[f64; 3]; 3] = [[10.0, 0.0, 0.0], [0.0, 20.5, 0.0], [-7.25, 3.0, 40.0]];

fn to(at: &[[f64; 3]]) -> Places {
    Places { at: at.to_vec(), point: 0, again: false }
}

fn view(fixed: Option<Places>, others: Vec<usize>) -> PlacesView {
    PlacesView { fixed, point: 0, others, movers: vec![], fast: vec![], is_counted: true, is_from_file: false, is_look: false, at_once: 0 }
}

fn away(s: &mut Session) {
    let ops = s.unplace().unwrap();
    s.apply("away", ops, &files()).unwrap();
}

/// `s` is `f` again.
fn as_it_was(s: &Session, f: &ParticleFile) {
    assert!(same_effect(s.bytes(), session_of(f, Starts::ByGame).bytes()) && !s.is_changed());
}

fn number(f: &mut ParticleFile, list: List, i: usize, field: &str, v: f64) {
    f.function_mut(list, i).unwrap().set(field, &Value::FloatInput(s2_particle::typed::FloatInput::literal(v))).unwrap();
}

fn put(s: &mut Session, p: &Places) {
    let ops = s.place(p).unwrap();
    s.apply("places", ops, &files()).unwrap();
}

/// Where each particle was born, in the order they came.
fn born(s: &Session, points: &[(usize, ControlPoint)], frames: usize) -> Vec<[f32; 3]> {
    let program = Program::build(s.file()).unwrap();
    let mut sim = Sim::new(Arc::new(program), Arc::new(Tables::substitute()), Options::seeded(7)).unwrap();
    points.iter().for_each(|(i, p)| assert!(sim.set_point(*i, *p)));
    (0..frames).for_each(|_| _ = sim.step(1.0 / 32.0));
    (0..sim.particles().len()).map(|i| sim.particles().vector(Attribute::POSITION, i)).collect()
}

fn near(a: &[[f32; 3]], b: &[[f64; 3]]) {
    let close = |(a, b): (&[f32; 3], &[f64; 3])| a.iter().zip(b).all(|(a, b)| (f64::from(*a) - b).abs() < 1e-3);
    assert!(a.len() == b.len() && a.iter().zip(b).all(close), "{a:?} is not {b:?}");
}

fn enabled(s: &Session) -> Vec<(String, bool)> {
    s.doc().lists.into_iter().find(|l| l.list == "m_Initializers").unwrap().parts.into_iter().map(|p| (p.class, p.enabled)).collect()
}

/// `hat` with places all over a ball.
fn wide() -> ParticleFile {
    let mut f = hat();
    let mut o = f.function_mut(List::Initializers, 0).unwrap();
    o.set("m_fRadiusMax", &Value::FloatInput(s2_particle::typed::FloatInput::literal(90.0))).unwrap();
    f
}

#[test]
fn each_particle_starts_at_its_place() {
    let mut s = session_of(&wide(), Starts::ByGame);
    assert_eq!(s.doc().places, view(None, vec![0]));
    put(&mut s, &to(&THREE));
    assert_eq!(s.doc().places, view(Some(to(&THREE)), vec![]));
    let on = |c: &str, on| (c.to_owned(), on);
    assert_eq!(enabled(&s), [on(SPHERE, true), on(OFFSET, true), on(SPHERE, false), on("C_INIT_RandomColor", true)]);
    // As many come as there are places.
    near(&born(&s, &[], 2), &THREE);
    // A quarter turn to the left: forward is y then.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let turned = ControlPoint::at([100.0, 0.0, 5.0]).turned([0.0, 0.0, half, half]);
    near(&born(&s, &[(0, turned)], 2), &THREE.map(|[x, y, z]| [100.0 - y, x, 5.0 + z]));
    let start = s.start().clone();
    s.undo().unwrap();
    assert_eq!(s.bytes(), &start);
}

#[test]
fn a_stream_starts_over_or_stays_on_the_last() {
    let mut f = file(&[(List::Emitters, "C_OP_ContinuousEmitter"), (List::Initializers, SPHERE)], &[]);
    let rate = Value::FloatInput(s2_particle::typed::FloatInput::literal(32.0));
    f.function_mut(List::Emitters, 0).unwrap().set("m_flEmitRate", &rate).unwrap();
    for again in [false, true] {
        let mut s = session_of(&f, Starts::ByGame);
        put(&mut s, &Places { again, ..to(&THREE) });
        assert_eq!(s.doc().places.fixed, Some(Places { again, ..to(&THREE) }));
        let b = born(&s, &[], 12);
        assert!(b.len() > 7, "{}", b.len());
        let of = |i: usize| THREE[if again { i % 3 } else { i.min(2) }];
        near(&b, &(0..b.len()).map(of).collect::<Vec<_>>());
    }
}

#[test]
fn places_move_come_and_go_in_the_same_parts() {
    let mut s = session_of(&wide(), Starts::ByGame);
    put(&mut s, &to(&THREE));
    let emitter = part(List::Emitters, 0, "C_OP_InstantaneousEmitter");
    let twelve = set(emitter, &["m_nParticlesToEmit"], Field::FloatInput(FloatIn::literal(12.0)));
    s.apply("amount", vec![twelve], &files()).unwrap();
    let mut p = to(&THREE);
    p.at[1] = [1.0, 2.0, 3.0];
    p.point = 4;
    put(&mut s, &p);
    // The amount the creator set stays while the places only move.
    assert_eq!((enabled(&s).len(), born(&s, &[], 2).len(), s.doc().places.fixed), (4, 12, Some(p.clone())));
    near(&born(&s, &[(4, ControlPoint::at([0.0, 0.0, 9.0]))], 2)[..2], &[[10.0, 0.0, 9.0], [1.0, 2.0, 12.0]]);
    p.at.push([5.0; 3]);
    put(&mut s, &p);
    assert_eq!((enabled(&s).len(), born(&s, &[], 2).len()), (4, 4));
    p.point = 0;
    p.at.truncate(1);
    put(&mut s, &p);
    assert_eq!(s.doc().places.fixed, Some(p.clone()));
    near(&born(&s, &[], 2), &p.at);
    // All on one spot are still as many.
    for at in [vec![[4.0, 0.0, 0.0]; 5], vec![[0.0; 3]; 2], vec![[0.0; 3]]] {
        put(&mut s, &to(&at));
        assert_eq!(s.doc().places.fixed, Some(to(&at)));
        near(&born(&s, &[], 2), &at);
    }
}

#[test]
fn an_effect_may_get_room_for_all_places() {
    let mut s = session();
    s.apply("few", vec![most(2)], &files()).unwrap();
    let at: Vec<[f64; 3]> = (0..MOST_PLACES).map(|i| [i as f64, 0.5 * i as f64, -1.0]).collect();
    put(&mut s, &to(&at));
    near(&born(&s, &[], 2), &at);
}

#[test]
fn without_places_the_parts_from_before_come_back() {
    let mut f = wide();
    f.insert_function(List::Initializers, 1, "C_INIT_RingWave").unwrap();
    f.insert_function(List::Initializers, 2, "C_INIT_PositionOffset").unwrap();
    f.function_mut(List::Initializers, 1).unwrap().set("m_bDisableOperator", &Value::Bool(true)).unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    let before = enabled(&s);
    assert_eq!(s.doc().places.others, [0, 2]);
    put(&mut s, &to(&THREE));
    let ops = s.unplace().unwrap();
    s.apply("away", ops, &files()).unwrap();
    // One the file had turned off stays off.
    assert_eq!((enabled(&s), s.doc().places.fixed), (before, None));
    assert_eq!(
        s.unplace().unwrap_err().said,
        "The places were not taken away. The effect is no longer as this page shows it. Open it again and repeat the change."
    );
    // Where nothing else places them they stay at the point.
    let mut s = session_of(&file(&[(List::Emitters, "C_OP_InstantaneousEmitter")], &[]), Starts::ByGame);
    put(&mut s, &to(&THREE));
    let ops = s.unplace().unwrap();
    s.apply("away", ops, &files()).unwrap();
    assert_eq!(enabled(&s), [(SPHERE.to_owned(), true)]);
}

#[test]
fn another_part_that_places_them_is_told_and_turned_off() {
    let mut s = session();
    put(&mut s, &to(&THREE));
    let ring = s.addable(List::Initializers).into_iter().find(|p| p.class == "C_INIT_RingWave").unwrap().part;
    s.apply("ring", vec![Op::Insert { list: List::Initializers, index: 9, part: ring }], &files()).unwrap();
    assert_eq!(s.doc().places, view(Some(to(&THREE)), vec![4]));
    put(&mut s, &to(&THREE));
    assert!(s.doc().places.others.is_empty());
    near(&born(&s, &[], 2), &THREE);
}

#[test]
fn a_part_that_moves_them_off_later_is_told() {
    let ops = ["C_OP_BasicMovement", "C_OP_MaintainSequentialPath", "C_OP_FadeOutSimple"].map(|c| (List::Operators, c));
    let mut s = session_of(&file(&[&[(List::Emitters, "C_OP_InstantaneousEmitter")], &ops[..]].concat(), &[]), Starts::ByGame);
    put(&mut s, &to(&THREE));
    assert_eq!(s.doc().places.movers, [1]);
    let target = On::Part { list: List::Operators, index: 1, class: "C_OP_MaintainSequentialPath".into() };
    s.apply("off", vec![Op::Turn { target, enabled: false }], &files()).unwrap();
    assert!(s.doc().places.movers.is_empty());
    near(&born(&s, &[], 9), &THREE);
}

#[test]
fn a_speed_that_goes_with_a_part_is_told() {
    let mut f = wide();
    f.function_mut(List::Initializers, 0).unwrap().set("m_fSpeedMax", &Value::FloatInput(s2_particle::typed::FloatInput::literal(50.0))).unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    assert_eq!(s.doc().places.fast, [0]);
    put(&mut s, &to(&THREE));
    let now = s.doc().places;
    assert_eq!((now.others, now.fast), (vec![], vec![2]), "it is off now");
    let ops = s.unplace().unwrap();
    s.apply("away", ops, &files()).unwrap();
    assert_eq!(s.doc().places.fast, [0]);
}

#[test]
fn what_carries_particles_along_keeps_them_on_their_places() {
    for class in ["C_OP_PositionLock", "C_OP_LockToBone"] {
        let parts = [(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Operators, "C_OP_BasicMovement"), (List::Operators, class)];
        let mut s = session_of(&file(&parts, &[]), Starts::ByGame);
        put(&mut s, &to(&THREE));
        assert!(s.doc().places.movers.is_empty(), "{class}");
        near(&born(&s, &[], 9), &THREE);
    }
}

/// 1801E55C0: puts each particle at the point plus an attribute. The simulator does not play it, so only its name is checked.
#[test]
fn a_rigid_attachment_is_named_as_a_mover() {
    let parts = [(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Operators, "C_OP_MovementRigidAttachToCP")];
    let mut s = session_of(&file(&parts, &[]), Starts::ByGame);
    put(&mut s, &to(&THREE));
    assert_eq!(s.doc().places.movers, [0]);
}

#[test]
fn a_random_count_comes_back_whole() {
    let mut f = wide();
    number(&mut f, List::Emitters, 0, "m_nParticlesToEmit", 7.0);
    let random = FloatIn {
        source: Source::Random { min: 2.0, max: 4.0, mode: Choice::Name("PF_RANDOM_MODE_CONSTANT".into()), seed: -1, sign_flip: false },
        map: Map::Direct,
    };
    let count = set(part(List::Emitters, 0, "C_OP_InstantaneousEmitter"), &["m_nParticlesToEmit"], Field::FloatInput(random));
    let mut start = session_of(&f, Starts::ByGame);
    start.apply("random", vec![count], &files()).unwrap();
    let mut s = Session::open(PATH, start.bytes().clone(), Starts::ByGame).unwrap();
    put(&mut s, &to(&THREE));
    away(&mut s);
    assert!(!s.is_changed());
}

#[test]
fn a_change_inside_a_count_of_a_rare_kind_counts() {
    use s2_particle::typed::{EnumValue, FloatInput, FloatMap, FloatSource};
    let rare = |kind, name| EnumValue::named(kind, name).unwrap();
    let source = FloatSource::Other(rare("ParticleFloatType_t", "PF_TYPE_CONTROL_POINT_IS_SET"));
    let map = FloatMap::Other(rare("ParticleFloatMapType_t", "PF_MAP_TYPE_INVALID"));
    let by_source = (FloatInput { source, map: FloatMap::Direct }, "m_nControlPoint", Field::Int { value: 7 });
    let by_map = (FloatInput { source: FloatSource::Literal(2.0), map }, "m_flMultFactor", Field::Float { value: 7.0 });
    for (count, member, value) in [by_source, by_map] {
        let mut f = wide();
        f.function_mut(List::Emitters, 0).unwrap().set("m_nParticlesToEmit", &Value::FloatInput(count)).unwrap();
        let mut s = session_of(&f, Starts::ByGame);
        let inside = set(part(List::Emitters, 0, "C_OP_InstantaneousEmitter"), &["m_nParticlesToEmit", member], value);
        s.apply("inside", vec![inside], &files()).unwrap();
        assert!(s.is_changed() && s.changes().len() == 1, "{member}");
    }
}

#[test]
fn where_places_may_not_hold_is_told() {
    const LOOK: &str = "C_INIT_StatusEffectCitadel";
    let mut f = wide();
    f.insert_function(List::Initializers, 1, LOOK).unwrap();
    f.definition_mut().unwrap().set("m_nInitialParticles", &Value::Int(2)).unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    let p = s.doc().places;
    assert!(p.is_look && p.at_once == 2);
    s.apply("off", vec![Op::Turn { target: part(List::Initializers, 1, LOOK), enabled: false }], &files()).unwrap();
    assert!(!s.doc().places.is_look);
}

#[test]
fn back_at_the_start_nothing_counts_as_changed() {
    let mut s = session_of(&wide(), Starts::ByGame);
    let turn = |enabled| Op::Turn { target: part(List::Initializers, 0, SPHERE), enabled };
    put(&mut s, &to(&THREE));
    assert!(s.is_changed() && !s.changes().is_empty());
    let p = s.plan("away", s.unplace().unwrap(), &files()).unwrap();
    assert!(p.is_change() && p.is_back() && p.count() == 0);
    s.commit(p);
    assert!(!s.is_changed() && s.changes().is_empty() && s.saved().is_empty());
    // The steps are still there to go through.
    s.undo().unwrap();
    assert_eq!(s.doc().places.fixed, Some(to(&THREE)));
    s.redo().unwrap();
    assert!(!s.is_changed());
    s.apply("off", vec![turn(false)], &files()).unwrap();
    assert!(s.is_changed());
    s.apply("on", vec![turn(true)], &files()).unwrap();
    assert!(!s.is_changed());
    // Another change stays one.
    s.apply("most", vec![most(50)], &files()).unwrap();
    put(&mut s, &to(&THREE));
    away(&mut s);
    assert!(s.is_changed() && !s.saved().is_empty());
}

#[test]
fn all_that_moves_particles_off_their_places_is_named() {
    for class in ["C_OP_MovementRotateParticleAroundAxis", "C_OP_PinParticleToCP", "C_OP_SetToCP", "C_OP_MovementMaintainOffset"] {
        let mut s = session_of(&file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Operators, class)], &[]), Starts::ByGame);
        put(&mut s, &to(&THREE));
        assert_eq!(s.doc().places.movers, [0], "{class}");
    }
    let mut f = wide();
    f.insert_function(List::Initializers, 1, "C_INIT_PositionWarpScalar").unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    assert_eq!(s.doc().places.others, [0, 1]);
    put(&mut s, &to(&THREE));
    near(&born(&s, &[], 2), &THREE);
}

#[test]
fn the_number_of_particles_comes_back() {
    let mut f = wide();
    number(&mut f, List::Emitters, 0, "m_nParticlesToEmit", 100.0);
    f.definition_mut().unwrap().set("m_nMaxParticles", &Value::Int(2)).unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    put(&mut s, &to(&THREE));
    put(&mut s, &to(&THREE[..2]));
    put(&mut s, &to(&THREE));
    assert_eq!(born(&s, &[], 2).len(), 3);
    away(&mut s);
    as_it_was(&s, &f);
    // One the creator chose since then stays.
    put(&mut s, &to(&THREE));
    let twelve = set(part(List::Emitters, 0, "C_OP_InstantaneousEmitter"), &["m_nParticlesToEmit"], Field::FloatInput(FloatIn::literal(12.0)));
    s.apply("amount", vec![twelve, most(50)], &files()).unwrap();
    away(&mut s);
    assert_eq!(born(&s, &[], 2).len(), 12);
}

#[test]
fn only_what_was_turned_off_for_the_places_comes_back() {
    let mut f = wide();
    f.insert_function(List::Initializers, 1, "C_INIT_RingWave").unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    let ring = s.addable(List::Initializers).into_iter().find(|p| p.class == "C_INIT_RingWave").unwrap().part;
    let off = Op::Turn { target: part(List::Initializers, 1, "C_INIT_RingWave"), enabled: false };
    s.apply("by hand", vec![off], &files()).unwrap();
    s.apply("ring", vec![Op::Insert { list: List::Initializers, index: 9, part: ring }], &files()).unwrap();
    let before = enabled(&s);
    put(&mut s, &to(&THREE));
    // Parts may change their places meanwhile.
    s.apply("move", vec![Op::Move { target: part(List::Initializers, 2, SPHERE), to: 5 }], &files()).unwrap();
    away(&mut s);
    let mut now = enabled(&s);
    let sphere = now.remove(now.iter().position(|p| p.0 == SPHERE).unwrap());
    now.insert(0, sphere);
    assert_eq!(now, before);
}

#[test]
fn places_a_file_came_with_are_told_from_new_ones() {
    let mut s = session_of(&wide(), Starts::ByGame);
    put(&mut s, &to(&THREE));
    let mut packed = Session::open(PATH, s.bytes().clone(), Starts::ByGame).unwrap();
    let now = packed.doc().places;
    assert!(now.is_from_file && now.fixed == Some(to(&THREE)));
    put(&mut packed, &to(&THREE[..2]));
    assert!(packed.doc().places.is_from_file, "still nobody knows what was there before");
    away(&mut packed);
    // They start on the point, and what spread them stays off.
    near(&born(&packed, &[], 2), &[[0.0; 3]; 2]);
    let saved = s.saved();
    let resumed = Session::resume(PATH, s.start().clone(), s.bytes().clone(), Starts::ByGame, &saved).unwrap();
    assert!(!resumed.doc().places.is_from_file);
}

/// 18001A485: below version 6 an initializer that sets nothing new is skipped, unless it stands at the limit or after it.
#[test]
fn an_old_effect_heeds_the_places_and_nothing_else_changes() {
    for limit in [None, Some(-1), Some(0), Some(1), Some(4), Some(9)] {
        let mut f = wide();
        f.insert_function(List::Initializers, 2, "C_INIT_InitFloat").unwrap();
        f.insert_function(List::Initializers, 3, "C_INIT_InitFloat").unwrap();
        for (i, v) in [(2, 5.0), (3, 7.0)] {
            f.function_mut(List::Initializers, i).unwrap().set("m_nOutputField", &Value::Int(3)).unwrap();
            number(&mut f, List::Initializers, i, "m_InputValue", v);
        }
        let mut d = f.definition_mut().unwrap();
        d.set("m_nBehaviorVersion", &Value::Int(5)).unwrap();
        if let Some(l) = limit {
            d.set("m_nFirstMultipleOverride_BackwardCompat", &Value::Int(l)).unwrap();
        }
        let mut s = session_of(&f, Starts::ByGame);
        let before = radius(&s);
        put(&mut s, &to(&THREE));
        assert_eq!(s.doc().places.fixed, Some(to(&THREE)), "{limit:?}");
        near(&born(&s, &[], 2), &THREE);
        assert_eq!(radius(&s), before, "{limit:?}");
        put(&mut s, &to(&THREE[..2]));
        near(&born(&s, &[], 2), &THREE[..2]);
        away(&mut s);
        as_it_was(&s, &f);
    }
}

fn radius(s: &Session) -> f32 {
    let program = Program::build(s.file()).unwrap();
    let mut sim = Sim::new(Arc::new(program), Arc::new(Tables::substitute()), Options::seeded(7)).unwrap();
    (0..2).for_each(|_| _ = sim.step(1.0 / 32.0));
    sim.particles().float(Attribute::RADIUS, 0)
}

#[test]
fn a_shift_of_all_particles_is_no_place() {
    let mut f = wide();
    f.insert_function(List::Initializers, 1, OFFSET).unwrap();
    f.function_mut(List::Initializers, 1).unwrap().set("m_bLocalCoords", &Value::Bool(true)).unwrap();
    assert_eq!(session_of(&f, Starts::ByGame).doc().places.fixed, None);
}

#[test]
fn places_go_through_a_save_and_onto_a_new_version() {
    let mut s = session_of(&wide(), Starts::ByGame);
    put(&mut s, &to(&THREE));
    put(&mut s, &to(&THREE[..2]));
    let saved: Saved = serde_json::from_str(&serde_json::to_string(&s.saved()).unwrap()).unwrap();
    let back = Session::resume(PATH, s.start().clone(), s.bytes().clone(), Starts::ByGame, &saved).unwrap();
    assert_eq!(back.doc().places.fixed, Some(to(&THREE[..2])));
    let mut new = wide();
    new.insert_function(List::Operators, 0, "C_OP_FadeOutSimple").unwrap();
    let (on, lost) = Session::replay(PATH, s.start(), new.write().unwrap().into(), Starts::ByGame, saved, &files()).unwrap();
    assert!(lost.is_empty(), "{lost:?}");
    assert_eq!((on.doc().places.fixed, classes(&on, List::Operators).len()), (Some(to(&THREE[..2])), 2));
    near(&born(&on, &[], 2), &THREE[..2]);
}

#[test]
fn what_no_place_can_be_is_refused() {
    let s = session();
    let said = |p: Places| s.place(&p).unwrap_err().said;
    for n in [0, MOST_PLACES + 1] {
        assert_eq!(said(to(&vec![[0.0; 3]; n])), "The places were not changed. There can be 1 to 30 of them.");
    }
    for v in [1e300, f64::NAN] {
        assert_eq!(said(to(&[[0.0, v, 0.0]])), "The places were not changed. The game cannot hold such a large number.");
    }
    let mut s = session();
    let ops = s.place(&Places { point: 64, ..to(&THREE) }).unwrap();
    let e = s.apply("places", ops, &files()).unwrap_err();
    assert!(e.said.contains("The game has control points 0 to 63.") && !s.is_changed(), "{}", e.said);
}
