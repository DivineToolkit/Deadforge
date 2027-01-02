//! Taking an emitter with everything below it from another effect: what comes along, what it needs, and the files.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use s2_particle::typed::{EnumValue, TransformInput, Value, ValueError, VecInput};
use s2_particle::validate::validate_effect;
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{Anchor, Configuration, Effect, EffectLimits, Given, Need, NeedUse, PointKind, Program, SimError, Traits};
use serde::{Deserialize, Serialize};

use crate::ending::{end_for, ends_by, host_ends, told, End, Told, SHORTEST};
use crate::refusal::{file_name, Refusal, Why};
use crate::session::{read, write, Bytes};
use crate::view::code_point;
use crate::{compiled, Files};

const GROUP: &str = "m_nGroupID";
const SETS_NUMBERS: &str = "C_OP_SetSingleControlPointPosition";
const SETS_PLACE: &str = "C_OP_SetControlPointPositions";
/// In the world, these write numbers that may be a place or not.
const EITHER: [&str; 2] = [SETS_NUMBERS, SETS_PLACE];
/// Where a copy is while it is tried out; nothing is written there.
const TRIAL: &str = "particles/deadforge/trial/";
/// More than any effect of the game has.
const MOST_FILES: usize = 200;

/// What to do about a control point the copy needs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "fix", rename_all = "snake_case")]
pub enum Fix {
    Same,
    /// It takes the point the new effect has under this number.
    Renumber {
        to: i64,
    },
    /// These numbers; for a place, how far forward, left and up from the effect.
    Fixed {
        value: [f64; 3],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointFix {
    pub point: i64,
    #[serde(flatten)]
    pub fix: Fix,
}

/// Where the new effect has a control point from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Has {
    /// A part of it sets the point.
    Set,
    /// It reads the point itself, so whatever plays it gives one.
    Given,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CopyNeed {
    pub point: i64,
    /// Read for numbers, such as a radius or a color, not as a place.
    pub is_value: bool,
    pub is_color: bool,
    /// Which of its three numbers are read.
    pub reads: [bool; 3],
    /// What the game's code sets it to, as a rule.
    pub code: Option<&'static str>,
    /// The classes that read it, each with the field that does.
    pub by: Vec<(String, String)>,
    /// `None`: nothing in the new effect speaks of it.
    pub host: Option<Has>,
    /// The new effect has the point, for something of another kind.
    pub clash: bool,
    /// The emitter above it sets the point where it comes from.
    pub was_set: bool,
    /// Points of the new effect it can take.
    pub others: Vec<i64>,
    /// Fixed numbers can stand for it, and these are a start.
    pub fixed: Option<[f64; 3]>,
    /// `fixed` is what its files say, not a guess.
    pub filed: bool,
    /// The other ends of a beam that has one here, 0 for the place of the effect.
    pub ends: Vec<i64>,
    /// Particles fly from one of them to the other, and nothing is drawn between.
    pub flies: bool,
    pub best: Fix,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CopyPlan {
    /// The files that are copied, the emitter first.
    pub files: Vec<String>,
    /// Textures, materials and models it goes on using where they are.
    pub uses: Vec<String>,
    /// Those of them that are nowhere.
    pub gone: Vec<String>,
    pub delay: f64,
    pub end_cap: bool,
    /// When the effect it goes into is over by itself, in seconds; `None` when it goes on until it is told to end.
    pub host_ends: Option<f64>,
    /// It shows something here, which tells whether it ends.
    pub host_known: bool,
    /// It goes on long after that, or without an end.
    pub lasts: bool,
    /// When the copy is over by itself, in seconds after its own start; `None` when it `lasts`.
    pub ends: Option<f64>,
    /// The end it can be given: with the effect, or a second after the end of that began. `None` when nothing ends it.
    pub end: Option<End>,
    /// Why no end could even be tried.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_fault: Option<Refusal>,
    pub needs: Vec<CopyNeed>,
    /// It does something with the particles of the emitter that starts it.
    pub reads_parent: bool,
    /// It asks for bones or hitboxes of a model.
    pub on_model: bool,
    /// It draws nothing, nor does anything below it.
    pub draws_nothing: bool,
}

/// An emitter with all it names, each file once.
pub struct Branch {
    files: Vec<(String, ParticleFile)>,
}

/// The effect that gets the copy: its file, and the whole effect that is in.
pub struct Host<'a> {
    pub path: &'a str,
    pub root: &'a str,
}

pub(crate) fn load(path: &str, files: &dyn Files) -> Option<Effect> {
    Effect::load(path.trim_end_matches("_c"), |n| ParticleFile::read(&files.read(&compiled(n))?).ok(), EffectLimits::default()).ok()
}

/// Whether anything of the effect at `path` that is switched on draws. `hidden` tells the files whose own drawing is off.
pub fn draws(path: &str, files: &dyn Files, hidden: impl Fn(&str) -> bool) -> bool {
    let one = |name: &str| {
        let file = files.read(&compiled(name)).and_then(|b| ParticleFile::read(&b).ok());
        !hidden(&compiled(name)) && file.and_then(|f| Traits::read(&f).ok()).is_some_and(|t| !t.is_helper())
    };
    load(path, files).is_some_and(|e| e.systems().iter().any(|s| one(&s.name)))
}

/// Inches between the ends of a beam that cannot be seen as one. The page's `SHORT` is the same.
const SHORT: f64 = 20.0;
/// What draws from particle to particle: all places its emitter reads can be ends.
const JOINS: [&str; 2] = ["C_OP_RenderRopes", "C_OP_RenderCables"];
/// What sends particles from where they are to a point, so the same goes for it.
const FLIES: [&str; 1] = ["C_INIT_MoveBetweenPoints"];

fn apart(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt() >= SHORT
}

/// The other places of what draws or lays a line from `need`: of one part that takes several, else of the same emitter.
fn ends(effect: &Effect, all: &[Need], need: &Need) -> Vec<i64> {
    let is_at = |u: &&NeedUse| matches!(u.kind, PointKind::Position | PointKind::Placement);
    let with = |same: &dyn Fn(&NeedUse, &NeedUse) -> bool| -> Vec<i64> {
        let meets = |o: &&Need| o.point != need.point && o.uses.iter().filter(is_at).any(|b| need.uses.iter().filter(is_at).any(|a| same(a, b)));
        all.iter().filter(meets).map(|o| o.point as i64).collect()
    };
    let one_part = with(&|a, b| a.system == b.system && a.function.is_some() && a.function == b.function);
    if !one_part.is_empty() {
        return one_part;
    }
    with(&|a, b| a.system == b.system && (has_any(effect, a.system, &JOINS) || has_any(effect, a.system, &FLIES)))
}

/// Whether a part of these classes is on in a system.
fn has_any(effect: &Effect, system: usize, classes: &[&str]) -> bool {
    effect.systems().get(system).is_some_and(|s| s.program.report().functions.iter().any(|f| !f.disabled && classes.contains(&f.class.as_str())))
}

/// Where a configuration has a point, as seen from the effect.
fn seen(c: &Configuration, point: usize) -> Option<[f64; 3]> {
    if point == 0 {
        return Some([0.0; 3]);
    }
    let of = |point| c.drivers.iter().find(|d| d.point == point);
    let d = of(point)?;
    let at = match of(0) {
        Some(o) if o.anchor == d.anchor => [0, 1, 2].map(|i| d.offset[i] - o.offset[i]),
        _ if d.anchor == Anchor::Scene => d.offset,
        _ => return None,
    };
    Some(at.map(f64::from))
}

/// What a control point holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    Numbers,
    Place,
    Snapshot,
    Model,
}

impl Holds {
    fn of(kind: PointKind) -> Holds {
        match kind {
            PointKind::Snapshot => Holds::Snapshot,
            PointKind::Model => Holds::Model,
            k if k.is_place() => Holds::Place,
            _ => Holds::Numbers,
        }
    }
}

/// A control point of the new effect: all it is known to hold.
#[derive(Debug, Clone, Default)]
struct There(Vec<(Has, Holds)>);

impl There {
    /// Where the new effect has it from, when it holds all that is needed.
    fn fits(&self, need: &Need) -> Option<Has> {
        // A place read for one of its numbers too is still a place.
        let wanted = need.uses.iter().map(|u| Holds::of(u.kind)).filter(|h| *h != Holds::Numbers || need.is_value());
        let from = |h: Holds| self.0.iter().filter(|(_, x)| *x == h).map(|(has, _)| *has).min_by_key(|has| *has != Has::Set);
        let all: Vec<Has> = wanted.map(from).collect::<Option<_>>()?;
        all.into_iter().min_by_key(|has| *has != Has::Set)
    }
}

/// The effects a file names: children, those that are off too, and what stands in for it.
fn named(f: &ParticleFile) -> Vec<String> {
    f.system().references().iter().filter(|r| r.extension() == Some("vpcf")).map(|r| compiled(r.name)).collect()
}

impl Branch {
    /// `lead` says what was not done, for a refusal.
    pub fn read(from: &str, files: &dyn Files, lead: &str) -> Result<Branch, Refusal> {
        let gone = || Why::detailed("Neither the game nor your mod has it.", from);
        let first = files.read(from).ok_or_else(gone).and_then(|b| read(&b)).map_err(|w| w.refuse(lead))?;
        let mut all = vec![(from.to_owned(), first)];
        let mut at = 0;
        while let Some((_, file)) = all.get(at) {
            for path in named(file) {
                // One that is not there stays named as it is; the check of the whole effect speaks of it.
                let known = all.iter().any(|(p, _)| *p == path);
                let Some(bytes) = (!known).then(|| files.read(&path)).flatten() else { continue };
                let inside = |w: Why| w.refuse(&format!("{lead} It starts “{}”.", file_name(&path)));
                all.push((path.clone(), read(&bytes).map_err(inside)?));
            }
            at += 1;
            if all.len() > MOST_FILES {
                return Err(Why::plain("It starts more effects than any effect of the game.").refuse(lead));
            }
        }
        Ok(Branch { files: all })
    }

    /// Textures, materials, models and all else it names beside effects, each once.
    pub fn uses(&self) -> Vec<String> {
        let mut uses: Vec<String> = Vec::new();
        for r in self.files.iter().flat_map(|(_, f)| f.system().references()).filter(|r| !r.name.is_empty() && r.extension() != Some("vpcf")) {
            if !uses.iter().any(|u| u == r.name) {
                uses.push(r.name.to_owned());
            }
        }
        uses
    }

    /// Whether no part is in any of its effects.
    pub fn is_empty(&self) -> bool {
        self.files.iter().all(|(_, f)| f.system().all_functions().is_empty())
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|(p, _)| p.as_str())
    }

    /// The control points a renumbering of the whole copy can take the needed one to.
    fn others(&self, need: &Need, host: &BTreeMap<i64, There>) -> Vec<i64> {
        let point = need.point as i64;
        let points = |f: &ParticleFile| f.system().points().unwrap_or_default().into_iter().map(|u| u.point);
        let used: BTreeSet<i64> = self.files.iter().flat_map(|(_, f)| points(f)).collect();
        let follows = |to: i64| self.files.iter().all(|(_, f)| f.clone().renumber_points(&[(point, to)]).is_ok());
        host.iter().filter(|(to, t)| t.fits(need).is_some() && !used.contains(*to) && follows(**to)).map(|(to, _)| *to).collect()
    }

    /// What a point had where the emitter was made; a place as seen from the effect. The game goes by the topmost file
    /// alone, so for a beam those are asked first, then its own files, then what is between.
    fn filed<'a>(&self, need: &Need, ends: &[i64], above: impl FnOnce() -> &'a Above) -> Option<[f64; 3]> {
        let own: Vec<Configuration> = self.files.iter().flat_map(|(_, f)| configurations(f)).collect();
        let long = |c: &Configuration| {
            let here = seen(c, need.point)?;
            let far = |p: &i64| usize::try_from(*p).ok().and_then(|p| seen(c, p)).is_some_and(|there| apart(here, there));
            ends.iter().any(far).then_some(here)
        };
        let of_beam = || {
            let Above { tops, between } = above();
            tops.iter().chain(&own).chain(between).find_map(long)
        };
        let beam = if ends.is_empty() { None } else { of_beam() };
        beam.or_else(|| Self::filed_in(own, need)).filter(|at| *at != [0.0; 3])
    }

    fn filed_in(all: Vec<Configuration>, need: &Need) -> Option<[f64; 3]> {
        let one = |c: Configuration| {
            let at = if need.is_value() {
                let d = c.drivers.iter().find(|d| d.point == need.point && d.anchor == Anchor::Scene)?;
                d.offset.map(f64::from)
            } else {
                seen(&c, need.point)?
            };
            (at != [0.0; 3]).then_some(at)
        };
        all.into_iter().find_map(one)
    }

    /// Usual numbers for a point no file speaks of.
    fn usual(need: &Need) -> [f64; 3] {
        let u = need.uses.first();
        match u.map(|u| u.kind) {
            Some(PointKind::Value) => [if u.is_some_and(|u| u.field.contains("Radius")) { 100.0 } else { 1.0 }; 3],
            Some(kind) => kind.usual().map(f64::from),
            None => [0.0; 3],
        }
    }

    /// The group the copy goes in: a new one when parts of its new parent steer its own.
    fn group(&self, host: &str, files: &dyn Files) -> Option<i64> {
        let own = self.files.first()?.1.system().get(GROUP).and_then(|n| n.as_i64()).unwrap_or(0);
        let report = validate_effect(host.trim_end_matches("_c"), |n| files.read(&compiled(n)).map(|b| ParticleFile::read(&b)), None).ok()?;
        let steered = report.files.first()?.steering.iter().any(|s| s.group.is_none_or(|g| g == own));
        steered.then(|| report.free_group(0))
    }

    /// What copying it below `host` brings and needs. `ways` lead up to it where it comes from, the likeliest first: each
    /// has what starts it, then what starts that, and so on.
    pub fn plan(&self, host: &Host<'_>, ways: &[Vec<String>], files: &dyn Files, lead: &str) -> Result<CopyPlan, Refusal> {
        let (from, first) = self.files.first().ok_or_else(|| Why::plain("It is empty.").refuse(lead))?;
        let name = from.as_str();
        let effect = load(name, files).ok_or_else(|| Why::plain("The emitter cannot be read as a whole.").refuse(lead))?;
        let own_group = first.system().get(GROUP).and_then(|n| n.as_i64()).unwrap_or(0);
        let there = self.supply(host, self.group(host.path, files).unwrap_or(own_group), files);
        let above = ways.first().map_or(&[][..], Vec::as_slice);
        let was = given_by(above, own_group as i32, files);
        let starters = OnceCell::new();
        let all = effect.needs();
        let mut needs = Vec::new();
        for n in all.iter().filter(|n| n.is_open() && n.point != 0) {
            let point = n.point as i64;
            let carried = n.uses.iter().any(|u| matches!(u.kind, PointKind::Snapshot | PointKind::Model));
            let mut by: Vec<(String, String)> = n
                .uses
                .iter()
                .filter_map(|u| {
                    let report = effect.systems().get(u.system)?.program.report();
                    let at = u.function.as_ref()?;
                    report.functions.iter().find(|f| f.path == *at).map(|f| (f.class.to_string(), u.field.clone()))
                })
                .collect();
            by.sort_unstable();
            by.dedup();
            let has = there.get(&point).and_then(|t| t.fits(n));
            let ends = ends(&effect, &all, n);
            let among = |classes: &[&str]| n.uses.iter().any(|u| has_any(&effect, u.system, classes));
            let filed = self.filed(n, &ends, || starters.get_or_init(|| Above::read(ways, files))).filter(|_| !carried);
            let fixed = (!carried).then(|| filed.unwrap_or_else(|| Self::usual(n)));
            let best = match fixed {
                Some(value) if has.is_none() => Fix::Fixed { value },
                _ => Fix::Same,
            };
            needs.push(CopyNeed {
                point,
                is_value: n.is_value(),
                is_color: n.uses.iter().all(|u| u.kind == PointKind::Color),
                reads: n.components(),
                code: code_point(point),
                by,
                host: has,
                clash: has.is_none() && there.contains_key(&point),
                was_set: was.contains(&point),
                others: self.others(n, &there),
                fixed,
                filed: filed.is_some(),
                flies: !ends.is_empty() && among(&FLIES) && !among(&JOINS),
                ends,
                best,
            });
        }
        let known = load(host.root, files).as_ref().and_then(host_ends);
        let over = known.flatten();
        let entry = above.first().and_then(|a| entry(&files.read(a)?, name));
        let (delay, at_end) = entry.unwrap_or_default();
        let seconds = match over {
            Some(s) if !at_end => (s - delay).max(SHORTEST),
            _ => 1.0,
        };
        let (ends, (end, end_fault)) = self.ending(&needs, host, over.unwrap_or(0.0), seconds, files, lead)?;
        let uses = self.uses();
        let traits: Vec<Traits> = self.files.iter().filter_map(|(_, f)| Traits::read(f).ok()).collect();
        Ok(CopyPlan {
            files: self.paths().map(str::to_owned).collect(),
            gone: uses.iter().filter(|u| !files.has(&compiled(u))).cloned().collect(),
            uses,
            delay,
            end_cap: at_end,
            host_ends: over,
            host_known: known.is_some(),
            lasts: ends.is_none(),
            ends,
            end,
            end_fault,
            needs,
            reads_parent: traits.first().is_some_and(|t| !t.parent.is_empty()),
            on_model: traits.iter().any(|t| t.models.iter().any(|m| m.bones || !m.hitbox_set.is_empty())),
            draws_nothing: traits.iter().all(Traits::is_helper),
        })
    }

    /// When a copy with all points as proposed is over; without one before long after `over` seconds, the end it can be given.
    fn ending(&self, needs: &[CopyNeed], host: &Host<'_>, over: f64, seconds: f64, files: &dyn Files, lead: &str) -> Result<(Option<f64>, Told), Refusal> {
        let names: BTreeMap<String, String> = self.paths().enumerate().map(|(i, p)| (p.to_owned(), format!("{TRIAL}{i}.vpcf_c"))).collect();
        let fixes: Vec<PointFix> = needs.iter().map(|n| PointFix { point: n.point, fix: n.best }).collect();
        let made = self.copies(&names, &fixes, host.path, files, lead)?;
        let mut all: BTreeMap<String, ParticleFile> = BTreeMap::new();
        for (path, bytes) in &made {
            all.insert(path.clone(), read(bytes).map_err(|w| w.refuse(lead))?);
        }
        let unread = |e: SimError| Ok((None, told(Err(Why::detailed("The copy cannot be read as a whole.", e)))));
        let Some((top, first)) = made.first().and_then(|(top, _)| Some((top, all.get(top)?))) else { return unread(SimError::NoFile(host.path.to_owned())) };
        let whole = |first: &ParticleFile| {
            let one = |n: &str| {
                let path = compiled(n);
                if path == *top {
                    Some(first.clone())
                } else {
                    all.get(&path).cloned().or_else(|| ParticleFile::read(&files.read(&path)?).ok())
                }
            };
            Effect::load(top.trim_end_matches("_c"), one, EffectLimits::default())
        };
        let effect = match whole(first) {
            Ok(e) => e,
            Err(e) => return unread(e),
        };
        Ok(match ends_by(&effect, over) {
            Some(s) => (Some(s), (None, None)),
            None => (None, told(end_for(first, seconds, whole))),
        })
    }

    /// The control points a new child of the host would find.
    fn supply(&self, host: &Host<'_>, group: i64, files: &dyn Files) -> BTreeMap<i64, There> {
        let mut all: BTreeMap<i64, There> = BTreeMap::new();
        let Some(root) = load(host.root, files) else { return all };
        // A point that only a system in it sets is not given to others.
        for n in root.needs().iter().filter(|n| n.is_open()) {
            let holds = n.uses.iter().filter(|u| !u.also_set).map(|u| (Has::Given, Holds::of(u.kind)));
            all.entry(n.point as i64).or_default().0.extend(holds);
        }
        // Without its place in the root, the file alone says what it sets.
        let at = root.systems().iter().position(|s| compiled(&s.name) == host.path);
        let given = match at {
            Some(i) => sets_of(&root, i, group),
            None => load(host.path, files).map_or(Vec::new(), |e| sets_of(&e, 0, group)),
        };
        for (point, holds) in given {
            all.entry(point).or_default().0.push((Has::Set, holds));
        }
        all.insert(0, There(vec![(Has::Given, Holds::Place), (Has::Given, Holds::Model)]));
        all
    }

    /// The files as copies under the names `to` gives them, ready to be started by `host`.
    pub fn copies(
        &self,
        to: &BTreeMap<String, String>,
        fixes: &[PointFix],
        host: &str,
        files: &dyn Files,
        lead: &str,
    ) -> Result<Vec<(String, Bytes)>, Refusal> {
        let moved: Vec<(i64, i64)> = fixes.iter().filter_map(|f| if let Fix::Renumber { to } = f.fix { Some((f.point, to)) } else { None }).collect();
        let group = self.group(host, files);
        let effect = self.files.first().and_then(|(from, _)| load(from, files));
        let needs = effect.map_or(Vec::new(), |e| e.needs());
        let is_place = |point: i64| needs.iter().any(|n| n.point as i64 == point && !n.is_value());
        let mut out = Vec::new();
        for (i, (from, file)) in self.files.iter().enumerate() {
            let inside = |w: Why| w.refuse(lead);
            let mut file = file.clone();
            let refused = |file: &ParticleFile, e: ValueError| Why::value(&e, None, file).refuse(lead);
            if !moved.is_empty() {
                file.renumber_points(&moved).map_err(|e| refused(&file.clone(), e))?;
            }
            let own = |n: &str| to.get(&compiled(n)).map(|p| p.trim_end_matches("_c").to_owned());
            file.rename_references(own).map_err(|e| inside(Why::detailed("Its files cannot be named anew.", e)))?;
            if i == 0 {
                if let Some(g) = group {
                    let done = file.definition_mut().and_then(|mut d| d.set(GROUP, &Value::Int(g)));
                    done.map_err(|e| refused(&file.clone(), e))?;
                }
                for f in fixes.iter().rev() {
                    let Fix::Fixed { value } = f.fix else { continue };
                    fix_point(&mut file, f.point, value, is_place(f.point)).map_err(|e| refused(&file.clone(), e))?;
                }
            }
            let path = to.get(from).ok_or_else(|| inside(Why::plain("A copy has no name.")))?;
            out.push((path.clone(), write(&file).map_err(inside)?.0));
        }
        Ok(out)
    }
}

/// The control points a new child of system `at` finds set, and what they then hold.
fn sets_of(effect: &Effect, at: usize, group: i64) -> Vec<(i64, Holds)> {
    let is_either = |g: &Given| {
        let report = effect.systems().get(g.system).map(|s| s.program.report());
        let f = report.and_then(|r| r.functions.iter().find(|f| Some(&f.path) == g.function.as_ref()));
        // One that reads a point puts the numbers on its axes.
        g.kind == PointKind::Position && f.is_some_and(|f| EITHER.contains(&f.class.as_str()) && !f.points.iter().any(|u| u.reads))
    };
    let mut all = Vec::new();
    for g in effect.given(at, group as i32) {
        let point = g.point as i64;
        if !is_either(&g) {
            all.push((point, Holds::of(g.kind)));
            continue;
        }
        // What the effect itself takes the numbers for says what they are.
        let reports = effect.systems().iter().map(|s| s.program.report());
        let uses = reports.flat_map(|r| r.points.iter().chain(r.functions.iter().flat_map(|f| &f.points)));
        let read: Vec<Holds> = uses.filter(|u| u.point == g.point && u.reads && !u.sets).map(|u| Holds::of(u.kind)).collect();
        let known = [Holds::Numbers, Holds::Place].into_iter().filter(|h| read.contains(h)).collect::<Vec<_>>();
        all.extend(if known.is_empty() { vec![Holds::Numbers, Holds::Place] } else { known }.into_iter().map(|h| (point, h)));
    }
    all
}

fn configurations(f: &ParticleFile) -> Vec<Configuration> {
    Program::build(f).map_or(Vec::new(), |p| p.configurations().to_vec())
}

/// Where the files above an emitter have their control points.
struct Above {
    tops: Vec<Configuration>,
    between: Vec<Configuration>,
}

impl Above {
    /// Each file once, those nearer to the top first.
    fn read(ways: &[Vec<String>], files: &dyn Files) -> Above {
        let mut seen = BTreeSet::new();
        let mut of = |path: &String| {
            let file = seen.insert(path.clone()).then(|| read(&files.read(path)?).ok()).flatten();
            file.map_or(Vec::new(), |f| configurations(&f))
        };
        let tops = ways.iter().filter_map(|w| w.last()).flat_map(&mut of).collect();
        Above { tops, between: ways.iter().flat_map(|w| w.iter().rev().skip(1)).flat_map(&mut of).collect() }
    }
}

/// The control points that those above an emitter set for it, the nearest of them first.
fn given_by(above: &[String], group: i32, files: &dyn Files) -> BTreeSet<i64> {
    let points = |given: Vec<Given>| given.iter().map(|g| g.point as i64).collect();
    let Some(near) = above.first() else { return BTreeSet::new() };
    let whole = above.last().and_then(|top| load(top, files));
    let place = whole.as_ref().and_then(|e| e.systems().iter().position(|s| compiled(&s.name) == *near));
    match (whole, place) {
        (Some(e), Some(i)) => points(e.given(i, group)),
        _ => load(near, files).map_or(BTreeSet::new(), |e| points(e.given(0, group))),
    }
}

/// No transform: numbers are taken as they are.
pub(crate) fn from_nothing() -> Result<TransformInput, ValueError> {
    let mut t = TransformInput::control_point(0)?;
    t.kind = EnumValue::named("ParticleTransformType_t", "PT_TYPE_INVALID")?;
    Ok(t)
}

/// Sets a point for the emitter and all below it, before anything there reads it. A place stays where it is seen from
/// the effect, and turns with it.
fn fix_point(file: &mut ParticleFile, point: i64, value: [f64; 3], is_place: bool) -> Result<(), ValueError> {
    if !is_place {
        let mut o = file.insert_function(List::PreEmission, 0, SETS_NUMBERS)?;
        o.set("m_nCP1", &Value::Int(point))?;
        // Without this the engine takes them as a place seen from point 0, and moves and turns them with it.
        o.set("m_transformInput", &Value::Transform(from_nothing()?))?;
        return o.set("m_vecCP1Pos", &Value::VecInput(VecInput::Literal(value)));
    }
    let mut o = file.insert_function(List::PreEmission, 0, SETS_PLACE)?;
    // It always sets four.
    for (p, at) in [("m_nCP1", "m_vecCP1Pos"), ("m_nCP2", "m_vecCP2Pos"), ("m_nCP3", "m_vecCP3Pos"), ("m_nCP4", "m_vecCP4Pos")] {
        o.set(p, &Value::Int(point))?;
        o.set(at, &Value::Vector(value))?;
    }
    o.set("m_bOrient", &Value::Bool(true))
}

/// How the file `above` starts `child`: the delay, and whether only at the end.
pub fn entry(above: &[u8], child: &str) -> Option<(f64, bool)> {
    let file = read(above).ok()?;
    let children = file.system().children();
    let names = |c: &&s2_particle::Child<'_>| c.name().is_some_and(|n| compiled(n) == child);
    children.iter().find(names).map(|c| (c.delay(), c.end_cap()))
}
