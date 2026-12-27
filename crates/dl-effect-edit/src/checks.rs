//! What is asked of a changed file before it is kept.

use std::collections::BTreeSet;

use s2_kv3::Seg;
use s2_particle::typed::PointPlace;
use s2_particle::validate::{validate, validate_effect, EffectProblem, EffectReport, EffectRule, Report, Rule, Severity};
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{Effect, EffectLimits, FunctionReport, PointKind, PointUse, Program};

use crate::refusal::{file_name, missing, quoted, Why};
use crate::view::code_point;
use crate::{compiled, Files, Session};
use serde::Serialize;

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
    // Those of other files are not this step's.
    let mut notes: Vec<String> = new.iter().filter(|p| p.file == 0).filter_map(|p| in_words(p, after)).collect();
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

/// A problem that keeps no change from being made; `file` is the effect's own.
fn in_words(p: &EffectProblem, file: &ParticleFile) -> Option<String> {
    let part = || {
        let class = List::at(&p.path).and_then(|(l, i)| Some(file.system().functions(l).get(i)?.function()?.class().to_owned()));
        class.map_or("A part".into(), |c| quoted(&c))
    };
    Some(match &p.rule {
        EffectRule::GroupEmpty { group } => format!("{} moves the emitters of group {group}, and none is in it, so it does nothing.", part()),
        EffectRule::GroupFull { children, served, .. } => {
            format!("{} places {served} emitters and there are {}. The last ones will not get their place.", part(), children.len())
        }
        EffectRule::Missing { name } if p.severity != Severity::Error => format!("“{}” is missing, but it is turned off.", file_name(name)),
        _ => return None,
    })
}

/// Something a creator should know about the effect as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProblemView {
    pub said: String,
    pub detail: String,
    /// The part's list and position, when it is about one.
    pub part: Option<(&'static str, usize)>,
    /// The game leaves something out because of it.
    pub is_error: bool,
}

/// A control point the effect reads and does not surely set itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NeedView {
    pub point: usize,
    /// Nothing in the effect sets it: it stays at 0 unless the game's code or an effect above does.
    pub is_open: bool,
    /// Read for numbers, such as a radius or a color, not as a place.
    pub is_value: bool,
    pub is_place: bool,
    /// Read for the points of a snapshot.
    pub is_snapshot: bool,
    /// Nothing in the effect ever puts a snapshot there.
    pub no_snapshot: bool,
    /// What the game's code sets it to, as a rule.
    pub code: Option<&'static str>,
    /// The classes that read it, each once.
    pub classes: Vec<String>,
}

/// A part that reads the snapshot at a control point, and what of the same file puts one there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotView {
    pub list: &'static str,
    pub index: usize,
    pub point: usize,
    /// The class of the part that makes it.
    pub made_by: Option<String>,
    /// Where the emitter's own settings put one, when one is chosen there.
    pub chosen_at: Option<usize>,
}

impl Session {
    /// The parts of the file that work by a snapshot; those that are off read none.
    pub fn snapshots(&self) -> Vec<SnapshotView> {
        let Ok(program) = Program::build(self.file()) else { return Vec::new() };
        let report = program.report();
        let is_set = |u: &&PointUse| u.kind == PointKind::Snapshot && u.sets && !u.of_children;
        let chosen_at = report.points.iter().find(is_set).map(|u| u.point);
        let on = || report.functions.iter().filter(|f| !f.disabled);
        let made_by = |point| on().find(|f| f.points.iter().filter(is_set).any(|u| u.point == point)).map(|f| f.class.clone());
        let one = |f: &FunctionReport| {
            let (list, index) = List::at(&f.path)?;
            let point = f.points.iter().find(|u| u.kind == PointKind::Snapshot && u.reads)?.point;
            Some(SnapshotView { list: list.key(), index, point, made_by: made_by(point), chosen_at })
        };
        on().filter_map(one).collect()
    }

    /// What is wrong with the effect as it is now, and what it needs from outside. The open control points come first.
    pub fn judge(&self, files: &dyn Files) -> (Vec<ProblemView>, Vec<NeedView>) {
        let (path, file) = (self.path(), self.file());
        // Settings the game never reads and parts turned off are in many files of the game.
        let mut problems: Vec<ProblemView> = self
            .report()
            .errors()
            .map(|p| {
                let w = Why::problem(p, file).refuse("");
                let part = p.function().map(|(l, i)| (l.key(), i));
                ProblemView { said: w.said.trim().to_owned(), detail: p.to_string(), part, is_error: true }
            })
            .collect();
        if let Ok(r) = report(path, file, files) {
            problems.extend(r.problems.iter().filter_map(|p| {
                let of = r.files.get(p.file).filter(|_| p.file != 0);
                let is_error = p.severity == Severity::Error;
                let said = match of {
                    None => in_words(p, file),
                    // Its own page tells the rest.
                    Some(_) if !is_error => return None,
                    Some(_) => None,
                };
                let said = said.unwrap_or_else(|| Why::effect(&p.rule, &p.path).refuse("").said.trim().to_owned());
                let said = of.map_or(said.clone(), |f| format!("In “{}”: {said}", file_name(&f.name)));
                let part = List::at(&p.path).filter(|_| of.is_none()).map(|(l, i)| (l.key(), i));
                Some(ProblemView { said, detail: format!("{}: {:?}", p.path, p.rule), part, is_error })
            }));
        }
        let effect = Effect::load(path.trim_end_matches("_c"), |n| read(path, file, files, n)?.ok(), EffectLimits::default());
        let mut needs: Vec<NeedView> = effect.map_or(Vec::new(), |e| {
            let view = |n: &s2_particle_sim::Need| {
                let class = |u: &s2_particle_sim::NeedUse| {
                    let report = e.systems().get(u.system)?.program.report();
                    let at = u.function.as_ref()?;
                    report.functions.iter().find(|f| f.path == *at).map(|f| f.class.to_string())
                };
                let mut classes: Vec<String> = n.uses.iter().filter_map(class).collect();
                classes.sort_unstable();
                classes.dedup();
                let is_snapshot = |u: &s2_particle_sim::NeedUse| u.kind == PointKind::Snapshot;
                NeedView {
                    point: n.point,
                    is_open: n.is_open(),
                    is_value: n.is_value(),
                    is_place: n.uses.iter().any(|u| u.kind.is_place()),
                    is_snapshot: n.uses.iter().any(is_snapshot),
                    no_snapshot: n.uses.iter().any(|u| is_snapshot(u) && !u.also_set),
                    code: code_point(n.point as i64).filter(|_| !n.uses.iter().all(is_snapshot)),
                    classes,
                }
            };
            e.needs().iter().map(view).collect()
        });
        needs.sort_by_key(|n| (!n.is_open, n.point));
        (problems, needs)
    }
}

/// The points a new child needs that nothing in its new parent sets.
fn unmet(path: &str, host: &ParticleFile, child: &str, files: &dyn Files) -> Option<String> {
    let load = |root: &str| Effect::load(root.trim_end_matches("_c"), |n| read(path, host, files, n)?.ok(), EffectLimits::default());
    let new = load(child).ok()?;
    let group = new.systems().first()?.program.definition().group;
    let given: BTreeSet<usize> = load(path).ok()?.given(0, group).iter().map(|g| g.point).collect();
    let needs = new.needs();
    let open: Vec<_> = needs.iter().filter(|n| n.is_open() && n.point != 0 && !given.contains(&n.point)).collect();
    let what = match (open.iter().any(|n| !n.is_value()), open.iter().any(|n| n.is_value())) {
        (true, true) => "where to be and how big or what colour to be",
        (false, true) => "how big or what colour to be",
        _ => "where to be",
    };
    let open: Vec<usize> = open.iter().map(|n| n.point).collect();
    let list = match open.split_last()? {
        (one, []) => format!("control point {one}"),
        (last, rest) => format!("control points {} and {last}", rest.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")),
    };
    let name = file_name(child);
    Some(if open.iter().all(|p| code_point(*p as i64).is_some()) {
        format!("“{name}” is told {what} by the game while it plays ({list}), so it can look different here. Look at it in the game before you share the mod.")
    } else {
        format!(
            "“{name}” has to be told {what} ({list}), and this effect does not do that. In the game it may be missing, too small or in the wrong \
             place. Try it there. If it looks wrong, remove it and pick another one."
        )
    })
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
