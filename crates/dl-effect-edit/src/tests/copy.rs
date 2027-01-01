use std::collections::BTreeMap;

use s2_particle::typed::{EnumValue, FloatInput, FloatMap, FloatSource, TransformInput};

use super::*;

const LEAD: &str = "Not added.";
const FROM: &str = "particles/theirs.vpcf_c";
const BELOW: &str = "particles/below.vpcf_c";
const HOST: &str = "particles/hat.vpcf_c";

fn point(f: &mut ParticleFile, list: List, index: usize, point: i64) {
    f.function_mut(list, index).unwrap().set("m_TransformInput", &Value::Transform(TransformInput::control_point(point).unwrap())).unwrap();
}

fn at(point: i64) -> TransformInput {
    TransformInput::control_point(point).unwrap()
}

/// Writes numbers to a point.
fn writes(f: &mut ParticleFile, point: i64, seen_from: TransformInput) {
    let mut o = f.insert_function(List::PreEmission, 0, "C_OP_SetSingleControlPointPosition").unwrap();
    o.set("m_nCP1", &Value::Int(point)).unwrap();
    o.set("m_transformInput", &Value::Transform(seen_from)).unwrap();
}

/// Holds particles at point 5; `below` it at point 7. The host sets 3 and reads 9.
fn theirs() -> Memory {
    let lock = |p: i64, children: &[&str]| {
        let mut f = file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Operators, "C_OP_PositionLock")], children);
        point(&mut f, List::Operators, 0, p);
        f
    };
    let mut m = files();
    let mut host = lock(9, &[]);
    writes(&mut host, 3, crate::copy::from_nothing().unwrap());
    let mut source = file(&[], &["particles/theirs.vpcf"]);
    source.child_mut(0).unwrap().set("m_flDelay", &Value::Float(0.5)).unwrap();
    source.child_mut(0).unwrap().set("m_bEndCap", &Value::Bool(true)).unwrap();
    // One file started twice.
    let all = [(HOST, host), (FROM, lock(5, &["particles/below.vpcf", "particles/below.vpcf"])), (BELOW, lock(7, &[])), ("particles/source.vpcf_c", source)];
    m.0.extend(all.map(|(p, f)| (p.to_owned(), f.write().unwrap())));
    m
}

fn names(b: &Branch) -> BTreeMap<String, String> {
    b.paths().map(|p| (p.to_owned(), p.replace("particles/", "particles/deadforge/"))).collect()
}

fn made(m: &Memory, fixes: &[PointFix]) -> Vec<(String, ParticleFile)> {
    let b = Branch::read(FROM, m, LEAD).unwrap();
    let all = b.copies(&names(&b), fixes, HOST, m, LEAD).unwrap();
    all.into_iter().map(|(p, b)| (p, ParticleFile::read(&b).unwrap())).collect()
}

fn reads(f: &ParticleFile) -> Vec<i64> {
    let mut all: Vec<i64> = f.system().points().unwrap().iter().filter(|u| u.function().is_some_and(|(l, _)| l == List::Operators)).map(|u| u.point).collect();
    all.dedup();
    all
}

#[test]
fn a_plan_says_what_comes_along_and_what_is_needed() {
    let m = theirs();
    let host = Host { path: HOST, root: HOST };
    let p = Branch::read(FROM, &m, LEAD).unwrap().plan(&host, &[vec!["particles/source.vpcf_c".to_owned()]], &m, LEAD).unwrap();
    assert_eq!(p.files, [FROM, BELOW]);
    assert_eq!((p.delay, p.end_cap, p.draws_nothing), (0.5, true, true));
    let needs: Vec<_> = p.needs.iter().map(|n| (n.point, n.is_value, n.host, n.others.clone())).collect();
    assert_eq!(needs, [(5, false, None, vec![0, 3, 9]), (7, false, None, vec![0, 3, 9])]);
    assert_eq!(p.needs[0].best, Fix::Fixed { value: [0.0; 3] }, "at the effect");
    // What the host has under the same number needs nothing.
    let below_nine = Host { path: SMOKE, root: HOST };
    let b = Branch::read(HOST, &m, LEAD).unwrap();
    let n = &b.plan(&below_nine, &[], &m, LEAD).unwrap().needs;
    assert_eq!((n[0].point, n[0].host, n[0].best), (9, Some(Has::Given), Fix::Same));
}

#[test]
fn a_copy_that_cannot_be_read_as_a_whole_is_not_said_to_end() {
    let m = theirs();
    let host = Host { path: HOST, root: HOST };
    // Its file was another one when it was taken: one that hands over to an effect that is not there.
    let mut before = theirs();
    change(&mut before, FROM, |f| f.definition_mut().unwrap().set("m_hReferenceReplacement", &Value::Resource("particles/gone.vpcf".into())).unwrap());
    let p = Branch::read(FROM, &before, LEAD).unwrap().plan(&host, &[], &m, LEAD).unwrap();
    assert_eq!((p.ends, p.lasts, p.end), (None, true, None));
    let fault = p.end_fault.unwrap();
    assert_eq!(fault.said, "No end could be made for it. The copy cannot be read as a whole.");
    assert!(fault.detail.is_some());
}

#[test]
fn numbers_take_no_place() {
    let mut m = theirs();
    let mut f = file(&[(List::Emitters, "C_OP_ContinuousEmitter")], &[]);
    let from = FloatInput { source: FloatSource::ControlPoint { control_point: 9, component: 0 }, map: FloatMap::Direct };
    f.function_mut(List::Emitters, 0).unwrap().set("m_flEmissionDuration", &Value::FloatInput(from)).unwrap();
    m.0.insert(FROM.into(), f.write().unwrap());
    let n = Branch::read(FROM, &m, LEAD).unwrap().plan(&Host { path: HOST, root: HOST }, &[], &m, LEAD).unwrap().needs.remove(0);
    // The host has a place at 9, and may have either at 3.
    assert_eq!((n.point, n.is_value, n.host, n.others), (9, true, None, vec![3]));
    assert_eq!((n.best, n.by), (Fix::Fixed { value: [1.0; 3] }, vec![("C_OP_ContinuousEmitter".into(), "m_flEmissionDuration".into())]));
}

#[test]
fn copies_name_each_other_and_take_the_new_points() {
    let m = theirs();
    let all = made(&m, &[PointFix { point: 5, fix: Fix::Renumber { to: 3 } }, PointFix { point: 7, fix: Fix::Fixed { value: [1.0, 2.0, 3.0] } }]);
    let [(top, first), (_, below)] = all.as_slice() else { panic!("{}", all.len()) };
    assert_eq!(top, "particles/deadforge/theirs.vpcf_c");
    let children: Vec<String> = first.system().children().iter().map(|c| c.name().unwrap().to_owned()).collect();
    assert_eq!(children, ["particles/deadforge/below.vpcf"; 2]);
    assert_eq!((reads(first), reads(below)), (vec![3], vec![7]));
    let set = first.system().functions(List::PreEmission);
    assert_eq!(set.len(), 1);
    // Nothing of point 7 is open any more.
    let mut m = m;
    m.0.extend(all.iter().map(|(p, f)| (p.clone(), f.write().unwrap())));
    let host = Host { path: HOST, root: HOST };
    let plan = Branch::read(top, &m, LEAD).unwrap().plan(&host, &[], &m, LEAD).unwrap();
    assert_eq!(plan.needs.iter().map(|n| (n.point, n.host)).collect::<Vec<_>>(), [(3, Some(Has::Set))]);
}

#[test]
fn a_fixed_number_is_the_same_wherever_the_effect_is() {
    use s2_particle_sim::{ControlPoint, Options, Sim};
    let mut m = theirs();
    change(&mut m, FROM, |f| {
        let from = FloatInput { source: FloatSource::ControlPoint { control_point: 9, component: 0 }, map: FloatMap::Direct };
        *f = file(&[(List::Emitters, "C_OP_ContinuousEmitter")], &[]);
        f.function_mut(List::Emitters, 0).unwrap().set("m_flEmissionDuration", &Value::FloatInput(from)).unwrap();
    });
    let f = made(&m, &[PointFix { point: 9, fix: Fix::Fixed { value: [200.0, 5.0, 0.0] } }]).remove(0).1;
    let mut sim = Sim::new(s2_particle_sim::Program::build(&f).unwrap().into(), s2_particle_sim::Tables::substitute().into(), Options::seeded(1)).unwrap();
    sim.set_point(0, ControlPoint { position: [900.0, 80.0, 7.0], forward: [0.0, 1.0, 0.0], left: [-1.0, 0.0, 0.0], up: [0.0, 0.0, 1.0] });
    sim.step(0.1);
    assert_eq!(sim.points().get(9).position, [200.0, 5.0, 0.0]);
}

#[test]
fn a_new_child_stays_out_of_what_the_host_steers() {
    let mut m = theirs();
    let steer = |m: &mut Memory| {
        let mut host = ParticleFile::read(&m.0[HOST]).unwrap();
        host.insert_function(List::PreEmission, 0, "C_OP_SetControlPointsToModelParticles").ok();
        host.insert_function(List::Operators, 0, "C_OP_SetPerChildControlPoint").unwrap();
        m.0.insert(HOST.into(), host.write().unwrap());
    };
    let group = |m: &Memory| made(m, &[])[0].1.system().get("m_nGroupID").and_then(|n| n.as_i64());
    assert_eq!(group(&m), None);
    steer(&mut m);
    assert_eq!(group(&m), Some(1));
}

#[test]
fn a_renumbering_that_cannot_be_is_refused() {
    let m = theirs();
    let b = Branch::read(FROM, &m, LEAD).unwrap();
    let to = |point, to| b.copies(&names(&b), &[PointFix { point, fix: Fix::Renumber { to } }], HOST, &m, LEAD);
    assert!(to(5, 64).unwrap_err().said.starts_with("Not added. The game has control points 0 to 63"));
    assert!(Branch::read("particles/gone.vpcf_c", &m, LEAD).is_err());
}

/// The file holds these places for points when it plays alone.
fn starts_at(f: &mut ParticleFile, all: &[(i64, [f64; 3])]) {
    let mut d = f.definition_mut().unwrap();
    let mut c = d.add_item("m_controlPointConfigurations", 99).unwrap();
    for (point, at) in all {
        let mut one = c.add_item("m_drivers", 99).unwrap();
        one.set("m_iControlPoint", &Value::Int(*point)).unwrap();
        one.set("m_iAttachType", &Value::Enum(EnumValue::named("ParticleAttachment_t", "PATTACH_WORLDORIGIN").unwrap())).unwrap();
        one.set("m_vecOffset", &Value::Vector(*at)).unwrap();
    }
}

fn plan(m: &Memory) -> CopyPlan {
    Branch::read(FROM, m, LEAD).unwrap().plan(&Host { path: HOST, root: HOST }, &[], m, LEAD).unwrap()
}

fn change(m: &mut Memory, path: &str, by: impl Fn(&mut ParticleFile)) {
    let mut f = ParticleFile::read(&m.0[path]).unwrap();
    by(&mut f);
    m.0.insert(path.into(), f.write().unwrap());
}

/// A beam from one point to another.
fn beam(from: i64, to: i64) -> ParticleFile {
    let mut f = file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Operators, "C_OP_MaintainSequentialPath")], &[]);
    let mut o = f.function_mut(List::Operators, 0).unwrap();
    let mut path = o.object("m_PathParams").unwrap();
    path.set("m_nStartControlPointNumber", &Value::Int(from)).unwrap();
    path.set("m_nEndControlPointNumber", &Value::Int(to)).unwrap();
    f
}

/// The proposed places of a beam from `from` to `to`, by the start values of its own file and of what starts it.
fn beam_ends(from: i64, to: i64, own: &[(i64, [f64; 3])], above: &[(i64, [f64; 3])]) -> Vec<(i64, [f64; 3], Vec<i64>)> {
    const ABOVE: &str = "particles/source.vpcf_c";
    let mut m = theirs();
    let mut f = beam(from, to);
    starts_at(&mut f, own);
    m.0.insert(FROM.into(), f.write().unwrap());
    let mut f = file(&[], &["particles/theirs.vpcf"]);
    starts_at(&mut f, above);
    m.0.insert(ABOVE.into(), f.write().unwrap());
    let plan = Branch::read(FROM, &m, LEAD).unwrap().plan(&Host { path: HOST, root: HOST }, &[vec![ABOVE.to_owned()]], &m, LEAD).unwrap();
    plan.needs.into_iter().map(|n| (n.point, n.fixed.unwrap(), n.ends)).collect()
}

fn along(x: f64) -> [f64; 3] {
    [x, 0.0, 0.0]
}

#[test]
fn the_far_end_of_a_beam_stays_where_its_file_has_it() {
    let own = [(0, [0.0, 0.0, 50.0]), (5, [1000.0, 0.0, 50.0])];
    assert_eq!(beam_ends(0, 5, &own, &[]), [(5, along(1000.0), vec![0])], "as seen from the effect");
    assert_eq!(beam_ends(0, 5, &own, &[(5, along(0.0))]), [(5, along(1000.0), vec![0])]);
    assert_eq!(beam_ends(0, 5, &own, &[(0, along(300.0)), (5, along(0.0))]), [(5, along(-300.0), vec![0])], "the game goes by the top one");
    // Both ends in one place, as many files have it, are no length. What starts it tells more.
    let own = [(0, [1.0; 3]), (5, [0.0; 3])];
    assert_eq!(beam_ends(0, 5, &own, &[]), [(5, [-1.0; 3], vec![0])]);
    assert_eq!(beam_ends(0, 5, &own, &[(0, along(500.0)), (5, along(0.0))]), [(5, along(-500.0), vec![0])]);
    // One place alone is no beam.
    assert!(plan(&theirs()).needs.iter().all(|n| n.ends.is_empty()));
}

#[test]
fn all_that_start_it_tell_and_the_top_one_first() {
    const MID: &str = "particles/source.vpcf_c";
    const TOP: &str = "particles/top.vpcf_c";
    const LONG: &str = "particles/long.vpcf_c";
    let mut m = theirs();
    m.0.insert(FROM.into(), beam(0, 5).write().unwrap());
    let mut mid = file(&[], &["particles/theirs.vpcf"]);
    starts_at(&mut mid, &[(0, along(0.0)), (5, along(0.0))]);
    m.0.insert(MID.into(), mid.write().unwrap());
    let mut top = file(&[], &["particles/source.vpcf"]);
    starts_at(&mut top, &[(0, along(0.0)), (5, along(700.0))]);
    writes(&mut top, 5, at(0));
    m.0.insert(TOP.into(), top.write().unwrap());
    let mut long = file(&[], &["particles/theirs.vpcf"]);
    starts_at(&mut long, &[(0, along(0.0)), (5, along(400.0))]);
    m.0.insert(LONG.into(), long.write().unwrap());
    let need = |ways: &[&[&str]]| {
        let ways: Vec<Vec<String>> = ways.iter().map(|w| w.iter().map(|a| (*a).to_owned()).collect()).collect();
        let n = Branch::read(FROM, &m, LEAD).unwrap().plan(&Host { path: HOST, root: HOST }, &ways, &m, LEAD).unwrap().needs.remove(0);
        (n.fixed.unwrap(), n.was_set)
    };
    assert_eq!(need(&[&[MID]]), ([0.0; 3], false));
    assert_eq!(need(&[&[MID, TOP]]), (along(700.0), true));
    assert_eq!(need(&[&[LONG, TOP]]).0, along(700.0), "the game uses the top one alone");
    assert_eq!(need(&[&[LONG, MID]]).0, along(400.0), "better than no length");
    assert_eq!(need(&[&[MID], &[MID, TOP], &[LONG]]), (along(700.0), false), "another way up knows it");
}

#[test]
fn particles_that_fly_to_a_point_need_a_way_to_go() {
    let mut m = theirs();
    let mut f = file(&[(List::Initializers, "C_INIT_CreateWithinSphereTransform"), (List::Initializers, "C_INIT_MoveBetweenPoints")], &[]);
    f.function_mut(List::Initializers, 1).unwrap().set("m_nEndControlPointNumber", &Value::Int(5)).unwrap();
    m.0.insert(FROM.into(), f.write().unwrap());
    let n = plan(&m).needs.remove(0);
    assert_eq!((n.point, n.ends, n.flies), (5, vec![0], true), "they begin at the effect");
    f.insert_function(List::Renderers, 0, "C_OP_RenderRopes").unwrap();
    m.0.insert(FROM.into(), f.write().unwrap());
    let n = plan(&m).needs.remove(0);
    assert_eq!((n.ends, n.flies), (vec![0], false), "a rope is between them too");
}

#[test]
fn a_beam_between_two_other_points_is_measured_between_them() {
    // A near end is right as it is, when nothing above says otherwise.
    let own = [(0, along(0.0)), (1, along(5.0)), (2, along(500.0))];
    let above = [(0, along(0.0)), (1, along(200.0)), (2, along(900.0))];
    assert_eq!(beam_ends(1, 2, &own, &[]), [(1, along(5.0), vec![2]), (2, along(500.0), vec![1])]);
    assert_eq!(beam_ends(1, 2, &own, &above), [(1, along(200.0), vec![2]), (2, along(900.0), vec![1])]);
    // Together, though far from the effect: both ends come from above, or stay.
    let own = [(0, along(0.0)), (1, along(100.0)), (2, along(100.0))];
    assert_eq!(beam_ends(1, 2, &own, &above), [(1, along(200.0), vec![2]), (2, along(900.0), vec![1])]);
    assert_eq!(beam_ends(1, 2, &own, &own), [(1, along(100.0), vec![2]), (2, along(100.0), vec![1])]);
}

#[test]
fn a_rope_joins_all_places_its_emitter_reads() {
    let mut m = theirs();
    let two = |rope: &str| {
        let mut f = file(
            &[
                (List::Emitters, "C_OP_InstantaneousEmitter"),
                (List::Operators, "C_OP_PositionLock"),
                (List::Operators, "C_OP_PositionLock"),
                (List::Renderers, rope),
            ],
            &[],
        );
        point(&mut f, List::Operators, 0, 5);
        point(&mut f, List::Operators, 1, 6);
        f.write().unwrap()
    };
    let mut ends = |rope: &str| {
        m.0.insert(FROM.into(), two(rope));
        plan(&m).needs.into_iter().map(|n| n.ends).collect::<Vec<_>>()
    };
    assert_eq!(ends("C_OP_RenderRopes"), [[6], [5]]);
    assert!(ends("C_OP_RenderSprites").iter().all(Vec::is_empty));
}

#[test]
fn a_copy_without_an_end_is_told_from_the_effect_it_goes_into() {
    let mut m = theirs();
    let dies = |f: &mut ParticleFile| {
        f.insert_function(List::Operators, 9, "C_OP_Decay").unwrap();
        f.insert_function(List::Renderers, 0, "C_OP_RenderSprites").unwrap();
    };
    let endless = |f: &mut ParticleFile| assert!(f.insert_function(List::Emitters, 0, "C_OP_ContinuousEmitter").is_ok());
    let end = |m: &Memory| {
        let p = plan(m);
        (p.host_ends.is_some(), p.lasts, p.end.map(|e| e.way))
    };
    // Nothing kills what either gives.
    assert_eq!(end(&m), (false, true, Some(Way::Clear)));
    [HOST, FROM, BELOW].iter().for_each(|p| change(&mut m, p, dies));
    assert_eq!(end(&m), (true, false, None));
    assert!(plan(&m).ends.is_some_and(|s| s > 0.0));
    change(&mut m, BELOW, endless);
    assert_eq!(end(&m), (true, true, Some(Way::Fade)));
    let p = plan(&m);
    assert_eq!((p.end.map(|e| e.seconds), p.ends), (p.host_ends, None));
    change(&mut m, HOST, endless);
    assert_eq!(end(&m), (false, true, Some(Way::Fade)));
}

#[test]
fn an_effect_that_shows_nothing_gives_a_copy_no_end() {
    let mut m = theirs();
    change(&mut m, FROM, |f| assert!(f.insert_function(List::Emitters, 0, "C_OP_ContinuousEmitter").is_ok()));
    // Without parts, waiting for something the game gives, and with particles that nothing draws.
    let decay = (List::Operators, "C_OP_Decay");
    for host in [file(&[], &[]), file(&[(List::Renderers, "C_OP_RenderSprites")], &[]), file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), decay], &[])] {
        m.0.insert(HOST.into(), host.write().unwrap());
        let p = plan(&m);
        assert_eq!((p.host_known, p.host_ends, p.lasts), (false, None, true));
    }
}

#[test]
fn an_emitter_that_nothing_ends_is_told() {
    let mut m = theirs();
    // It gives a last particle when it is stopped, which nothing kills.
    change(&mut m, FROM, |f| {
        *f = file(&[(List::Emitters, "C_OP_ContinuousEmitter")], &[]);
        f.function_mut(List::Emitters, 0).unwrap().set("m_bForceEmitOnLastUpdate", &Value::Bool(true)).unwrap();
    });
    let p = plan(&m);
    assert_eq!((p.lasts, p.end), (true, None));
}

#[test]
fn an_end_is_a_change_like_any_other() {
    let mut s = session();
    let before = s.bytes().clone();
    s.apply("end", vec![End { seconds: 1.5, way: Way::Fade }.op().unwrap()], &files()).unwrap();
    assert!((s.saved().by_hand(), s.saved().listed()) == (0, 1));
    let f = ParticleFile::read(s.bytes()).unwrap();
    assert_eq!(f.system().functions(List::PreEmission).len(), 1);
    s.undo().unwrap();
    assert!(same_effect(s.bytes(), &before));
}

#[test]
fn a_point_the_host_sets_counts_only_for_what_it_holds() {
    let mut m = theirs();
    let of = |m: &Memory| {
        let n = plan(m).needs.remove(0);
        (n.point, n.host, n.clash, n.others)
    };
    // The place wanted is a number in the new effect.
    change(&mut m, HOST, |f| {
        f.insert_function(List::PreEmission, 0, "C_OP_SetControlPointToVectorExpression").unwrap().set("m_nOutputCP", &Value::Int(5)).unwrap()
    });
    assert_eq!(of(&m), (5, None, true, vec![0, 3, 9]));
    // What the effect reads as a place is one, though it is written as numbers.
    change(&mut m, FROM, |f| {
        let from = FloatInput { source: FloatSource::ControlPoint { control_point: 3, component: 0 }, map: FloatMap::Direct };
        *f = file(&[(List::Emitters, "C_OP_ContinuousEmitter")], &[]);
        f.function_mut(List::Emitters, 0).unwrap().set("m_flEmissionDuration", &Value::FloatInput(from)).unwrap();
    });
    assert_eq!(of(&m), (3, Some(Has::Set), false, vec![5]));
    let host = m.0[HOST].clone();
    change(&mut m, HOST, |f| writes(f, 3, at(0)));
    change(&mut m, HOST, |f| f.remove_function(List::PreEmission, 2).unwrap());
    assert_eq!(of(&m), (3, None, true, vec![5]), "seen from the effect it is a place");
    m.0.insert(HOST.into(), host);
    change(&mut m, HOST, |f| {
        f.insert_function(List::Operators, 0, "C_OP_PositionLock").unwrap();
        point(f, List::Operators, 0, 3);
    });
    assert_eq!(of(&m), (3, None, true, vec![5]));
}

#[test]
fn a_point_that_only_a_child_sets_is_not_given() {
    let number = || Value::FloatInput(FloatInput { source: FloatSource::ControlPoint { control_point: 5, component: 0 }, map: FloatMap::Direct });
    let of = |answers: f64, takes_number: bool| {
        let mut m = theirs();
        let mut child = file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Initializers, "C_INIT_InitFloat")], &[]);
        child.function_mut(List::Emitters, 0).unwrap().set("m_flInitFromKilledParentParticles", &Value::Float(answers)).unwrap();
        child.function_mut(List::Initializers, 0).unwrap().set("m_InputValue", &number()).unwrap();
        writes(&mut child, 5, at(0));
        child.function_mut(List::PreEmission, 0).unwrap().set("m_bSetOnce", &Value::Bool(false)).unwrap();
        m.0.insert("particles/child.vpcf_c".into(), child.write().unwrap());
        change(&mut m, HOST, |f| f.add_child(0, "particles/child.vpcf").map(drop).unwrap());
        // One that answers its parent reads the point before it sets it.
        let needs = crate::copy::load(HOST, &m).unwrap().needs();
        assert_eq!(needs.iter().find(|n| n.point == 5).map(|n| n.is_open()), (answers > 0.0).then_some(false));
        if takes_number {
            change(&mut m, FROM, |f| {
                *f = file(&[(List::Emitters, "C_OP_ContinuousEmitter")], &[]);
                f.function_mut(List::Emitters, 0).unwrap().set("m_flEmissionDuration", &number()).unwrap();
            });
        }
        let n = plan(&m).needs.remove(0);
        assert_eq!((n.point, n.is_value), (5, takes_number));
        (n.host, n.clash, matches!(n.best, Fix::Fixed { .. }))
    };
    for (answers, takes_number) in [(0.0, false), (0.0, true), (1.0, false), (1.0, true)] {
        assert_eq!(of(answers, takes_number), (None, false, true), "{answers} {takes_number}");
    }
}
