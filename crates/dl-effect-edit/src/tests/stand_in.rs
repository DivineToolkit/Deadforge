use s2_particle::typed::TransformInput;

use super::*;

const NEW: &str = "particles/new.vpcf_c";

/// `(name, points)` of each set of start values.
fn starts(f: &ParticleFile) -> Vec<(String, Vec<i64>)> {
    let d = f.system().typed().unwrap();
    let text = |v: Option<Value>| if let Some(Value::String(s)) = v { s } else { String::new() };
    let int = |v: Option<Value>| if let Some(Value::Int(i)) = v { i } else { 0 };
    let sets = d.objects("m_controlPointConfigurations").unwrap();
    let points = |c: &s2_particle::typed::ObjectRef<'_>| c.objects("m_drivers").unwrap().iter().map(|d| int(d.get("m_iControlPoint").unwrap())).collect();
    sets.iter().map(|c| (text(c.get("m_name").unwrap()), points(c))).collect()
}

fn with_starts(mut f: ParticleFile, sets: &[(&str, &[i64])]) -> ParticleFile {
    let mut d = f.definition_mut().unwrap();
    for (name, points) in sets {
        let mut c = d.add_item("m_controlPointConfigurations", 99).unwrap();
        c.set("m_name", &Value::String((*name).into())).unwrap();
        for p in *points {
            c.add_item("m_drivers", 99).unwrap().set("m_iControlPoint", &Value::Int(*p)).unwrap();
        }
    }
    f
}

fn replace(with: &ParticleFile) -> Op {
    Op::Replace { name: "new".into(), file: WholeFile(with.write().unwrap().into()) }
}

#[test]
fn another_effect_takes_the_place_and_keeps_the_start_values_the_game_asks_for() {
    let mut s = session_of(&with_starts(hat(), &[("preview", &[0, 1]), ("game", &[0])]), Starts::ByGame);
    let start = s.bytes().clone();
    s.apply("put", vec![replace(&file(&[], &[SMOKE]))], &files()).unwrap();
    assert!(s.file().system().functions(List::Renderers).is_empty());
    assert_eq!(s.file().system().children().len(), 1);
    assert_eq!(starts(s.file()), [("preview".into(), vec![0, 1]), ("game".into(), vec![0])]);
    assert_eq!(s.saved().replaced_by(), Some("new"));
    // Kept as text, and made again on a newer file.
    let saved: Saved = serde_json::from_str(&serde_json::to_string(&s.saved()).unwrap()).unwrap();
    assert_eq!(saved, s.saved());
    let newer: Bytes = with_starts(hat(), &[("game", &[0, 4])]).write().unwrap().into();
    let (again, lost) = Session::replay(PATH, &start, newer, Starts::ByGame, saved, &files()).unwrap();
    assert!(lost.is_empty());
    assert_eq!((starts(again.file()), again.file().system().children().len()), (vec![("game".into(), vec![0, 4])], 1));
    s.undo().unwrap();
    assert_eq!(*s.bytes(), start);
}

#[test]
fn start_values_of_both_come_together_by_name() {
    let mut s = session_of(&with_starts(hat(), &[("game", &[0, 1])]), Starts::ByGame);
    s.apply("put", vec![replace(&with_starts(file(&[], &[SMOKE]), &[("other", &[5]), ("game", &[1, 7])]))], &files()).unwrap();
    assert_eq!(starts(s.file()), [("game".into(), vec![0, 1, 7]), ("other".into(), vec![5])]);
    // Without a set of that name the first one's points are there too.
    let mut s = session_of(&with_starts(hat(), &[("game", &[0])]), Starts::ByGame);
    s.apply("put", vec![replace(&with_starts(file(&[], &[SMOKE]), &[("other", &[5])]))], &files()).unwrap();
    assert_eq!(starts(s.file()), [("game".into(), vec![0, 5]), ("other".into(), vec![5])]);
}

#[test]
fn only_what_was_changed_by_hand_counts_as_that() {
    let mut s = session();
    let end = End { seconds: 1.0, way: Way::Fade }.op().unwrap();
    s.apply("put", vec![replace(&file(&[], &[SMOKE])), end], &files()).unwrap();
    assert_eq!((s.saved().by_hand(), s.saved().listed()), (0, 2));
    s.apply("more", vec![Op::AddChild { index: 1, name: SMOKE.into() }], &files()).unwrap();
    assert_eq!(s.saved().by_hand(), 1);
    // The same part, but picked in the editor.
    let mut s = session();
    let Op::Insert { list, part, .. } = End { seconds: 1.0, way: Way::Fade }.op().unwrap() else { unreachable!() };
    s.apply("stop", vec![Op::Insert { list, index: s.file().system().functions(list).len(), part }], &files()).unwrap();
    assert_eq!((s.saved().by_hand(), s.saved().listed()), (1, 1));
}

#[test]
fn an_effect_draws_when_something_switched_on_does() {
    let mut m = files();
    m.0.insert(PATH.into(), hat().write().unwrap());
    let mut put = |f: &ParticleFile| {
        m.0.insert(NEW.into(), f.write().unwrap());
        draws(NEW, &m, |_| false)
    };
    let mut f = ParticleFile::new().unwrap();
    assert!(!put(&f), "a new one");
    f = file(&[(List::Renderers, "C_OP_RenderSprites")], &[]);
    assert!(put(&f));
    f.function_mut(List::Renderers, 0).unwrap().set("m_bDisableOperator", &Value::Bool(true)).unwrap();
    assert!(!put(&f), "its part is off");
    f = file(&[], &[PATH.trim_end_matches("_c")]);
    assert!(put(&f), "by what it starts");
    assert!(draws(NEW, &m, |p| p == NEW) && !draws(NEW, &m, |p| p != NEW));
    let mut s = Session::open(NEW, m.0[NEW].clone().into(), Starts::ByGame).unwrap();
    let name = PATH.trim_end_matches("_c").to_owned();
    s.apply("off", vec![Op::Turn { target: On::Child { index: 0, name }, enabled: false }], &m).unwrap();
    m.0.insert(NEW.into(), s.bytes().to_vec());
    assert!(!draws(NEW, &m, |_| false), "its only emitter is off");
}

#[test]
fn a_circle_is_refused() {
    let mut s = session();
    let e = s.apply("put", vec![replace(&file(&[], &["particles/hat.vpcf"]))], &files()).unwrap_err();
    assert!(e.said.starts_with("“new” was not put here."), "{}", e.said);
}

/// Files of which `NEW` is whole for so many reads, and then damaged.
struct Spoils<'a>(&'a Memory, std::cell::Cell<usize>);

impl Files for Spoils<'_> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if path != NEW {
            return self.0.read(path);
        }
        let left = self.1.get();
        self.1.set(left.saturating_sub(1));
        if left == 0 {
            Some(b"nothing".to_vec())
        } else {
            self.0.read(path)
        }
    }
    fn has(&self, path: &str) -> bool {
        self.0.has(path)
    }
}

#[test]
fn it_is_told_why_no_end_could_be_made() {
    let mut m = files();
    for (path, emitter) in [(NEW, "C_OP_ContinuousEmitter"), (PATH, "C_OP_InstantaneousEmitter")] {
        let f = file(&[(List::Emitters, emitter), (List::Renderers, "C_OP_RenderSprites"), (List::Operators, "C_OP_Decay")], &[]);
        m.0.insert(path.into(), f.write().unwrap());
    }
    let mut said = Vec::new();
    for reads in 0..9 {
        let Ok(s) = stand_in(NEW, PATH, &[], &Spoils(&m, reads.into())) else { continue };
        if s.lasts == Lasts::Longer {
            assert!(s.end.is_some() != s.end_fault.is_some(), "{reads}: {s:?}");
            said.extend(s.end_fault.map(|f| f.said));
        }
    }
    assert_eq!(said, ["No end could be made for it. Its file is damaged."]);
    // Nor is it silent where the end part is refused.
    let old = ParticleFile::read(&of_format(&ParticleFile::read(&m.0[NEW]).unwrap(), Format::Vpcf(65).guid().unwrap().0)).unwrap();
    let (end, fault) = crate::ending::told(crate::ending::end_for(&old, 1.0, |_| unreachable!()));
    assert!(end.is_none() && fault.unwrap().detail.is_some());
}

#[test]
fn it_is_told_which_points_are_given_and_how_long_it_lasts() {
    let lock = |points: &[i64], emitter: &str| {
        let mut parts = vec![(List::Emitters, emitter), (List::Renderers, "C_OP_RenderSprites")];
        parts.extend(points.iter().map(|_| (List::Operators, "C_OP_PositionLock")));
        let mut f = file(&parts, &[]);
        for (i, p) in points.iter().enumerate() {
            let at = Value::Transform(TransformInput::control_point(*p).unwrap());
            f.function_mut(List::Operators, i).unwrap().set("m_TransformInput", &at).unwrap();
        }
        f
    };
    let mut m = files();
    m.0.insert(NEW.into(), lock(&[0, 1, 2, 3, 6], "C_OP_ContinuousEmitter").write().unwrap());
    m.0.insert(PATH.into(), with_starts(lock(&[1], "C_OP_InstantaneousEmitter"), &[("game", &[2])]).write().unwrap());
    let s = stand_in(NEW, PATH, &[3], &m).unwrap();
    use GivenAs::{Fits, Nothing};
    assert_eq!(s.points.iter().map(|p| (p.point, p.given)).collect::<Vec<_>>(), [(1, Fits), (2, Fits), (3, Fits), (6, Nothing)]);
    // Nothing kills what either gives, so both go on.
    assert_eq!((s.lasts, s.end), (Lasts::Alike, None));
    for p in [NEW, PATH] {
        let mut f = ParticleFile::read(&m.0[p]).unwrap();
        f.insert_function(List::Operators, 9, "C_OP_Decay").unwrap();
        m.0.insert(p.into(), f.write().unwrap());
    }
    let s = stand_in(NEW, PATH, &[3], &m).unwrap();
    assert_eq!((s.lasts, s.end.map(|e| e.way)), (Lasts::Longer, Some(Way::Fade)));
    assert_eq!(stand_in(PATH, NEW, &[], &m).unwrap().lasts, Lasts::Shorter);
    // The same of a file in an older format, as some of the game's are.
    let now = m.0[NEW].clone();
    m.0.insert(NEW.into(), of_format(&ParticleFile::read(&now).unwrap(), Format::Vpcf(65).guid().unwrap().0));
    assert_eq!(stand_in(NEW, PATH, &[3], &m).unwrap(), s);
    m.0.insert(NEW.into(), now);
    // One that shows nothing here does not tell when it ends.
    m.0.insert(PATH.into(), file(&[], &[]).write().unwrap());
    let s = stand_in(NEW, PATH, &[], &m).unwrap();
    assert_eq!((s.lasts, s.end), (Lasts::Unknown, None));
    assert_eq!(stand_in(PATH, PATH, &[], &m).unwrap().lasts, Lasts::Alike);
    assert!(stand_in("particles/gone.vpcf_c", PATH, &[], &m).is_err());
}
