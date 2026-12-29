use std::collections::HashMap;

use s2_kv3::same_values;
use s2_particle::typed::{FloatInput, Value, ValueError};
use s2_particle::{Format, List, ParticleFile};

use crate::*;

mod copy;
mod places;
mod stand_in;
mod starts;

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
    let mut noted = |name: &str, point: i64| {
        let mut f = file(&[(List::Emitters, "C_OP_InstantaneousEmitter"), (List::Initializers, "C_INIT_CreateWithinSphereTransform")], &[]);
        let place = Value::Transform(s2_particle::typed::TransformInput::control_point(point).unwrap());
        f.function_mut(List::Initializers, 0).unwrap().set("m_TransformInput", &place).unwrap();
        files.0.insert(format!("particles/{name}.vpcf_c"), f.write().unwrap());
        s.apply("add", vec![Op::AddChild { index: 9, name: format!("particles/{name}.vpcf") }], &files).unwrap()
    };
    let needy = "“needy” has to be told where to be (control point 5), and this effect does not do that. In the game it may be missing, too small or in \
                 the wrong place. Try it there. If it looks wrong, remove it and pick another one.";
    assert_eq!(noted("needy", 5), [needy]);
    let told = "“told” is told where to be by the game while it plays (control point 15), so it can look different here. Look at it in the game before \
                you share the mod.";
    assert_eq!(noted("told", 15), [told]);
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
    let (mut again, lost) = Session::replay(PATH, s.start(), s.start().clone(), Starts::ByGame, saved.clone(), &files).unwrap();
    assert_eq!(lost, []);
    assert!(same_values(&again.file().document().root, &s.file().document().root));
    assert_eq!(again.saved(), s.saved());
    again.undo().unwrap();
    assert!(!again.is_changed());

    // In a new version of the file the sphere is gone.
    let newer = file(&[(List::Initializers, "C_INIT_RingWave"), (List::Initializers, "C_INIT_RandomColor")], &[]);
    let (new, lost) = Session::replay(PATH, s.start(), newer.write().unwrap().into(), Starts::ByGame, saved, &files).unwrap();
    assert_eq!(lost.len(), 1);
    assert!(lost[0].why.said.starts_with("The “radius max” of “Create within sphere transform” was not changed."));
    assert_eq!(classes(&new, List::Initializers), ["C_INIT_RandomColor", "C_INIT_RingWave"]);
    assert_eq!(classes(&new, List::Operators), ["C_OP_FadeOutSimple"]);
}

/// The radius of each sphere, `None` where nothing is stored.
fn radii(s: &Session) -> Vec<Option<Value>> {
    let system = s.file().system();
    system.functions(List::Initializers).iter().filter_map(|e| e.function()).map(|f| f.typed().unwrap().get("m_fRadiusMax").ok().flatten()).collect()
}

#[test]
fn on_a_newer_file_changes_find_the_part_they_were_made_to() {
    let files = files();
    let spheres = |n: usize| -> Vec<(List, &str)> { vec![(List::Initializers, "C_INIT_CreateWithinSphereTransform"); n] };
    let size = |i, v| set(part(List::Initializers, i, "C_INIT_CreateWithinSphereTransform"), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(v)));
    let mut s = session_of(&file(&spheres(2), &[SMOKE]), Starts::ByGame);
    s.apply("a", vec![size(1, 7.0), Op::Turn { target: smoke(), enabled: false }], &files).unwrap();
    // Another part came before them.
    let newer: Vec<_> = [vec![(List::Initializers, "C_INIT_RandomColor")], spheres(2)].concat();
    let (new, lost) = Session::replay(PATH, s.start(), file(&newer, &[SMOKE]).write().unwrap().into(), Starts::ByGame, s.saved(), &files).unwrap();
    assert_eq!(lost, []);
    assert!(radii(&new)[0].is_none() && radii(&new)[1].is_none() && radii(&new)[2].is_some());
    assert!(matches!(&new.changes()[0].op, Op::Set { at, .. } if at.on == part(List::Initializers, 2, "C_INIT_CreateWithinSphereTransform")));
    // With one more of them nobody knows which it was.
    let (new, lost) = Session::replay(PATH, s.start(), file(&spheres(3), &[]).write().unwrap().into(), Starts::ByGame, s.saved(), &files).unwrap();
    assert!(!new.is_changed());
    let said: Vec<&str> = lost.iter().map(|l| l.why.said.as_str()).collect();
    let why = "The new version of the file does not have it, or has another number of them, so it is not sure which one is meant.";
    assert_eq!(said, [format!("The “radius max” of “Create within sphere transform” was not changed. {why}"), format!("“smoke” was not turned off. {why}")]);
    assert!(lost.iter().all(|l| !l.why.reopen));
}

const SPHERE: &str = "C_INIT_CreateWithinSphereTransform";

fn radius(i: usize, v: f64) -> Op {
    set(part(List::Initializers, i, SPHERE), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(v)))
}

/// Spheres of these sizes.
fn balls(sizes: &[f64]) -> ParticleFile {
    let mut f = file(&vec![(List::Initializers, SPHERE); sizes.len()], &[]);
    for (i, v) in sizes.iter().enumerate() {
        radius(i, *v).apply(&mut f, Starts::ByGame).unwrap();
    }
    f
}

fn sizes(f: &ParticleFile) -> Vec<f64> {
    let of = |f: s2_particle::Function| match Field::of(&f.typed().unwrap().get("m_fRadiusMax").unwrap().unwrap()) {
        Some(Field::FloatInput(FloatIn { source: Source::Literal { value }, .. })) => value,
        other => panic!("{other:?}"),
    };
    f.system().functions(List::Initializers).into_iter().filter_map(|e| e.function()).filter(|f| f.class() == SPHERE).map(of).collect()
}

/// The sizes after `ops`, made on spheres of `old`, are made again on `new`, and how many were lost.
fn again(old: &[f64], ops: Vec<Op>, new: &[f64]) -> (Vec<f64>, usize) {
    let mut s = session_of(&balls(old), Starts::ByGame);
    s.apply("a", ops, &files()).unwrap();
    let (s, lost) = Session::replay(PATH, s.start(), balls(new).write().unwrap().into(), Starts::ByGame, s.saved(), &files()).unwrap();
    (sizes(s.file()), lost.len())
}

#[test]
fn among_parts_of_one_kind_a_change_finds_its_own() {
    // The game swapped them, or put one between.
    assert_eq!(again(&[1.0, 2.0], vec![radius(0, 9.0)], &[2.0, 1.0]), (vec![2.0, 9.0], 0));
    assert_eq!(again(&[1.0, 2.0, 3.0], vec![radius(0, 9.0), radius(0, 8.0), radius(2, 7.0)], &[3.0, 2.0, 1.0]), (vec![7.0, 2.0, 8.0], 0));
    // It changed one of them, and that is still the first.
    assert_eq!(again(&[1.0, 2.0], vec![radius(0, 9.0)], &[1.5, 2.0]), (vec![9.0, 2.0], 0));
    // It changed both: they may have changed places too.
    assert_eq!(again(&[1.0, 2.0], vec![radius(1, 9.0)], &[1.5, 2.5]), (vec![1.5, 2.5], 1));
    assert_eq!(again(&[1.0, 2.0, 3.0], vec![radius(1, 9.0)], &[1.5, 2.0, 3.5]), (vec![1.5, 9.0, 3.5], 0), "the one that stayed");
    // The first went and another came after the second: that is not the one.
    assert_eq!(again(&[1.0, 2.0], vec![radius(0, 9.0)], &[2.0, 3.0]), (vec![2.0, 3.0], 1));
    assert_eq!(again(&[1.0, 2.0], vec![radius(1, 9.0)], &[3.0, 1.0]), (vec![3.0, 1.0], 1));
    // Two alike go by order.
    assert_eq!(again(&[1.0, 1.0], vec![radius(1, 9.0)], &[1.0, 1.0]), (vec![1.0, 9.0], 0));
    let gone = Op::Remove { target: part(List::Initializers, 0, SPHERE) };
    assert_eq!(again(&[1.0, 2.0], vec![gone, radius(0, 9.0)], &[2.0, 1.0]), (vec![9.0], 0));
}

/// Two spheres told apart by a second setting, both changed and swapped.
#[test]
fn parts_that_changed_and_swapped_are_told_apart_by_their_other_settings() {
    let speed = |i: usize, v: f64| set(part(List::Initializers, i, SPHERE), &["m_fSpeedMax"], Field::FloatInput(FloatIn::literal(v)));
    let with = |sizes: &[f64], speeds: &[f64]| {
        let mut f = balls(sizes);
        speeds.iter().enumerate().for_each(|(i, v)| drop(speed(i, *v).apply(&mut f, Starts::ByGame).unwrap()));
        f
    };
    let replay = |new: ParticleFile| {
        let mut s = session_of(&with(&[1.0, 2.0], &[10.0, 20.0]), Starts::ByGame);
        s.apply("a", vec![radius(0, 9.0)], &files()).unwrap();
        let (s, lost) = Session::replay(PATH, s.start(), new.write().unwrap().into(), Starts::ByGame, s.saved(), &files()).unwrap();
        (sizes(s.file()), lost.len())
    };
    assert_eq!(replay(with(&[2.5, 1.5], &[20.0, 10.0])), (vec![2.5, 9.0], 0));
    assert_eq!(replay(with(&[2.5, 1.5], &[21.0, 11.0])), (vec![2.5, 1.5], 1), "nothing tells which it is");
}

/// Two settings of life and size: the one of life does not name its attribute, as that is the default.
#[test]
fn life_and_size_are_told_apart_when_both_values_change() {
    const INIT: &str = "C_INIT_InitFloat";
    let float = |i: usize, name: &str, value: Field| set(part(List::Initializers, i, INIT), &[name], value);
    let value = |i: usize, v: f64| float(i, "m_InputValue", Field::FloatInput(FloatIn::literal(v)));
    let of = |rows: &[(Option<i64>, f64)]| {
        let mut f = file(&vec![(List::Initializers, INIT); rows.len()], &[]);
        for (i, (field, v)) in rows.iter().enumerate() {
            value(i, *v).apply(&mut f, Starts::ByGame).unwrap();
            if let Some(n) = field {
                float(i, "m_nOutputField", Field::Int { value: *n }).apply(&mut f, Starts::ByGame).unwrap();
            }
        }
        f
    };
    let values = |f: &ParticleFile| -> Vec<f64> {
        let one = |f: s2_particle::Function| match Field::of(&f.typed().unwrap().get("m_InputValue").unwrap().unwrap()) {
            Some(Field::FloatInput(FloatIn { source: Source::Literal { value }, .. })) => value,
            other => panic!("{other:?}"),
        };
        f.system().functions(List::Initializers).into_iter().filter_map(|e| e.function()).map(one).collect()
    };
    let replay = |old: &[(Option<i64>, f64)], i: usize, new: &[(Option<i64>, f64)]| {
        let mut s = session_of(&of(old), Starts::ByGame);
        s.apply("a", vec![value(i, 9.0)], &files()).unwrap();
        let (s, lost) = Session::replay(PATH, s.start(), of(new).write().unwrap().into(), Starts::ByGame, s.saved(), &files()).unwrap();
        (values(s.file()), lost.len())
    };
    let old = [(None, 1.0), (Some(7), 2.0)];
    assert_eq!(replay(&old, 0, &[(None, 1.5), (Some(7), 2.5)]), (vec![9.0, 2.5], 0));
    assert_eq!(replay(&old, 1, &[(None, 1.5), (Some(7), 2.5)]), (vec![1.5, 9.0], 0));
    assert_eq!(replay(&old, 0, &[(Some(7), 2.5), (None, 1.5)]), (vec![2.5, 9.0], 0), "swapped");
    // The attribute counts for more than the value.
    let named = [(Some(4), 1.0), (Some(7), 2.0)];
    assert_eq!(replay(&named, 0, &[(Some(4), 2.0), (Some(7), 1.0)]), (vec![9.0, 1.0], 0));
    // With another attribute it is another part, whatever changed beside it.
    assert_eq!(replay(&named, 1, &[(Some(4), 1.5), (Some(16), 2.0)]), (vec![1.5, 2.0], 1));
    assert_eq!(replay(&named, 1, &[(Some(4), 1.5), (None, 2.0)]), (vec![1.5, 2.0], 1));
    assert_eq!(replay(&named, 1, &[(Some(16), 2.0), (Some(4), 1.5)]), (vec![2.0, 1.5], 1));
    assert_eq!(replay(&named, 0, &[(Some(4), 1.5), (Some(16), 2.0)]), (vec![9.0, 2.0], 0));
    // The only one left is it with another value, but not with another attribute.
    assert_eq!(replay(&named, 1, &[(Some(4), 1.0), (Some(7), 2.5)]), (vec![1.0, 9.0], 0));
    assert_eq!(replay(&named, 1, &[(Some(4), 1.0), (Some(16), 2.0)]), (vec![1.0, 2.0], 1));
    assert_eq!(replay(&old[1..], 0, &[(Some(16), 2.0)]), (vec![2.0], 1));
    assert_eq!(replay(&old[1..], 0, &[(None, 2.0)]), (vec![2.0], 1));
    // Two of one attribute with new values: not sure.
    assert_eq!(replay(&[(Some(7), 1.0), (Some(7), 2.0)], 0, &[(Some(7), 1.5), (Some(7), 2.5)]), (vec![1.5, 2.5], 1));
    // Twins changed in the same way go by order, others do not.
    assert_eq!(replay(&[(None, 1.0), (None, 1.0)], 1, &[(None, 2.0), (None, 2.0)]), (vec![2.0, 9.0], 0));
    assert_eq!(replay(&[(None, 1.0), (None, 1.0)], 1, &[(None, 2.0), (None, 3.0)]), (vec![2.0, 3.0], 1));
}

/// The control point of a place says what a part works on, how the place is used does not.
#[test]
fn parts_at_other_control_points_are_other_parts() {
    let at = |rows: &[(i64, f64, bool)]| {
        let mut f = balls(&rows.iter().map(|r| r.1).collect::<Vec<_>>());
        for (i, (point, _, turns)) in rows.iter().enumerate() {
            let mut place = s2_particle::typed::TransformInput::control_point(*point).unwrap();
            place.use_orientation = *turns;
            f.function_mut(List::Initializers, i).unwrap().set("m_TransformInput", &Value::Transform(place)).unwrap();
        }
        f
    };
    let replay = |i: usize, new: &[(i64, f64, bool)]| {
        let mut s = session_of(&at(&[(1, 1.0, true), (2, 2.0, true)]), Starts::ByGame);
        s.apply("a", vec![radius(i, 9.0)], &files()).unwrap();
        let (s, lost) = Session::replay(PATH, s.start(), at(new).write().unwrap().into(), Starts::ByGame, s.saved(), &files()).unwrap();
        (sizes(s.file()), lost.len())
    };
    assert_eq!(replay(1, &[(1, 1.5, true), (5, 2.0, true)]), (vec![1.5, 2.0], 1));
    assert_eq!(replay(1, &[(1, 1.0, true), (5, 2.0, true)]), (vec![1.0, 2.0], 1));
    assert_eq!(replay(0, &[(1, 2.0, true), (2, 1.0, true)]), (vec![9.0, 1.0], 0));
    assert_eq!(replay(1, &[(1, 1.5, false), (2, 2.0, false)]), (vec![1.5, 9.0], 0));
}

#[test]
fn what_was_put_in_or_moved_goes_beside_the_same_neighbour() {
    let files = files();
    let ball = |v: f64| PartData(balls(&[v]).system().functions(List::Initializers)[0].function().unwrap().part().unwrap());
    let insert = |index| Op::Insert { list: List::Initializers, index, part: ball(9.0) };
    assert_eq!(again(&[1.0, 2.0], vec![insert(1)], &[2.0, 1.0]).0, [9.0, 2.0, 1.0], "before the 2");
    assert_eq!(again(&[1.0, 2.0], vec![insert(2)], &[1.0, 2.0, 3.0]).0, [1.0, 2.0, 3.0, 9.0], "last stays last");
    assert_eq!(again(&[1.0, 2.0, 3.0], vec![insert(2)], &[5.0]).0, [5.0, 9.0], "no neighbour left");
    let to = |i, to| vec![Op::Move { target: part(List::Initializers, i, SPHERE), to }];
    assert_eq!(again(&[1.0, 2.0, 3.0], to(0, 2), &[2.0, 1.0, 3.0]).0, [2.0, 3.0, 1.0]);
    assert_eq!(again(&[1.0, 2.0, 3.0], to(2, 0), &[2.0, 1.0, 3.0]).0, [2.0, 3.0, 1.0], "before the 1");
    // Emitters too.
    let mut s = session_of(&file(&[], &[SMOKE]), Starts::ByGame);
    let mut more = Memory(files.0.clone());
    more.0.insert("particles/other.vpcf_c".into(), file(&[], &[]).write().unwrap());
    more.0.insert("particles/new.vpcf_c".into(), file(&[], &[]).write().unwrap());
    s.apply("a", vec![Op::AddChild { index: 0, name: "particles/other.vpcf".into() }], &more).unwrap();
    let newer = file(&[], &["particles/new.vpcf", SMOKE]).write().unwrap();
    let (new, lost) = Session::replay(PATH, s.start(), newer.into(), Starts::ByGame, s.saved(), &more).unwrap();
    let names: Vec<String> = new.doc().children.into_iter().map(|c| c.name).collect();
    assert_eq!((names, lost.len()), (vec!["particles/new.vpcf".to_owned(), "particles/other.vpcf".into(), SMOKE.into()], 0));
}

#[test]
fn an_entry_of_a_list_is_changed_only_while_the_list_is_as_long() {
    let files = files();
    let layers = || at(sprites(), &["m_vecTexturesInput"]);
    let glow = |i: &str| set(sprites(), &["m_vecTexturesInput", i, "m_hTexture"], Field::File { name: GLOW.into() });
    let add = |index| Op::AddItem { at: layers(), index, item: None };
    let with = |n: usize| {
        let mut f = file(&[(List::Renderers, "C_OP_RenderSprites")], &[]);
        (0..n).for_each(|i| drop(add(i).apply(&mut f, Starts::ByGame).unwrap()));
        f
    };
    let again = |ops: Vec<Op>, n: usize| {
        let mut s = session_of(&with(2), Starts::ByGame);
        s.apply("a", ops, &files).unwrap();
        let (s, lost) = Session::replay(PATH, s.start(), with(n).write().unwrap().into(), Starts::ByGame, s.saved(), &files).unwrap();
        let f = s.fields(&layers()).err().map(|e| e.said);
        let sprite = s.file().system().functions(List::Renderers)[0].function().unwrap();
        let count = sprite.get("m_vecTexturesInput").map_or(0, |l| l.items().count());
        (count, lost.into_iter().map(|l| l.why.said).collect::<Vec<_>>(), f.is_some())
    };
    assert_eq!(again(vec![glow("1")], 2).1, [""; 0]);
    let said = again(vec![glow("1")], 3).1;
    assert!(
        said.len() == 1 && said[0].ends_with("The list has another length in the new version of the file, so it is not sure which entry is meant."),
        "{said:?}"
    );
    let less = |i| Op::RemoveItem { at: layers(), index: i };
    assert_eq!((again(vec![less(0)], 2).0, again(vec![less(0)], 3).0, again(vec![less(0)], 3).1.len()), (1, 3, 1));
    // One more at the end is that in any list.
    let end = again(vec![add(2)], 3);
    assert_eq!((end.0, end.1.len()), (4, 0));
}

#[test]
fn a_child_without_a_file_is_found_again() {
    let files = files();
    let mut f = file(&[], &[SMOKE]);
    Op::Reset { at: at(smoke(), &["m_ChildRef"]) }.apply(&mut f, Starts::ByGame).unwrap();
    let nameless = On::Child { index: 0, name: String::new() };
    let mut s = session_of(&f, Starts::ByGame);
    assert_eq!(s.file().system().children()[0].name(), None);
    s.apply("a", vec![Op::Turn { target: nameless, enabled: false }], &files).unwrap();
    let (new, lost) = Session::replay(PATH, s.start(), s.start().clone(), Starts::ByGame, s.saved(), &files).unwrap();
    assert_eq!((lost, new.changes()), (vec![], s.changes()));
}

#[test]
fn one_change_the_newer_game_refuses_costs_no_other() {
    let (mut s, all) = (session(), files());
    s.apply("a", vec![most(24), Op::AddChild { index: 9, name: "particles/other.vpcf".into() }], &{
        let mut f = files();
        f.0.insert("particles/other.vpcf_c".into(), file(&[], &[]).write().unwrap());
        f
    })
    .unwrap();
    // The other effect is gone from the game.
    let (new, lost) = Session::replay(PATH, s.start(), s.start().clone(), Starts::ByGame, s.saved(), &all).unwrap();
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0].why.said, "“other” was not added. The effect would need “particles/other.vpcf”, and neither the game nor your mod has it.");
    assert_eq!(new.changes().len(), 1);
    let e = Session::replay(PATH, b"x", s.start().clone(), Starts::ByGame, s.saved(), &all).unwrap_err();
    assert_eq!(e.said, "Your changes were not made again. The list of changes belongs to another file.");
}

#[test]
fn a_new_part_of_every_offered_class_goes_in_and_shows_its_settings() {
    let (mut s, files) = (session(), files());
    for list in List::ALL {
        let all = s.addable(list);
        assert!(!all.is_empty(), "{list:?}");
        assert!(all.iter().all(|p| p.class.starts_with("C_")), "{all:?}");
        for p in all {
            let fields = s.part_fields(list, &p.part).unwrap();
            assert!(fields.iter().all(|f| f.state != ValueState::Stored), "{}", p.class);
            s.apply("add", vec![Op::Insert { list, index: 99, part: p.part }], &files).unwrap_or_else(|e| panic!("{}: {e:?}", p.class));
            assert_eq!(classes(&s, list).last().unwrap(), p.class);
            s.undo().unwrap();
        }
    }
    let sprites = s.addable(List::Renderers).into_iter().find(|p| p.class == "C_OP_RenderSprites").unwrap();
    assert_eq!(sprites.name, "Render sprites");
    let e = s.part_fields(List::Operators, &sprites.part).unwrap_err();
    assert_eq!(e.said, "“Render sprites” cannot be added here. “Render sprites” does not belong there. It goes under “How it is drawn”.");
}

#[test]
fn a_part_of_another_effect_comes_with_its_settings() {
    let (mut s, files) = (session(), files());
    let mut other = session_of(&file(&[(List::Initializers, "C_INIT_CreateWithinSphereTransform")], &[SMOKE]), Starts::ByGame);
    other.apply("size", vec![set(sphere(), &["m_fRadiusMax"], Field::FloatInput(FloatIn::literal(7.0)))], &files).unwrap();
    let taken = other.part(&sphere()).unwrap();
    let shown = s.part_fields(List::Initializers, &taken).unwrap();
    let radius = shown.iter().find(|f| f.field == "m_fRadiusMax").unwrap();
    assert_eq!((radius.state, &radius.value), (ValueState::Stored, &Some(Field::FloatInput(FloatIn::literal(7.0)))));
    s.apply("take", vec![Op::Insert { list: List::Initializers, index: 1, part: taken.clone() }], &files).unwrap();
    assert_eq!(s.part(&part(List::Initializers, 1, "C_INIT_CreateWithinSphereTransform")).unwrap(), taken);
    assert!(s.part(&part(List::Initializers, 9, "C_INIT_RingWave")).unwrap_err().reopen);
    let child = other.part(&smoke()).unwrap();
    s.apply("child", vec![Op::InsertChild { index: 9, child }], &files).unwrap();
    assert_eq!(s.doc().children.len(), 2);
}

#[test]
fn a_child_can_start_another_file() {
    let (mut s, mut files) = (session(), files());
    let own = files.0[&compiled(SMOKE)].clone();
    files.0.insert("particles/deadforge/a/smoke.vpcf_c".into(), own);
    s.apply("own", vec![Op::repoint(0, SMOKE, "particles/deadforge/a/smoke.vpcf_c")], &files).unwrap();
    assert_eq!(s.doc().children[0].name, "particles/deadforge/a/smoke.vpcf");
    refused(
        &mut s,
        vec![Op::repoint(0, "particles/deadforge/a/smoke.vpcf", "particles/gone.vpcf_c")],
        &files,
        "The “child ref” of “smoke” was not changed. The effect would need “particles/gone.vpcf”, and neither the game nor your mod has it.",
    );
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
fn a_part_that_reads_a_snapshot_knows_what_makes_it() {
    let mut f = file(&[(List::Initializers, "C_INIT_InitFromCPSnapshot"), (List::Emitters, "C_OP_InstantaneousEmitter")], &[]);
    f.function_mut(List::Initializers, 0).unwrap().set("m_nControlPointNumber", &Value::Int(5)).unwrap();
    f.definition_mut().unwrap().set("m_hSnapshot", &Value::Resource("models/a.vsnap".into())).unwrap();
    let of = |f: &ParticleFile| {
        let s = session_of(f, Starts::ByGame);
        let all = s.snapshots();
        assert_eq!(all.len(), 1, "the emitter reads none by itself");
        (all[0].index, all[0].point, all[0].made_by.clone(), all[0].chosen_at, s.judge(&files()).1.iter().any(|n| n.no_snapshot))
    };
    assert_eq!(of(&f), (0, 5, None, Some(0), true), "chosen for another point");
    f.definition_mut().unwrap().set("m_nSnapshotControlPoint", &Value::Int(5)).unwrap();
    assert_eq!(of(&f), (0, 5, None, Some(5), false));
    const BOLT: &str = "C_OP_LightningSnapshotGenerator";
    let mut o = f.insert_function(List::PreEmission, 0, BOLT).unwrap();
    o.set("m_nCPSnapshot", &Value::Int(5)).unwrap();
    f.definition_mut().unwrap().set("m_hSnapshot", &Value::Resource(String::new())).unwrap();
    assert_eq!(of(&f), (0, 5, Some(BOLT.into()), None, false));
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
    let mut s = Session::open("particles/new.vpcf_c", ParticleFile::new().unwrap().write().unwrap().into(), Starts::ByGame).unwrap();
    for list in [List::Emitters, List::Initializers] {
        let part = s.common(list).into_iter().find(|p| p.name.contains("of a snapshot")).unwrap().part;
        s.apply("add", vec![Op::Insert { list, index: 0, part }], &m).unwrap();
    }
    let (_, needs) = s.judge(&m);
    assert_eq!(needs.iter().map(|n| (n.point, n.is_open, n.is_snapshot, n.no_snapshot)).collect::<Vec<_>>(), [(0, true, true, true)]);
    let s = session();
    m.0.remove(&compiled(SMOKE));
    let (problems, _) = s.judge(&m);
    assert!(
        problems.iter().any(|p| p.is_error && p.said == "The effect would need “particles/smoke.vpcf”, and neither the game nor your mod has it."),
        "{problems:?}"
    );
    m.0.insert(compiled(SMOKE), smoke.write().unwrap());
    assert_eq!(s.judge(&m).0, []);
}

/// The toolkit's list of kinds is open, so the compiler does not tell of a new one.
#[test]
fn every_way_to_decide_a_number_can_be_edited() {
    use s2_particle::typed::{EnumValue, FloatMap, FloatSource};
    const KIND: &str = "ParticleFloatType_t";
    let mut typed = 0;
    for (name, _) in s2_particle::schema::schema().enum_named(KIND).unwrap().values {
        // Only the type is stored, and the reader says which kind that is.
        let source = FloatSource::Other(EnumValue::named(KIND, name).unwrap());
        let mut f = file(&[(List::Initializers, SPHERE)], &[]);
        let mut o = f.function_mut(List::Initializers, 0).unwrap();
        o.set("m_fRadiusMax", &Value::FloatInput(FloatInput { source, map: FloatMap::Direct })).unwrap();
        let read = o.as_ref().get("m_fRadiusMax").unwrap().unwrap();
        let Value::FloatInput(input) = &read else { panic!("{name}: {read:?}") };
        if matches!(input.source, FloatSource::Other(_)) {
            continue;
        }
        typed += 1;
        let shown = Field::of(&read).unwrap_or_else(|| panic!("{name} has no case in FloatIn::of"));
        assert!(!matches!(&shown, Field::FloatInput(FloatIn { source: Source::Other { .. }, .. })), "{name}");
        let kind = s2_particle::schema::Type::FloatInput("CPerParticleFloatInput");
        assert_eq!(shown.value(kind).unwrap(), read, "{name}");
    }
    assert!(typed > 20, "{typed}");
}

/// Each number of an input is another one, so none can take the place of another.
#[test]
fn inputs_come_back_as_they_were_put_in() {
    let n = |name: &str| Choice::Name(name.into());
    let bias = || Bias { shape: n("PF_BIAS_TYPE_GAIN"), parameter: 0.25 };
    let key = |x, y, slope_in, slope_out| Key { x, y, slope_in, slope_out };
    let curve = Curve {
        keys: vec![key(0.0, 1.0, 2.0, 3.0), key(0.5, 4.0, 5.0, 6.0)],
        tangents: vec![("CURVE_TANGENT_FREE".into(), "CURVE_TANGENT_LINEAR".into()), ("CURVE_TANGENT_LINEAR".into(), "CURVE_TANGENT_FREE".into())],
        min: [0.0, 1.0],
        max: [0.5, 4.0],
    };
    let noise = Noise {
        position_attribute: 2,
        point: 5,
        output: [1.0, 2.0],
        scale: 3.0,
        offset_rate: [4.0, 5.0, 6.0],
        offset: 7.0,
        octaves: 2,
        turbulence: n("PF_NOISE_TURB_FEEDBACK"),
        turbulence_scale: 8.0,
        turbulence_mix: 0.75,
        shape: n("PF_NOISE_TYPE_SIMPLEX"),
        modifier: n("PF_NOISE_MODIFIER_LINES"),
    };
    let mode = || n("PF_INPUT_MODE_LOOPED");
    let random = |sign_flip| Source::Random { min: 1.0, max: 2.0, mode: n("PF_RANDOM_MODE_VARYING"), seed: 3, sign_flip };
    let all = [
        FloatIn { source: random(true), map: Map::Direct },
        FloatIn { source: random(false), map: Map::Times { factor: 4.0 } },
        FloatIn {
            source: Source::RandomBiased { min: 1.0, max: 2.0, mode: n("PF_RANDOM_MODE_VARYING"), seed: 3, sign_flip: true, bias: bias() },
            map: Map::Direct,
        },
        FloatIn { source: Source::Noise(noise), map: Map::Direct },
        FloatIn { source: Source::ParticleNumber { reverse: true }, map: Map::Mod { divisor: 5.0 } },
        FloatIn { source: Source::VectorAttribute { attribute: 6, component: 2 }, map: Map::Remap { input: [1.0, 2.0], output: [3.0, 4.0], mode: mode() } },
        FloatIn {
            source: Source::Point { point: 7, component: 1 },
            map: Map::RemapBiased { input: [1.0, 2.0], output: [3.0, 4.0], mode: mode(), bias: bias() },
        },
        FloatIn { source: Source::ParticleLife, map: Map::Curve { curve, mode: mode() } },
        FloatIn { source: Source::EffectAge, map: Map::Notched { range: [1.0, 2.0], outside: 3.0, inside: 4.0 } },
    ];
    let between = |clamped| VecIn::Between {
        input: Box::new(FloatIn { source: Source::ParticleLife, map: Map::Direct }),
        range: [1.0, 2.0],
        output: [[3.0, 4.0, 5.0], [6.0, 7.0, 8.0]],
        clamped,
    };
    let vectors = [
        between(true),
        between(false),
        VecIn::Random { min: [1.0, 2.0, 3.0], max: [4.0, 5.0, 6.0] },
        VecIn::RandomOffset { min: [1.0, 2.0, 3.0], max: [4.0, 5.0, 6.0], attribute: 21, scale: [7.0, 8.0, 9.0] },
        VecIn::PointDelta { point: 5, to: 6 },
    ];
    let floats = all.into_iter().map(|f| ("m_fRadiusMax", Field::FloatInput(f)));
    for (name, value) in floats.chain(vectors.into_iter().map(|input| ("m_vecDistanceBias", Field::VecInput { input }))) {
        let (mut s, files) = (session(), files());
        s.apply("input", vec![set(sphere(), &[name], value.clone())], &files).unwrap_or_else(|e| panic!("{value:?}: {e:?}"));
        let again = Session::open(PATH, s.bytes().clone(), Starts::ByGame).unwrap();
        let shown = again.fields(&at(sphere(), &[])).unwrap();
        assert_eq!(shown.iter().find(|f| f.field == name).unwrap().value, Some(value));
    }
}

#[test]
fn a_duplicate_comes_after_the_first_one_and_may_wait_for_the_end() {
    let (mut s, files) = (session(), files());
    s.apply("end", vec![Op::Duplicate { target: smoke() }, set(On::Child { index: 1, name: SMOKE.into() }, &["m_bEndCap"], Field::Bool { on: true })], &files)
        .unwrap();
    assert_eq!(s.doc().children.iter().map(|c| (c.index, c.end_cap)).collect::<Vec<_>>(), [(0, false), (1, true)]);
    s.apply("one", vec![Op::Turn { target: smoke(), enabled: false }, Op::Duplicate { target: smoke() }], &files).unwrap();
    assert_eq!(s.doc().children.iter().map(|c| (c.enabled, c.end_cap)).collect::<Vec<_>>(), [(false, false), (false, false), (true, true)]);
    refused(&mut s, vec![most(-5)], &files, "The “max particles” of the emitter was not changed. There cannot be fewer than 0 particles.");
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
    assert_eq!(e.said, "This effect cannot be edited. Its file is damaged.");
    assert!(e.detail.is_some() && !e.reopen);
}

/// The bytes of `f`, said to be of the format `id`.
fn of_format(f: &ParticleFile, id: [u8; 16]) -> Vec<u8> {
    let (mut bytes, now) = (f.write().unwrap(), Format::CURRENT.guid().unwrap().0);
    let at = bytes.windows(16).position(|w| w == now).unwrap();
    bytes[at..at + 16].copy_from_slice(&id);
    bytes
}

#[test]
fn a_file_of_a_newer_game_is_not_called_damaged() {
    let not = |id| Session::open(PATH, of_format(&hat(), id).into(), Starts::ByGame).unwrap_err().said;
    let newer = "It was made for a newer version of the game than this version of Deadforge knows.";
    assert_eq!(not([0xab; 16]), format!("This effect cannot be edited. {newer}"));
    assert_eq!(not(Format::Vpcf(40).guid().unwrap().0), "This effect cannot be edited. It is too old for the game.");
    // The same words for one that is only checked.
    let file = ParticleFile::read(&of_format(&hat(), [0xab; 16])).unwrap();
    let report = s2_particle::validate::validate(&file, None);
    let said: Vec<String> = report.errors().map(|p| refusal::Why::problem(p, &file).refuse("").said).collect();
    assert_eq!(said, [format!(" {newer}")]);
}

const BOLT: &str = "C_OP_LightningSnapshotGenerator";

/// The points where the bolt of `f` starts and ends.
fn bolt_ends(f: &ParticleFile) -> [Option<Value>; 2] {
    let all = f.system().functions(List::PreEmission);
    let path = all[0].function().unwrap().get("m_PathParams").unwrap().to_value();
    ["m_nStartControlPointNumber", "m_nEndControlPointNumber"]
        .map(|k| path.get(k).and_then(|v| if let s2_kv3::Value::Int(n) = v { Some(Value::Int(*n)) } else { None }))
}

#[test]
fn changes_saved_before_the_ends_of_a_bolt_moved_go_to_their_new_place() {
    let bolt = || file(&[(List::PreEmission, BOLT)], &[]);
    let old: Bytes = of_format(&bolt(), Format::Vpcf(66).guid().unwrap().0).into();
    let there = |path: &str| format!(r#""at":{{"on":"part","list":"m_PreEmissionOperators","index":0,"class":"{BOLT}","path":["{path}"]}}"#);
    let saved =
        |ops: &[String]| -> Saved { serde_json::from_str(&format!(r#"{{"start":"{}","changes":[{}]}}"#, blake3::hash(&old).to_hex(), ops.join(","))).unwrap() };
    let set = |path: &str, n: i64| {
        format!(r#"{{"op":"set",{},"value":{},"was":{{"state":"unset"}}}}"#, there(path), serde_json::to_string(&Field::Int { value: n }).unwrap())
    };
    let int = |n| Some(Value::Int(n));
    let files = files();

    // The game's new version of the file has something else about it.
    let mut new = bolt();
    new.function_mut(List::PreEmission, 0).unwrap().set("m_flSegments", &Value::FloatInput(FloatInput::literal(8.0))).unwrap();
    let new: Bytes = new.write().unwrap().into();
    let (s, lost) = Session::replay(PATH, &old, new.clone(), Starts::ByGame, saved(&[set("m_nCPStartPnt", 7)]), &files).unwrap();
    assert_eq!((bolt_ends(s.file()), lost), ([int(7), int(1)], vec![]));
    let (s, lost) = Session::replay(PATH, &old, new, Starts::ByGame, saved(&[set("m_nCPStartPnt", 7), set("m_nCPEndPnt", 9)]), &files).unwrap();
    assert_eq!((bolt_ends(s.file()), lost), ([int(7), int(9)], vec![]));
    assert_eq!(ParticleFile::read(s.bytes()).unwrap().format(), Format::CURRENT);

    // The older format had no path: an end that was not set is 1 there.
    let list = saved(&[set("m_nCPEndPnt", 9)]);
    let nine = Session::replay(PATH, &old, old.clone(), Starts::ByGame, list.clone(), &files).unwrap().0;
    let mut went = Session::resume(PATH, old.clone(), nine.bytes().clone(), Starts::ByGame, &list).unwrap();
    went.apply("reset", vec![Op::Reset { at: at(part(List::PreEmission, 0, BOLT), &["m_PathParams", "m_nEndControlPointNumber"]) }], &files).unwrap();
    assert_eq!((bolt_ends(went.file()), went.is_changed()), ([int(0), int(1)], false));

    // Of the same start the list goes on, and one more change of the setting is no second one.
    let made: Bytes = s.bytes().clone();
    let mut s = Session::resume(PATH, old.clone(), made, Starts::ByGame, &saved(&[set("m_nCPEndPnt", 9)])).unwrap();
    let on = part(List::PreEmission, 0, BOLT);
    s.apply("end", vec![Op::Set { at: at(on, &["m_PathParams", "m_nEndControlPointNumber"]), value: Field::Int { value: 5 } }], &files).unwrap();
    assert_eq!((s.changes().len(), bolt_ends(s.file())), (1, [int(7), int(5)]));
}

#[test]
fn a_bolt_between_other_points_is_another_bolt() {
    let bolt = |ends: [Option<i64>; 2], segments: f64| {
        let mut f = file(&[(List::PreEmission, BOLT)], &[]);
        let mut o = f.function_mut(List::PreEmission, 0).unwrap();
        o.set("m_flSegments", &Value::FloatInput(FloatInput::literal(segments))).unwrap();
        for (name, end) in ["m_nStartControlPointNumber", "m_nEndControlPointNumber"].into_iter().zip(ends) {
            let Some(end) = end else { continue };
            o.object("m_PathParams").unwrap().set(name, &Value::Int(end)).unwrap();
        }
        f
    };
    let lost = |old: [Option<i64>; 2], new: [Option<i64>; 2]| {
        let mut s = session_of(&bolt(old, 4.0), Starts::ByGame);
        let offset = set(part(List::PreEmission, 0, BOLT), &["m_flOffset"], Field::FloatInput(FloatIn::literal(9.0)));
        s.apply("a", vec![offset], &files()).unwrap();
        Session::replay(PATH, s.start(), bolt(new, 8.0).write().unwrap().into(), Starts::ByGame, s.saved(), &files()).unwrap().1.len()
    };
    assert_eq!(lost([Some(1), Some(2)], [Some(3), Some(4)]), 1);
    assert_eq!(lost([Some(1), Some(2)], [Some(1), Some(4)]), 1);
    assert_eq!(lost([Some(1), Some(2)], [Some(1), Some(2)]), 0);
    // Said or not, it goes from 0 to 1.
    assert_eq!(lost([None, None], [Some(0), Some(1)]), 0);
    assert_eq!(lost([None, None], [Some(0), Some(0)]), 1);
    // A stored path without an end goes to 0.
    let of = |old: ParticleFile, new: [Option<i64>; 2]| {
        let mut s = session_of(&old, Starts::ByGame);
        let offset = set(part(List::PreEmission, 0, BOLT), &["m_flOffset"], Field::FloatInput(FloatIn::literal(9.0)));
        s.apply("a", vec![offset], &files()).unwrap();
        Session::replay(PATH, s.start(), bolt(new, 8.0).write().unwrap().into(), Starts::ByGame, s.saved(), &files()).unwrap().1.len()
    };
    assert_eq!([Some(0), Some(1)].map(|end| of(bolt_without_end(true), [Some(3), end])), [0, 1]);
}

/// Lightning whose path is not stored, or is stored with a start alone.
fn bolt_without_end(is_stored: bool) -> ParticleFile {
    let mut f = file(&[(List::PreEmission, BOLT)], &[]);
    if is_stored {
        let mut o = f.function_mut(List::PreEmission, 0).unwrap();
        let mut path = o.object("m_PathParams").unwrap();
        path.set("m_nStartControlPointNumber", &Value::Int(3)).unwrap();
        path.reset("m_nEndControlPointNumber").unwrap();
    }
    f
}

/// Without a path the class says 1; a stored one is read by itself.
#[test]
fn an_end_of_a_bolt_that_is_not_set_is_point_1_without_a_path_and_0_in_one() {
    let end = || at(part(List::PreEmission, 0, BOLT), &["m_PathParams", "m_nEndControlPointNumber"]);
    let to = |value| Op::Set { at: end(), value: Field::Int { value } };
    let shown = |s: &Session| {
        let above = At { path: end().path[..1].to_vec(), ..end() };
        let Some(Field::Int { value }) = s.fields(&above).unwrap().into_iter().find(|f| f.field == "m_nEndControlPointNumber").unwrap().value else { panic!() };
        value
    };
    for (is_stored, unset) in [(false, 1), (true, 0)] {
        let mut s = session_of(&bolt_without_end(is_stored), Starts::ByGame);
        assert_eq!(shown(&s), unset);
        s.apply("nothing to reset", vec![Op::Reset { at: end() }], &files()).unwrap();
        assert!(shown(&s) == unset && !s.is_changed(), "{is_stored}");
        s.apply("the other", vec![to(1 - unset)], &files()).unwrap();
        assert_eq!((shown(&s), bolt_ends(s.file())[1].clone()), (1 - unset, Some(Value::Int(1 - unset))), "{is_stored}");
        // As the page goes back, by what the change says was there, and by a plain reset.
        let was = s.changes().iter().find_map(|c| c.was.clone()).unwrap();
        let back = if let Original::Stored { value } = was { Op::Set { at: end(), value: *value } } else { Op::Reset { at: end() } };
        for back in [back, Op::Reset { at: end() }] {
            s.apply("back", vec![back], &files()).unwrap();
            assert!(shown(&s) == unset && !s.is_changed() && s.bytes() == s.start(), "{is_stored}");
            s.apply("the other", vec![to(1 - unset)], &files()).unwrap();
        }
    }
}

/// The path goes only when nothing in it is left, and an end of the file's own comes back.
#[test]
fn a_reset_end_of_a_bolt_is_what_the_file_had() {
    let ends = |name: &str| at(part(List::PreEmission, 0, BOLT), &["m_PathParams", name]);
    let (start, end) = (|| ends("m_nStartControlPointNumber"), || ends("m_nEndControlPointNumber"));
    let to = |at, value| vec![Op::Set { at, value: Field::Int { value } }];
    let mut s = session_of(&bolt_without_end(false), Starts::ByGame);
    s.apply("start", to(start(), 7), &files()).unwrap();
    s.apply("end", to(end(), 5), &files()).unwrap();
    s.apply("reset", vec![Op::Reset { at: end() }], &files()).unwrap();
    assert_eq!(bolt_ends(s.file()), [Some(Value::Int(7)), Some(Value::Int(1))]);
    s.apply("reset", vec![Op::Reset { at: start() }], &files()).unwrap();
    assert!(!s.is_changed() && s.file().system().functions(List::PreEmission)[0].function().unwrap().get("m_PathParams").is_none());

    let mut own = bolt_without_end(true);
    own.function_mut(List::PreEmission, 0).unwrap().object("m_PathParams").unwrap().set("m_nEndControlPointNumber", &Value::Int(9)).unwrap();
    let mut s = session_of(&own, Starts::ByGame);
    s.apply("end", to(end(), 5), &files()).unwrap();
    s.apply("reset", vec![Op::Reset { at: end() }], &files()).unwrap();
    assert!(!s.is_changed() && bolt_ends(s.file())[1] == Some(Value::Int(9)));
}

/// The end comes into the file beside another change, so it has none of its own.
#[test]
fn an_end_stored_beside_a_changed_start_stays_the_games_own() {
    let on = |index| part(List::PreEmission, index, BOLT);
    let ends = |index, name: &str| at(on(index), &["m_PathParams", name]);
    let (start, end) = (|i| ends(i, "m_nStartControlPointNumber"), |i| ends(i, "m_nEndControlPointNumber"));
    let reset = |at| vec![Op::Reset { at }];
    let shown = |s: &Session, index| {
        let all = s.fields(&at(on(index), &["m_PathParams"])).unwrap();
        let f = all.into_iter().find(|f| f.field == "m_nEndControlPointNumber").unwrap();
        (f.state, f.value)
    };
    let own = || (ValueState::Default, Some(Field::Int { value: 1 }));
    let begun = || {
        let mut s = session_of(&bolt_without_end(false), Starts::ByGame);
        s.apply("start", vec![Op::Set { at: start(0), value: Field::Int { value: 7 } }], &files()).unwrap();
        s
    };
    for order in [[end(0), start(0)], [start(0), end(0)]] {
        let mut s = begun();
        assert_eq!((bolt_ends(s.file()), shown(&s, 0)), ([Some(Value::Int(7)), Some(Value::Int(1))], own()));
        for at in order {
            s.apply("reset", reset(at), &files()).unwrap();
            assert_eq!(shown(&s, 0), own());
        }
        assert!(!s.is_changed() && s.bytes() == s.start());
    }
    // Points with other numbers, and a part that stands elsewhere now.
    let mut s = session_of(&bolt_without_end(false), Starts::AsChild);
    s.apply("points", vec![Op::Renumber { points: vec![(1, 9)] }], &files()).unwrap();
    assert_eq!(shown(&s, 0), (ValueState::Stored, Some(Field::Int { value: 9 })));
    s.apply("reset", reset(end(0)), &files()).unwrap();
    assert_eq!(shown(&s, 0), own());

    // Each is judged by where it came from, wherever it stands.
    let mut two = bolt_without_end(true);
    two.insert_function(List::PreEmission, 0, BOLT).unwrap();
    let mut s = session_of(&two, Starts::ByGame);
    s.apply("start", vec![Op::Set { at: start(0), value: Field::Int { value: 7 } }], &files()).unwrap();
    s.apply("move", vec![Op::Move { target: on(0), to: 1 }], &files()).unwrap();
    s.apply("copy", vec![Op::Duplicate { target: on(1) }], &files()).unwrap();
    s.apply("remove", vec![Op::Remove { target: on(1) }], &files()).unwrap();
    s.apply("end", vec![Op::Set { at: end(0), value: Field::Int { value: 1 } }], &files()).unwrap();
    assert_eq!((shown(&s, 0).0, shown(&s, 1)), (ValueState::Stored, own()));
    for index in [0, 1] {
        s.apply("reset", reset(end(index)), &files()).unwrap();
    }
    assert_eq!((shown(&s, 0), shown(&s, 1)), ((ValueState::Default, Some(Field::Int { value: 0 })), own()));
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

#[test]
fn parts_say_what_they_write_and_draw() {
    let mut f = file(&[(List::Initializers, "C_INIT_InitFloat"), (List::Initializers, "C_INIT_InitFloat"), (List::Emitters, "C_OP_InstantaneousEmitter")], &[]);
    f.function_mut(List::Initializers, 1).unwrap().set("m_nOutputField", &Value::Int(7)).unwrap();
    f.insert_function(List::Renderers, 0, "C_OP_RenderSprites").unwrap();
    let mut s = session_of(&f, Starts::ByGame);
    let on = || On::Part { list: List::Renderers, index: 0, class: "C_OP_RenderSprites".into() };
    let add = Op::AddItem { at: at(on(), &["m_vecTexturesInput"]), index: 0, item: None };
    s.apply("glow", vec![add, set(on(), &["m_vecTexturesInput", "0", "m_hTexture"], Field::File { name: GLOW.into() })], &files()).unwrap();
    let doc = s.doc();
    let of = |list: &str| doc.lists.iter().find(|l| l.list == list).unwrap().parts.iter().map(|p| (p.writes, p.texture.as_deref())).collect::<Vec<_>>();
    assert_eq!(of("m_Initializers"), [(Some(3), None), (Some(7), None)]);
    assert_eq!((of("m_Emitters"), of("m_Renderers")), (vec![(None, None)], vec![(None, Some(GLOW))]));
}

#[test]
fn only_plain_textures_that_are_there_are_offered() {
    let mut m = Memory::default();
    assert!(plain_textures(&m).is_empty());
    m.0.insert("materials/default/default_normal.vtex_c".into(), Vec::new());
    let all = serde_json::to_value(plain_textures(&m)).unwrap();
    assert_eq!((all.as_array().unwrap().len(), &all[0]["name"], &all[0]["layer"]), (1, &"Flat normal".into(), &"SPRITECARD_TEXTURE_NORMALMAP".into()));
}
