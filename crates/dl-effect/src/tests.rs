use std::sync::Arc;

use crate::info::{PartState, TableState};
use crate::testutil::*;
use crate::{Change, Effect, Files, Tables};

fn open(files: Arc<Memory>) -> Effect {
    Effect::open(PATH, files, Some(Tables::stand_in()), None).unwrap()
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
    assert_eq!((frames[0].alive, frames[1].alive, &frames[1].batches), (0, 5, &vec![(0, 5)]));
    assert!((frames[2].seconds - 2.0 / 60.0).abs() < 1e-6);
    let late = read(&s.frames(40, 1).unwrap()).1;
    assert!(late[0].ended && late[0].alive == 0);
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
    let s = open(files(burst(5, GLOW))).play().unwrap().unwrap();
    let before = s.frames(1, 1).unwrap();
    assert_eq!(s.change(Change { rate: Some(144.0), seed: None }), Ok(1));
    let (generation, frames) = read(&s.frames(1, 1).unwrap());
    assert_eq!(generation, 1);
    assert!((frames[0].seconds - 1.0 / 144.0).abs() < 1e-6);
    assert_eq!(s.change(Change { rate: Some(60.0), seed: Some(2) }), Ok(2));
    assert_ne!(s.frames(1, 1).unwrap()[8..], before[8..]);
    assert_eq!(s.change(Change { rate: Some(60.0), seed: Some(1) }), Ok(3));
    assert_eq!(s.frames(1, 1).unwrap()[8..], before[8..]);
    for bad in [0.0, f32::NAN, 1e9] {
        assert!(s.change(Change { rate: Some(bad), seed: None }).is_err());
    }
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
    let mut e = Effect::open(PATH, files(burst(5, GLOW)), None, Some("no game".into())).unwrap();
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
    let c = &e.info.children[0];
    assert_eq!((c.path.as_str(), c.found, c.end_cap, c.delay), ("particles/child.vpcf_c", false, true, 0.5));
    assert!(e.play().unwrap().is_some());
    assert_eq!(e.info.probe.unwrap().most_drawn, 3);
}

#[test]
fn a_texture_that_is_not_there_is_a_difference() {
    let e = open(files(burst(1, "materials/gone.vtex")));
    let sprite = &e.info.lists[6].parts[0];
    assert_eq!(sprite.state, PartState::About);
    assert!(sprite.reasons[0].contains("materials/gone.vtex_c"), "{:?}", sprite.reasons);
    assert_eq!(e.info.renderers[0].textures[0].texture, None);
}

#[test]
fn textures_arrive_with_their_pixels() {
    let s = open(files(burst(1, GLOW))).play().unwrap().unwrap();
    let t = s.texture(0).unwrap();
    let words: Vec<u32> = t[..24].as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    assert_eq!(words, [crate::packet::TEXTURE, 0, 2, 1, 1, 0]);
    assert_eq!(t[24..], [1, 2, 3, 4, 5, 6, 7, 8]);
    assert!(s.texture(1).is_err());
}

#[test]
fn a_broken_file_is_an_error() {
    let f = Memory([(PATH.to_owned(), b"nonsense".to_vec())].into());
    assert!(!f.has("x"));
    let e = Effect::open(PATH, Arc::new(f), Some(Tables::stand_in()), None).err().unwrap();
    assert!(e.contains(PATH), "{e}");
}
