//! How the game's code plays an effect that its scripts name: which control points it writes, and how it ends it.
//!
//! The rows of [`exact`] and of [`written`] were read in the code. The rest is the habit of the code for one kind of use.

mod written;

use s2_kv3::Value;
use serde::{Deserialize, Serialize};

use written::{Gets, Number};

/// Units of the game in a metre.
const METRE: f64 = 39.37;
/// Where the end of a beam and the second hero stand here: ten and five metres ahead.
const BEAM: f32 = 393.7;
const OTHER: f32 = 196.85;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A modifier's effect that its data names: every point is the file's.
    Modifier,
    Screen,
    Muzzle,
    CastEvent,
    /// A modifier plays it by its own code.
    Carried,
    Cast,
    Shot,
    Melee,
    Projectile,
    Tracer,
    BulletImpact,
    Hit,
    Impact,
    Explosion,
    Ground,
    Beam,
    Tether,
    Preview,
    Other,
}

/// How the game ends an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ends {
    /// Nobody tells it to.
    Alone,
    Full,
    Gone,
    Unknown,
}

/// A control point that code writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub point: i64,
    /// `None` keeps the number of the file: that the code writes it is known, not what.
    pub at: [Option<f32>; 3],
    /// The attachment of the hero that it goes along with; `at` is then not used.
    #[serde(default)]
    pub on: Option<String>,
    /// What the code puts there.
    pub what: String,
    /// Read in the code of this very ability, not the habit of its kind.
    pub sure: bool,
    /// It counts over what the file says; else only where the file says nothing.
    pub over: bool,
    /// That the code writes it was read, whatever it puts there.
    #[serde(default)]
    pub written: bool,
}

/// One way the game plays an effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Use {
    /// The code name of the ability, unit or modifier whose data names the effect.
    pub by: String,
    pub field: String,
    pub kind: Kind,
    pub ends: Ends,
    /// The control point configuration that the data names.
    pub configuration: Option<String>,
    pub sets: Vec<Set>,
    /// All that this code writes is in `sets`: any other point that the file leaves open stays at 0.
    #[serde(default)]
    pub whole: bool,
}

/// Every way `scripts` play the effect at `path`, each once.
pub fn uses<'a>(scripts: impl IntoIterator<Item = &'a Value>, path: &str) -> Vec<Use> {
    let mut out = Vec::new();
    for (entry, v) in scripts.into_iter().filter_map(Value::as_object).flatten() {
        let mut found = Vec::new();
        walk(v, &mut vec![("", v)], &mut |way| {
            if way.last().and_then(|(_, v)| v.as_str()).is_some_and(|s| names(s, path)) {
                found.push(one(entry, way, path));
            }
        });
        for u in found {
            if !out.iter().any(|o: &Use| o.by == u.by && o.kind == u.kind && o.sets == u.sets && o.whole == u.whole && o.configuration == u.configuration) {
                out.push(u);
            }
        }
    }
    // What was read in an ability's own code comes first.
    out.sort_by_key(|u| !u.sets.iter().any(|s| s.sure));
    out
}

/// Folders of effects that play on no hero, and what is in the names of others.
const FOLDERS: [&str; 5] = ["npc", "trooper", "environment", "creatures", "ui"];
const NAMES: [&str; 8] = ["titan", "bridge", "minimap", "trooper", "neutral", "npc", "sentry", "turret"];

/// Whether the effect plays on a creature, a thing or a part of the map, so that no hero is right for it.
pub fn on_no_hero(path: &str, by: Option<&Use>) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or_default();
    let mut words = name.split('.').next().unwrap_or_default().split('_');
    folders.split('/').nth(1).is_some_and(|f| FOLDERS.contains(&f))
        || words.any(|w| w.ends_with("boss") || NAMES.contains(&w))
        || by.is_some_and(|b| b.by.starts_with("npc_") || b.by.contains("pickup"))
}

/// Every effect that `scripts` name.
pub fn named<'a>(scripts: impl IntoIterator<Item = &'a Value>) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for v in scripts {
        walk(v, &mut vec![("", v)], &mut |way| {
            if let Some(s) = way.last().and_then(|(_, v)| v.as_str()).map(plain).filter(|s| s.ends_with(".vpcf")) {
                out.insert(format!("{}_c", s.to_ascii_lowercase()));
            }
        });
    }
    out
}

fn plain(s: &str) -> &str {
    s.rsplit(':').next().unwrap_or(s).trim_matches('"')
}

fn names(s: &str, path: &str) -> bool {
    s.contains(".vpcf") && plain(s).eq_ignore_ascii_case(path.trim_end_matches("_c"))
}

/// The members from an entry down to a value.
type Way<'a> = Vec<(&'a str, &'a Value)>;

fn walk<'a>(v: &'a Value, way: &mut Way<'a>, see: &mut impl FnMut(&Way<'a>)) {
    if let Some(members) = v.as_object() {
        for (k, v) in members {
            way.push((k, v));
            walk(v, way, see);
            way.pop();
        }
    } else if let Some(items) = v.as_array() {
        for v in items {
            way.push(("", v));
            walk(v, way, see);
            way.pop();
        }
    } else {
        see(way);
    }
}

/// The numbers near a field: those of the objects round it, then the ability's own.
struct Data<'a> {
    way: &'a Way<'a>,
}

impl Data<'_> {
    /// The object that holds the field.
    fn beside(&self, key: &str) -> Option<&Value> {
        self.way.iter().rev().skip(1).find(|(_, v)| v.as_object().is_some())?.1.get(key)
    }

    /// Whose code reads the field.
    fn class(&self) -> Option<&str> {
        self.way.iter().rev().skip(1).find_map(|(_, v)| ["_class", "m_strClass"].iter().find_map(|k| v.get(k)?.as_str()).filter(|c| !c.is_empty()))
    }

    /// A number that the code writes, and whether it is the one the code takes.
    fn value(&self, n: Number) -> (Option<f32>, bool) {
        let known = |v: Option<f32>| (v, v.is_some());
        match n {
            Number::Is(v) => known(Some(v)),
            Number::Property(name) => known(self.stored(name).filter(|v| *v > 0.0 || !name.ends_with("Radius"))),
            Number::Time => match self.near("m_flDuration") {
                Some(v) => (Some(v), true),
                None => (self.duration(&["DebuffDuration", "BuffDuration", "AbilityDuration"]), false),
            },
            Number::Radius => match self.near("m_flAuraRadius") {
                Some(v) => (Some(v), true),
                None => (self.radius(&["AuraRadius"]), false),
            },
        }
    }

    fn near(&self, key: &str) -> Option<f32> {
        let mut found = self.way.iter().rev().skip(1).filter_map(|(_, v)| number(v.get(key)?));
        found.find(|n| *n > 0.0)
    }

    fn properties(&self) -> &[(String, Value)] {
        self.way.first().and_then(|(_, v)| v.get("m_mapAbilityProperties")?.as_object()).unwrap_or_default()
    }

    fn stored(&self, name: &str) -> Option<f32> {
        let (_, v) = self.properties().iter().find(|(k, _)| k == name)?;
        number(v.get("m_strValue").unwrap_or(v))
    }

    /// A number above 0 of the ability.
    fn property(&self, name: &str) -> Option<f32> {
        self.stored(name).filter(|n| *n > 0.0)
    }

    /// The first of `names` that has one; else the only one whose name ends with `end`.
    fn first(&self, names: &[&str], end: &str, not: &[&str]) -> Option<f32> {
        names.iter().find_map(|n| self.property(n)).or_else(|| {
            let fits = |k: &str| k.ends_with(end) && !not.iter().any(|n| k.contains(n));
            let mut own = self.properties().iter().filter(|(k, _)| fits(k)).filter_map(|(k, _)| self.property(k));
            let only = own.next()?;
            own.next().is_none().then_some(only)
        })
    }

    fn radius(&self, first: &[&str]) -> Option<f32> {
        let names: Vec<&str> = first.iter().copied().chain(["Radius"]).collect();
        self.first(&names, "Radius", &["Spotted", "Search", "Bullet", "Multiplier", "Tech", "Collision"])
    }

    fn duration(&self, first: &[&str]) -> Option<f32> {
        self.near("m_flDuration").or_else(|| self.first(first, "Duration", &["PostCast", "Buildup", "BuildUp", "Slow"]))
    }
}

/// "7m" is in metres; a bare number is as the game takes it.
fn number(v: &Value) -> Option<f32> {
    let n = v.as_f64().or_else(|| {
        let s = v.as_str()?.trim();
        s.strip_suffix('m').map_or_else(|| s.parse().ok(), |m| m.trim().parse::<f64>().ok().map(|m| m * METRE))
    });
    n.filter(|n| n.is_finite()).map(|n| n as f32)
}

fn kind(way: &Way<'_>) -> Kind {
    let field = way.iter().rev().map(|(k, _)| *k).find(|k| !k.is_empty()).unwrap_or_default();
    let below = |key: &str| way.iter().any(|(k, _)| *k == key);
    let has = |words: &[&str]| words.iter().any(|w| field.contains(w));
    let by_modifier = || way.iter().skip(1).any(|(_, v)| v.get("_class").and_then(Value::as_str).is_some_and(|c| c.starts_with("modifier_")));
    match () {
        () if has(&["review", "skillshotMiss"]) => Kind::Preview,
        () if has(&["ScreenParticle"]) => Kind::Screen,
        () if matches!(field, "m_strParticleEffect" | "m_strParticleStatusEffect") => Kind::Modifier,
        () if below("m_mapCastEventParticles") => Kind::CastEvent,
        () if below("m_mapImpactEffects") || has(&["WeaponImpact", "BulletImpact"]) => Kind::BulletImpact,
        () if below("m_mapProjectileInfos") && field == "m_particle" => Kind::Projectile,
        () if has(&["Swipe", "Melee", "Swing", "Slash"]) => Kind::Melee,
        () if has(&["Tracer"]) => Kind::Tracer,
        () if has(&["Muzzle"]) => Kind::Muzzle,
        () if has(&["Explo", "AOEImpact"]) => Kind::Explosion,
        () if has(&["Hit"]) => Kind::Hit,
        () if has(&["Impact"]) => Kind::Impact,
        () if has(&["Ground", "AoE", "AOE", "AreaE", "AreaW", "AreaP", "RadiusP"]) => Kind::Ground,
        () if has(&["Tether", "Drain", "Rope"]) => Kind::Tether,
        () if has(&["Beam"]) && !has(&["Charg", "Target"]) => Kind::Beam,
        () if has(&["Shoot"]) => Kind::Shot,
        () if by_modifier() || has(&["Buff", "Debuff", "Shield"]) => Kind::Carried,
        () if has(&["Cast", "Channel", "Charge"]) => Kind::Cast,
        () => Kind::Other,
    }
}

const OPEN: Option<f32> = None;

fn one(by: &str, way: &Way<'_>, path: &str) -> Use {
    let data = Data { way };
    let field = way.iter().rev().map(|(k, _)| *k).find(|k| !k.is_empty()).unwrap_or_default();
    let kind = kind(way);
    let configuration = configured(field).and_then(|k| data.beside(k)?.as_str()).filter(|c| !c.is_empty()).map(str::to_owned);
    let stem = path.rsplit('/').next().unwrap_or(path).split('.').next().unwrap_or_default();
    let row = written::row(data.class().unwrap_or(by), field).filter(|_| field != "m_particle" || kind == Kind::Projectile);
    let (sets, ends) = match (exact(stem, by, &data), row) {
        (Some(known), _) => known,
        (None, Some(row)) => (of_row(row, kind, &data), ends(kind)),
        // The configuration that is named places everything.
        (None, None) if kind == Kind::Preview && configuration.is_some() => (Vec::new(), Ends::Gone),
        (None, None) => (usual(kind, &data), ends(kind)),
    };
    let whole = row.is_some_and(|r| r.closed && r.points.iter().all(|(p, _)| *p == 0 || sets.iter().any(|s| s.point == *p)));
    Use { by: by.to_owned(), field: field.to_owned(), kind, ends, configuration, sets, whole }
}

/// The points that the code for this field writes. What it puts there may be known by the habit of its kind alone.
fn of_row(row: &written::Row, kind: Kind, data: &Data<'_>) -> Vec<Set> {
    let habit = usual(kind, data);
    let of = |(point, gets): &(i64, Gets)| {
        let set = |at, on: Option<&str>, what, sure| Set { point: *point, at, on: on.map(str::to_owned), what, sure, over: true, written: true };
        match gets {
            Gets::Hero(None) => Some(set([Some(0.0); 3], None, "the origin of who has it".into(), true)),
            Gets::Hero(Some(name)) => Some(set([Some(0.0); 3], Some(name), format!("\"{name}\" on who has it"), true)),
            Gets::Numbers(all) => {
                let (at, sure): (Vec<_>, Vec<_>) = all.iter().map(|n| data.value(*n)).unzip();
                let [a, b, c] = all.map(|n| n.to_string());
                Some(set([at[0], at[1], at[2]], None, format!("{a}, {b} and {c}"), sure.into_iter().all(|s| s)))
            }
            Gets::Something => habit.iter().find(|s| s.point == *point).map(|s| Set { written: true, ..s.clone() }).or_else(|| {
                let what = "written by the code, and what it puts there was not read".into();
                (*point != 0).then(|| set([OPEN; 3], None, what, false))
            }),
        }
    };
    let mut out: Vec<Set> = row.points.iter().filter_map(of).collect();
    // The data itself asks for that one.
    out.extend(habit.iter().filter(|s| kind == Kind::Modifier && !row.points.iter().any(|(p, _)| *p == s.point)).cloned());
    out
}

/// The member that names the configuration for a field.
fn configured(field: &str) -> Option<&'static str> {
    Some(match field {
        "m_strParticleEffect" => "m_strParticleEffectConfig",
        "m_strParticleStatusEffect" => "m_strParticleStatusEffectConfig",
        "m_strScreenParticleEffect" => "m_strScreenParticleEffectConfig",
        "m_szMuzzleFlashEffectName" => "m_szMuzzleFlashParticleConfig",
        "m_previewParticle" | "m_PreviewPathParticle" => "m_strPreviewParticleEffectConfig",
        _ => return None,
    })
}

fn ends(kind: Kind) -> Ends {
    match kind {
        Kind::Modifier | Kind::Screen | Kind::Carried | Kind::Projectile | Kind::Tracer | Kind::Ground | Kind::Tether => Ends::Full,
        Kind::Beam | Kind::Preview => Ends::Gone,
        Kind::Other => Ends::Unknown,
        _ => Ends::Alone,
    }
}

/// The attachment that `what` names first; a second hero, who stands elsewhere, has none here.
fn attachment(what: &str, at: [Option<f32>; 3]) -> Option<String> {
    let (name, _) = what.strip_prefix('"')?.split_once('"')?;
    (at == [Some(0.0); 3]).then(|| name.to_owned())
}

/// What the code for one kind of use writes, by the trace of its call sites.
fn usual(kind: Kind, data: &Data<'_>) -> Vec<Set> {
    let set = |point, at, what: &str, over| Set { point, at, on: attachment(what, at), what: what.to_owned(), sure: false, over, written: false };
    let zero = [Some(0.0); 3];
    let at_origin = |what| set(0, zero, what, true);
    let apply = |whose: &str| set(1, zero, &format!("\"ability_apply\" on {whose}"), false);
    match kind {
        Kind::Modifier => {
            let aura = data.beside("m_modifierProvidedByAura").is_some() || data.beside("m_flAuraRadius").is_some();
            let radius = data.near("m_flAuraRadius").or_else(|| data.radius(&["AuraRadius"])).filter(|_| aura);
            let point = data.beside("m_nAmbientParticleRadiusControlPoint").and_then(Value::as_i64).unwrap_or(32);
            radius.map(|r| set(point, [Some(r), OPEN, OPEN], "the radius of the aura", true)).into_iter().collect()
        }
        Kind::Screen | Kind::Muzzle | Kind::CastEvent | Kind::Other => Vec::new(),
        Kind::Carried => {
            let mut out = vec![at_origin("the origin of the hero who carries it"), apply("that hero")];
            out.extend(
                data.duration(&["DebuffDuration", "BuffDuration", "AbilityDuration"]).map(|d| set(2, [Some(d), OPEN, OPEN], "how long it lasts", false)),
            );
            out
        }
        Kind::Cast => vec![at_origin("the caster"), apply("the caster")],
        Kind::Shot => vec![at_origin("the muzzle"), set(1, zero, "the origin of who shoots", false)],
        Kind::Melee => vec![at_origin("the origin of who strikes"), apply("who strikes")],
        Kind::Hit => vec![at_origin("\"ability_apply\" on who is hit"), apply("who is hit")],
        Kind::Projectile => {
            let radii = [OPEN, data.near("m_flTriggerRadius"), data.near("m_flPhysicsRadius")];
            let mut out = vec![at_origin("the projectile, forwards along its flight")];
            if radii.iter().any(Option::is_some) {
                out.push(set(2, radii, "the radii of the projectile: of its effect, its trigger and its body", true));
            }
            out
        }
        Kind::Tracer => {
            let speed = data.near("m_flBulletSpeed");
            let velocity = speed.map(|v| set(2, [Some(v), Some(0.0), Some(0.0)], "how fast the bullet flies, and where to", true));
            [at_origin("the bullet, forwards along its flight")].into_iter().chain(velocity).collect()
        }
        Kind::BulletImpact => {
            let sizes = [data.near("m_flExplosionRadius").or(Some(0.0)), data.near("m_flBulletRadius").or(OPEN), Some(0.0)];
            vec![
                at_origin("the point that is hit, forwards away from the wall"),
                set(1, zero, "the point that is hit, forwards where the bullet would bounce", true),
                set(2, zero, "the point that is hit, forwards back along the shot", true),
                set(4, [Some(1.0), Some(0.0), Some(0.0)], "the direction away from the wall, as numbers", true),
                set(5, sizes, "the radius of the explosion and of the bullet", true),
            ]
        }
        Kind::Impact | Kind::Explosion => {
            let own = data.near("m_flExplosionRadius").or_else(|| data.radius(&["ExplosionRadius", "ExplodeRadius", "ImpactRadius"]));
            let place = at_origin("the place that is hit");
            [place].into_iter().chain(own.map(|r| set(1, [Some(r), OPEN, OPEN], "the radius of the ability", true))).collect()
        }
        Kind::Ground => {
            let radius = data.near("m_flAuraRadius").or_else(|| data.radius(&["AuraRadius", "GroundAuraRadius"]));
            let lasts = data.duration(&["AuraDuration", "GroundAuraDuration", "AbilityDuration"]);
            let size = radius.map(|r| set(1, [Some(r), Some(r), lasts], "the radius, again the radius, and how long it lasts", true));
            [at_origin("a place on the ground")].into_iter().chain(size).collect()
        }
        Kind::Beam => vec![
            at_origin("the start of the beam, every frame"),
            set(1, [Some(BEAM), Some(0.0), Some(0.0)], "the end of the beam, every frame", false),
            set(30, [Some(0.0), OPEN, OPEN], "1 when another piece of the beam follows, 0 for the last", true),
        ],
        Kind::Tether => vec![
            at_origin("\"ability_apply\" on one hero"),
            set(1, [Some(OTHER), Some(0.0), Some(0.0)], "\"ability_apply\" on the other hero", false),
            set(2, zero, "the origin of the first hero", false),
            set(3, [Some(OTHER), Some(0.0), Some(0.0)], "the origin of the other hero", false),
        ],
        Kind::Preview => vec![at_origin("\"ability_cast\" on the caster"), set(1, zero, "the origin of the caster", false)],
    }
}

/// A number that an ability's code writes.
enum N {
    /// The file's stays.
    File,
    Is(f32),
    /// A property of the ability, so many times.
    Of(&'static str, f32),
}
use N::{File, Is, Of};

type Row = (i64, [N; 3], &'static str);

/// What was read in the code of single abilities: `None` for all others.
fn exact(effect: &str, by: &str, data: &Data<'_>) -> Option<(Vec<Set>, Ends)> {
    const HERE: [N; 3] = [Is(0.0), Is(0.0), Is(0.0)];
    let carrier = || (0, HERE, "the origin of the hero");
    let apply = || (1, HERE, "\"ability_apply\" on that hero");
    let hit = || (0, HERE, "the place that is hit");
    let (rows, ends): (Vec<Row>, Ends) = match (by, effect) {
        ("citadel_ability_self_vacuum", "dynamo_singularity" | "dynamo_singularity_enemy") => {
            let size = [Of("VacuumRadius", 1.0), Of("AbilityChannelTime", 1.0), Is(1.0)];
            (vec![(0, [Is(0.0), Is(0.0), Is(2.0)], "2 above the hero, once"), (1, size, "the radius, how long it lasts, and 1")], Ends::Full)
        }
        ("citadel_ability_self_vacuum", "dynamo_singularity_finish") => {
            let r = || Of("VacuumRadius", 1.0);
            (
                vec![
                    carrier(),
                    (1, [r(), r(), r()], "the radius, three times"),
                    (2, [Is(5.0), Is(1.0), Of("VacuumRadius", 2.0)], "5, 1, and twice the radius"),
                ],
                Ends::Alone,
            )
        }
        ("ability_ice_grenade", "kelvin_ice_grenade_explode_v2") => {
            let size = [Of("Radius", 1.0), File, Is(1.0)];
            (
                vec![
                    hit(),
                    (1, size, "the radius, a 0 or 1 nobody knows the reason of, and 1"),
                    (2, [Of("AuraDuration", 1.0), File, File], "how long its ground lasts"),
                ],
                Ends::Alone,
            )
        }
        ("ability_icebeam", "kelvin_ice_beam") => {
            let end = (1, [File, File, File], "the end of the beam, every frame");
            (
                vec![
                    (0, HERE, "the start of the beam, every frame"),
                    end,
                    (30, [Is(0.0), File, File], "1 when another piece of the beam follows, 0 for the last"),
                ],
                Ends::Gone,
            )
        }
        ("citadel_ability_bebop_laser_beam", "bebop_laser_beam" | "bebop_laser_beam_player") => {
            let sizes = [Of("BeamWidth", 1.0), Of("BeamCloseRadius", 1.0), Of("BeamEndRadius", 1.0)];
            let rows = vec![
                (0, HERE, "the start of the beam, every frame"),
                (1, [File, File, File], "the end of the beam, every frame"),
                (2, sizes, "the width of the beam, its radius near the hero and at the end"),
                (3, HERE, "the origin of the caster"),
                (7, [File, File, File], "0 or 1; nobody knows the reason"),
                (30, [Is(0.0), File, File], "1 when another piece of the beam follows, 0 for the last"),
            ];
            (rows, Ends::Gone)
        }
        ("citadel_ability_bebop_laser_beam", "bebop_laser_beam_charge_up") => {
            (vec![(0, HERE, "the muzzle"), (1, [Of("AbilityCastDelay", 1.0), Is(1.0), Is(1.0)], "how long it charges, and 1 twice")], Ends::Full)
        }
        ("citadel_ability_sticky_bomb", "bebop_sticky_bomb_debuff" | "bebop_sticky_bomb_debuff_victim_team") => {
            (vec![carrier(), apply(), (2, [Is(0.0), Of("FuseTime", 1.0), Is(0.0)], "how long it burns, as the second number")], Ends::Full)
        }
        ("citadel_ability_sticky_bomb", "bebop_sticky_bomb_explode") => {
            let r = || Of("Radius", 1.0);
            (vec![hit(), (1, [r(), r(), r()], "the radius, three times")], Ends::Alone)
        }
        ("citadel_ability_sticky_bomb", "bebop_sticky_bomb_cast") => {
            (vec![(0, HERE, "\"ability_apply\" on the caster"), (1, [Is(OTHER), Is(0.0), Is(0.0)], "\"ability_apply\" on the target")], Ends::Alone)
        }
        ("ability_bookworm_dragonfire", "bookworm_dragonfire_aura") => {
            let size = [Of("Radius", 1.0), Of("Radius", 1.0), Of("GroundFlameDuration", 1.0)];
            (vec![(0, HERE, "a place on the ground, once"), (1, size, "the radius, again the radius, and how long it lasts")], Ends::Full)
        }
        ("ability_bookworm_dragonfire", "bookworm_dragonfire_spawn") => {
            (vec![hit(), (1, [Of("Radius", 1.0), Is(0.0), Is(1.0)], "the radius, 0 and 1")], Ends::Alone)
        }
        ("ability_sleep_dagger", "haze_sleep_dagger_bomb_explode") => {
            (vec![hit(), (1, [Of("ExplosionRadius", 1.0), Is(0.0), Is(0.0)], "the radius of the explosion, which only an upgrade gives")], Ends::Alone)
        }
        ("ability_sleep_dagger", "haze_sleep_dagger_debuff") => (vec![carrier(), apply()], Ends::Full),
        ("citadel_ability_bull_charge", "abrams_charge") => {
            let d = || Of("AbilityDuration", 1.0);
            (vec![carrier(), apply(), (2, [d(), d(), d()], "how long it lasts, three times")], Ends::Full)
        }
        ("citadel_ability_lightning_ball", "gigawatt_lightning_ball_explode_upgraded") => {
            (vec![hit(), (1, [Of("ShockRadius", 1.0), Is(0.0), Is(0.0)], "the radius"), (3, HERE, "the place that is hit")], Ends::Alone)
        }
        ("citadel_ability_lightning_ball", "gigawatt_lightning_ball_zap") => {
            (vec![(0, HERE, "the ball"), (1, [Is(OTHER), Is(0.0), Is(0.0)], "\"ability_apply\" on the target")], Ends::Alone)
        }
        ("ability_flame_dash", "inferno_flame_dash") => {
            (vec![carrier(), apply(), (2, [Is(1.0), Of("FlameAuraRadius", 1.0), Is(0.0)], "1, the radius of the flames, and 0")], Ends::Full)
        }
        ("ability_flame_dash", "inferno_incendiary_debug") => {
            let r = || Of("FlameAuraRadius", 1.0);
            (vec![(0, HERE, "a place on the ground"), (1, [r(), r(), Is(0.0)], "the radius, again the radius, and 0")], Ends::Full)
        }
        ("ability_afterburn", "inferno_afterburn_debuff") => {
            let lasts = (2, [Of("BurnDuration", 1.0), Is(0.0), Is(0.0)], "how long it burns");
            (vec![(0, HERE, "\"ability_apply\" on the target"), (1, HERE, "the origin of the target"), lasts], Ends::Full)
        }
        _ => return None,
    };
    let value = |n: N| match n {
        File => None,
        Is(v) => Some(v),
        Of(name, times) => data.stored(name).filter(|v| *v > 0.0 || !name.ends_with("Radius")).map(|v| v * times),
    };
    let set = |(point, at, what): Row| {
        let at = at.map(value);
        Set { point, at, on: attachment(what, at), what: what.to_owned(), sure: true, over: true, written: true }
    };
    Some((rows.into_iter().map(set).collect(), ends))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Value {
        Value::String(s.into())
    }
    fn object(members: Vec<(&str, Value)>) -> Value {
        Value::Object(members.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }
    /// One ability with these numbers.
    fn script(code: &str, numbers: Vec<(&str, &str)>, mut members: Vec<(&str, Value)>) -> Value {
        let numbers = numbers.into_iter().map(|(k, v)| (k, object(vec![("m_strValue", text(v))]))).collect();
        members.push(("m_mapAbilityProperties", object(numbers)));
        object(vec![(code, object(members))])
    }
    fn of(script: &Value, path: &str) -> Use {
        let mut all = uses([script], path);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }
    fn of_field(field: &'static str, by: &str) -> Use {
        of(&script(by, vec![], vec![(field, text("particles/a.vpcf"))]), "particles/a.vpcf_c")
    }
    fn at(u: &Use, point: i64) -> [Option<f32>; 3] {
        u.sets.iter().find(|s| s.point == point).unwrap().at
    }

    #[test]
    fn an_ability_that_was_read_gives_its_own_numbers() {
        let aura = object(vec![("m_AlliedParticle", text("particles/abilities/dynamo/dynamo_singularity.vpcf"))]);
        let numbers = vec![("VacuumRadius", "7m"), ("AbilityChannelTime", "2.75")];
        let v = script("citadel_ability_self_vacuum", numbers, vec![("m_VacuumAuraModifier", aura)]);
        let u = of(&v, "particles/abilities/dynamo/dynamo_singularity.vpcf_c");
        let [r, lasts, one] = at(&u, 1).map(Option::unwrap);
        assert!((r - 275.59).abs() < 0.01 && lasts == 2.75 && one == 1.0);
        assert_eq!((at(&u, 0)[2], u.ends), (Some(2.0), Ends::Full));
        assert!(u.sets.iter().all(|s| s.sure && s.over));
        let bomb = |code, field: &'static str, effect: &str, numbers| {
            of(&script(code, numbers, vec![(field, text(&format!("particles/{effect}.vpcf")))]), &format!("particles/{effect}.vpcf_c"))
        };
        let ice = bomb("ability_ice_grenade", "m_ExplodeParticle", "kelvin_ice_grenade_explode_v2", vec![("Radius", "6.5m"), ("AuraDuration", "0")]);
        assert_eq!(at(&ice, 2)[0], Some(0.0), "no time is what the game sets");
        let dagger = bomb("ability_sleep_dagger", "m_AOEImpactParticle", "haze_sleep_dagger_bomb_explode", vec![("ExplosionRadius", "0m")]);
        assert_eq!(at(&dagger, 1)[0], None, "without its upgrade it is not played");
    }

    #[test]
    fn another_ability_with_the_same_effect_goes_by_its_kind() {
        let members = vec![("m_ExplodeParticle", text("particles/a/kelvin_ice_grenade_explode_v2.vpcf"))];
        let u = of(&script("ability_other", vec![("ExplodeRadius", "5m"), ("Radius", "1m")], members), "particles/a/kelvin_ice_grenade_explode_v2.vpcf_c");
        assert_eq!((u.kind, u.ends), (Kind::Explosion, Ends::Alone));
        assert_eq!(at(&u, 1), [Some(196.85), None, None], "the file's y and z stay");
        assert!(!u.sets[1].sure);
    }

    #[test]
    fn data_of_a_modifier_leaves_the_points_to_the_file() {
        let own = |more: Vec<(&'static str, Value)>| {
            let mut m = vec![("_class", text("modifier_x")), ("m_strParticleEffect", text("resource:\"particles/a.vpcf\""))];
            m.extend(more);
            of(&script("x", vec![("Radius", "2m")], vec![("m_Mod", object(m))]), "particles/a.vpcf_c")
        };
        let plain = own(vec![("m_strParticleEffectConfig", text("follow"))]);
        assert_eq!((plain.kind, plain.sets.len(), plain.configuration.as_deref()), (Kind::Modifier, 0, Some("follow")));
        assert_eq!(at(&own(vec![("m_flAuraRadius", Value::Int(-1))]), 32), [Some(78.74), None, None]);
        let named = own(vec![("m_flAuraRadius", Value::Double(50.0)), ("m_nAmbientParticleRadiusControlPoint", Value::Int(2))]);
        assert_eq!(at(&named, 2)[0], Some(50.0));
    }

    #[test]
    fn a_number_is_guessed_only_when_there_is_one() {
        let field = || vec![("m_GroundParticle", text("particles/a.vpcf"))];
        let two = of(&script("x", vec![("StartRadius", "1m"), ("EndRadius", "2m")], field()), "particles/a.vpcf_c");
        assert_eq!(two.sets.len(), 1, "which of them is not known");
        let one = of(&script("x", vec![("StartRadius", "1m"), ("EndRadius", "0m")], field()), "particles/a.vpcf_c");
        assert_eq!(at(&one, 1), [Some(39.37), Some(39.37), None]);
    }

    #[test]
    fn a_weapon_s_effects_know_its_bullet() {
        let weapon = object(vec![
            ("m_flBulletSpeed", Value::Int(1600)),
            ("m_flExplosionRadius", Value::Int(90)),
            ("m_szBulletTravelTracerParticle", text("particles/t.vpcf")),
            ("m_strWeaponImpactEffect", text("particles/i.vpcf")),
        ]);
        let v = script("x", vec![], vec![("m_mapWeaponInfos", object(vec![("primary", weapon)]))]);
        assert_eq!(at(&of(&v, "particles/t.vpcf_c"), 2), [Some(1600.0), Some(0.0), Some(0.0)]);
        assert_eq!(at(&of(&v, "particles/i.vpcf_c"), 5), [Some(90.0), None, Some(0.0)]);
        assert_eq!(named([&v]).len(), 2);
    }

    #[test]
    fn code_that_was_read_says_which_points_it_writes() {
        let named = |field: &'static str, path: &str| vec![("_class", text("ability_crackshot")), (field, text(path))];
        let bomb = || vec![("_class", text("ability_fire_bomb")), ("m_ExplodeParticle", text("particles/a.vpcf"))];
        let v = script("x", vec![("Radius", "2m")], bomb());
        let u = of(&v, "particles/a.vpcf_c");
        assert_eq!((u.whole, at(&u, 1)), (true, [Some(78.74), Some(1.0), Some(1.0)]));
        let one = u.sets.iter().find(|s| s.point == 1).unwrap();
        assert!(one.sure && one.what == "Radius of the ability, 1 and 1");
        let v = script("x", vec![], bomb());
        let u = of(&v, "particles/a.vpcf_c");
        assert!(u.whole && !u.sets.iter().find(|s| s.point == 1).unwrap().sure, "the data has no such number");
        let u = of(&script("x", vec![], named("m_ReadyParticle", "particles/a.vpcf")), "particles/a.vpcf_c");
        assert_eq!(u.sets.iter().map(|s| (s.point, s.on.as_deref())).collect::<Vec<_>>(), [(0, None), (1, Some("ability_cast")), (2, Some("muzzle_fx"))]);
        let u = of(&script("x", vec![], named("m_ExplosionVictimParticle", "particles/a.vpcf")), "particles/a.vpcf_c");
        assert!(!u.whole && at(&u, 1) == [None, Some(1.0), Some(1.0)], "not all that write it were followed");
        let u = of(&script("x", vec![], named("m_NobodyReadThis", "particles/a.vpcf")), "particles/a.vpcf_c");
        assert!(!u.whole);
    }

    #[test]
    fn a_modifier_adds_to_its_file_only_what_its_own_code_does() {
        let of = |class: &str, more: Vec<(&'static str, Value)>| {
            let mut m = vec![("_class", text(class)), ("m_strParticleEffect", text("particles/a.vpcf"))];
            m.extend(more);
            of(&script("x", vec![("SlowDuration", "3"), ("AbilityDuration", "4")], vec![("m_Mod", object(m))]), "particles/a.vpcf_c")
        };
        let plain = of("modifier_without_code", vec![]);
        assert!(plain.whole && plain.sets.is_empty());
        let root = |more| {
            let u = of("modifier_citadel_root", more);
            let one = u.sets.iter().find(|s| s.point == 1).unwrap();
            (one.at, one.sure)
        };
        assert_eq!(root(vec![("m_flDuration", Value::Double(1.5))]), ([Some(1.5), Some(0.0), Some(0.0)], true));
        assert_eq!(root(vec![]), ([Some(4.0), Some(0.0), Some(0.0)], false), "how long is only likely");
        assert!(!of("other", vec![]).whole);
        assert!(of("modifier_x", vec![("m_flAuraRadius", Value::Int(100))]).sets.iter().any(|s| s.point == 32));
    }

    #[test]
    fn a_projectile_and_a_bullet_leave_other_points_alone() {
        let projectile = object(vec![("m_particle", text("particles/p.vpcf")), ("m_flTriggerRadius", Value::Int(10))]);
        let v = script("x", vec![], vec![("m_mapProjectileInfos", object(vec![("a", projectile)])), ("m_szMuzzleFlashEffectName", text("particles/m.vpcf"))]);
        let u = of(&v, "particles/p.vpcf_c");
        assert!(u.whole && at(&u, 2) == [None, Some(10.0), None]);
        assert_eq!(u.sets.iter().map(|s| (s.point, s.what.starts_with("written"))).collect::<Vec<_>>(), [(0, false), (2, false), (3, true), (5, true)]);
        let u = of(&v, "particles/m.vpcf_c");
        assert!(u.whole && u.sets.is_empty(), "its file or its configuration places it");
    }

    #[test]
    fn no_hero_is_right_for_a_creature_or_the_map() {
        let of = |p: &str| on_no_hero(&format!("particles/{p}.vpcf_c"), None);
        let things =
            ["npc/mother/mother_dot_body_glow", "environment/winter/snow", "creatures/creeps/core", "ui/ui_range", "generic/titan_invunerable_start_ring"];
        assert!(things.into_iter().chain(["generic/bridge_buff_destruction_mist", "abilities/tier2boss_laser"]).all(of));
        assert!(!["abilities/sumo/sumo_charge_glow", "generic/air_dash_dust", "upgrades/guardian_ward_buff"].into_iter().any(of));
        let by = of_field("m_AmbientParticle", "npc_x");
        assert!(on_no_hero("particles/generic/a.vpcf_c", Some(&by)));
    }

    #[test]
    fn a_point_written_later_is_never_one_of_the_file() {
        let of = |class: &str| {
            let m = object(vec![("_class", text(class)), ("m_strParticleEffect", text("particles/a.vpcf"))]);
            of(&script("x", vec![], vec![("m_Mod", m)]), "particles/a.vpcf_c")
        };
        let written = |u: Use| u.sets.iter().filter(|s| s.written && s.over && s.at[0].is_none()).map(|s| s.point).collect::<Vec<_>>();
        assert_eq!(written(of("modifier_necro_gun_searching")), [1, 3]);
        assert_eq!(written(of("modifier_warden_riot_protocol")), [2, 3, 4]);
        assert_eq!(written(of("modifier_nurse_fear_buildup")), [11]);
        assert_eq!(written(of("modifier_shield_impact")), [1]);
        assert_eq!(written(of("modifier_bull_heal_aura")), [1, 3]);
        assert_eq!(written(of("modifier_werewolf_huntaura_werewolf")), [1, 3]);
    }

    #[test]
    fn beams_and_previews_are_gone_at_once() {
        let v = script("x", vec![], vec![("m_BeamParticle", text("particles/b.vpcf")), ("m_previewParticle", text("particles/p.vpcf"))]);
        for path in ["particles/b.vpcf_c", "particles/p.vpcf_c"] {
            assert_eq!(of(&v, path).ends, Ends::Gone);
        }
    }
}
