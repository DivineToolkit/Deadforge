use std::collections::BTreeMap;

use s2_particle::typed::{FloatInput, FloatMap, FloatSource, TransformInput};

use super::*;

const LEAD: &str = "Not added.";
const FROM: &str = "particles/theirs.vpcf_c";
const BELOW: &str = "particles/below.vpcf_c";
const HOST: &str = "particles/hat.vpcf_c";

fn point(f: &mut ParticleFile, list: List, index: usize, point: i64) {
    f.function_mut(list, index).unwrap().set("m_TransformInput", &Value::Transform(TransformInput::control_point(point).unwrap())).unwrap();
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
    host.insert_function(List::PreEmission, 0, "C_OP_SetSingleControlPointPosition").unwrap().set("m_nCP1", &Value::Int(3)).unwrap();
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
    let p = Branch::read(FROM, &m, LEAD).unwrap().plan(&host, Some("particles/source.vpcf_c"), &m, LEAD).unwrap();
    assert_eq!(p.files, [FROM, BELOW]);
    assert_eq!((p.delay, p.end_cap, p.draws_nothing), (0.5, true, true));
    let needs: Vec<_> = p.needs.iter().map(|n| (n.point, n.is_value, n.host, n.others.clone())).collect();
    assert_eq!(needs, [(5, false, None, vec![0, 3, 9]), (7, false, None, vec![0, 3, 9])]);
    assert_eq!(p.needs[0].best, Fix::Fixed { value: [0.0; 3] }, "at the effect");
    // What the host has under the same number needs nothing.
    let below_nine = Host { path: SMOKE, root: HOST };
    let b = Branch::read(HOST, &m, LEAD).unwrap();
    let n = &b.plan(&below_nine, None, &m, LEAD).unwrap().needs;
    assert_eq!((n[0].point, n[0].host, n[0].best), (9, Some(Has::Given), Fix::Same));
}

#[test]
fn numbers_take_no_place() {
    let mut m = theirs();
    let mut f = file(&[(List::Emitters, "C_OP_ContinuousEmitter")], &[]);
    let from = FloatInput { source: FloatSource::ControlPoint { control_point: 9, component: 0 }, map: FloatMap::Direct };
    f.function_mut(List::Emitters, 0).unwrap().set("m_flEmissionDuration", &Value::FloatInput(from)).unwrap();
    m.0.insert(FROM.into(), f.write().unwrap());
    let n = Branch::read(FROM, &m, LEAD).unwrap().plan(&Host { path: HOST, root: HOST }, None, &m, LEAD).unwrap().needs.remove(0);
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
    let plan = Branch::read(top, &m, LEAD).unwrap().plan(&host, None, &m, LEAD).unwrap();
    assert_eq!(plan.needs.iter().map(|n| (n.point, n.host)).collect::<Vec<_>>(), [(3, Some(Has::Set))]);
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
