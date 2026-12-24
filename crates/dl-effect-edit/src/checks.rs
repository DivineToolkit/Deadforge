//! What is asked of a changed file before it is kept.

use std::collections::BTreeSet;

use s2_kv3::Seg;
use s2_particle::typed::PointPlace;
use s2_particle::validate::{validate, validate_effect, EffectReport, EffectRule, Report, Rule, Severity};
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{Effect, EffectLimits};

use crate::refusal::{file_name, missing, quoted, Why};
use crate::view::code_point;
use crate::{compiled, Files};

const CONFIGURATIONS: &str = "m_controlPointConfigurations";

/// Refuses what the game would, when `before` did not have it.
pub(crate) fn file(before: &Report, after: &ParticleFile) -> Result<Report, Why> {
    let new = validate(after, None);
    let bad = new.new_since(before).into_iter().find(|p| p.severity == Severity::Error).map(|p| Why::problem(p, after));
    bad.map_or(Ok(new), Err)
}

/// Every effect a file names with where, and whether that child is off.
fn effects(f: &ParticleFile) -> Vec<(String, bool)> {
    let system = f.system();
    let children = system.children();
    let off = |path: &[Seg]| match path {
        [Seg::Key(k), Seg::Index(i), ..] if k == "m_Children" => {
            children.get(*i).and_then(|c| c.get("m_bDisableChild")).and_then(|n| n.as_bool()).unwrap_or(false)
        }
        _ => false,
    };
    system.references().iter().filter(|r| r.extension() == Some("vpcf")).map(|r| (compiled(r.name), off(r.path.segs()))).collect()
}

/// The effect of the file at `path`, whatever its children are; an error when it cannot be followed.
fn report(path: &str, own: &ParticleFile, files: &dyn Files) -> s2_particle::Result<EffectReport> {
    validate_effect(path.trim_end_matches("_c"), |n| read(path, own, files, n), None)
}

fn read(path: &str, own: &ParticleFile, files: &dyn Files, name: &str) -> Option<s2_particle::Result<ParticleFile>> {
    let name = compiled(name);
    if name == compiled(path) {
        return Some(Ok(own.clone()));
    }
    files.read(&name).map(|b| ParticleFile::read(&b))
}

/// Refuses files that are not there and effects that start each other in a circle; tells what else a creator should know.
pub(crate) fn between(path: &str, before: &ParticleFile, after: &ParticleFile, files: &dyn Files) -> Result<Vec<String>, Why> {
    let names = |f: &ParticleFile| -> BTreeSet<String> { f.system().references().iter().filter(|r| !r.name.is_empty()).map(|r| r.name.to_owned()).collect() };
    let old = names(before);
    if let Some(gone) = names(after).difference(&old).find(|n| !n.ends_with(".vpcf") && !files.has(&compiled(n))) {
        return Err(Why::detailed(missing(gone), gone));
    }
    let (was, now) = (effects(before), effects(after));
    if was == now {
        return Ok(Vec::new());
    }
    let damaged = |e| Why::detailed("The effect cannot be read as a whole.", e);
    let (was_report, now_report) = (report(path, before, files).map_err(damaged)?, report(path, after, files).map_err(damaged)?);
    let new = now_report.new_since(&was_report);
    if let Some(p) = new.iter().find(|p| p.severity == Severity::Error) {
        return Err(Why::effect(&p.rule, &p.path));
    }
    let part = |p: &s2_kv3::Path| {
        let class = List::at(p).and_then(|(l, i)| Some(after.system().functions(l).get(i)?.function()?.class().to_owned()));
        class.map_or("A part".into(), |c| quoted(&c))
    };
    // Those of other files are not this step's.
    let mut notes: Vec<String> = new
        .iter()
        .filter(|p| p.file == 0)
        .filter_map(|p| match &p.rule {
            EffectRule::GroupEmpty { group } => Some(format!("{} moves the emitters of group {group}, and none is in it, so it does nothing.", part(&p.path))),
            EffectRule::GroupFull { children, served, .. } => {
                Some(format!("{} places {served} emitters and there are {}. The last ones will not get their place.", part(&p.path), children.len()))
            }
            EffectRule::Missing { name } => Some(format!("“{}” is missing, but it is turned off.", file_name(name))),
            _ => None,
        })
        .collect();
    let mut left = was;
    for (name, off) in now {
        match left.iter().position(|(n, _)| *n == name) {
            Some(i) => drop(left.swap_remove(i)),
            None if !off => notes.extend(unmet(path, before, &name, files)),
            None => {}
        }
    }
    Ok(notes)
}

/// The points a new child needs that nothing in its new parent sets.
fn unmet(path: &str, host: &ParticleFile, child: &str, files: &dyn Files) -> Option<String> {
    let load = |root: &str| Effect::load(root.trim_end_matches("_c"), |n| read(path, host, files, n)?.ok(), EffectLimits::default());
    let new = load(child).ok()?;
    let group = new.systems().first()?.program.definition().group;
    let given: BTreeSet<usize> = load(path).ok()?.given(0, group).iter().map(|g| g.point).collect();
    let open: Vec<usize> = new.needs().iter().filter(|n| n.is_open() && n.point != 0 && !given.contains(&n.point)).map(|n| n.point).collect();
    let list = match open.split_last()? {
        (one, []) => format!("control point {one}"),
        (last, rest) => format!("control points {} and {last}", rest.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")),
    };
    Some(format!(
        "“{}” also needs {list}, and nothing in this emitter sets that. It works only where the game's code or an emitter above does.",
        file_name(child)
    ))
}

/// Told when children change place: parts that name them by position.
pub(crate) fn by_position(after: &ParticleFile) -> Vec<String> {
    let names = |f: &s2_particle::Function<'_>| f.typed().is_ok_and(|o| o.field("m_nFirstChild").is_ok());
    let all = after.system().all_functions();
    let said =
        |f: &s2_particle::Function<'_>| format!("{} picks emitters by their place in the list. Check that it still picks the right ones.", quoted(f.class()));
    all.iter().filter(|f| names(f)).map(said).collect()
}

/// Told when the start values of points change: those the game's code sets itself.
pub(crate) fn overwritten(after: &ParticleFile) -> Vec<String> {
    let points: BTreeSet<i64> = after
        .system()
        .points()
        .unwrap_or_default()
        .iter()
        .filter(|u| u.configuration().is_some() && u.place == PointPlace::Field && code_point(u.point).is_some())
        .map(|u| u.point)
        .collect();
    let said = |p: &i64| format!("The game's code usually sets control point {p} itself, so what the file says there may not count in the game.");
    points.iter().map(said).collect()
}

/// Whether a setting is among the start values of points.
pub(crate) fn is_configuration(first: Option<&crate::Step>) -> bool {
    matches!(first, Some(crate::Step::Field(k)) if k == CONFIGURATIONS)
}

/// Refuses a file the game does not load at all.
pub(crate) fn loads(f: &ParticleFile) -> Result<Report, Why> {
    const WHOLE: [Rule; 3] = [Rule::UnknownClass, Rule::Unflagged, Rule::TooDeep];
    let report = validate(f, None);
    let bad = report.errors().find(|p| WHOLE.contains(&p.rule)).map(|p| Why::problem(p, f));
    bad.map_or(Ok(report), Err)
}
