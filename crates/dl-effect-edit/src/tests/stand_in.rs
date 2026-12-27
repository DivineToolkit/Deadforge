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
fn a_circle_is_refused() {
    let mut s = session();
    let e = s.apply("put", vec![replace(&file(&[], &["particles/hat.vpcf"]))], &files()).unwrap_err();
    assert!(e.said.starts_with("“new” was not put here."), "{}", e.said);
}

#[test]
fn it_is_told_which_points_are_given_and_how_long_it_lasts() {
    let lock = |points: &[i64], emitter: &str| {
        let mut parts = vec![(List::Emitters, emitter)];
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
    assert_eq!(s.lasts, Lasts::Longer);
    assert_eq!(stand_in(PATH, NEW, &[], &m).unwrap().lasts, Lasts::Shorter);
    assert!(stand_in("particles/gone.vpcf_c", PATH, &[], &m).is_err());
}
