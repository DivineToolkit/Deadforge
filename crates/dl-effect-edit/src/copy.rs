//! Taking an emitter with everything below it from another effect: what comes along, what it needs, and the files.

use std::collections::{BTreeMap, BTreeSet};

use s2_particle::typed::{Value, ValueError, VecInput};
use s2_particle::validate::validate_effect;
use s2_particle::{List, ParticleFile};
use s2_particle_sim::{Anchor, Effect, EffectLimits, Need, PointKind, Program, Traits};
use serde::{Deserialize, Serialize};

use crate::refusal::{file_name, Refusal, Why};
use crate::session::{read, write, Bytes};
use crate::view::code_point;
use crate::{compiled, Files};

const GROUP: &str = "m_nGroupID";
const SETS_NUMBERS: &str = "C_OP_SetSingleControlPointPosition";
const SETS_PLACE: &str = "C_OP_SetControlPointPositions";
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
    /// The emitter above it sets the point where it comes from.
    pub was_set: bool,
    /// Points of the new effect it can take.
    pub others: Vec<i64>,
    /// Fixed numbers can stand for it, and these are a start.
    pub fixed: Option<[f64; 3]>,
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

/// A control point of the new effect.
#[derive(Debug, Clone, Copy)]
struct There {
    has: Has,
    /// It takes numbers from the point, or a place; `None` when either may be there.
    is_value: Option<bool>,
}

impl There {
    fn fits(&self, need: &Need) -> bool {
        self.is_value.is_none_or(|v| v == need.is_value())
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

    /// Whether any of it gives particles without an end.
    pub(crate) fn is_endless(&self) -> bool {
        self.files.iter().filter_map(|(_, f)| Traits::read(f).ok()).any(|t| t.is_endless())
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
        host.iter().filter(|(to, t)| t.fits(need) && !used.contains(*to) && follows(**to)).map(|(to, _)| *to).collect()
    }

    /// The numbers a point had where the emitter was made, or usual ones.
    fn usual(&self, need: &Need) -> [f64; 3] {
        let drivers = self.files.iter().filter_map(|(_, f)| Program::build(f).ok()).flat_map(|p| p.configurations().to_vec()).flat_map(|c| c.drivers);
        let filed = drivers.into_iter().find(|d| d.point == need.point && d.anchor == Anchor::Scene && d.offset != [0.0; 3]);
        if let Some(d) = filed.filter(|_| need.is_value()) {
            return d.offset.map(f64::from);
        }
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

    /// What copying it below `host` brings and needs; `above` is what starts it where it comes from.
    pub fn plan(&self, host: &Host<'_>, above: Option<&str>, files: &dyn Files, lead: &str) -> Result<CopyPlan, Refusal> {
        let (from, first) = self.files.first().ok_or_else(|| Why::plain("It is empty.").refuse(lead))?;
        let name = from.as_str();
        let effect = load(name, files).ok_or_else(|| Why::plain("The emitter cannot be read as a whole.").refuse(lead))?;
        let own_group = first.system().get(GROUP).and_then(|n| n.as_i64()).unwrap_or(0);
        let there = self.supply(host, self.group(host.path, files).unwrap_or(own_group), files);
        let was = above.and_then(|a| load(a, files)).map_or(BTreeSet::new(), |a| points_of(&a.given(0, own_group as i32)));
        let mut needs = Vec::new();
        for n in effect.needs().iter().filter(|n| n.is_open() && n.point != 0) {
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
            let has = there.get(&point).filter(|t| t.fits(n)).map(|t| t.has);
            let fixed = (!carried).then(|| self.usual(n));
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
                was_set: was.contains(&point),
                others: self.others(n, &there),
                fixed,
                best,
            });
        }
        let uses = self.uses();
        let traits: Vec<Traits> = self.files.iter().filter_map(|(_, f)| Traits::read(f).ok()).collect();
        let entry = above.and_then(|a| entry(&files.read(a)?, name));
        Ok(CopyPlan {
            files: self.paths().map(str::to_owned).collect(),
            gone: uses.iter().filter(|u| !files.has(&compiled(u))).cloned().collect(),
            uses,
            delay: entry.map_or(0.0, |e| e.0),
            end_cap: entry.is_some_and(|e| e.1),
            needs,
            reads_parent: traits.first().is_some_and(|t| !t.parent.is_empty()),
            on_model: traits.iter().any(|t| t.models.iter().any(|m| m.bones || !m.hitbox_set.is_empty())),
            draws_nothing: traits.iter().all(Traits::is_helper),
        })
    }

    /// The control points a new child of the host would find.
    fn supply(&self, host: &Host<'_>, group: i64, files: &dyn Files) -> BTreeMap<i64, There> {
        let mut all = BTreeMap::new();
        let Some(root) = load(host.root, files) else { return all };
        for n in root.needs() {
            all.insert(n.point as i64, There { has: Has::Given, is_value: Some(n.is_value()) });
        }
        // Without its place in the root, the file alone says what it sets.
        let at = root.systems().iter().position(|s| compiled(&s.name) == host.path);
        let given = match at {
            Some(i) => points_of(&root.given(i, group as i32)),
            None => load(host.path, files).map_or(BTreeSet::new(), |e| points_of(&e.given(0, group as i32))),
        };
        all.extend(given.into_iter().map(|p| (p, There { has: Has::Set, is_value: None })));
        all.insert(0, There { has: Has::Given, is_value: Some(false) });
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

fn points_of(given: &[s2_particle_sim::Given]) -> BTreeSet<i64> {
    given.iter().map(|g| g.point as i64).collect()
}

/// Sets a point for the emitter and all below it, before anything there reads it. A place stays where it is seen from
/// the effect, and turns with it.
fn fix_point(file: &mut ParticleFile, point: i64, value: [f64; 3], is_place: bool) -> Result<(), ValueError> {
    if !is_place {
        let mut o = file.insert_function(List::PreEmission, 0, SETS_NUMBERS)?;
        o.set("m_nCP1", &Value::Int(point))?;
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
