use std::collections::HashMap;

use s2_kv3::same_values;
use s2_particle::typed::{Value, ValueError};
use s2_particle::{List, ParticleFile};

use crate::*;

const PATH: &str = "particles/hat.vpcf_c";
const SMOKE: &str = "particles/smoke.vpcf";
const GLOW: &str = "materials/glow.vtex";

#[derive(Default)]
struct Memory(HashMap<String, Vec<u8>>);

impl Files for Memory {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
    fn has(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }
}

fn file(parts: &[(List, &str)], children: &[&str]) -> ParticleFile {
    let mut f = ParticleFile::new().unwrap();
    for (list, class) in parts {
        f.insert_function(*list, 99, class).unwrap();
    }
    for c in children {
        f.add_child(99, c).unwrap();
    }
    f
}

/// A burst of sprites that starts `smoke`.
fn hat() -> ParticleFile {
    let parts = [
        (List::Emitters, "C_OP_InstantaneousEmitter"),
        (List::Initializers, "C_INIT_CreateWithinSphereTransform"),
        (List::Initializers, "C_INIT_RandomColor"),
        (List::Operators, "C_OP_Decay"),
        (List::Renderers, "C_OP_RenderSprites"),
    ];
    file(&parts, &[SMOKE])
}

fn files() -> Memory {
    let smoke = file(&[(List::Initializers, "C_INIT_CreateWithinSphereTransform")], &[]);
    let mut m = Memory::default();
    m.0.insert(compiled(SMOKE), smoke.write().unwrap());
    m.0.insert(compiled(GLOW), Vec::new());
    m
}

fn session_of(f: &ParticleFile, starts: Starts) -> Session {
    Session::open(PATH, f.write().unwrap().into(), starts).unwrap()
}

fn session() -> Session {
    session_of(&hat(), Starts::ByGame)
}

fn part(list: List, index: usize, class: &str) -> On {
    On::Part { list, index, class: class.into() }
}

fn sphere() -> On {
    part(List::Initializers, 0, "C_INIT_CreateWithinSphereTransform")
}

fn sprites() -> On {
    part(List::Renderers, 0, "C_OP_RenderSprites")
}

fn smoke() -> On {
    On::Child { index: 0, name: SMOKE.into() }
}

fn at(on: On, path: &[&str]) -> At {
    let step = |s: &&str| s.parse().map_or_else(|_| Step::Field((*s).into()), Step::Item);
    At { on, path: path.iter().map(step).collect() }
}

fn set(on: On, path: &[&str], value: Field) -> Op {
    Op::Set { at: at(on, path), value }
}

fn most(value: i64) -> Op {
    set(On::System, &["m_nMaxParticles"], Field::Int { value })
}

fn classes(s: &Session, list: List) -> Vec<String> {
    s.file().system().functions(list).into_iter().map(|e| e.function().unwrap().class().to_owned()).collect()
}

/// The step is refused with this sentence, and nothing of the session is different.
fn refused(s: &mut Session, ops: Vec<Op>, files: &dyn Files, said: &str) -> Refusal {
    let before = (s.bytes().clone(), s.file().document().root.clone(), s.saved(), s.next_undo().map(str::to_owned), s.next_redo().map(str::to_owned));
    let e = s.apply("refused", ops, files).unwrap_err();
    assert_eq!(e.said, said);
    let after = (s.bytes().clone(), s.file().document().root.clone(), s.saved(), s.next_undo().map(str::to_owned), s.next_redo().map(str::to_owned));
    assert_eq!(before, after);
    e
}

#[test]
fn a_value_changes_and_goes_back() {
    let (mut s, files) = (session(), files());
    let start = s.bytes().clone();
    s.apply("most", vec![most(24)], &files).unwrap();
    s.apply("size", vec![set(sphere(), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(12.5)))], &files).unwrap();
    let edited = s.bytes().clone();
    assert_eq!(s.file().system().typed().unwrap().get("m_nMaxParticles").unwrap(), Some(Value::Int(24)));
    assert_eq!((s.next_undo(), s.next_redo(), s.is_changed()), (Some("size"), None, true));
    assert_eq!(s.undo().unwrap().as_deref(), Some("size"));
    assert_eq!(s.undo().unwrap().as_deref(), Some("most"));
    assert_eq!((s.undo().unwrap(), s.bytes(), s.is_changed()), (None, &start, false));
    assert!(s.changes().is_empty());
    assert_eq!(s.redo().unwrap().as_deref(), Some("most"));
    assert_eq!(s.redo().unwrap().as_deref(), Some("size"));
    assert_eq!((s.redo().unwrap(), s.bytes()), (None, &edited));
    s.undo().unwrap();
    s.apply("other", vec![most(30)], &files).unwrap();
    assert_eq!(s.next_redo(), None);
}

#[test]
fn a_step_that_changes_nothing_is_none() {
    let (mut s, files) = (session(), files());
    let p = s.plan("same", vec![most(1000)], &files).unwrap();
    assert!(!p.is_change());
    s.commit(p);
    assert_eq!((s.next_undo(), s.is_changed()), (None, false));
}

#[test]
fn parts_come_go_move_and_turn_off() {
    let (mut s, files) = (session(), files());
    let color = |index| part(List::Initializers, index, "C_INIT_RandomColor");
    s.apply("copy", vec![Op::Duplicate { target: sphere() }], &files).unwrap();
    assert_eq!(classes(&s, List::Initializers), ["C_INIT_CreateWithinSphereTransform", "C_INIT_CreateWithinSphereTransform", "C_INIT_RandomColor"]);
    s.apply(
        "two at once",
        vec![Op::Move { target: color(2), to: 0 }, Op::Remove { target: part(List::Initializers, 1, "C_INIT_CreateWithinSphereTransform") }],
        &files,
    )
    .unwrap();
    assert_eq!(classes(&s, List::Initializers), ["C_INIT_RandomColor", "C_INIT_CreateWithinSphereTransform"]);
    s.apply("off", vec![Op::Turn { target: color(0), enabled: false }], &files).unwrap();
    let on = |s: &Session| s.doc().lists[2].parts.iter().map(|p| p.enabled).collect::<Vec<_>>();
    assert_eq!(on(&s), [false, true]);
    s.undo().unwrap();
    assert_eq!(on(&s), [true, true]);
    let from = file(&[(List::Operators, "C_OP_FadeOutSimple")], &[]);
    let fade = PartData(from.system().functions(List::Operators)[0].function().unwrap().part().unwrap());
    s.apply("add", vec![Op::Insert { list: List::Operators, index: 0, part: fade }], &files).unwrap();
    assert_eq!(classes(&s, List::Operators), ["C_OP_FadeOutSimple", "C_OP_Decay"]);
}

#[test]
fn children_come_go_and_wait() {
    let (mut s, mut files) = (session(), files());
    files.0.insert("particles/spark.vpcf_c".into(), file(&[], &[]).write().unwrap());
    s.apply("add", vec![Op::AddChild { index: 9, name: "particles/spark.vpcf_c".into() }], &files).unwrap();
    s.apply("wait", vec![set(smoke(), &["m_flDelay"], Field::Float { value: 0.5 }), Op::Move { target: smoke(), to: 1 }], &files).unwrap();
    s.apply("off", vec![Op::Turn { target: On::Child { index: 1, name: SMOKE.into() }, enabled: false }], &files).unwrap();
    let doc = s.doc();
    let seen: Vec<_> = doc.children.iter().map(|c| (c.name.as_str(), c.delay, c.enabled)).collect();
    assert_eq!(seen, [("particles/spark.vpcf", 0.0, true), (SMOKE, 0.5, false)]);
    s.apply("remove", vec![Op::Remove { target: On::Child { index: 1, name: SMOKE.into() } }], &files).unwrap();
    assert_eq!(s.doc().children.len(), 1);
}

/// The page tells from this that both start one file.
#[test]
fn a_duplicated_child_starts_the_same_file() {
    let (mut s, files) = (session(), files());
    s.apply("twice", vec![Op::Duplicate { target: smoke() }], &files).unwrap();
    let children: Vec<_> = s.doc().children.into_iter().map(|c| (c.index, c.name)).collect();
    assert_eq!(children, [(0, SMOKE.to_owned()), (1, SMOKE.to_owned())]);
}

#[test]
fn texture_layers_are_items() {
    let (mut s, files) = (session(), files());
    let layers = || at(sprites(), &["m_vecTexturesInput"]);
    let glow = set(sprites(), &["m_vecTexturesInput", "0", "m_hTexture"], Field::File { name: GLOW.into() });
    s.apply("layer", vec![Op::AddItem { at: layers(), index: 0, item: None }, glow], &files).unwrap();
    s.apply("second", vec![Op::AddItem { at: layers(), index: 1, item: None }, Op::MoveItem { at: layers(), index: 1, to: 0 }], &files).unwrap();
    let texture = |s: &Session, i: &str| {
        let f = s.fields(&at(sprites(), &["m_vecTexturesInput", i])).unwrap();
        f.into_iter().find(|f| f.field == "m_hTexture").unwrap().value
    };
    assert_eq!(texture(&s, "1"), Some(Field::File { name: GLOW.into() }));
    s.apply("less", vec![Op::RemoveItem { at: layers(), index: 0 }], &files).unwrap();
    assert_eq!(texture(&s, "0"), Some(Field::File { name: GLOW.into() }));
}

#[test]
fn refusals_say_what_was_not_done_and_change_nothing() {
    let (mut s, mut files) = (session(), files());
    s.apply("one", vec![most(5)], &files).unwrap();
    s.apply("two", vec![most(6)], &files).unwrap();
    s.undo().unwrap();
    let number = |value| set(sphere(), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(value)));
    let whole = "This must be a whole number from -2147483648 to 2147483647.";
    refused(&mut s, vec![most(1 << 40)], &files, &format!("The “max particles” of the emitter was not changed. {whole}"));
    let kind = set(On::System, &["m_nMaxParticles"], Field::Float { value: 1.0 });
    refused(&mut s, vec![kind], &files, &format!("The “max particles” of the emitter was not changed. {whole}"));
    let size = "The “radius max” of “Create within sphere transform” was not changed. This must be a way to decide a number the game can hold.";
    for v in [1e300, f64::INFINITY, f64::NAN] {
        refused(&mut s, vec![number(v)], &files, size);
    }
    refused(&mut s, vec![most(7), number(1e300)], &files, &format!("{size} The other changes of this step were not made either."));

    let choice = set(sprites(), &["m_nOutputBlendMode"], Field::Choice { choice: Choice::Name("PINK".into()) });
    let said = "The “output blend mode” of “Render sprites” was not changed. The game does not know this choice. Pick one from the list.";
    refused(&mut s, vec![choice], &files, said);

    let texture = vec![
        Op::AddItem { at: at(sprites(), &["m_vecTexturesInput"]), index: 0, item: None },
        set(sprites(), &["m_vecTexturesInput", "0", "m_hTexture"], Field::File { name: "materials/gone.vtex".into() }),
    ];
    refused(&mut s, texture, &files, "Nothing was changed. The effect would need “materials/gone.vtex”, and neither the game nor your mod has it.");
    let gone = Op::AddChild { index: 9, name: "particles/gone.vpcf".into() };
    refused(&mut s, vec![gone], &files, "“gone” was not added. The effect would need “particles/gone.vpcf”, and neither the game nor your mod has it.");
    refused(&mut s, vec![Op::AddChild { index: 9, name: "a.vtex".into() }], &files, "“a” was not added. It is no effect file.");

    let own = Op::AddChild { index: 9, name: "particles/hat.vpcf".into() };
    refused(&mut s, vec![own], &files, "“hat” was not added. The effect would start itself: “hat” starts “hat”. The game crashes on that.");
    files.0.insert("particles/ring.vpcf_c".into(), file(&[], &["particles/hat.vpcf"]).write().unwrap());
    let ring = Op::AddChild { index: 9, name: "particles/ring.vpcf".into() };
    refused(&mut s, vec![ring], &files, "“ring” was not added. The effect would start itself: “hat” starts “ring” starts “hat”. The game crashes on that.");

    let from = hat();
    let sprite = PartData(from.system().functions(List::Renderers)[0].function().unwrap().part().unwrap());
    let wrong = Op::Insert { list: List::Operators, index: 0, part: sprite };
    refused(&mut s, vec![wrong], &files, "“Render sprites” was not added. “Render sprites” does not belong there. It goes under “How it is drawn”.");
    let point = set(sphere(), &["m_TransformInput", "m_nControlPoint"], Field::Int { value: 64 });
    refused(&mut s, vec![point], &files, "The “control point” of “Create within sphere transform” was not changed. The game has control points 0 to 63.");
}

#[test]
fn what_a_part_of_another_version_or_no_file_can_hold_has_a_sentence() {
    let said = |e: ValueError| crate::refusal::Why::value(&e, None, &hat()).refuse("It was not added.").said;
    let other = ValueError::VersionMeaning { class: "C_OP_Decay", from: 3, to: 12, reason: "x" };
    let class = ValueError::WrongClass { class: "C_OP_Decay", wanted: "ParticleChildrenInfo_t" };
    assert!(said(other).contains("works differently"));
    assert_eq!(said(ValueError::Unwritable("x".into())), "It was not added. It holds something that no effect file can store.");
    assert_eq!(said(class), "It was not added. “Decay” does not belong there.");
}

#[test]
fn the_version_an_effect_is_read_by_stays() {
    let (mut s, files) = (session(), files());
    let version = at(On::System, &["m_nBehaviorVersion"]);
    let said = "The “behavior version” of the emitter was not changed. It tells the game by which rules to read everything in this effect. With another number the same settings would do something else.";
    for value in [3, 99, -5] {
        refused(&mut s, vec![Op::Set { at: version.clone(), value: Field::Int { value } }], &files, said);
    }
    refused(&mut s, vec![Op::Reset { at: version }], &files, said);
    assert!(s.fields(&at(On::System, &[])).unwrap().iter().all(|f| f.field != "m_nBehaviorVersion"));
    assert!(s.doc().behavior_version > 0);
}

#[test]
fn a_page_that_is_behind_is_told_to_open_again() {
    let (mut s, files) = (session(), files());
    let other = "The effect is no longer as this page shows it. Open it again and repeat the change.";
    let color = part(List::Initializers, 0, "C_INIT_RandomColor");
    let cases = [
        (Op::Remove { target: color.clone() }, "“Random color” was not removed."),
        (Op::Turn { target: color, enabled: false }, "“Random color” was not turned off."),
        (Op::Duplicate { target: On::Child { index: 4, name: SMOKE.into() } }, "“smoke” was not copied."),
        (set(sphere(), &["m_flNothing"], Field::Null), "The “nothing” of “Create within sphere transform” was not changed."),
        (Op::Reset { at: at(On::System, &["m_Operators"]) }, "The “operators” of the emitter was not changed."),
        (set(On::System, &["m_Children", "0", "m_flDelay"], Field::Float { value: 1.0 }), "The “delay” of the emitter was not changed."),
    ];
    for (op, lead) in cases {
        assert!(refused(&mut s, vec![op], &files, &format!("{lead} {other}")).reopen);
    }
}

#[test]
fn points_get_new_numbers_only_where_no_code_knows_them() {
    let files = files();
    let ops = || vec![Op::Renumber { points: vec![(0, 7)] }];
    let said = "The control points kept their numbers. The game may start this effect by its own name, and then its code sets the points by their numbers.";
    refused(&mut session(), ops(), &files, said);
    let mut child = session_of(&hat(), Starts::AsChild);
    child.apply("points", ops(), &files).unwrap();
    let points: Vec<i64> = child.doc().points.iter().map(|p| p.point).collect();
    assert_eq!(points, [7]);
    let both = vec![set(sphere(), &["m_vecDistanceBias"], Field::VecInput { input: VecIn::Point { point: 5, scale: [1.0; 3] } })];
    child.apply("both", both, &files).unwrap();
    let merge = vec![Op::Renumber { points: vec![(5, 7)] }];
    refused(&mut child, merge, &files, "The control points kept their numbers. The effect uses both control point 5 and 7, and both would become 7.");
    let twice = vec![Op::Renumber { points: vec![(5, 8), (5, 9)] }];
    refused(&mut child, twice, &files, "The control points kept their numbers. Control point 5 cannot become both 8 and 9.");
    let mut fixed = session_of(&file(&[(List::Operators, "C_OP_MoveToHitbox")], &[]), Starts::AsChild);
    let said = "The control points kept their numbers. Control point 0 cannot get this number: “Move to hitbox” always uses it, or uses it as one of several in a row.";
    refused(&mut fixed, ops(), &files, said);
}

#[test]
fn points_the_games_code_sets_are_marked() {
    let (mut s, files) = (session(), files());
    let list = |k: &[&str]| at(On::System, k);
    let steps = vec![
        Op::AddItem { at: list(&["m_controlPointConfigurations"]), index: 0, item: None },
        Op::AddItem { at: list(&["m_controlPointConfigurations", "0", "m_drivers"]), index: 0, item: None },
        set(On::System, &["m_controlPointConfigurations", "0", "m_drivers", "0", "m_iControlPoint"], Field::Int { value: 1 }),
    ];
    let notes = s.apply("start", steps, &files).unwrap();
    assert_eq!(notes, ["The game's code usually sets control point 1 itself, so what the file says there may not count in the game."]);
    let doc = s.doc();
    let one = doc.points.iter().find(|p| p.point == 1).unwrap();
    assert!(one.code.is_some() && one.places[0].is_start);
    assert_eq!((code_point(2), code_point(5)), (None, None));
}

#[test]
fn a_new_child_tells_which_points_it_lacks() {
    let (mut s, mut files) = (session(), files());
    let mut needy = file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Initializers, "C_INIT_CreateWithinSphereTransform")], &[]);
    let place = Value::Transform(s2_particle::typed::TransformInput::control_point(5).unwrap());
    needy.function_mut(List::Initializers, 0).unwrap().set("m_TransformInput", &place).unwrap();
    files.0.insert("particles/needy.vpcf_c".into(), needy.write().unwrap());
    let notes = s.apply("add", vec![Op::AddChild { index: 9, name: "particles/needy.vpcf".into() }], &files).unwrap();
    let said = "“needy” also needs control point 5, and nothing in this emitter sets that. It works only where the game's code or an emitter above does.";
    assert_eq!(notes, [said]);
}

#[test]
fn the_list_of_changes_shows_what_is_different() {
    let (mut s, files) = (session(), files());
    let was = |s: &Session| s.changes().into_iter().map(|c| c.was).collect::<Vec<_>>();
    let size = |v| set(sphere(), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(v)));
    s.apply("a", vec![size(3.0)], &files).unwrap();
    s.apply("b", vec![most(5)], &files).unwrap();
    s.apply("c", vec![size(4.0)], &files).unwrap();
    assert_eq!(was(&s), [Some(Original::Unset), Some(Original::Unset)]);
    assert_eq!(s.changes()[0].op, size(4.0));
    s.apply("back", vec![Op::Reset { at: at(sphere(), &["m_fRadiusMax"]) }], &files).unwrap();
    assert_eq!(s.changes().len(), 1);
    s.apply("off", vec![Op::Turn { target: sphere(), enabled: false }], &files).unwrap();
    assert_eq!(s.changes().len(), 2);
    s.apply("on", vec![Op::Turn { target: sphere(), enabled: true }], &files).unwrap();
    assert_eq!(s.changes().len(), 1);
    // The same position means another part after a move.
    s.apply("d", vec![size(3.0)], &files).unwrap();
    s.apply("e", vec![Op::Duplicate { target: sphere() }], &files).unwrap();
    s.apply("f", vec![size(9.0)], &files).unwrap();
    assert_eq!(s.changes().len(), 4);
    assert_eq!(s.changes()[3].was, Some(Original::Stored { value: Box::new(Field::FloatInput(FloatIn::literal(3.0))) }));
}

#[test]
fn saved_changes_are_made_again() {
    let (mut s, files) = (session(), files());
    let from = file(&[(List::Operators, "C_OP_FadeOutSimple")], &[]);
    let fade = PartData(from.system().functions(List::Operators)[0].function().unwrap().part().unwrap());
    let size = set(sphere(), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(0.1 + 0.2)));
    let color = part(List::Initializers, 1, "C_INIT_RandomColor");
    s.apply("a", vec![size, Op::Insert { list: List::Operators, index: 0, part: fade }], &files).unwrap();
    s.apply("b", vec![Op::Move { target: color, to: 0 }], &files).unwrap();
    let text = serde_json::to_string(&s.saved()).unwrap();
    let saved: Saved = serde_json::from_str(&text).unwrap();
    assert_eq!(saved, s.saved());
    assert!(saved.starts_from(s.start()) && !saved.starts_from(b"x"));
    let (mut again, lost) = Session::restore(PATH, s.start().clone(), Starts::ByGame, saved.clone(), &files).unwrap();
    assert_eq!(lost, []);
    assert!(same_values(&again.file().document().root, &s.file().document().root));
    assert_eq!(again.saved(), s.saved());
    again.undo().unwrap();
    assert!(!again.is_changed());

    // In a new version of the file the sphere is gone.
    let newer = file(&[(List::Initializers, "C_INIT_RingWave"), (List::Initializers, "C_INIT_RandomColor")], &[]);
    let (new, lost) = Session::restore(PATH, newer.write().unwrap().into(), Starts::ByGame, saved, &files).unwrap();
    assert_eq!(lost.len(), 1);
    assert!(lost[0].why.said.starts_with("The “radius max” of “Create within sphere transform” was not changed."));
    assert_eq!(classes(&new, List::Initializers), ["C_INIT_RandomColor", "C_INIT_RingWave"]);
    assert_eq!(classes(&new, List::Operators), ["C_OP_FadeOutSimple"]);
}

#[test]
fn a_session_goes_on_from_its_saved_list() {
    let (files, mut s) = (files(), session());
    s.apply("most", vec![most(9)], &files).unwrap();
    s.apply("end", vec![Op::Remove { target: part(List::Operators, 0, "C_OP_Decay") }], &files).unwrap();
    let text = serde_json::to_string(&s.saved()).unwrap();
    let saved: Saved = serde_json::from_str(&text).unwrap();
    let mut back = Session::resume(PATH, s.start().clone(), s.bytes().clone(), Starts::ByGame, &saved).unwrap();
    assert_eq!((back.changes(), back.bytes(), back.saved()), (s.changes(), s.bytes(), s.saved()));
    back.apply("most", vec![most(12)], &files).unwrap();
    assert_eq!(back.saved().len(), 3);
    // Another start is not the one the list tells of.
    let other = Session::resume(PATH, s.bytes().clone(), s.bytes().clone(), Starts::ByGame, &saved);
    assert_eq!(other.err().unwrap().said, "This effect cannot be edited. The list of changes belongs to another file.");
}

#[test]
fn open_points_come_first_and_missing_files_are_told() {
    let smoke = file(&[(List::Initializers, "C_INIT_CreateWithinSphereTransform")], &[]);
    let mut m = files();
    let mut s = session();
    let far = Field::Transform {
        kind: Choice::Name("PT_TYPE_CONTROL_POINT".into()),
        point: 7,
        use_orientation: true,
        range_max: 0,
        growth_time: 0.0,
        name: String::new(),
    };
    s.apply("far", vec![set(sphere(), &["m_TransformInput"], far)], &m).unwrap();
    let (problems, needs) = s.judge(&m);
    assert_eq!(problems, []);
    let seven = needs.iter().find(|n| n.point == 7).unwrap();
    assert_eq!(
        (seven.is_open, seven.is_value, seven.code, seven.classes.as_slice()),
        (true, false, None, &["C_INIT_CreateWithinSphereTransform".to_owned()][..])
    );
    assert!(needs.windows(2).all(|n| n[0].is_open >= n[1].is_open), "{needs:?}");
    m.0.remove(&compiled(SMOKE));
    let (problems, _) = s.judge(&m);
    assert!(
        problems.iter().any(|p| p.is_error && p.said == "The effect would need “particles/smoke.vpcf”, and neither the game nor your mod has it."),
        "{problems:?}"
    );
    m.0.insert(compiled(SMOKE), smoke.write().unwrap());
    assert_eq!(s.judge(&m).0, []);
}

#[test]
fn it_follows_an_undo_made_elsewhere() {
    let (mut s, files) = (session(), files());
    let start = s.bytes().clone();
    let mut states = vec![start.clone()];
    for n in 1..5 {
        s.apply(&format!("step {n}"), vec![most(n)], &files).unwrap();
        states.push(s.bytes().clone());
    }
    assert!(s.follow(&states[2]).unwrap());
    assert_eq!((s.next_undo(), s.next_redo(), s.bytes()), (Some("step 2"), Some("step 3"), &states[2]));
    assert!(s.follow(&states[4]).unwrap() && s.next_redo().is_none());
    assert!(s.follow(&start).unwrap() && !s.is_changed());
    assert!(!s.follow(b"something else").unwrap());
    assert_eq!(s.bytes(), &start);
}

#[test]
fn only_the_last_steps_are_kept() {
    let (mut s, files) = (session(), files());
    for n in 0..LEVELS as i64 + 5 {
        s.apply("step", vec![most(n + 1)], &files).unwrap();
    }
    let mut back = 0;
    while s.undo().unwrap().is_some() {
        back += 1;
    }
    assert_eq!(back, LEVELS);
    assert!(s.is_changed());
}

#[test]
fn a_file_the_game_refuses_is_not_opened() {
    let e = Session::open(PATH, Bytes::from_static(b"nothing"), Starts::ByGame).unwrap_err();
    assert_eq!(e.said, "This effect cannot be edited. Its file is damaged or too old for the game.");
    assert!(e.detail.is_some() && !e.reopen);
}

#[test]
fn names_are_words() {
    assert_eq!(part_name("C_INIT_CreateWithinSphereTransform"), "Create within sphere transform");
    assert_eq!(part_name("C_OP_DistanceBetweenCPsToCP"), "Distance between CPs to CP");
    assert_eq!(part_name(""), "");
    let names = ["m_flRadiusMax", "m_vecTexturesInput", "m_name", "m_Color", "m_nCP1", "m_"].map(field_name);
    assert_eq!(names, ["radius max", "textures input", "name", "color", "CP1", ""]);
}

#[test]
fn every_kind_of_change_has_a_form_for_the_page() {
    let json = |op: Op| serde_json::to_string(&op).unwrap();
    let size = set(sphere(), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(2.0)));
    let text = r#"{"op":"set","at":{"on":"part","list":"m_Initializers","index":0,"class":"C_INIT_CreateWithinSphereTransform","path":["m_fRadiusMax"]},"value":{"kind":"float_input","source":{"from":"literal","value":2.0},"map":{"map":"direct"}}}"#;
    assert_eq!(json(size.clone()), text);
    // As the page writes them: whole numbers without a point, the map left out.
    let short = text.replace("2.0", "2").replace(r#","map":{"map":"direct"}"#, "");
    assert_eq!(serde_json::from_str::<Op>(&short).unwrap(), size);
    let turn = Op::Turn { target: smoke(), enabled: false };
    assert_eq!(json(turn), r#"{"op":"turn","target":{"on":"child","index":0,"name":"particles/smoke.vpcf"},"enabled":false}"#);
    let item = Op::RemoveItem { at: at(On::System, &["m_a", "3", "m_b"]), index: 1 };
    assert_eq!(json(item.clone()), r#"{"op":"remove_item","at":{"on":"system","path":["m_a",3,"m_b"]},"index":1}"#);
    assert_eq!(serde_json::from_str::<Op>(&json(item.clone())).unwrap(), item);
    assert!(serde_json::from_str::<Op>(r#"{"op":"insert","list":"m_Nothing","index":0,"part":""}"#).is_err());
}

#[test]
fn a_number_that_is_none_is_not_shown() {
    assert_eq!(Field::of(&Value::Vector([0.0, f64::NAN, 0.0])), None);
    assert_eq!(Field::of(&Value::List(vec![Value::Float(1.0), Value::Float(f64::INFINITY)])), None);
    assert!(Field::of(&Value::Float(f64::MAX)).is_some());
}
