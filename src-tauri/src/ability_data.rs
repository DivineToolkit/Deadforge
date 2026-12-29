//! The game's ability data with another effect under a name that the client itself reads.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

use dl_effect_edit::compiled;
use dl_workspace::Blob;
use s2_kv3::{same_values, Document, Path, Value};
use s2_resource::{FourCC, Resource};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::effect_copy::left_over;
use super::effect_edit::Now;
use super::{change, held, view_of, AppState, Edits, Layers, View};

/// The fields of any ability whose effect the client starts by name: read in its code, the first seen in the game too.
/// A field that is in none of these lists counts as the server's, which sends the number of the game's own effect.
const OF_ABILITY: [&str; 8] = [
    "m_previewParticle",
    "m_AOEPreviewParticleOverride",
    "m_ConePreviewParticleOverride",
    "m_LinePreviewParticleOverride",
    "m_TargetingPreviewParticle",
    ARC,
    MISS,
    DEPLOYED,
];
/// The arc along which something would fly.
const ARC: &str = "m_PreviewPathParticle";
/// Plays for the caster when a cast is refused, not when a shot misses.
const MISS: &str = "m_skillshotMissParticle";
const DEPLOYED: &str = "m_deploymentInfo/m_previewParticle";

/// Those of any modifier inside an ability.
const OF_MODIFIER: [&str; 3] = ["m_strParticleEffect", "m_strParticleStatusEffect", "m_strScreenParticleEffect"];

/// Those that only these classes start on the client. Another class may use the name for one of the server's.
const OF_CLASS: [(&str, &[&str]); 53] = [
    // Abilities
    ("m_AnimCastEffect", &["ability_infinity_slash"]),
    ("m_AoEPreviewParticle", &["citadel_ability_bull_leap", "citadel_ability_psychic_lift", "citadel_ability_storm_cloud", "upgrade_rocket_booster"]),
    ("m_BeamParticle", &["ability_wrecker_ultimate"]),
    ("m_ChargePreviewParticle", &["citadel_ability_charged_tackle"]),
    ("m_DirPreviewEffect", &["ability_fencer_ultimate"]),
    ("m_EnemyGrappleParticle", &["citadel_ability_flying_strike"]),
    ("m_LaserSightParticleOwnerOnly", &["ability_priest_crossbowweapon", "citadel_ability_hornet_snipe"]),
    ("m_PassiveWeaponParticle", &["ability_familiar_primary_weapon_bubblegun", "citadel_ability_necro_primaryweapon", "citadel_ability_primary_weapon"]),
    ("m_ProjectileHelperParticle", &["ability_artist_rollingprojectile"]),
    ("m_RadiusParticle", &["abiilty_boho_channeltether", "synth_pulse"]),
    ("m_RangeCircleIndicator", &["ability_deadpack_chargeblast"]),
    ("m_RangeIndicatorParticle", &["ability_deadpack_chargeblast"]),
    ("m_SlideParticle", &["citadel_ability_slide"]),
    ("m_SpectatingProjectileParticle", &["ability_wrecker_teleport"]),
    ("m_TargetPreviewAllyParticle", &["ability_chessmaster_movechesspiece"]),
    ("m_TargetPreviewBishopParticle", &["ability_chessmaster_movechesspiece"]),
    ("m_TargetPreviewKingParticle", &["ability_chessmaster_movechesspiece"]),
    ("m_TargetPreviewParticle", &["citadel_ability_lash_down_strike"]),
    ("m_TargetPreviewQueenParticle", &["ability_chessmaster_movechesspiece"]),
    ("m_ZipLinePreviewParticle", &["citadel_ability_trooper_zip_line", "citadel_ability_zip_line"]),
    ("m_ZipLineTetherParticle", &["citadel_ability_trooper_zip_line", "citadel_ability_zip_line"]),
    ("m_ZipLineTetherStartParticle", &["citadel_ability_trooper_zip_line", "citadel_ability_zip_line"]),
    ("m_strAllyPositionPreview", &["citadel_ability_void_sphere"]),
    // Modifiers
    ("m_AOEParticle", &["modifier_nano_predatory_statue"]),
    ("m_BuffEndParticle", &["modifier_citadel_metal_skin", "modifier_citadel_petrify"]),
    ("m_BuffParticle", &["modifier_electric_slippers", "modifier_icarus_wings"]),
    ("m_BuffStartParticle", &["modifier_citadel_metal_skin", "modifier_citadel_petrify"]),
    ("m_BurrowPlayerParticle", &["modifier_burrow"]),
    ("m_DashParticle", &["modifier_citadel_shiv_dash", "modifier_fencer_ultimate_caster"]),
    ("m_DebuffParticle", &["modifier_citadel_nurse_fear_debuff", "modifier_citadel_throw_sand_debuff"]),
    ("m_DirectionParticle", &["modifier_viscous_ball"]),
    ("m_DomeParticle", &["modifier_ice_dome"]),
    ("m_DrawEnemy", &["modifier_citadel_stormcloud"]),
    ("m_DrawFriendly", &["modifier_citadel_stormcloud"]),
    ("m_EnemyHeroGrabEffect", &["modifier_wrecker_ultimate_grab_enemy"]),
    ("m_FlogDebuffParticle", &["modifier_lash_flog_debuff"]),
    ("m_FullyChargedParticle", &["modifier_frank_shockfullycharged"]),
    ("m_GlowParticle", &["modifier_low_health_glow"]),
    ("m_GroundParticle", &["modifier_firebomb"]),
    ("m_InvisDetectRadiusParticle", INVISIBLE),
    ("m_InvisLoopParticle", INVISIBLE),
    ("m_KnockoffParticle", &["modifier_ratking_ratarmor"]),
    ("m_LinkEffect", &["modifier_citadel_gravity_lasso_enemy", "modifier_citadel_hooktarget", "modifier_citadel_hornet_chain_connection"]),
    ("m_RopeParticle", &["modifier_punkgoat_tether"]),
    ("m_ShivOnlyExecuteHeart", &["modifier_killing_blow_glow"]),
    ("m_StatusEffectParticle", &["modifier_movechesspiececooldown"]),
    ("m_TeleportModelParticle", &["modifier_citadel_projectmind"]),
    ("m_TeleportTrailParticle", &["modifier_citadel_projectmind", "modifier_magewalk", "modifier_void_sphere"]),
    ("m_VictimParticleEffect", &["modifier_drifter_darkness_target"]),
    ("m_WeaponBuffParticle", &["modifier_wrecker_salvage_buff"]),
    ("m_ZapParticle", &["modifier_citadel_lightningball"]),
    ("m_ZipLineKnockdownProtectionStatusEnemyParticle", &["modifier_zipline_knockdown_immune"]),
    ("m_ZipLineKnockdownProtectionStatusParticle", &["modifier_zipline_knockdown_immune"]),
];
const INVISIBLE: &[&str] = &[
    "modifier_citadel_smoke_bomb_invis",
    "modifier_cloaking_device_active_invis",
    "modifier_invis",
    "modifier_nano_shadow_step",
    "modifier_shadow_strike_invis",
];

/// Classes in which the server starts the effect of a field that is the client's elsewhere.
const NOT_IN: [(&str, &[&str]); 3] = [
    (MISS, &["ability_bebop_stickybomb2", "citadel_ability_sticky_bomb"]),
    ("m_strParticleEffect", &["modifier_attack_sludge_aura", "modifier_viscous_goo_aura"]),
    ("m_strParticleStatusEffect", &["modifier_cadence_gun_spikes", "modifier_thumper_ability_2"]),
];

/// What becomes of the effect that an ability names at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// The client starts it by its name, for some only with a setting of the player.
    Client(Option<Quick>),
    /// The client would, but the rest of the ability never lets it. With the reason.
    Idle(&'static str),
    /// The server starts it, as far as is known.
    Server,
}

/// The casting mode of the player that an effect asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Quick {
    /// Instant Cast or Quick Cast.
    On,
    /// Confirm Cast or Quick Cast.
    Off,
    /// Any but Instant Cast.
    NotInstant,
    /// Any but Confirm Cast.
    NotConfirm,
}

const NOT_HELD: &str = "your game shows this only while a player holds the ability ready to aim, and this one is never held so";
const NO_ARC: &str = "your game draws this arc only for an ability that throws something and has a targeting shape";
const NO_SHAPE: &str = "your game shows this only for an ability whose targeting shape is the one in the field's name";
const NO_UNIT: &str = "your game shows this only for an ability that is aimed at a unit";
const NO_MISS: &str =
    "your game plays this effect only when the cast of an ability is refused for want of a target or a valid spot, and that does not happen with this one";
const NO_RING: &str = "your game draws this ring only when the ability's SpottedRadius is above 0";

/// Classes that take their ability in hand by themselves.
const TAKES_ITSELF: [&str; 8] = [
    "ability_artist_inkbrush",
    "ability_fencer_ultimate",
    "ability_lash_flog",
    "ability_scrap_blast",
    "ability_unicorn_dazzlingorb",
    "ability_unicorn_radiantblast",
    "citadel_ability_werewolf_frenzy",
    "drifter_blood_blast",
];
/// Classes that refuse a cast for reasons of their own.
const REFUSES_ITSELF: [&str; 6] =
    ["ability_trapper_webwall", "ability_wrecker_salvage", "cosmetic_voting_poster", "fathom_reefdweller_harpoon", "upgrade_aoe_root", "viscous_telepunch"];

/// The place `field`, in an object of the class `class`, of an ability whose own values `own` gives.
fn place(field: &str, class: &str, own: &dyn Fn(&str) -> String) -> Place {
    let last = field.rsplit('/').next().unwrap_or(field);
    let of = |all: &[(&str, &[&str])]| all.iter().any(|(f, classes)| *f == last && classes.contains(&class));
    let modifier = field.contains('/') && class.contains("modifier") && OF_MODIFIER.contains(&last);
    if !(OF_ABILITY.contains(&field) || modifier || of(&OF_CLASS)) || of(&NOT_IN) {
        return Place::Server;
    }
    condition(field, class, own).map_or_else(Place::Idle, Place::Client)
}

/// What else the client asks of the ability before it starts the effect at `field`, or why it never does.
fn condition(field: &str, class: &str, own: &dyn Fn(&str) -> String) -> Result<Option<Quick>, &'static str> {
    let is = |key: &str, kind: &str, names: &[&str]| {
        own(key).strip_prefix("CITADEL_ABILITY_").and_then(|v| v.strip_prefix(kind)).is_some_and(|v| names.contains(&v))
    };
    let behaves = |b: &str| own("m_AbilityBehaviorsBits").split('|').any(|x| x.trim().strip_prefix("CITADEL_ABILITY_BEHAVIOR_") == Some(b));
    let cast = |names: &[&str]| is("m_eAbilityActivation", "ACTIVATION_", names);
    let shape = |names: &[&str]| is("m_eAbilityTargetingShape", "TARGETING_SHAPE_", names);
    let location = |names: &[&str]| is("m_eAbilityTargetingLocation", "TARGETING_LOCATION_", names);
    // The player's setting then takes the place of the activation.
    let quick = behaves("CAN_SET_QUICK_CAST") && own("m_eAbilityType") != "EAbilityType_Innate";
    let held = || {
        let toggle = behaves("WEAPON_TOGGLE");
        let ready = cast(&["PRESS", "PRESS_TOGGLE", "ON_BUTTON_RELEASE", "INSTANT_CAST_ON_BUTTON_RELEASE"]) && !toggle;
        if behaves("IS_PRIMARY_WEAPON") || TAKES_ITSELF.contains(&class) {
            Ok(None)
        } else if ready {
            Ok(quick.then_some(Quick::NotInstant))
        } else if quick && !toggle {
            Ok(Some(Quick::Off))
        } else {
            Err(NOT_HELD)
        }
    };
    let channelled = behaves("CHANNELLED");
    // A player who channels is busy, which hides these without this.
    let aimed = || if channelled && own("m_bShowTargetingPreviewWhileChanneling") == "true" { Ok(None) } else { held() };
    let need = |ok: bool, why| if ok { Ok(()) } else { Err(why) };
    match field {
        "m_previewParticle" if channelled => Ok(None),
        "m_previewParticle" => held(),
        ARC => {
            let shaped = shape(&["SPHERE", "LINE", "CIRCLE", "CONE", "CAPSULE"]);
            need(behaves("PROJECTILE") && shaped && class != "ability_baba_hexing_brew_throw", NO_ARC)?;
            aimed()
        }
        "m_AOEPreviewParticleOverride" => need(shape(&["CIRCLE"]), NO_SHAPE).and_then(|()| aimed()),
        "m_ConePreviewParticleOverride" => need(shape(&["CONE"]), NO_SHAPE).and_then(|()| aimed()),
        "m_LinePreviewParticleOverride" => need(shape(&["LINE"]), NO_SHAPE).and_then(|()| aimed()),
        DEPLOYED => aimed(),
        "m_strAllyPositionPreview" => held(),
        "m_TargetingPreviewParticle" if class == "ability_deadpack_rocketeer" => Ok(None),
        "m_TargetingPreviewParticle" => {
            let by = held()?;
            let at_once = cast(&["INSTANT_CAST", "INSTANT_CAST_ON_BUTTON_RELEASE"]);
            need(quick || !at_once, NOT_HELD)?;
            need(class == "citadel_ability_void_sphere" || location(&["UNIT", "UNIT_OR_GROUND"]), NO_UNIT).map(|()| if at_once { Some(Quick::Off) } else { by })
        }
        MISS => {
            let unit = location(&["UNIT", "MINIMAP_UNIT"]) && !behaves("NO_TARGET");
            let refused = unit || location(&["GROUND", "UNIT_OR_GROUND", "DEPLOYED_OBJECT"]) || REFUSES_ITSELF.contains(&class);
            let (always, at_once) = (behaves("ALWAYS_PREVIEW_RADIUS"), cast(&["INSTANT_CAST", "ON_BUTTON_RELEASE"]));
            need(refused && (always || at_once || quick) && !behaves("SILENT_CAST_FAILURE_FEEDBACK"), NO_MISS)?;
            Ok((quick && !always).then_some(if at_once { Quick::NotConfirm } else { Quick::On }))
        }
        _ if field.ends_with("/m_InvisDetectRadiusParticle") => {
            let radius = own("m_mapAbilityProperties/SpottedRadius/m_strValue");
            need(radius.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f32>().is_ok_and(|r| r > 0.0), NO_RING).map(|()| None)
        }
        _ => Ok(None),
    }
}

/// Ability -> way to the field, such as `m_AutoIntrinsicModifiers/[0]/m_strParticleEffect` -> what stands there.
pub type Names = BTreeMap<String, BTreeMap<String, Named>>;

/// An effect's name put into the ability data, and what it was put on. Names are without `_c`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    /// The name that stood there.
    pub was: String,
    /// The class of the object it stands in.
    pub class: String,
}

/// The ability data with other names in it.
#[derive(Clone)]
pub struct DataEdit {
    pub bytes: Blob,
    pub names: Names,
}

pub fn path() -> &'static str {
    &dl_data::newest().paths.scripts.abilities
}

fn at(ability: &str, field: &str) -> Path {
    let place = |s: &str| s.strip_prefix('[')?.strip_suffix(']')?.parse().ok();
    field.split('/').fold(Path::root().key(ability), |p, s| if let Some(i) = place(s) { p.index(i) } else { p.key(s) })
}

/// The text at `field` of `ability`.
fn text(doc: &Document, ability: &str, field: &str) -> Option<String> {
    doc.get(&at(ability, field))?.as_str().map(str::to_owned)
}

fn said(text: Option<&str>, flag: Option<bool>) -> String {
    text.map(str::to_owned).or(flag.map(|b| b.to_string())).unwrap_or_default()
}

/// What becomes of an effect at `field` of `ability`.
fn place_in(doc: &Document, ability: &str, field: &str) -> Place {
    let own = |key: &str| doc.get(&at(ability, key)).map(|n| said(n.as_str(), n.as_bool())).unwrap_or_default();
    place(field, &class(doc, ability, field), &own)
}

/// The class of the object that holds `field`.
fn class(doc: &Document, ability: &str, field: &str) -> String {
    let class = field.rsplit_once('/').map_or("_class".into(), |(above, _)| format!("{above}/_class"));
    text(doc, ability, &class).unwrap_or_default()
}

fn document(file: &[u8]) -> Result<Document, String> {
    s2_resource::kv3::data_document(file, Default::default()).map_err(|e| format!("The ability data cannot be read: {e}"))
}

/// The ability data as a file has it.
struct Parsed {
    file: Blob,
    doc: Document,
    /// Written here: its list of strings may stand in another order than in the file, so no other file is made from it.
    written: bool,
    /// Every place that names an effect, and whether the server starts it.
    places: OnceLock<Vec<(Start, bool)>>,
}

impl Parsed {
    fn places(&self) -> &[(Start, bool)] {
        self.places.get_or_init(|| {
            let mut all = Vec::new();
            each_place(&self.doc.to_value(), &mut |s, server| all.push((s, server)));
            all
        })
    }
}

/// The last few files that were read: the game's, the mod's own and the one with the edits. Reading one takes long.
struct Kept(Mutex<Vec<Arc<Parsed>>>);
static KEPT: Kept = Kept(Mutex::new(Vec::new()));

impl Kept {
    fn get(&self, file: &[u8]) -> Result<Arc<Parsed>, String> {
        let mut kept = held(&self.0);
        if let Some(i) = kept.iter().position(|p| p.file[..] == *file) {
            let p = kept.remove(i);
            kept.push(p.clone());
            return Ok(p);
        }
        drop(kept);
        Ok(self.put(Blob::copy_from_slice(file), document(file)?, false))
    }

    fn put(&self, file: Blob, doc: Document, written: bool) -> Arc<Parsed> {
        let new = Arc::new(Parsed { file, doc, written, places: OnceLock::new() });
        let mut kept = held(&self.0);
        kept.retain(|p| p.file != new.file);
        if kept.len() > 2 {
            kept.remove(0);
        }
        kept.push(new.clone());
        new
    }
}

pub fn read(file: &[u8]) -> Result<Value, String> {
    KEPT.get(file).map(|p| p.doc.to_value())
}

/// `file` with `names` in it. One where they stand already comes back byte for byte.
pub fn renamed(file: &[u8], names: &Names) -> Result<Vec<u8>, String> {
    let was = KEPT.get(file)?;
    let all = || names.iter().flat_map(|(a, fields)| fields.iter().map(move |(f, n)| (a, f, &n.name)));
    if all().all(|(ability, field, name)| text(&was.doc, ability, field).as_ref() == Some(name)) {
        return Ok(file.to_vec());
    }
    let mut doc = if was.written { document(file)? } else { was.doc.clone() };
    for (ability, field, name) in all() {
        doc.set_str(&at(ability, field), name).map_err(|_| format!("The ability data has no {field} for {ability}."))?;
    }
    let written = |e: &dyn std::fmt::Display| format!("The ability data cannot be written: {e}");
    let res = Resource::parse(file).map_err(|e| written(&e))?;
    let (block, _) = res.find(FourCC::DATA).ok_or_else(|| written(&"it has no data"))?;
    let mut buf = res.to_buf();
    buf.replace(block, doc.encode().map_err(|e| written(&e))?).map_err(|e| written(&e))?;
    let made = buf.encode();
    KEPT.put(Blob::copy_from_slice(&made), doc, true);
    Ok(made)
}

/// An effect that the client can start by its name: the ability, the way to the field, the class of the object there and the file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Start {
    pub ability: String,
    pub field: String,
    pub class: String,
    pub file: String,
    /// Why it never does, if so.
    pub idle: Option<&'static str>,
    /// The setting of the player without which it does not.
    pub quick: Option<Quick>,
}

/// Every place of `data` whose effect the client starts by name, and those where only the rest of the ability keeps it from that.
pub fn started(data: &Value) -> Vec<Start> {
    let mut out = Vec::new();
    each_place(data, &mut |s, server| {
        if !server {
            out.push(s)
        }
    });
    out
}

/// Every place of `data` that names an effect, and whether the server starts it.
fn each_place(data: &Value, out: &mut dyn FnMut(Start, bool)) {
    for (ability, a) in data.as_object().unwrap_or_default() {
        let own = |key: &str| key.split('/').try_fold(a, |v, k| v.get(k)).map(|v| said(v.as_str(), v.as_bool())).unwrap_or_default();
        below(a, "", &mut |field, class, name| {
            let (idle, quick, server) = match place(&field, class, &own) {
                Place::Client(quick) => (None, quick, false),
                Place::Idle(why) => (Some(why), None, false),
                Place::Server if name.ends_with(".vpcf") => (None, None, true),
                Place::Server => return,
            };
            out(Start { ability: ability.clone(), field, class: class.to_owned(), file: compiled(name), idle, quick }, server);
        });
    }
}

/// Why no copy takes the place `field` of `ability`, which only `idle` keeps from playing, or the server.
fn refusal(ability: &str, field: &str, idle: Option<&str>) -> String {
    match idle {
        Some(why) => format!("As far as Deadforge knows {ability} never plays the effect in {field}: {why}. So a file of its own would do nothing."),
        None => format!("Deadforge gives this effect no file of its own. As far as it knows the server starts the one in {field}, for the other players at least. A new name may play in a match on your own PC, but a real server most likely knows only the game's own. Change the effect at its own path."),
    }
}

/// Every text of `v` that is not empty, with the way to it and the class of its object.
fn below(v: &Value, way: &str, out: &mut dyn FnMut(String, &str, &str)) {
    let on = |s: &str| if way.is_empty() { s.to_owned() } else { format!("{way}/{s}") };
    let class = v.get("_class").and_then(Value::as_str).unwrap_or_default();
    for (k, x) in v.as_object().unwrap_or_default() {
        match x.as_str() {
            Some("") => {}
            Some(name) => out(on(k), class, name),
            None => below(x, &on(k), out),
        }
    }
    v.as_array().unwrap_or_default().iter().enumerate().for_each(|(i, x)| below(x, &on(&format!("[{i}]")), out));
}

/// The file of the effect that `ability` starts by `field` now.
pub fn current(view: &View, ability: &str, field: &str) -> Result<String, String> {
    let file = view.current(path()).map_err(|e| format!("{}: {e}", path()))?;
    let name = text(&KEPT.get(&file)?.doc, ability, field).map(|n| compiled(&n));
    name.ok_or_else(|| format!("The ability data has no {field} for {ability}."))
}

/// Puts `name` into the field `field` of `ability`; without one, that of the game.
pub(super) fn put(e: &mut Edits, layers: &Arc<Layers>, ability: &str, field: &str, name: Option<&str>) -> Result<(), String> {
    let read = |b: Result<Vec<u8>, s2_vpk::VpkError>| b.map_err(|e| format!("{}: {e}", path()));
    let below = read(layers.read(path()))?;
    let game = read(View::new(layers.clone()).game(path()).map(Vec::from))?;
    let (own, stock) = (KEPT.get(&below)?, KEPT.get(&game)?);
    let (doc, stock) = (&own.doc, &stock.doc);
    match place_in(doc, ability, field) {
        _ if name.is_none() => {}
        Place::Client(_) => {}
        Place::Idle(why) => return Err(refusal(ability, field, Some(why))),
        Place::Server => return Err(refusal(ability, field, None)),
    }
    let now = text(doc, ability, field).ok_or_else(|| format!("The ability data has no {field} for {ability}."))?;
    let name = name.map(str::to_owned).or_else(|| text(stock, ability, field)).unwrap_or_else(|| now.clone());
    let mut names = e.data_edits.get(path()).map(|x| x.names.clone()).unwrap_or_default();
    let fields = names.entry(ability.to_owned()).or_default();
    if name == now {
        fields.remove(field);
    } else {
        fields.insert(field.to_owned(), Named { name, was: now, class: class(doc, ability, field) });
    }
    names.retain(|_, f| !f.is_empty());
    if names.is_empty() {
        if e.data_edits.contains_key(path()) {
            e.data_edits.remove(path());
        }
        return Ok(());
    }
    let mut bytes = renamed(&below, &names)?;
    // The mod's own file as the game has it again: then the game's very bytes, so no pack holds it.
    if same_values(&KEPT.get(&bytes)?.doc.root, &stock.root) {
        bytes = game;
    }
    e.data_edits.insert(path().to_owned(), DataEdit { bytes: bytes.into(), names });
    Ok(())
}

fn ended(why: String) -> String {
    format!("{}.", why.trim_end_matches('.'))
}

/// Puts the names of `e` into the ability data as it is under them now, after an update of the game too. Returns what no longer fits.
pub fn put_again(e: &mut Edits, layers: &Layers) -> Vec<String> {
    let mut lost = Vec::new();
    let Some(old) = e.data_edits.get(path()).cloned() else { return lost };
    let below = match layers.read(path()) {
        Ok(b) => b,
        Err(why) => {
            e.data_edits.remove(path());
            return vec![format!("The ability data cannot be read ({why}). So your abilities play the game's own effects again, not your copies.")];
        }
    };
    let own = match KEPT.get(&below) {
        Ok(p) => p,
        Err(why) => {
            e.data_edits.remove(path());
            return vec![format!("{} So your abilities play the game's own effects again, not your copies.", ended(why))];
        }
    };
    let doc = &own.doc;
    let mut names = Names::new();
    for (ability, fields) in old.names {
        for (field, named) in fields {
            // After an update another modifier may stand at the same place of a list.
            let why = match text(doc, &ability, &field) {
                None => format!("The ability data has no {field} for {ability}"),
                // The mod's own file may have the copy's name already: a pack of these edits.
                Some(now) if (now != named.was && now != named.name) || class(doc, &ability, &field) != named.class => {
                    format!("The game now has something else at {field} of {ability} than when you made your copy")
                }
                Some(_) => {
                    names.entry(ability.clone()).or_default().insert(field, named);
                    continue;
                }
            };
            lost.push(format!("{why}. So it plays the game's own effect again, not your copy {}.", named.name));
        }
    }
    e.data_edits.remove(path());
    if let Some(bytes) = renamed(&below, &names).ok().filter(|_| !names.is_empty()) {
        e.data_edits.insert(path().to_owned(), DataEdit { bytes: bytes.into(), names });
    }
    lost
}

/// A place in an ability whose effect the client starts by name.
#[derive(Serialize)]
pub struct Preview {
    ability: String,
    field: String,
    class: String,
    /// The game names another one there.
    changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    quick: Option<Quick>,
    /// Why no copy may take its place.
    #[serde(skip_serializing_if = "Option::is_none")]
    refused: Option<String>,
}

/// The abilities that name the effect at `effect` where a copy may take its place. If none does, those that name it anywhere, and why not.
#[tauri::command(async)]
pub fn ability_previews(effect: String, state: State<AppState>) -> Result<Vec<Preview>, String> {
    let (layers, edits) = super::effect::layers(&state)?;
    let view = view_of(layers, &edits);
    let read = |b: Result<Blob, s2_vpk::VpkError>| KEPT.get(&b.map_err(|e| format!("{}: {e}", path()))?);
    let now = read(view.current(path()))?;
    let mut named: Vec<&(Start, bool)> = now.places().iter().filter(|(s, _)| s.file == effect).collect();
    fn free((s, server): &(Start, bool)) -> bool {
        s.idle.is_none() && !server
    }
    if named.iter().any(|p| free(p)) {
        named.retain(|p| free(p));
    }
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let game = read(view.game(path()))?;
    let stock: BTreeSet<&Start> = game.places().iter().map(|(s, _)| s).collect();
    let shown = |p: &(Start, bool)| {
        let s = p.0.clone();
        let refused = (!free(p)).then(|| refusal(&s.ability, &s.field, s.idle));
        Preview { changed: !stock.contains(&s), quick: s.quick, ability: s.ability, field: s.field, class: s.class, refused }
    };
    Ok(named.into_iter().map(shown).collect())
}

#[derive(Serialize)]
pub struct Set {
    /// The file of the effect that plays now.
    path: String,
    notes: Vec<String>,
}

/// Lets `ability` start `effect` where its data names one in `field`; without `effect`, the game's own again.
#[tauri::command(async)]
pub fn ability_effect_set(ability: String, field: String, effect: Option<String>, state: State<AppState>) -> Result<Set, String> {
    let (of, layers, edits) = state.now()?;
    if let Some(p) = &effect {
        if !p.ends_with(".vpcf_c") || !dl_effect_edit::Files::has(&Now::new(view_of(layers.clone(), &edits), edits), p) {
            return Err(format!("Neither the game nor your mod has the effect {p}."));
        }
    }
    let (path, notes) = change(&state, of, |e| {
        let notes = put_and_tidy(e, &layers, &ability, &field, effect.as_deref())?;
        Ok((current(&view_of(layers.clone(), e), &ability, &field)?, notes))
    })?;
    Ok(Set { path, notes })
}

/// [`put`], and drops the copies nothing starts any more; one with changes stays, and a sentence says so.
pub(super) fn put_and_tidy(e: &mut Edits, layers: &Arc<Layers>, ability: &str, field: &str, effect: Option<&str>) -> Result<Vec<String>, String> {
    let left = left_over(layers, e);
    put(e, layers, ability, field, effect.map(|p| p.trim_end_matches("_c")))?;
    let mut notes = Vec::new();
    for p in left_over(layers, e).difference(&left) {
        let mine = e.vfx_edits.get(p).is_some_and(|x| !x.look.is_none() || x.own.as_ref().is_some_and(|o| o.start != o.bytes));
        if mine {
            notes.push(format!("Nothing starts your copy {p} any more. It stays here with your changes, but no pack holds it."));
        } else {
            e.vfx_edits.remove(p);
        }
    }
    Ok(notes)
}

#[cfg(test)]
pub mod tests {
    use s2_kv3::{first_difference, Compression, Flag, Guid, Header, Node, Seg, Version, WireType};
    use s2_resource::ResourceBuf;
    use serde_json::{json, Value as Json};

    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{edit, effect, open, paths, Files};

    const ICE: &str = "particles/abilities/ice_preview.vpcf";
    const FIELD: &str = "m_previewParticle";

    fn name(s: &str) -> Node {
        Node { ty: WireType::String, flag: Some(Flag::ResourceName), value: s2_kv3::Val::String(s.into()) }
    }

    fn object(m: Vec<(String, Node)>) -> Node {
        Node::new(WireType::Object, s2_kv3::Val::Object(m))
    }

    /// Ability data where each ability is held to aim and has these fields, all naming effects.
    pub fn data(abilities: &[(&str, &[(&str, &str)])]) -> Vec<u8> {
        let held = ("m_eAbilityActivation", "CITADEL_ABILITY_ACTIVATION_PRESS");
        let one = |fields: &[(&str, &str)]| object(fields.iter().chain([&held]).map(|(f, n)| ((*f).to_owned(), name(n))).collect());
        file(object(abilities.iter().map(|(a, f)| ((*a).to_owned(), one(f))).collect()))
    }

    /// Ability data where `ice`, whose values let the client start whatever stands at `field`, names `effect` at `field`, in an object of the class `class`.
    pub fn placed(field: &str, class: &str, effect: &str) -> Vec<u8> {
        let shape = if field.contains("Line") {
            "LINE"
        } else if field.contains("Cone") {
            "CONE"
        } else {
            "CIRCLE"
        };
        let shape = format!("CITADEL_ABILITY_TARGETING_SHAPE_{shape}");
        let own = [
            ("m_AbilityBehaviorsBits", "A | CITADEL_ABILITY_BEHAVIOR_PROJECTILE"),
            ("m_eAbilityActivation", "CITADEL_ABILITY_ACTIVATION_ON_BUTTON_RELEASE"),
            ("m_eAbilityTargetingLocation", "CITADEL_ABILITY_TARGETING_LOCATION_UNIT"),
            ("m_eAbilityTargetingShape", &shape),
            ("m_mapAbilityProperties/SpottedRadius/m_strValue", "2.5m"),
        ];
        placed_in(&own, field, class, effect)
    }

    /// The same in an ability with the values `own`.
    pub fn placed_in(own: &[(&str, &str)], field: &str, class: &str, effect: &str) -> Vec<u8> {
        let (above, last) = field.rsplit_once('/').unwrap_or(("", field));
        let mut v = object(vec![("_class".into(), name(class)), (last.into(), name(effect))]);
        for s in above.rsplit('/').filter(|s| !s.is_empty()) {
            v = if s == "[0]" { Node::new(WireType::Array, s2_kv3::Val::Array(vec![v])) } else { object(vec![(s.into(), v)]) };
        }
        if let s2_kv3::Val::Object(m) = &mut v.value {
            m.extend(own.iter().map(|(way, x)| {
                let mut keys = way.rsplit('/');
                let last = keys.next().unwrap_or_default().to_owned();
                keys.fold((last, name(x)), |inner, k| (k.to_owned(), object(vec![inner])))
            }));
        }
        file(object(vec![("ice".into(), v)]))
    }

    /// Every field the client starts, with a class that has it.
    pub fn every_field() -> Vec<(String, &'static str)> {
        let inside = |f: &str| format!("m_Intrinsic/[0]/{f}");
        let one = |(f, classes): &(&str, &'static [&'static str])| {
            let f = *f;
            classes.iter().map(move |c| (if c.starts_with("modifier") { inside(f) } else { f.to_owned() }, *c)).collect::<Vec<_>>()
        };
        let all = OF_ABILITY.iter().map(|f| ((*f).to_owned(), "any")).chain(OF_MODIFIER.iter().map(|f| (inside(f), "modifier_any")));
        all.chain(OF_CLASS.iter().flat_map(one)).collect()
    }

    fn file(root: Node) -> Vec<u8> {
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Zstd, dict_id: 0 };
        let mut buf = ResourceBuf::new(1);
        buf.push(FourCC::RED2, b"red2".to_vec()).unwrap();
        buf.push(FourCC::DATA, Document::new(header, root).encode().unwrap()).unwrap();
        buf.encode()
    }

    fn put_at(ability: &str, field: &str, name: &str) -> Names {
        let named = Named { name: name.to_owned(), was: ICE.to_owned(), class: String::new() };
        [(ability.to_owned(), [(field.to_owned(), named)].into())].into()
    }

    fn names(ability: &str, name: &str) -> Names {
        put_at(ability, FIELD, name)
    }

    /// The paths of every value in which two files differ, found by making them equal one by one.
    fn differences(a: &[u8], b: &[u8]) -> Vec<String> {
        let (mut a, b) = (document(a).unwrap(), document(b).unwrap());
        let mut out = Vec::new();
        while let Some(p) = first_difference(&a.root, &b.root) {
            let there = b.get(&p).unwrap().as_str().unwrap().to_owned();
            a.set_str(&p, &there).unwrap();
            out.push(p.segs().iter().map(|s| if let Seg::Key(k) = s { k.clone() } else { "[]".into() }).collect::<Vec<_>>().join("/"));
        }
        out
    }

    /// Every block but the data, and what the data block is without its compression.
    fn alike(a: &[u8], b: &[u8]) -> bool {
        let (a, b) = (Resource::parse(a).unwrap(), Resource::parse(b).unwrap());
        let rest = |r: &Resource<'_>| {
            r.blocks().iter().enumerate().filter(|(_, x)| x.kind != FourCC::DATA).map(|(i, x)| (x.kind, r.block(i).map(<[u8]>::to_vec))).collect::<Vec<_>>()
        };
        rest(&a) == rest(&b)
    }

    #[test]
    fn only_the_name_changes() {
        let file = data(&[("ice", &[(FIELD, ICE), ("m_CastParticle", ICE)]), ("other", &[(FIELD, ICE)])]);
        assert_eq!(renamed(&file, &Names::new()).unwrap(), file);
        assert_eq!(renamed(&file, &names("ice", ICE)).unwrap(), file, "the same name changes no byte");
        let made = renamed(&file, &names("ice", "particles/new.vpcf")).unwrap();
        assert_eq!(differences(&file, &made), ["ice/m_previewParticle"]);
        assert!(alike(&file, &made));
        assert!(renamed(&file, &names("nobody", ICE)).unwrap_err().contains("nobody"));
        assert!(renamed(b"no", &names("ice", ICE)).is_err());
    }

    #[test]
    fn a_file_is_read_once_while_it_is_in_use() {
        let kept = Kept(Mutex::new(Vec::new()));
        let file = |n: u8| data(&[("ice", &[(FIELD, &format!("particles/{n}.vpcf"))])]);
        let first = kept.get(&file(0)).unwrap();
        for n in 1..6 {
            kept.get(&file(n)).unwrap();
            assert!(Arc::ptr_eq(&first, &kept.get(&file(0)).unwrap()), "the one in use stays");
        }
        assert_eq!(held(&kept.0).len(), 3);
        assert!(kept.get(b"no").is_err());
        // What was written is kept with what a reader would find, and changing it again gives the same bytes.
        let made = renamed(&file(0), &names("ice", "particles/new.vpcf")).unwrap();
        assert!(KEPT.get(&made).unwrap().doc.root == document(&made).unwrap().root);
        let again = || renamed(&made, &names("ice", "particles/newer.vpcf")).unwrap();
        KEPT.put(Blob::copy_from_slice(&made), document(&made).unwrap(), true);
        let first = again();
        KEPT.put(Blob::copy_from_slice(&made), document(&made).unwrap(), false);
        assert!(first == again());
    }

    #[test]
    fn an_effect_only_the_server_starts_says_so() {
        let f = Files::new();
        f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), data(&[("ice", &[("m_CastParticle", ICE)])]))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        let shown = |h: &Harness| h.call("ability_previews", json!({ "effect": format!("{ICE}_c") })).ok().clone();
        assert!(shown(&h)[0]["refused"].as_str().unwrap().contains("the server starts the one in m_CastParticle"));
        // With a place that takes a copy only that one is shown.
        let f = Files::new();
        f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), data(&[("ice", &[("m_CastParticle", ICE), (FIELD, ICE)])]))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        assert_eq!(shown(&h).as_array().unwrap().iter().map(|p| (&p["field"], p.get("refused"))).collect::<Vec<_>>(), [(&json!(FIELD), None)]);
    }

    /// How long the parts take on the game's own file.
    #[test]
    #[ignore = "needs the installed game"]
    fn the_games_ability_data_is_changed_without_reading_it_again() {
        let layers = Layers::new(s2_vpk::VpkArchive::open(s2_testkit::Corpus::open().unwrap().install().game_vpk()).unwrap(), None);
        let file = layers.read(path()).unwrap();
        let time = |what: &str, f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            f();
            println!("{what}: {:?}", t.elapsed());
        };
        time("one reading", &mut || drop(document(&file).unwrap()));
        time("the first list", &mut || assert!(!KEPT.get(&file).unwrap().places().is_empty()));
        let at = KEPT.get(&file).unwrap().places().iter().find(|(s, server)| s.idle.is_none() && !server).unwrap().0.clone();
        let new =
            Names::from([(at.ability.clone(), BTreeMap::from([(at.field, Named { name: "particles/new.vpcf".into(), was: String::new(), class: at.class })]))]);
        let mut made = Vec::new();
        time("another name", &mut || made = renamed(&file, &new).unwrap());
        time("the list after it", &mut || assert!(KEPT.get(&made).unwrap().places().iter().any(|(s, _)| s.file == "particles/new.vpcf_c")));
        time("a list again", &mut || assert!(!KEPT.get(&file).unwrap().places().is_empty()));
        assert!(KEPT.get(&made).unwrap().doc.root == document(&made).unwrap().root);
    }

    #[test]
    fn a_field_counts_only_where_the_client_starts_it() {
        for (field, class) in every_field() {
            let file = placed(&field, class, ICE);
            let start = Start { ability: "ice".into(), field: field.clone(), class: class.into(), file: format!("{ICE}_c"), idle: None, quick: None };
            assert_eq!(started(&read(&file).unwrap()), [start], "{field}");
            let new = put_at("ice", &field, "particles/new.vpcf");
            let made = renamed(&file, &new).unwrap();
            assert_eq!(differences(&file, &made), [format!("ice/{}", field.replace("[0]", "[]"))]);
        }
        let none = |field: &str, class: &str| assert_eq!(started(&read(&placed(field, class, ICE)).unwrap()), [], "{field} {class}");
        none("m_AoEPreviewParticle", "ability_artist_inkbrush");
        none("m_Intrinsic/[0]/m_BuffParticle", "modifier_guardian_ward");
        none("m_Other/m_previewParticle", "any");
        none("m_strParticleEffect", "any");
        // Only the server is known to start these.
        none("m_TargetPreviewParticle", "ability_fencer_ultimate");
        none("m_TilePreviewParticle", "ability_chessmaster_queen");
        none("m_DivingPreviewParticle", "citadel_ability_bull_leap");
        for (field, classes) in NOT_IN {
            classes.iter().for_each(|c| none(&if field == MISS { field.to_owned() } else { format!("m_Intrinsic/[0]/{field}") }, c));
        }
    }

    #[test]
    fn an_effect_needs_what_the_client_asks_of_its_ability() {
        // Behaviours, activation, targeting location and shape.
        let is = |own: [&str; 4], field: &str, class: &str| {
            let long = |kind: &str, v: &str| v.split(' ').map(|x| format!("CITADEL_ABILITY_{kind}_{x}")).collect::<Vec<_>>().join(" | ");
            let kinds = ["BEHAVIOR", "ACTIVATION", "TARGETING_LOCATION", "TARGETING_SHAPE"];
            let keys = ["m_AbilityBehaviorsBits", "m_eAbilityActivation", "m_eAbilityTargetingLocation", "m_eAbilityTargetingShape"];
            let own: Vec<_> = (0..4).filter(|i| !own[*i].is_empty()).map(|i| (keys[i], long(kinds[i], own[i]))).collect();
            let own: Vec<_> = own.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let s = started(&read(&placed_in(&own, field, class, ICE)).unwrap()).remove(0);
            s.idle.map_or(Ok(s.quick), Err)
        };
        const QUICK: &str = "CAN_SET_QUICK_CAST";
        let held = "m_previewParticle";
        assert_eq!(is(["", "PRESS", "", ""], held, "a"), Ok(None));
        assert_eq!(is(["WEAPON_TOGGLE", "PRESS", "", ""], held, "a"), Err(NOT_HELD));
        assert_eq!(is(["", "INSTANT_CAST", "", ""], held, "a"), Err(NOT_HELD));
        assert_eq!(is(["", "PASSIVE", "", ""], held, "a"), Err(NOT_HELD));
        assert_eq!(is([QUICK, "INSTANT_CAST", "", ""], held, "a"), Ok(Some(Quick::Off)));
        assert_eq!(is([QUICK, "PRESS", "", ""], held, "a"), Ok(Some(Quick::NotInstant)));
        assert_eq!(is([QUICK, "PRESS", "", ""], "m_strAllyPositionPreview", "citadel_ability_void_sphere"), Ok(Some(Quick::NotInstant)));
        assert_eq!(is(["CHANNELLED", "INSTANT_CAST", "", ""], held, "a"), Ok(None));
        assert_eq!(is(["CHANNELLED", "INSTANT_CAST", "", ""], DEPLOYED, "a"), Err(NOT_HELD));
        assert_eq!(is(["", "INSTANT_CAST", "", ""], held, "ability_fencer_ultimate"), Ok(None));
        assert_eq!(is(["", "INSTANT_CAST", "", ""], held, "citadel_ability_fissure_wall"), Err(NOT_HELD));

        assert_eq!(is(["PROJECTILE", "PRESS", "", "CIRCLE"], ARC, "a"), Ok(None));
        assert_eq!(is(["PROJECTILE_X B", "PRESS", "", "CIRCLE"], ARC, "a"), Err(NO_ARC));
        assert_eq!(is(["PROJECTILE", "PRESS", "", "NONE"], ARC, "a"), Err(NO_ARC));
        assert_eq!(is(["PROJECTILE", "PRESS", "", ""], ARC, "a"), Err(NO_ARC));
        assert_eq!(is(["PROJECTILE", "PRESS", "", "CIRCLE"], ARC, "ability_baba_hexing_brew_throw"), Err(NO_ARC));
        assert_eq!(is(["PROJECTILE", "INSTANT_CAST", "", "CIRCLE"], ARC, "a"), Err(NOT_HELD));

        assert_eq!(is(["", "PRESS", "", "CIRCLE"], "m_AOEPreviewParticleOverride", "a"), Ok(None));
        assert_eq!(is(["", "PRESS", "", "CONE"], "m_AOEPreviewParticleOverride", "a"), Err(NO_SHAPE));
        let targets = "m_TargetingPreviewParticle";
        assert_eq!(is(["", "PRESS", "UNIT", ""], targets, "a"), Ok(None));
        assert_eq!(is(["", "INSTANT_CAST_ON_BUTTON_RELEASE", "UNIT", ""], targets, "a"), Err(NOT_HELD));
        assert_eq!(is(["", "INSTANT_CAST", "UNIT", ""], targets, "ability_lash_flog"), Err(NOT_HELD));
        assert_eq!(is(["", "PRESS", "SELF", ""], targets, "a"), Err(NO_UNIT));
        assert_eq!(is(["", "PRESS", "DEPLOYED_OBJECT", ""], targets, "citadel_ability_void_sphere"), Ok(None));

        for place in ["UNIT", "MINIMAP_UNIT", "GROUND", "UNIT_OR_GROUND", "DEPLOYED_OBJECT"] {
            assert_eq!(is(["", "INSTANT_CAST", place, ""], MISS, "a"), Ok(None), "{place}");
        }
        assert_eq!(is(["", "ON_BUTTON_RELEASE", "UNIT", ""], MISS, "a"), Ok(None));
        assert_eq!(is(["ALWAYS_PREVIEW_RADIUS", "PRESS", "UNIT", ""], MISS, "a"), Ok(None));
        assert_eq!(is([QUICK, "PRESS", "UNIT", ""], MISS, "a"), Ok(Some(Quick::On)));
        assert_eq!(is([QUICK, "INSTANT_CAST", "UNIT", ""], MISS, "a"), Ok(Some(Quick::NotConfirm)));
        assert_eq!(is([QUICK, "ON_BUTTON_RELEASE", "UNIT", ""], MISS, "a"), Ok(Some(Quick::NotConfirm)));
        assert_eq!(is(["CAN_SET_QUICK_CAST ALWAYS_PREVIEW_RADIUS", "INSTANT_CAST", "UNIT", ""], MISS, "a"), Ok(None));
        assert_eq!(is(["", "PRESS", "UNIT", ""], MISS, "a"), Err(NO_MISS));
        assert_eq!(is(["NO_TARGET", "INSTANT_CAST", "UNIT", ""], MISS, "a"), Err(NO_MISS));
        assert_eq!(is(["SILENT_CAST_FAILURE_FEEDBACK", "INSTANT_CAST", "UNIT", ""], MISS, "a"), Err(NO_MISS));
        assert_eq!(is(["", "INSTANT_CAST", "SELF", ""], MISS, "a"), Err(NO_MISS));
        assert_eq!(is(["", "INSTANT_CAST", "SELF", ""], MISS, "fathom_reefdweller_harpoon"), Ok(None));

        let ring = |radius| {
            let own = [("m_mapAbilityProperties/SpottedRadius/m_strValue", radius)];
            started(&read(&placed_in(&own, "m_Mod/m_InvisDetectRadiusParticle", "modifier_invis", ICE)).unwrap())[0].idle
        };
        assert_eq!((ring("18m"), ring("0m")), (None, Some(NO_RING)));

        let f = Files::new();
        f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), placed_in(&[], ARC, "a", ICE))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        // The page says why there is no copy.
        let shown = h.call("ability_previews", json!({ "effect": format!("{ICE}_c") })).ok().clone();
        assert_eq!((shown.as_array().unwrap().len(), &shown[0]["field"], &shown[0]["changed"]), (1, &json!(ARC), &json!(false)));
        assert!(shown[0]["refused"].as_str().unwrap().contains("only for an ability that throws"));
        let r = edit(&h, "ability_effect_own", json!({ "ability": "ice", "field": ARC }));
        assert!(matches!(r, Reply::Err(e) if e.to_string().contains("only for an ability that throws")));
    }

    #[test]
    fn after_an_update_a_name_goes_only_where_the_same_modifier_stands() {
        const LIST: &str = "m_Intrinsic/[0]/m_strParticleEffect";
        let list = |all: &[(&str, &str)]| {
            let one = |(class, effect): &(&str, &str)| object(vec![("_class".into(), name(class)), ("m_strParticleEffect".into(), name(effect))]);
            let array = Node::new(WireType::Array, s2_kv3::Val::Array(all.iter().map(one).collect()));
            file(object(vec![("ice".into(), object(vec![("m_Intrinsic".into(), array)]))]))
        };
        let cold = ("modifier_cold", ICE);
        for (now, kept) in [
            (vec![cold, ("modifier_new", ICE)], true),
            (vec![("modifier_new", ICE), cold], false),
            (vec![("modifier_viscous_goo_aura", ICE), cold], false),
            (vec![("modifier_cold", "particles/later.vpcf")], false),
            (vec![], false),
        ] {
            let f = Files::new();
            let game = |data| f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), data)]);
            game(list(&[cold]));
            let h = Harness::new();
            open(&h, &f, &f.a_mod("one_dir.vpk"));
            let copy = edit(&h, "ability_effect_own", json!({ "ability": "ice", "field": LIST })).ok()["path"].as_str().unwrap().to_owned();
            h.call("edits_save", json!({})).ok();
            drop(h);
            let new = list(&now);
            game(new.clone());
            let h = Harness::new();
            open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
            let notes = h.call("edits_load", json!({})).ok()["notes"].to_string();
            assert_eq!(notes.contains(LIST) && notes.contains("not your copy"), !kept, "{now:?} {notes}");
            let view = crate::view(&h.state()).unwrap();
            if kept {
                assert_eq!(current(&view, "ice", LIST).unwrap(), copy);
            } else {
                assert!(h.state().edits().data_edits.is_empty());
                assert_eq!(view.current(path()).unwrap()[..], new[..]);
            }
        }
    }

    #[test]
    fn a_modifier_inside_an_ability_gets_a_copy() {
        let field = "m_Intrinsic/[0]/m_strParticleEffect";
        let f = Files::new();
        f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), placed(field, "modifier_cold", ICE))]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        let copy = edit(&h, "ability_effect_own", json!({ "ability": "ice", "field": field })).ok()["path"].as_str().unwrap().to_owned();
        assert_eq!(current(&crate::view(&h.state()).unwrap(), "ice", field).unwrap(), copy);
        assert_eq!(
            h.call("ability_previews", json!({ "effect": copy })).ok(),
            &json!([{ "ability": "ice", "field": field, "class": "modifier_cold", "changed": true }])
        );
        let out = f.0.join("out_dir.vpk");
        h.call("pack_vpk", json!({ "output": out, "onlyEdits": false })).ok();
        assert!(paths(&out).contains(&copy));
        assert_eq!(edit(&h, "ability_effect_set", json!({ "ability": "ice", "field": field })).ok()["path"], json!(format!("{ICE}_c")));
        assert!(h.state().edits().data_edits.is_empty());
    }

    /// The effect of `ice`, which `other` starts too.
    fn start() -> (Files, Harness) {
        let f = Files::new();
        f.game(vec![
            (format!("{ICE}_c"), effect([1, 0, 0])),
            (path().into(), data(&[("ice", &[(FIELD, ICE), ("m_CastParticle", ICE)]), ("other", &[(FIELD, ICE)])])),
        ]);
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        (f, h)
    }

    fn own(h: &Harness, ability: &str) -> String {
        edit(h, "ability_effect_own", json!({ "ability": ability, "field": FIELD })).ok()["path"].as_str().unwrap().to_owned()
    }

    fn named(h: &Harness, ability: &str) -> String {
        current(&crate::view(&h.state()).unwrap(), ability, FIELD).unwrap()
    }

    #[test]
    fn an_ability_gets_a_copy_that_is_saved_and_packed_with_the_data() {
        let (f, h) = start();
        let copy = own(&h, "ice");
        assert!(copy.starts_with("particles/deadforge/one_") && copy.ends_with("/by_ability/ice/ice_preview.vpcf_c"), "{copy}");
        assert_eq!((named(&h, "ice"), named(&h, "other")), (copy.clone(), format!("{ICE}_c")));
        assert_eq!(crate::effect_edit::starts(&copy), dl_effect_edit::Starts::ByGame, "the ability's code knows its points");
        let shown = |path: &str| h.call("ability_previews", json!({ "effect": path })).ok().clone();
        assert_eq!(shown(&copy), json!([{ "ability": "ice", "field": FIELD, "class": "", "changed": true }]));
        assert_eq!(shown(&format!("{ICE}_c")), json!([{ "ability": "other", "field": FIELD, "class": "", "changed": false }]));
        h.call("edits_save", json!({})).ok();
        let out = f.0.join("out_dir.vpk");
        let r = h.call("pack_vpk", json!({ "output": out, "onlyEdits": false })).ok().clone();
        assert_eq!((&r["left_out"], &r["unplayed"]), (&Json::Null, &Json::Null));
        let packed = paths(&out);
        assert!(packed.contains(&copy) && packed.contains(&path().to_owned()), "{packed:?}");

        // The pack in the place of the mod: its data names the copy already.
        let two = f.0.join("mods").join("one_dir.vpk");
        let old = std::fs::read(&two).unwrap();
        std::fs::copy(&out, &two).unwrap();
        let again = Harness::new();
        open(&again, &f, &two);
        let notes = again.call("edits_load", json!({})).ok()["notes"].to_string();
        assert!(!notes.contains("not your copy"), "{notes}");
        assert_eq!(named(&again, "ice"), copy);
        assert!(again.state().edits().data_edits.contains_key(path()));
        drop(again);
        std::fs::write(&two, old).unwrap();

        // After an update of the game the names go into its new data, and one whose ability is gone is said.
        own(&h, "other");
        h.call("edits_save", json!({})).ok();
        drop(h);
        let new = data(&[("ice", &[(FIELD, ICE), ("m_CastParticle", "particles/later.vpcf")])]);
        f.game(vec![(format!("{ICE}_c"), effect([1, 0, 0])), (path().into(), new.clone())]);
        let h = Harness::new();
        open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
        let notes = h.call("edits_load", json!({})).ok()["notes"].to_string();
        assert!(notes.contains("other") && !notes.contains("ice."), "{notes}");
        let made = crate::view(&h.state()).unwrap().current(path()).unwrap();
        assert_eq!(differences(&new, &made), ["ice/m_previewParticle"]);
        assert_eq!(named(&h, "ice"), copy);
    }

    #[test]
    fn a_save_without_ability_data_under_it_is_said() {
        let (f, h) = start();
        own(&h, "ice");
        h.call("edits_save", json!({})).ok();
        drop(h);
        for (data, said) in [(None, "cannot be read ("), (Some(b"no".to_vec()), "need 16. So your abilities play the game's own")] {
            let mut files = vec![(format!("{ICE}_c"), effect([1, 0, 0]))];
            files.extend(data.map(|d| (path().to_owned(), d)));
            f.game(files);
            let h = Harness::new();
            open(&h, &f, &f.0.join("mods").join("one_dir.vpk"));
            let notes = h.call("edits_load", json!({})).ok()["notes"].to_string();
            assert!(notes.contains(said), "{notes}");
            assert!(h.state().edits().data_edits.is_empty());
        }
    }

    #[test]
    fn the_games_effect_comes_back_and_the_copy_goes() {
        let (_f, h) = start();
        let before = h.state().edits();
        let copy = own(&h, "ice");
        let back = |h: &Harness| edit(h, "ability_effect_set", json!({ "ability": "ice", "field": FIELD })).ok().clone();
        assert_eq!(back(&h), json!({ "path": format!("{ICE}_c"), "notes": [] }));
        let e = h.state().edits();
        assert!(e.data_edits.is_empty() && e.vfx_edits.is_empty());
        h.call("undo", json!({})).ok();
        assert_eq!(named(&h, "ice"), copy);
        h.call("undo", json!({})).ok();
        assert!(h.state().edits().vfx_edits.len() == before.vfx_edits.len() && h.state().edits().data_edits.is_empty());
        // One with work in it stays, and is said.
        let copy = own(&h, "ice");
        let most = json!([{ "op": "set", "at": { "on": "system", "path": ["m_nMaxParticles"] }, "value": { "kind": "int", "value": 7 } }]);
        edit(&h, "effect_edit_apply", json!({ "path": copy, "label": "most", "ops": most })).ok();
        assert!(back(&h)["notes"][0].as_str().unwrap().contains(&copy));
        assert!(h.state().edits().vfx_edits.contains_key(&copy));
    }

    #[test]
    fn only_a_field_the_client_reads_takes_another_effect() {
        let (_f, h) = start();
        let set = |field: &str, effect: &str| edit(&h, "ability_effect_set", json!({ "ability": "ice", "field": field, "effect": effect }));
        let said = |r: Reply| if let Reply::Err(e) = r { e.to_string() } else { panic!("{r:?}") };
        assert!(said(set("m_CastParticle", &format!("{ICE}_c"))).contains("the server starts"));
        assert!(said(set(FIELD, "particles/nowhere.vpcf_c")).contains("Neither the game nor your mod"));
        assert!(said(edit(&h, "ability_effect_own", json!({ "ability": "ice", "field": "m_CastParticle" }))).contains("the server starts"));
        assert!(h.state().edits().data_edits.is_empty() && h.state().edits().vfx_edits.is_empty());
    }

    /// `cargo test -p deadlock-tool the_installed -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the game"]
    fn the_installed_ability_data_goes_out_as_it_came_in() {
        let v = s2_vpk::VpkArchive::open(s2_testkit::Corpus::open().unwrap().install().game_vpk()).unwrap();
        let file = v.read(v.get(path()).unwrap()).unwrap();
        // Untouched: the very bytes.
        assert_eq!(renamed(&file, &names("ability_ice_grenade", "particles/abilities/kelvin/kelvin_ice_grenade_preview.vpcf")).unwrap(), file);
        let new = "particles/deadforge/test_1/by_ability/ability_ice_grenade/kelvin_ice_grenade_preview.vpcf";
        let made = renamed(&file, &names("ability_ice_grenade", new)).unwrap();
        assert_eq!(differences(&file, &made), ["ability_ice_grenade/m_previewParticle"]);
        assert!(alike(&file, &made));
        // There and back: the data written anew holds the same bytes under its compression.
        let back = renamed(&made, &names("ability_ice_grenade", "particles/abilities/kelvin/kelvin_ice_grenade_preview.vpcf")).unwrap();
        assert!(differences(&file, &back).is_empty() && alike(&file, &back));
        // Written anew without a change, the block differs only in how it is compressed.
        let block = Resource::parse(&file).unwrap().data().unwrap().to_vec();
        let anew = document(&file).unwrap().encode().unwrap();
        assert_eq!(s2_kv3::payload(&block).unwrap(), s2_kv3::payload(&anew).unwrap());
        // Every field and class of the lists is in the game, and a name can go to the first place of each.
        let value = read(&file).unwrap();
        let (all, idle): (Vec<_>, Vec<_>) = started(&value).into_iter().partition(|s| s.idle.is_none());
        let mut seen = BTreeMap::<String, (BTreeSet<&str>, &Start)>::new();
        for s in &all {
            let last = if s.field == DEPLOYED { DEPLOYED } else { s.field.rsplit('/').next().unwrap() };
            seen.entry(last.to_owned()).or_insert_with(|| (BTreeSet::new(), s)).0.insert(&s.ability);
        }
        for (field, (abilities, first)) in &seen {
            let quick =
                all.iter().filter(|s| s.quick.is_some() && (s.field == *field || (s.field != DEPLOYED && s.field.ends_with(&format!("/{field}"))))).count();
            println!("{field}: {} abilities, {quick} by the quick cast setting, {} {}", abilities.len(), first.ability, first.field);
            let one = put_at(&first.ability, &first.field, new);
            assert_eq!(differences(&file, &renamed(&file, &one).unwrap()).len(), 1);
        }
        let absent: Vec<_> = every_field().into_iter().map(|(f, _)| f).filter(|f| f != DEPLOYED && !seen.contains_key(f.rsplit('/').next().unwrap())).collect();
        for why in [NOT_HELD, NO_ARC, NO_SHAPE, NO_UNIT, NO_MISS, NO_RING] {
            let of: Vec<_> = idle.iter().filter(|s| s.idle == Some(why)).map(|s| s.field.rsplit('/').next().unwrap()).collect();
            let fields = of.iter().map(|f| (*f, of.iter().filter(|x| *x == f).count())).collect::<BTreeMap<_, _>>();
            println!("{} places idle, {fields:?}: {why}", of.len());
        }
        println!("{} places; named by none: {absent:?}", all.len());
        assert_eq!(started(&read(&made).unwrap()).iter().filter(|s| s.file == format!("{new}_c")).count(), 1);
    }
}
