//! Effects of the installed game: `cargo test -p dl-effect-edit --release --test game -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, reason = "a test")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dl_effect_edit::{
    compiled, plain_textures, stand_in, At, Branch, Choice, Field, FieldView, Files, Fix, FloatIn, Host, Lasts, Map, On, Op, PartData, Places, PointFix, Saved,
    Session, Source, Starts, Step, Takes, ValueState, VecIn, WholeFile, LEVELS,
};
use s2_kv3::same_values;
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{ControlPoint, Effect, EffectLimits, Options, Origin, Program, Sim, Tables};
use s2_testkit::Corpus;
use s2_vpk::VpkArchive;

/// The game's pack and the engine's below it.
struct Game([VpkArchive; 2]);

impl Files for Game {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.iter().find_map(|p| p.read(p.get(path)?).ok())
    }
    fn has(&self, path: &str) -> bool {
        self.0.iter().any(|p| p.get(path).is_some())
    }
}

fn game() -> (Game, Vec<String>) {
    let install = Corpus::open().unwrap().install().clone();
    let packs = [install.game_vpk(), install.core_dir().join("pak01_dir.vpk")].map(|p| VpkArchive::open(p).unwrap());
    let mut names: Vec<String> = packs[0].entries().iter().map(|e| e.path().to_string()).filter(|p| p.ends_with(".vpcf_c")).collect();
    names.sort();
    (Game(packs), names)
}

/// The same choices in every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn one<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        of.get(self.below(of.len()))
    }
    /// Some with all 64 bits in use.
    fn number(&mut self) -> f64 {
        let n = (self.next() % 2_000_001) as f64 / 1000.0 - 1000.0;
        match self.below(4) {
            0 => n / 3.0,
            1 => n.round(),
            2 => 0.0,
            _ => n,
        }
    }
    fn vector(&mut self) -> [f64; 3] {
        [self.number(), self.number(), self.number()]
    }
    fn color(&mut self) -> Vec<u8> {
        self.next().to_le_bytes()[..4].to_vec()
    }
    fn float_input(&mut self) -> FloatIn {
        let source = match self.below(5) {
            0 => Source::Random { min: self.number(), max: self.number(), mode: Choice::Name("PF_RANDOM_MODE_CONSTANT".into()), seed: -1, sign_flip: false },
            1 => Source::Point { point: self.below(20) as i64, component: self.below(3) as i64 },
            2 => Source::ParticleAge,
            _ => return FloatIn::literal(self.number()),
        };
        let map = if self.below(2) == 0 { Map::Times { factor: self.number() } } else { Map::Direct };
        FloatIn { source, map }
    }
    /// Another value of the same kind, or `None` for a kind that is left alone.
    fn value(&mut self, f: &FieldView) -> Option<Field> {
        Some(match f.value.clone()? {
            Field::Bool { on } => Field::Bool { on: !on },
            Field::Int { value } => Field::Int { value: value + self.below(9) as i64 - 4 },
            Field::Float { .. } => Field::Float { value: self.number() },
            Field::Choice { .. } => Field::Choice { choice: Choice::Name((*self.one(&f.choices)?).to_owned()) },
            Field::Vector { .. } => Field::Vector { value: self.vector() },
            Field::Color { .. } => Field::Color { color: self.color() },
            Field::Text { .. } => Field::Text { text: "“edited”".into() },
            Field::FloatInput(_) => Field::FloatInput(self.float_input()),
            Field::VecInput { .. } if self.below(2) == 0 => {
                Field::VecInput { input: VecIn::Components { parts: Box::new([self.float_input(), self.float_input(), self.float_input()]) } }
            }
            Field::VecInput { .. } => Field::VecInput { input: VecIn::Literal { value: self.vector() } },
            Field::Gradient { mut stops } => {
                let color = self.color();
                stops.first_mut()?.color = color;
                Field::Gradient { stops }
            }
            Field::Curve(mut c) => {
                c.keys.first_mut()?.y = self.number();
                Field::Curve(c)
            }
            Field::Transform { kind, use_orientation, range_max, growth_time, name, .. } => {
                Field::Transform { kind, point: self.below(20) as i64, use_orientation, range_max, growth_time, name }
            }
            // As it is: a set that changes nothing.
            other => other,
        })
    }

    fn target(&mut self, s: &Session) -> On {
        let doc = s.doc();
        if self.below(8) == 0 {
            return On::System;
        }
        if let Some(c) = self.one(&doc.children).filter(|_| self.next().is_multiple_of(6)) {
            return On::Child { index: c.index, name: c.name.clone() };
        }
        let parts: Vec<On> = doc
            .lists
            .iter()
            .flat_map(|l| l.parts.iter().map(|p| On::Part { list: List::from_key(l.list).unwrap(), index: p.index, class: p.class.clone() }))
            .collect();
        self.one(&parts).cloned().unwrap_or(On::System)
    }

    /// A field somewhere in `on`, down to three objects deep.
    fn field(&mut self, s: &Session, on: On) -> Option<(At, FieldView)> {
        let mut at = At { on, path: vec![] };
        for _ in 0..4 {
            let fields = s.fields(&at).unwrap();
            // Stored ones more often.
            let stored: Vec<FieldView> = fields.iter().filter(|f| f.state == ValueState::Stored).cloned().collect();
            let f = if self.below(3) > 0 && !stored.is_empty() { self.one(&stored) } else { self.one(&fields) }?.clone();
            at.path.push(Step::Field(f.field.to_owned()));
            match &f.value {
                Some(Field::Object { .. }) => {}
                Some(Field::List { items }) if f.items == Some(Takes::Object) && !items.is_empty() && self.below(2) == 0 => {
                    at.path.push(Step::Item(self.below(items.len())))
                }
                _ => return Some((at, f)),
            }
        }
        None
    }

    fn op(&mut self, s: &Session, names: &[String]) -> Option<Op> {
        let on = self.target(s);
        let is_system = on == On::System;
        Some(match self.below(24) {
            0 if !is_system => Op::Remove { target: on },
            1 if !is_system => Op::Duplicate { target: on },
            2 | 3 if !is_system => Op::Turn { target: on, enabled: self.below(2) == 0 },
            4 if !is_system => Op::Move { target: on, to: self.below(4) },
            5 => {
                let On::Part { list, index, .. } = on else { return None };
                let part = s.file().system().functions(list)[index].function()?.part().ok()?;
                Op::Insert { list, index: self.below(9), part: PartData(part) }
            }
            6 => Op::AddChild { index: self.below(4), name: self.one(names)?.trim_end_matches("_c").to_owned() },
            // Refused, each for another reason.
            7 => match self.below(5) {
                0 => Op::AddChild { index: 0, name: "particles/not/there.vpcf".into() },
                1 => Op::Remove { target: On::Part { list: List::Operators, index: 999, class: "C_OP_Decay".into() } },
                2 => Op::Renumber { points: vec![(0, 5)] },
                3 => Op::Set { at: At { on, path: vec![Step::Field("m_noSuchField".into())] }, value: Field::Bool { on: true } },
                _ => Op::Set { at: self.field(s, on)?.0, value: Field::Float { value: 1e300 } },
            },
            8 | 9 => {
                let (at, f) = self.field(s, on)?;
                let Some(Field::List { items }) = &f.value else { return Some(Op::Reset { at }) };
                match self.below(3) {
                    0 if !items.is_empty() => Op::RemoveItem { at, index: self.below(items.len()) },
                    1 if !items.is_empty() => Op::MoveItem { at, index: self.below(items.len()), to: self.below(items.len()) },
                    _ => Op::AddItem { at, index: self.below(items.len() + 1), item: None },
                }
            }
            10 | 11 => Op::Reset { at: self.field(s, on)?.0 },
            _ => {
                let (at, f) = self.field(s, on)?;
                Op::Set { at, value: self.value(&f)? }
            }
        })
    }
}

fn name(op: &Op) -> String {
    serde_json::to_value(op).unwrap()["op"].as_str().unwrap().to_owned()
}

/// Everything the page can see of it, and the file.
fn all_of(s: &Session) -> (Vec<u8>, String, String) {
    (s.bytes().to_vec(), serde_json::to_string(&s.doc()).unwrap(), serde_json::to_string(&s.saved()).unwrap())
}

#[test]
#[ignore = "reads the installed game"]
fn random_edits_of_game_files_come_back_the_same() {
    const FILES: usize = 1200;
    const STEPS: usize = 14;
    let (game, names) = game();
    let (mut files, mut made, mut nothing, mut refused, mut taken) = (0, 0, 0, 0, BTreeMap::<String, [usize; 2]>::new());
    let (mut not_opened, mut reasons, mut times) = (BTreeMap::<String, usize>::new(), BTreeMap::<String, (usize, String)>::new(), Vec::<Duration>::new());
    let mut unlike = 0;
    for (n, path) in names.iter().enumerate().step_by((names.len() / FILES).max(1)) {
        let bytes: bytes::Bytes = game.read(path).unwrap().into();
        let mut s = match Session::open(path, bytes.clone(), Starts::ByGame) {
            Ok(s) => s,
            Err(e) => {
                *not_opened.entry(e.said).or_default() += 1;
                continue;
            }
        };
        files += 1;
        let mut dice = Dice(n as u64 + 0x9E37_79B9_7F4A_7C15);
        let start = all_of(&s);
        let mut steps = 0;
        for _ in 0..STEPS {
            let ops: Vec<Op> = (0..1 + dice.below(5) / 3).filter_map(|_| dice.op(&s, &names)).collect();
            if ops.is_empty() {
                continue;
            }
            // As they come from the page.
            let ops: Vec<Op> = serde_json::from_str(&serde_json::to_string(&ops).unwrap()).unwrap();
            let before = all_of(&s);
            let tree = s.file().clone();
            let began = Instant::now();
            let r = s.apply("a step", ops.clone(), &game);
            times.push(began.elapsed());
            match r {
                Err(e) => {
                    refused += 1;
                    assert!(e.said.ends_with('.') && e.said.contains(". ") && !e.said.contains("“m_"), "{path}: {}", e.said);
                    assert!(all_of(&s) == before && same_values(&tree.document().root, &s.file().document().root), "{path}: a refusal changed it");
                    ops.iter().for_each(|o| taken.entry(name(o)).or_default()[1] += 1);
                    let why = e.said.split_once(". ").unwrap().1.to_owned();
                    reasons.entry(why).or_insert((0, format!("{path}: {ops:?}: {:?}", e.detail))).0 += 1;
                }
                Ok(_) => {
                    if s.bytes()[..] == before.0[..] {
                        nothing += 1;
                    } else {
                        made += 1;
                        steps += 1;
                    }
                    ops.iter().for_each(|o| taken.entry(name(o)).or_default()[0] += 1);
                    if let [Op::Set { at, value }] = ops.as_slice() {
                        let (Some(Step::Field(last)), up) = (at.path.last(), &at.path[..at.path.len() - 1]) else { panic!() };
                        let now = s.fields(&At { on: at.on.clone(), path: up.to_vec() }).unwrap();
                        let now = now.iter().find(|f| f.field == last).unwrap();
                        assert_eq!(now.value.as_ref(), Some(value), "{path}: {at:?}");
                    }
                    let again = Session::open(path, s.bytes().clone(), Starts::ByGame).unwrap();
                    assert!(same_values(&again.file().document().root, &s.file().document().root), "{path}: {ops:?}");
                }
            }
        }
        let end = all_of(&s);
        let saved: Saved = serde_json::from_str(&end.2).unwrap();
        assert!(saved.starts_from(&bytes) && saved == s.saved(), "{path}");
        let (again, lost) = Session::replay(path, &bytes, bytes.clone(), Starts::ByGame, saved, &game).unwrap_or_else(|e| panic!("{path}: {e:?}"));
        assert!(lost.is_empty(), "{path}: {lost:?}");
        assert!(same_values(&again.file().document().root, &s.file().document().root), "{path}: saved changes give another file");
        unlike += usize::from(again.bytes() != s.bytes());
        for _ in 0..steps {
            s.undo().unwrap().unwrap();
        }
        assert!(all_of(&s) == start && s.undo().unwrap().is_none(), "{path}: undo does not lead to the start");
        for _ in 0..steps {
            s.redo().unwrap().unwrap();
        }
        assert!(all_of(&s) == end, "{path}: redo does not lead to the end");
    }
    times.sort();
    println!("{files} of {} files, {made} steps made, {nothing} changed nothing, {refused} refused; not opened {not_opened:?}", names.len());
    println!("operations taken and refused: {taken:?}");
    println!("replayed files with other bytes: {unlike}");
    println!("a step: middle {:?}, 99 of 100 below {:?}, longest {:?}", times[times.len() / 2], times[times.len() * 99 / 100], times[times.len() - 1]);
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for (why, (n, first)) in reasons.iter().take(40) {
        println!("{n:5} {why}\n      {}", first.chars().take(300).collect::<String>());
    }
    assert!(files >= 500 && made > 5 * files);
}

/// What every game file shows can be set as it is.
#[test]
#[ignore = "reads the installed game"]
fn every_game_file_opens_and_shows_its_values() {
    let (game, names) = game();
    let (mut opened, mut not, mut fields, mut unreadable) = (0, BTreeMap::<String, (usize, String)>::new(), 0, BTreeMap::<String, usize>::new());
    let mut unset = 0;
    for path in &names {
        let s = match Session::open(path, game.read(path).unwrap().into(), Starts::ByGame) {
            Ok(s) => s,
            Err(e) => {
                not.entry(e.said).or_insert((0, format!("{path}: {:?}", e.detail))).0 += 1;
                continue;
            }
        };
        opened += 1;
        let doc = s.doc();
        let parts =
            doc.lists.iter().flat_map(|l| l.parts.iter().map(|p| On::Part { list: List::from_key(l.list).unwrap(), index: p.index, class: p.class.clone() }));
        let children = doc.children.iter().map(|c| On::Child { index: c.index, name: c.name.clone() });
        for on in parts.chain(children).chain([On::System]) {
            for f in s.fields(&At { on: on.clone(), path: vec![] }).unwrap() {
                fields += 1;
                match f.state {
                    ValueState::Unreadable => *unreadable.entry(f.field.into()).or_default() += 1,
                    ValueState::Unknown => unset += 1,
                    _ => {
                        let v = f.value.unwrap();
                        let back: Field = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap_or_else(|e| panic!("{path}: {}: {e}", f.field));
                        assert_eq!(back, v, "{path}: {}", f.field);
                    }
                }
            }
        }
    }
    println!("{opened} of {} files open, {fields} settings, {unset} of unknown default, unreadable {unreadable:?}\nnot opened {not:#?}", names.len());
    assert!(opened * 100 >= names.len() * 99);
}

/// Every curve in `v`, as the page gets it.
fn curves_in(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(o) if o.contains_key("tangents") => drop(out.insert(v.to_string())),
        serde_json::Value::Object(o) => o.values().for_each(|v| curves_in(v, out)),
        serde_json::Value::Array(a) => a.iter().for_each(|v| curves_in(v, out)),
        _ => {}
    }
}

/// Writes the different curves of the game to the file that `GAME_CURVES` names, for the page's test.
#[test]
#[ignore = "reads the installed game"]
fn curves_of_the_game_are_listed() {
    let (game, names) = game();
    let mut all = BTreeSet::new();
    for path in &names {
        let Ok(s) = Session::open(path, game.read(path).unwrap().into(), Starts::ByGame) else { continue };
        let doc = s.doc();
        let parts = doc.lists.iter().flat_map(|l| l.parts.iter().map(|p| (List::from_key(l.list).unwrap(), p)));
        for (list, p) in parts {
            let at = At { on: On::Part { list, index: p.index, class: p.class.clone() }, path: vec![] };
            s.fields(&at).unwrap().iter().for_each(|f| curves_in(&serde_json::to_value(&f.value).unwrap(), &mut all));
        }
    }
    println!("{} different curves", all.len());
    assert!(all.len() > 5000);
    if let Ok(to) = std::env::var("GAME_CURVES") {
        std::fs::write(to, format!("[{}]", all.into_iter().collect::<Vec<_>>().join(","))).unwrap();
    }
}

#[test]
#[ignore = "reads the installed game"]
fn two_hundred_steps_on_the_largest_file() {
    let (game, names) = game();
    let path = names.iter().max_by_key(|p| game.read(p).map_or(0, |b| b.len())).unwrap();
    let mut s = Session::open(path, game.read(path).unwrap().into(), Starts::ByGame).unwrap();
    let at = At { on: On::System, path: vec![Step::Field("m_nMaxParticles".into())] };
    let began = Instant::now();
    let mut kept = 0;
    for n in 0..LEVELS as i64 {
        s.apply("most", vec![Op::Set { at: at.clone(), value: Field::Int { value: 2000 + n } }], &game).unwrap();
        kept += s.bytes().len();
    }
    println!("{path}: start {} bytes, {LEVELS} steps keep {kept} bytes, {:?} a step", s.start().len(), began.elapsed() / LEVELS as u32);
    let time = |what: &str, f: &dyn Fn()| {
        let began = Instant::now();
        (0..20).for_each(|_| f());
        println!("  {what}: {:?}", began.elapsed() / 20);
    };
    time("read", &|| drop(s2_particle::ParticleFile::read(s.bytes()).unwrap()));
    time("write", &|| drop(s.file().write().unwrap()));
    time("judge", &|| drop(s2_particle::validate::validate(s.file(), None)));
    time("copy", &|| drop(s.file().clone()));
    time("show", &|| drop(s.doc()));
    time("settings", &|| drop(s.fields(&At { on: On::System, path: vec![] }).unwrap()));
}

/// Parts of one game file go into another, or are refused with a reason; and what the game uses can be added new.
#[test]
#[ignore = "reads the installed game"]
fn parts_of_game_files_go_into_others() {
    let (game, names) = game();
    let open = |p: &String| Session::open(p, game.read(p).unwrap().into(), Starts::ByGame).ok();
    let (mut taken, mut reasons, mut used) = (0, BTreeMap::<String, usize>::new(), BTreeMap::<(String, String), usize>::new());
    let mut host: Option<Session> = None;
    for path in names.iter().step_by(15) {
        let Some(s) = open(path) else { continue };
        for l in s.doc().lists {
            let list = List::from_key(l.list).unwrap();
            for p in l.parts {
                *used.entry((l.list.to_owned(), p.class.clone())).or_default() += 1;
                let part = s.part(&On::Part { list, index: p.index, class: p.class.clone() }).unwrap();
                let Some(host) = &mut host else { continue };
                match host.plan("take", vec![Op::Insert { list, index: 0, part: part.clone() }], &game) {
                    Ok(plan) => {
                        taken += 1;
                        assert!(plan.is_change() && host.part_fields(list, &part).is_ok(), "{path}: {}", p.class);
                    }
                    Err(e) => *reasons.entry(e.said.split_once(". ").unwrap().1.to_owned()).or_default() += 1,
                }
            }
        }
        host = Some(s);
    }
    println!("{taken} parts taken; refused {reasons:#?}");
    let newest = names.iter().filter_map(open).max_by_key(|s| (s.doc().behavior_version, s.addable(List::Renderers).len())).unwrap();
    let offered: Vec<(String, String)> =
        List::ALL.iter().flat_map(|l| newest.addable(*l).into_iter().map(|p| (l.key().to_owned(), p.class.to_owned()))).collect();
    let missing: Vec<_> = used.iter().filter(|(k, _)| !offered.contains(k)).collect();
    println!("{} classes offered, {} used by these files, not offered: {missing:#?}", offered.len(), used.len());
    assert!(taken > 5000);
}

/// Fixed places go into effects of the game and away again.
/// Where new particles start in `file` alone, before anything moves them.
fn born(file: &ParticleFile) -> Vec<[f32; 3]> {
    let mut f = file.clone();
    for list in [List::Operators, List::Forces, List::Constraints] {
        (0..f.system().functions(list).len()).rev().for_each(|i| drop(f.remove_function(list, i)));
    }
    let Ok(program) = Program::build(&f) else { return vec![] };
    let mut sim = Sim::new(Arc::new(program), Arc::new(Tables::substitute()), Options::seeded(7)).unwrap();
    (0..60).for_each(|_| _ = sim.step(1.0 / 32.0));
    let all = sim.particles();
    (0..all.len()).map(|i| all.vector(s2_particle_sim::Attribute::POSITION, i)).collect()
}

#[test]
#[ignore = "reads the installed game"]
fn every_snapshot_of_the_game_tells_its_shape() {
    let (game, _) = game();
    let names: Vec<String> = game.0[0].entries().iter().map(|e| e.path().to_string()).filter(|p| p.ends_with(".vsnap_c")).collect();
    let all: Vec<_> = names.iter().map(|n| dl_effect_edit::shape(n, &game.read(n).unwrap()).unwrap()).collect();
    println!("{} snapshots, {} letters to send", all.len(), serde_json::to_string(&all).unwrap().len());
    assert!(all.len() > 100);
    for s in all {
        assert!(s.points > 0 && !s.dots.is_empty() && s.dots.len() <= 160, "{}", s.file);
        assert!(s.dots.iter().flatten().all(|v| (0.0..=1.0).contains(v)), "{}", s.file);
    }
}

#[test]
#[ignore = "reads the installed game"]
fn common_parts_go_into_game_files() {
    let (game, names) = game();
    let (mut put, mut old) = (0, 0);
    for name in names.iter().step_by(97) {
        let Ok(mut s) = Session::open(name, game.read(name).unwrap().into(), Starts::ByGame) else { continue };
        for list in List::ALL {
            let common = s.common(list);
            old += usize::from(common.is_empty());
            for p in common {
                let r = s.apply("add", vec![Op::Insert { list, index: 99, part: p.part }], &game);
                r.unwrap_or_else(|e| panic!("{name}, {}: {e:?}", p.name));
                put += 1;
                s.undo().unwrap();
            }
        }
    }
    println!("{put} parts put in; {old} lists of files take none");
    assert!(put > 1000);
}

#[test]
#[ignore = "reads the installed game"]
fn places_go_into_game_files() {
    let (game, names) = game();
    let to = Places { at: vec![[0.0, 10.0, 0.0], [5.0, 0.0, 0.5], [0.0, -10.0, 99.0]], point: 0, again: true };
    let (mut done, mut had, mut refused) = (0, Vec::new(), BTreeMap::<String, usize>::new());
    let (mut old, mut seen, mut still, mut astray) = (0, 0, Vec::new(), Vec::new());
    for (i, path) in names.iter().enumerate() {
        let Ok(mut s) = Session::open(path, game.read(path).unwrap().into(), Starts::ByGame) else { continue };
        let is_old = s.file().system().behavior_version() < 6;
        if !is_old && i % 6 != 0 {
            continue;
        }
        let before = s.doc();
        let on = |d: &dl_effect_edit::Doc| {
            d.lists.iter().find(|l| l.list == "m_Initializers").unwrap().parts.iter().map(|p| (p.class.clone(), p.enabled)).collect::<Vec<_>>()
        };
        if let Some(p) = &before.places.fixed {
            had.push(format!("{path}: {} places", p.at.len()));
            continue;
        }
        let ops = s.place(&to).unwrap();
        // As they go to the page and back.
        let ops: Vec<Op> = serde_json::from_str(&serde_json::to_string(&ops).unwrap()).unwrap();
        if let Err(e) = s.apply("places", ops, &game) {
            *refused.entry(e.said).or_default() += 1;
            continue;
        }
        let now = s.doc().places;
        assert!(now.fixed.as_ref() == Some(&to) && now.others.is_empty(), "{path}: {now:?}");
        if is_old {
            old += 1;
            let at = born(s.file());
            seen += usize::from(!at.is_empty());
            let is_there = |p: &[f32; 3]| to.at.iter().any(|t| (0..3).all(|a| (f64::from(p[a]) - t[a]).abs() < 0.01));
            if !at.iter().all(is_there) {
                astray.push((path, at.into_iter().find(|p| !is_there(p))));
            }
        }
        let ops = s.unplace().unwrap();
        s.apply("away", ops, &game).unwrap();
        let (was, is) = (on(&before), on(&s.doc()));
        // Without another placer the part that puts them on the point stays.
        assert!(is == was || before.places.others.is_empty() && is.len() == was.len() + 1, "{path}: {was:?} {is:?}");
        // Without another placer one was put in for good.
        if s.is_changed() && !before.places.others.is_empty() {
            still.push(path);
        }
        done += 1;
    }
    println!("{} still count as changed: {:#?}", still.len(), &still[..still.len().min(9)]);
    println!("{done} files; refused {refused:#?}; {} had places: {had:#?}", had.len());
    println!("{old} old ones, {seen} of them gave particles; not on their places: {astray:#?}");
    assert!(done > 2500 && refused.is_empty());
}

/// The only two effects that read a particle's place in its rope.
#[test]
#[ignore = "reads the installed game"]
fn a_place_in_a_rope_is_edited_and_put_back() {
    let (game, names) = game();
    let mut seen = 0;
    for part in ["bluster", "additional_wind"] {
        let mut found = 0;
        for path in names.iter().filter(|p| p.contains("christmas_north_wind") && p.contains(part)) {
            let bytes: bytes::Bytes = game.read(path).unwrap().into();
            let mut s = Session::open(path, bytes.clone(), Starts::ByGame).unwrap();
            let parts = s.doc().lists.into_iter().flat_map(|l| l.parts.into_iter().map(move |p| (l.list, p.index, p.class))).collect::<Vec<_>>();
            for (list, index, class) in parts {
                let on = On::Part { list: List::from_key(list).unwrap(), index, class };
                for f in s.fields(&At { on: on.clone(), path: vec![] }).unwrap() {
                    let Some(Field::FloatInput(input)) = f.value.clone() else { continue };
                    let Source::RopePlace { reverse } = input.source else { continue };
                    found += 1;
                    println!("{path}: {list} {index} {}: {input:?}", f.field);
                    let at = At { on: on.clone(), path: vec![Step::Field(f.field.to_owned())] };
                    let set = |reverse| {
                        let value = Field::FloatInput(FloatIn { source: Source::RopePlace { reverse }, map: input.map.clone() });
                        vec![Op::Set { at: at.clone(), value }]
                    };
                    s.apply("the same", set(reverse), &game).unwrap();
                    assert!(!s.is_changed() && *s.bytes() == bytes, "{path}: the same value changed it");
                    s.apply("turned", set(!reverse), &game).unwrap();
                    assert!(s.is_changed());
                    let again = Session::open(path, s.bytes().clone(), Starts::ByGame).unwrap();
                    let now = again.fields(&At { on: on.clone(), path: vec![] }).unwrap().into_iter().find(|x| x.field == f.field).unwrap().value;
                    assert!(matches!(now, Some(Field::FloatInput(FloatIn { source: Source::RopePlace { reverse: r }, .. })) if r != reverse));
                    s.apply("back", set(reverse), &game).unwrap();
                    let (was, is) = (ParticleFile::read(&bytes).unwrap(), ParticleFile::read(s.bytes()).unwrap());
                    assert!(same_values(&was.document().root, &is.document().root), "{path}: it does not come back");
                }
            }
        }
        assert!(found > 0, "{part} reads none");
        seen += found;
    }
    assert_eq!(seen, 2);
}

#[test]
#[ignore = "reads the installed game"]
fn plain_textures_look_as_they_say() {
    let (game, _) = game();
    let all = plain_textures(&game);
    let corner_middle = |name: &str| {
        let t = all.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} is not there"));
        let b = game.read(&format!("{}_c", t.file)).unwrap();
        let m = s2_texture::Texture::parse(&b).unwrap().decode(0, 0).unwrap();
        let s2_texture::Pixels::Rgba8(px) = &m.pixels else { panic!("{name}") };
        let (w, h) = (m.width as usize, m.height as usize);
        let is_flat = px.chunks(4).all(|p| p.iter().zip(&px[..4]).all(|(a, b)| a.abs_diff(*b) < 3));
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&px[(y * w + x) * 4..][..4]).unwrap();
        let brightest = (0..w).map(|x| at(x, h / 2)[3]).max().unwrap();
        (is_flat, at(0, 0), at(w / 2, h / 2), brightest)
    };
    let flat = ["White", "Black", "Clear", "Flat normal"].map(|n| (n, corner_middle(n)));
    for ((name, seen), want) in flat.into_iter().zip([[255; 4], [0, 0, 0, 255], [0; 4], [129, 128, 255, 255]]) {
        assert!(seen.0 && seen.1 == want, "{name}: {seen:?}");
    }
    for (name, middle) in [("Soft dot", true), ("Soft strip", true), ("Ring", false)] {
        let (_, corner, mid, brightest) = corner_middle(name);
        assert!(corner[3] == 0 && (mid[3] > 240) == middle && brightest > 240, "{name}: {corner:?} {mid:?} {brightest}");
    }
    assert_eq!(all.len(), 7);
}

/// The game with copies that are in no pack.
struct With<'a>(&'a Game, BTreeMap<String, Vec<u8>>);

impl Files for With<'_> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.1.get(path).cloned().or_else(|| self.0.read(path))
    }
    fn has(&self, path: &str) -> bool {
        self.1.contains_key(path) || self.0.has(path)
    }
}

/// Emitters taken from anywhere go into any effect with all below them, and need nothing more than the plan says.
#[test]
#[ignore = "reads many effects of the installed game"]
fn emitters_of_game_files_go_into_others() {
    let (game, names) = game();
    let mut d = Dice(20_261_227);
    let (mut done, mut files, mut most, mut moved, mut fixed) = (0, 0, 0, 0, 0);
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let start = Instant::now();
    for _ in 0..1000 {
        let (host, from) = (d.one(&names).unwrap().clone(), d.one(&names).unwrap().clone());
        let mut say = |r: dl_effect_edit::Refusal| *refused.entry(r.said).or_default() += 1;
        let at = Host { path: &host, root: &host };
        let branch = match Branch::read(&from, &game, "") {
            Ok(b) => b,
            Err(r) => {
                say(r);
                continue;
            }
        };
        if branch.paths().any(|p| p == host) {
            continue;
        }
        let plan = match branch.plan(&at, &[], &game, "") {
            Ok(p) => p,
            Err(r) => {
                say(r);
                continue;
            }
        };
        // Every point goes its best way, or to another one.
        let mut taken = Vec::new();
        let mut fixes = Vec::new();
        for n in &plan.needs {
            let to = d.one(&n.others).copied().filter(|to| !taken.contains(to) && d.below(2) == 0);
            let fix = to.map_or(n.best, |to| Fix::Renumber { to });
            taken.extend(to);
            moved += usize::from(to.is_some());
            fixed += usize::from(matches!(fix, Fix::Fixed { .. }));
            fixes.push(PointFix { point: n.point, fix });
        }
        let to: BTreeMap<String, String> = branch.paths().enumerate().map(|(i, p)| (p.to_owned(), format!("particles/deadforge/t/{i}.vpcf_c"))).collect();
        let copies = match branch.copies(&to, &fixes, &host, &game, "") {
            Ok(c) => c,
            Err(r) => {
                say(r);
                continue;
            }
        };
        (files, most) = (files + copies.len(), most.max(copies.len()));
        let top = copies[0].0.clone();
        let with = With(&game, copies.into_iter().map(|(p, b)| (p, b.to_vec())).collect());
        // No copy names an uncopied file that is there.
        for b in with.1.values() {
            let f = ParticleFile::read(b).unwrap();
            for r in f.system().references().iter().filter(|r| r.extension() == Some("vpcf")) {
                assert!(r.name.starts_with("particles/deadforge/") || !game.has(&compiled(r.name)), "{from}: {}", r.name);
            }
        }
        // What was fixed is not asked for any more.
        let again = Branch::read(&top, &with, "").unwrap().plan(&at, &[], &with, "").unwrap();
        for f in fixes.iter().filter(|f| matches!(f.fix, Fix::Fixed { .. })) {
            assert!(!again.needs.iter().any(|n| n.point == f.point), "{from}: {f:?}");
        }
        let Ok(mut s) = Session::open(&host, game.read(&host).unwrap().into(), Starts::ByGame) else { continue };
        let index = s.doc().children.len();
        match s.apply("take", vec![Op::AddChild { index, name: top.trim_end_matches("_c").into() }], &with) {
            Ok(_) => done += 1,
            Err(r) => say(r),
        }
    }
    println!("{done} taken, {files} files, at most {most}, {moved} points renumbered, {fixed} fixed, {:?}; refused: {refused:#?}", start.elapsed());
    assert!(done > 900);
}

/// The names of the sets of start values, each with its points.
fn starts(f: &ParticleFile) -> BTreeMap<String, Vec<i64>> {
    let mut f = f.clone();
    f.upgrade().unwrap();
    let d = f.system().typed().unwrap();
    let sets = d.objects("m_controlPointConfigurations").unwrap();
    let text =
        |o: &s2_particle::typed::ObjectRef<'_>| o.stored().find(|(k, _)| *k == "m_name").and_then(|(_, n)| n.as_str().map(str::to_owned)).unwrap_or_default();
    let point = |o: &s2_particle::typed::ObjectRef<'_>| o.stored().find(|(k, _)| *k == "m_iControlPoint").and_then(|(_, n)| n.as_i64()).unwrap_or(0);
    sets.iter().map(|c| (text(c), c.objects("m_drivers").unwrap().iter().map(point).collect())).collect()
}

#[test]
#[ignore = "reads many effects of the installed game"]
fn effects_of_the_game_take_the_place_of_others() {
    let (game, names) = game();
    let mut d = Dice(23);
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let (mut done, mut with_starts, mut told, start) = (0, 0, 0, Instant::now());
    for _ in 0..3000 {
        let (from, to) = (d.one(&names).unwrap(), d.one(&names).unwrap());
        let (new, old) = (game.read(from).unwrap(), game.read(to).unwrap());
        let Ok(mut s) = Session::open(to, old.clone().into(), Starts::ByGame) else { continue };
        if ParticleFile::read(&new).and_then(|mut f| f.upgrade()).is_err() {
            continue;
        }
        if let Err(r) = s.apply("put", vec![Op::Replace { name: "new".into(), file: WholeFile(new.into()) }], &game) {
            *refused.entry(r.said).or_default() += 1;
            continue;
        }
        done += 1;
        let (was, now) = (starts(&ParticleFile::read(&old).unwrap()), starts(s.file()));
        for (name, points) in &was {
            assert!(points.iter().all(|p| now[name].contains(p)), "{from} at {to}: {name}");
        }
        with_starts += usize::from(!was.is_empty());
        told += usize::from(stand_in(from, to, &[], &game).is_ok());
        let saved: Saved = serde_json::from_str(&serde_json::to_string(&s.saved()).unwrap()).unwrap();
        assert_eq!(saved, s.saved());
        s.undo().unwrap();
        assert_eq!(**s.bytes(), *old);
    }
    println!("{done} put, {with_starts} kept start values, {told} told, {:?}; refused: {refused:#?}", start.elapsed());
    assert!(done > 2800 && told > 2800);
}

#[test]
#[ignore = "reads effects of the installed game"]
fn beams_of_the_game_keep_their_length() {
    let (game, names) = game();
    let host = names.iter().find(|n| n.ends_with("/bebop_hook_impact.vpcf_c")).or(names.first()).unwrap();
    for name in [
        "hornet_assassinate_beam_thin",
        "wrecker_ultimate_beam",
        "gigawatt_lightning_ball_zap_beam",
        "neutral_laser_beam_a_core",
        "savior_cast_beam",
        "wraith_ambient_gun_levitate_beam",
        "kelvin_ice_beam_rings",
    ] {
        let from = names.iter().find(|n| n.ends_with(&format!("/{name}.vpcf_c"))).unwrap_or_else(|| panic!("{name}"));
        let plan = Branch::read(from, &game, "").unwrap().plan(&Host { path: host, root: host }, &[], &game, "").unwrap();
        let far: Vec<_> = plan.needs.iter().filter(|n| !n.is_value).map(|n| (n.point, n.best, n.filed, !n.ends.is_empty())).collect();
        println!("{name}: {far:?}");
        assert!(far.iter().any(|n| n.2), "{name}");
    }
}

/// Its own file has both ends within two inches; the effect that starts it has them 500 apart.
#[test]
#[ignore = "reads effects of the installed game"]
fn a_beam_that_its_file_has_no_length_for_takes_that_of_its_effect() {
    let (game, names) = game();
    let host = names.iter().find(|n| n.ends_with("/abrams_charge.vpcf_c")).unwrap();
    let above = "particles/abilities/ghost/ghost_life_drain.vpcf_c";
    let branch = Branch::read("particles/abilities/ghost/ghost_life_drain_beam.vpcf_c", &game, "").unwrap();
    let end = |above: &[Vec<String>]| {
        let plan = branch.plan(&Host { path: host, root: host }, above, &game, "").unwrap();
        let n = plan.needs.into_iter().find(|n| n.point == 1).unwrap();
        (n.fixed.unwrap(), n.ends)
    };
    assert_eq!(end(&[vec![above.into()]]), ([-500.0, 0.0, 0.0], vec![0]));
    assert_eq!(end(&[]), ([-1.0; 3], vec![0]), "so the page warns");
}

/// When an effect ends that is played from its start values; `None` when it still goes on after 25 seconds.
fn ends(name: &str, files: &dyn Files) -> Option<f32> {
    let e = Effect::load(name.trim_end_matches("_c"), |n| ParticleFile::read(&files.read(&compiled(n))?).ok(), EffectLimits::default()).unwrap();
    let mut sim = e.play(Tables::substitute().into(), Options::seeded(3)).unwrap();
    for p in e.start(None).points.iter().filter(|p| p.origin != Origin::Unknown) {
        sim.set_point(p.point, p.at(&ControlPoint::at([0.0; 3])));
    }
    (1..=1500)
        .find(|_| {
            sim.step(1.0 / 60.0);
            sim.is_finished()
        })
        .map(|n| n as f32 / 60.0)
}

/// The host with a copy of `from`, by the proposed points: when it ends as it was, with the copy, and with the copy given the
/// proposed end.
fn with_copy(game: &Game, host: &str, from: &str) -> (dl_effect_edit::CopyPlan, [Option<f32>; 3]) {
    let at = Host { path: host, root: host };
    let branch = Branch::read(from, game, "").unwrap();
    let plan = branch.plan(&at, &[], game, "").unwrap();
    let fixes: Vec<_> = plan.needs.iter().map(|n| PointFix { point: n.point, fix: n.best }).collect();
    let to: BTreeMap<String, String> = branch.paths().enumerate().map(|(i, p)| (p.to_owned(), format!("particles/deadforge/t/{i}.vpcf_c"))).collect();
    let mut all: BTreeMap<String, Vec<u8>> = branch.copies(&to, &fixes, host, game, "").unwrap().into_iter().map(|(p, b)| (p, b.to_vec())).collect();
    let top = to[from].clone();
    let mut s = Session::open(host, game.read(host).unwrap().into(), Starts::ByGame).unwrap();
    let index = s.doc().children.len();
    s.apply("take", vec![Op::AddChild { index, name: top.trim_end_matches("_c").into() }], &With(game, all.clone())).unwrap();
    all.insert(host.to_owned(), s.bytes().to_vec());
    let without = ends(host, &With(game, all.clone()));
    let mut ended = without;
    if let Some(end) = plan.end {
        let mut s = Session::open(&top, all[&top].clone().into(), Starts::ByGame).unwrap();
        s.apply("end", vec![end.op().unwrap()], &With(game, all.clone())).unwrap();
        all.insert(top, s.bytes().to_vec());
        ended = ends(host, &With(game, all));
    }
    (plan, [ends(host, game), without, ended])
}

#[test]
#[ignore = "plays effects of the installed game"]
fn an_effect_that_goes_on_is_offered_an_end_in_the_place_of_one_that_ends() {
    let (game, names) = game();
    let find = |name: &str| names.iter().find(|n| n.ends_with(&format!("/{name}.vpcf_c"))).unwrap_or_else(|| panic!("{name}"));
    let mut bad = Vec::new();
    for new in ["inferno_incendiary_ground", "inferno_incendiary_ground_edge", "ice_beam_solid_tgt"].map(find) {
        let format = ParticleFile::read(&game.read(new).unwrap()).unwrap().format();
        for old in ["kelvin_ice_grenade_explode_v2", "inferno_fire_bomb_explode", "shiv_dash_impact"].map(find) {
            let s = stand_in(new, old, &[], &game).unwrap();
            println!("{new} ({format}) for {old}: {:?}, {:?}", s.lasts, s.end);
            if s.lasts != Lasts::Longer || s.end.is_none() {
                bad.push((new, old));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
#[ignore = "plays effects of the installed game"]
fn a_copy_without_an_end_ends_with_its_effect() {
    let (game, names) = game();
    let find = |part: &str| names.iter().filter(|n| n.contains(part)).cloned().collect::<Vec<_>>();
    let beam = find("/ice_beam_solid_tgt.vpcf_c").remove(0);
    let hosts: Vec<String> = [find("muzzle_flash"), find("ice_grenade"), find("frost_grenade")].concat();
    let one_shot: Vec<&String> = hosts.iter().filter(|h| ends(h, &game).is_some()).collect();
    println!("{} hosts, {} end", hosts.len(), one_shot.len());
    assert!(one_shot.iter().any(|h| h.ends_with("/kelvin_ice_grenade_explode.vpcf_c")) && one_shot.iter().any(|h| h.contains("muzzle_flash")));
    for host in one_shot.iter().filter(|h| h.contains("grenade")).chain(one_shot.iter().filter(|h| h.contains("muzzle")).step_by(9)) {
        let (plan, [alone, without, ended]) = with_copy(&game, host, &beam);
        println!("{host}: alone {alone:?}, with a copy {without:?}, with its end {ended:?}, {:?}", plan.end);
        assert!(plan.lasts && without.is_none(), "{host}");
        assert!(ended.is_some_and(|e| e < alone.unwrap() + 10.0), "{host}");
    }
    // Any emitter of the game in any effect that ends: what the plan says of it, and what then happens.
    let mut d = Dice(23);
    let (mut told, mut untold, mut wrongly, mut bad): (usize, Vec<String>, Vec<String>, Vec<String>) = Default::default();
    let (mut pairs, mut slowest) = (0, Duration::ZERO);
    while pairs < 400 {
        let (host, from) = (d.one(&names).unwrap(), d.one(&names).unwrap());
        let Ok(b) = Branch::read(from, &game, "") else { continue };
        if b.paths().any(|p| p == host) {
            continue;
        }
        let start = Instant::now();
        let Ok(plan) = b.plan(&Host { path: host, root: host }, &[], &game, "") else { continue };
        slowest = slowest.max(start.elapsed());
        if plan.host_ends.is_none() {
            continue;
        }
        pairs += 1;
        let (_, [alone, without, ended]) = with_copy(&game, host, from);
        if alone.is_none() {
            continue;
        }
        let name = || format!("{from} in {host}: {:?}", plan.end);
        match (without.is_none(), plan.lasts) {
            (true, true) => told += 1,
            (true, false) => untold.push(name()),
            (false, true) => wrongly.push(name()),
            _ => {}
        }
        if plan.end.is_some() && ended.is_none() {
            bad.push(name());
        }
    }
    println!("{told} go on and are told, slowest plan {slowest:?}, untold {untold:#?}, wrongly told {wrongly:#?}, still going {bad:#?}");
    assert!(told > 60 && untold.len() <= 4 && wrongly.len() <= 4 && bad.len() <= 4);
}
