use std::sync::Arc;

use s2_particle_sim::{Attribute, ControlPoint, Options, Program, Sim, Tables};

use super::*;
use crate::starts::starts;

/// All files the common parts name.
fn with_theirs() -> Memory {
    let mut files = files();
    for s in starts() {
        let f = file(&[], &[]);
        let part = session_of(&f, Starts::ByGame).common(s.list).into_iter().find(|p| p.name == s.title).unwrap();
        let mut one = f;
        one.insert_part(s.list, 0, &part.part.0).unwrap();
        files.0.extend(one.system().references().iter().map(|r| (compiled(r.name), Vec::new())));
    }
    files
}

#[test]
fn common_parts_go_in_with_all_their_values() {
    let (mut s, files) = (session(), with_theirs());
    let mut seen = 0;
    for list in List::ALL {
        let all = s.common(list);
        for p in &all {
            assert!(p.is_common && !p.name.is_empty());
            let fields = s.part_fields(list, &p.part).unwrap();
            let start = starts().into_iter().find(|x| x.title == p.name).unwrap();
            for (name, value) in &start.fields {
                let f = fields.iter().find(|f| f.field == *name).unwrap();
                // What is the game's own value anyway is not stored.
                assert!(matches!(f.state, ValueState::Stored | ValueState::Default), "{}: {name}", p.name);
                assert_eq!(f.value.as_ref(), Some(value), "{}: {name}", p.name);
            }
            s.apply("add", vec![Op::Insert { list, index: 99, part: p.part.clone() }], &files).unwrap_or_else(|e| panic!("{}: {e:?}", p.name));
            s.undo().unwrap();
        }
        seen += all.len();
    }
    assert_eq!(seen, starts().len());
}

#[test]
fn an_empty_effect_gets_a_first_emitter_that_shows_moves_and_ends() {
    let files = with_theirs();
    let mut s = session_of(&file(&[], &[]), Starts::ByGame);
    let ops = s.first_parts().unwrap();
    s.apply("first", ops, &files).unwrap();
    assert!(s.first_parts().unwrap_err().said.contains("parts in it already"));
    let mut all = files;
    all.0.insert(PATH.into(), s.bytes().to_vec());
    assert!(draws(PATH, &all, |_| false));

    let made = ParticleFile::read(&s.bytes()).unwrap();
    let mut sim = Sim::new(Arc::new(Program::build(&made).unwrap()), Arc::new(Tables::substitute()), Options::seeded(7)).unwrap();
    sim.set_point(0, ControlPoint::at([0.0; 3]));
    let far = |sim: &Sim| {
        let p = sim.particles();
        (0..p.len()).map(|i| p.vector(Attribute::POSITION, i).iter().map(|v| v * v).sum::<f32>().sqrt()).fold(0.0, f32::max)
    };
    (0..2).for_each(|_| _ = sim.step(1.0 / 32.0));
    let near = far(&sim);
    assert_eq!(sim.particles().len(), 14);
    (0..8).for_each(|_| _ = sim.step(1.0 / 32.0));
    assert!(far(&sim) > near + 5.0, "{near} {}", far(&sim));
    (0..32).for_each(|_| _ = sim.step(1.0 / 32.0));
    assert_eq!(sim.particles().len(), 0);
}
