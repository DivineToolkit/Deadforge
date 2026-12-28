//! The Effects page: the list of effects and the one that plays. `dl-effect` does the work.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use dl_effect::{
    driving, read_entries, Body, Camera, Cast, Change, Changed, Effect, EffectInfo, Ending, Entry, Files, Index, Joint, JointInfo, Node, Off, Placed, Role,
    Session, Stop, Tables, MOST_PIXELS,
};
use s2_kv3::Value;
use s2_vpk::{Layers, VpkArchive};
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{Emitter, Manager, State};

use super::error::AppError;
use super::game::{mark, vpk_signature, Mark, Signature};
use super::jobs::run_blocking;
use super::{ability_data, extra, held, select, view_of, AppState, Blob, Edits, View};

pub mod recolor;

/// Where `particles.dll` is below the folder `game`.
const LIBRARY: &str = "bin/win64/particles.dll";

#[derive(Default)]
pub struct Playing {
    /// One effect at a time: opening another ends this one.
    session: Mutex<Option<(u32, Arc<Session>)>>,
    /// The one whose small picture is being made.
    still: Mutex<Option<(u32, Arc<Session>)>>,
    beside: recolor::Beside,
    count: AtomicU32,
    /// The number of the last one asked for.
    latest: AtomicU32,
    /// The number of the last `effect_look_at`.
    looks: AtomicU32,
    /// What the game's own effects are made of, for its pack as it was.
    entries: Mutex<Option<(Stamp, HashMap<String, Entry>)>>,
    /// The game's scripts, the packs they were read from, and the ability data the mod changed.
    scripts: Mutex<Option<(Read, Arc<Vec<Value>>)>>,
    /// The random numbers and what they were read from.
    tables: Mutex<Option<(Library, Tables)>>,
}

/// The engine's library, and the `ClientVersion` of the game.
type Library = (PathBuf, Mark, Option<u32>);

/// A pack with its numbered files, and which files they are now.
type Stamp = (PathBuf, Signature);
type Read = (Vec<Stamp>, Option<Blob>);

/// The files as they are now, every edit included, over the engine's own.
struct Now {
    view: View,
    core: Option<VpkArchive>,
}

impl Files for Now {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        if let Some((core, e)) = self.core.as_ref().filter(|_| !self.view.contains(path)).and_then(|c| Some((c, c.get(path)?))) {
            return core.read(e).map_err(|e| e.to_string());
        }
        if !self.view.contains(path) {
            return Err(format!("Neither the game nor your mod has {path}."));
        }
        self.view.current(path).map(Vec::from).map_err(|e| e.to_string())
    }

    fn has(&self, path: &str) -> bool {
        self.view.contains(path) || self.core.as_ref().is_some_and(|c| c.get(path).is_some())
    }
}

/// The open mod over the game; the game alone when no VPK is open.
pub(super) fn layers(state: &AppState) -> Result<(Arc<Layers>, Edits), String> {
    if let Ok((_, l, edits)) = state.now() {
        return Ok((l, edits));
    }
    Ok((state.game.installed()?, Edits::default()))
}

/// The folder `game` of the install these files belong to.
fn game_dir(layers: &Layers) -> Option<PathBuf> {
    let above = |v: &VpkArchive| Some(v.dir_path().parent()?.parent()?.to_path_buf());
    let near = layers.base().and_then(above).or_else(|| layers.opened_game().then(|| above(layers.top())).flatten());
    near.filter(|d| d.join(LIBRARY).is_file()).or_else(|| Some(extra::game_pak()?.parent()?.parent()?.to_path_buf()))
}

fn tables(state: &AppState, game: Option<&Path>) -> Result<Tables, String> {
    let path = game.ok_or("Deadlock was not found on this computer.")?.join(LIBRARY);
    let read = |e: std::io::Error| format!("{} cannot be read: {e}", path.display());
    let build = game.and_then(|g| dl_game::GameInstall::at(g.parent()?).ok()?.client_version());
    // One that can't be told apart is read each time.
    let stamp = mark(&path).map(|m| (path.clone(), m, build));
    let mut kept = held(&state.effect.tables);
    if let Some((_, t)) = kept.as_ref().filter(|(s, _)| Some(s) == stamp.as_ref()) {
        return Ok(t.clone());
    }
    let t = Tables::from_game(&std::fs::read(&path).map_err(read)?).map_err(|e| format!("{}: {e}", path.display()))?.of_build(build);
    *kept = stamp.map(|s| (s, t.clone()));
    Ok(t)
}

#[derive(Serialize)]
pub struct EffectList {
    mod_files: Vec<String>,
    /// Those of `game_files` that the mod changes.
    changed: Vec<String>,
    game_files: Vec<String>,
    /// The game's own names of the heroes, by code name.
    heroes: BTreeMap<String, String>,
}

/// Every effect of the open mod, those only an edit holds too, and of the game, each once, by path.
#[tauri::command(async)]
pub fn effect_list(state: State<AppState>) -> Result<EffectList, String> {
    let (layers, edits) = layers(&state)?;
    let mut list = EffectList { mod_files: Vec::new(), changed: Vec::new(), game_files: Vec::new(), heroes: dl_heroes::names::game_names(&layers) };
    for (origin, e) in layers.entries().filter(|(_, e)| e.extension() == "vpcf_c") {
        let own = matches!(origin, s2_vpk::Origin::Mod) && !layers.opened_game();
        if own { &mut list.mod_files } else { &mut list.game_files }.push(e.path().to_owned());
    }
    list.mod_files.extend(edits.vfx_edits.keys().filter(|p| !layers.contains(p)).cloned());
    list.mod_files.sort_unstable();
    list.game_files.sort_unstable();
    list.changed = list.game_files.iter().filter(|p| edits.vfx_edits.contains_key(*p)).cloned().collect();
    Ok(list)
}

/// The files and the random numbers an effect needs.
struct Ready {
    files: Arc<Now>,
    tables: Option<Tables>,
    why: Option<String>,
}

fn ready(state: &AppState, inexact: bool) -> Result<Ready, String> {
    let (layers, edits) = layers(state)?;
    let game = game_dir(&layers);
    let (tables, why) = match tables(state, game.as_deref()) {
        Ok(t) => (Some(t), None),
        Err(e) => (inexact.then(Tables::stand_in), Some(e)),
    };
    let core = game.and_then(|g| VpkArchive::open(g.join("core").join("pak01_dir.vpk")).ok());
    Ok(Ready { files: Arc::new(Now { view: view_of(layers, &edits), core }), tables, why })
}

#[derive(Serialize)]
pub struct Opened<T> {
    /// `None` when it does not play for want of the game's random numbers.
    session: Option<u32>,
    /// Who stands where the effect takes a hero.
    hero: Option<OnHero>,
    #[serde(flatten)]
    info: T,
}

#[derive(Serialize)]
pub struct OnHero {
    /// Its code name.
    code: String,
    model: String,
    /// Why nobody stands there all the same.
    fault: Option<String>,
    /// Nobody chose that one.
    stands_in: bool,
    /// Else it stands as it was built.
    idles: bool,
}

/// Who stands where an effect takes a hero when neither the page nor its path says who.
const ANY_HERO: &str = "atlas";
const STANDS_IN: &str = "It plays on a hero, and nobody chose one: this one stands in.";

const NO_HERO: &str = "In the game it plays on a creature, a thing or a part of the map, and a hero stands in for that.";

/// The older code names that files still go by, with those of today; the page has them too.
pub(super) static OLD_HEROES: LazyLock<HashMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../src/lib/oldHeroes.json")).unwrap_or_default());

fn renamed(folder: &str) -> &str {
    OLD_HEROES.get(folder).map_or(folder, String::as_str)
}

/// What the hero who stands there leaves open, whoever chose it.
fn wrong_hero(path: &str, by: Option<&driving::Use>, hero: Option<&OnHero>, on_hero: bool) -> Option<&'static str> {
    let hero = hero.filter(|h| on_hero && h.fault.is_none())?;
    if driving::on_no_hero(path, by) {
        Some(NO_HERO)
    } else {
        hero.stands_in.then_some(STANDS_IN)
    }
}

/// A hero for an effect without one: the one its path names, or any.
fn stand_in(state: &AppState, files: &Now, path: &str) -> Option<(OnHero, Body)> {
    let of = |code: &str| {
        let (hero, body) = hero(state, files, Some(code), None)?;
        Some((OnHero { stands_in: true, ..hero }, body?))
    };
    let folders = path.rsplit_once('/').map_or("", |(f, _)| f).split('/').skip(2);
    folders.map(renamed).chain([ANY_HERO]).find_map(of)
}

/// The hero `code`, or the one that has the ability `by`. An empty code is nobody.
fn hero(state: &AppState, files: &Now, code: Option<&str>, by: Option<&driving::Use>) -> Option<(OnHero, Option<Body>)> {
    let nobody = |why: String| {
        code.filter(|c| !c.is_empty()).map(|c| (OnHero { code: c.to_owned(), model: String::new(), fault: Some(why), stands_in: false, idles: false }, None))
    };
    let scripts = match scripts(state) {
        Ok(s) => s,
        Err(e) => return nobody(format!("The game's scripts cannot be read: {e}")),
    };
    // Abilities have no such map, and a hero's own entry names its model.
    let heroes = || scripts.iter().filter_map(Value::as_object).flatten().filter(|(_, h)| h.get("m_mapBoundAbilities").is_some());
    let has = |h: &Value, a: &str| h.get("m_mapBoundAbilities").and_then(Value::as_object).unwrap_or_default().iter().any(|(_, x)| x.as_str() == Some(a));
    let found = match (code, by) {
        (Some(code), _) => heroes().find(|(n, _)| n.strip_prefix("hero_") == Some(code)),
        (None, Some(by)) => heroes().find(|(n, h)| *n == by.by || has(h, &by.by)),
        _ => None,
    };
    let Some((name, entry)) = found else { return nobody("The game's scripts have no such hero.".into()) };
    let Some(model) = entry.get("m_strModelName").and_then(Value::as_str) else { return nobody("The game's scripts name no model for it.".into()) };
    let model = format!("{}_c", model.rsplit(':').next().unwrap_or(model).trim_matches('"'));
    let (body, fault) = match files.read(&model).and_then(|b| Body::read(&b)) {
        Ok(b) => (Some(b), None),
        Err(e) => (None, Some(e)),
    };
    let idles = body.as_ref().is_some_and(Body::idles);
    Some((OnHero { code: name.trim_start_matches("hero_").to_owned(), model, fault, stands_in: false, idles }, body))
}

/// Runs `start` and keeps its session, unless another effect was asked for meanwhile: a later click wins, whichever is
/// ready first.
fn play<T>(state: &AppState, start: impl FnOnce() -> Result<(Option<Session>, Option<OnHero>, T), String>) -> Result<Opened<T>, String> {
    let playing = &state.effect;
    let id = playing.count.fetch_add(1, Ordering::Relaxed) + 1;
    playing.latest.fetch_max(id, Ordering::Relaxed);
    held(&playing.session).take();
    let (session, hero, info) = start()?;
    let mut open = held(&playing.session);
    if playing.latest.load(Ordering::Relaxed) != id {
        return Err("Another effect was opened.".into());
    }
    *open = session.map(|s| (id, Arc::new(s)));
    Ok(Opened { session: open.as_ref().map(|_| id), hero, info })
}

/// Opens an effect and starts it. `inexact`: play with other random numbers when the game's are not found.
/// `by`: play it as this ability or unit does; `hero`: on this one, not the one of that ability.
#[tauri::command(async)]
pub fn effect_open(path: String, inexact: bool, by: Option<driving::Use>, hero: Option<String>, state: State<AppState>) -> Result<Opened<EffectInfo>, String> {
    play(&state, || {
        let r = ready(&state, inexact)?;
        let (free, (mut hero, body)) = (hero.is_none(), self::hero(&state, &r.files, hero.as_deref(), by.as_ref()).unzip());
        let open = |on: Option<&Body>| Effect::open(&path, r.files.clone(), r.tables.clone(), r.why.clone(), Role { by: by.as_ref(), on });
        let mut effect = open(body.flatten().as_ref())?;
        if let Some((other, body)) = (free && hero.is_none() && effect.wants_hero()).then(|| stand_in(&state, &r.files, &path)).flatten() {
            effect = open(Some(&body))?;
            hero = Some(other);
        }
        effect.info.system.extend(wrong_hero(&path, by.as_ref(), hero.as_ref(), effect.info.on_hero).map(str::to_owned));
        Ok((effect.play()?, hero, effect.info))
    })
}

/// Opens an effect and starts it with everything it starts in the game. `part`: only the system there is shown, with what
/// that one starts.
#[tauri::command(async)]
pub fn effect_open_together(
    path: String,
    inexact: bool,
    by: Option<driving::Use>,
    hero: Option<String>,
    part: Vec<usize>,
    state: State<AppState>,
) -> Result<Opened<JointInfo>, String> {
    play(&state, || together(&state, &ready(&state, inexact)?, &path, &part, by.as_ref(), hero.as_deref()))
}

/// The effect with everything it starts, on `hero` or on the one it takes by itself.
fn together(
    state: &AppState,
    r: &Ready,
    path: &str,
    part: &[usize],
    by: Option<&driving::Use>,
    hero: Option<&str>,
) -> Result<(Option<Session>, Option<OnHero>, JointInfo), String> {
    let (free, (mut hero, body)) = (hero.is_none(), self::hero(state, &r.files, hero, by).unzip());
    let open = |on: Option<&Body>| Joint::open_part(path, part, r.files.clone(), r.tables.clone(), r.why.clone(), Role { by, on });
    let mut joint = open(body.flatten().as_ref())?;
    if let Some((other, body)) = (free && hero.is_none() && joint.wants_hero()).then(|| stand_in(state, &r.files, path)).flatten() {
        joint = open(Some(&body))?;
        hero = Some(other);
    }
    joint.info.system.extend(wrong_hero(path, by, hero.as_ref(), joint.info.on_hero).map(str::to_owned));
    Ok((joint.play()?, hero, joint.info))
}

/// An effect to look at, and those that may start it: it plays inside the first that does.
#[derive(Deserialize)]
pub struct ToLook {
    path: String,
    homes: Vec<String>,
}

/// Plays the first seconds of each with everything it starts, beside what plays, and says what differs from the game.
/// `None` for one that does not open. Asked again, the one before stops and fails; for none, it only stops.
#[tauri::command]
pub async fn effect_look_at<R: tauri::Runtime>(all: Vec<ToLook>, app: tauri::AppHandle<R>) -> Result<Vec<Option<JointInfo>>, AppError> {
    let mine = app.state::<AppState>().effect.looks.fetch_add(1, Ordering::Relaxed) + 1;
    // It takes long: the threads that answer the page stay free.
    run_blocking(move || look_at(&all, mine, &app.state::<AppState>())).await
}

fn look_at(all: &[ToLook], mine: u32, state: &AppState) -> Result<Vec<Option<JointInfo>>, AppError> {
    let is_last = || state.effect.looks.load(Ordering::Relaxed) == mine;
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let r = ready(state, false)?;
    let scripts = scripts(state)?;
    let look = |one: &ToLook| {
        let place = |home: &str| place_of(&dl_effect::tree(home, &*r.files).ok()?, &one.path);
        let (root, part) = one.homes.iter().find_map(|h| Some((h.as_str(), place(h)?))).unwrap_or((&one.path, Vec::new()));
        let by = driving::uses(scripts.iter(), root).into_iter().next();
        let mut info = together(state, &r, root, &part, by.as_ref(), None).ok()?.2;
        info.members.iter_mut().flat_map(|m| &mut m.lists).flat_map(|l| &mut l.parts).for_each(|p| p.settings.clear());
        Some(info)
    };
    // The rest of the computer stays usable.
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 6));
    let (next, out) = (AtomicU32::new(0), Mutex::new(all.iter().map(|_| None).collect::<Vec<_>>()));
    std::thread::scope(|s| {
        for _ in 0..threads.min(all.len()) {
            s.spawn(|| {
                while is_last() {
                    let i = next.fetch_add(1, Ordering::Relaxed) as usize;
                    let Some(one) = all.get(i) else { break };
                    let info = look(one);
                    held(&out)[i] = info;
                }
            });
        }
    });
    // One that stopped knows nothing of the rest.
    is_last().then(|| out.into_inner().unwrap_or_else(|e| e.into_inner())).ok_or_else(AppError::cancelled)
}

/// Where the effect plays `path` before it is told to end.
fn place_of(root: &Node, path: &str) -> Option<Vec<usize>> {
    root.children.iter().enumerate().filter(|(_, c)| c.at.found && !c.at.disabled && !c.at.end_cap).find_map(|(i, c)| {
        let below = if c.at.path == path { Vec::new() } else { place_of(c, path)? };
        Some([vec![i], below].concat())
    })
}

/// Opens an effect beside the one that plays, for a small picture. It lasts until the next one.
#[tauri::command(async)]
pub fn effect_open_still(path: String, state: State<AppState>) -> Result<Opened<EffectInfo>, String> {
    let r = ready(&state, false)?;
    let mut effect = Effect::open(&path, r.files, r.tables, r.why, Role::default())?;
    effect.take_hints();
    let session = effect.play()?;
    let id = state.effect.count.fetch_add(1, Ordering::Relaxed) + 1;
    let mut still = held(&state.effect.still);
    *still = session.map(|s| (id, Arc::new(s)));
    Ok(Opened { session: still.as_ref().map(|_| id), hero: None, info: effect.info })
}

/// The effect with every system it starts, down to the last.
#[derive(Serialize)]
pub struct Tree {
    #[serde(flatten)]
    root: Node,
    /// How the game's code plays it: one entry for each ability or unit whose data names it.
    uses: Vec<driving::Use>,
    /// Why that is not known.
    uses_fault: Option<String>,
}

#[tauri::command(async)]
pub fn effect_tree(path: String, state: State<AppState>) -> Result<Tree, String> {
    let root = dl_effect::tree(&path, &*ready(&state, false)?.files)?;
    let (uses, uses_fault) = match scripts(&state) {
        Ok(s) => (driving::uses(s.iter(), &path), None),
        Err(e) => (Vec::new(), Some(e)),
    };
    Ok(Tree { root, uses, uses_fault })
}

/// What every effect of the mod and the game is made of, to search in. Reading the game's takes some seconds once.
#[tauri::command(async)]
pub fn effect_index<R: tauri::Runtime>(app: tauri::AppHandle<R>, state: State<AppState>) -> Result<Index, String> {
    let list = effect_list(state.clone())?;
    let files = ready(&state, false)?.files;
    let (changed, own): (Vec<String>, Vec<String>) = list.game_files.into_iter().partition(|p| files.view.is_edited(p));
    let fresh: Vec<String> = list.mod_files.into_iter().chain(changed).collect();
    let read = read_entries(&fresh, &*files, &|_| {});
    let mut all: Vec<(String, Entry)> = fresh.into_iter().zip(read).collect();
    let mut kept = held(&state.effect.entries);
    let stamp = game_stamp(&state);
    if kept.as_ref().is_none_or(|(s, _)| Some(s) != stamp.as_ref()) {
        *kept = stamp.map(|s| (s, HashMap::new()));
    }
    let Some((_, kept)) = kept.as_mut() else {
        let read = read_entries(&own, &*files, &|_| {});
        all.extend(own.into_iter().zip(read));
        return Ok(Index::new(all));
    };
    let new: Vec<String> = own.iter().filter(|p| !kept.contains_key(*p)).cloned().collect();
    let told = |n: usize| drop(app.emit("effect-index", (n, new.len())));
    let read = read_entries(&new, &*files, &told);
    kept.extend(new.into_iter().zip(read));
    all.extend(own.into_iter().filter_map(|p| Some((p.clone(), kept.get(&p)?.clone()))));
    Ok(Index::new(all))
}

/// Each file the edits hold, with a number of what is in it: to see which ones an edit changed.
#[tauri::command(async)]
pub fn effect_edited_files(state: State<AppState>) -> Result<BTreeMap<String, u32>, String> {
    let (layers, edits) = layers(&state)?;
    Ok(super::view_of(layers, &edits).edits().into_iter().map(|(p, b)| (p, crc32fast::hash(&b))).collect())
}

/// The game's pack as it is on the disk now.
fn game_stamp(state: &AppState) -> Option<Stamp> {
    let (layers, _) = layers(state).ok()?;
    stamp(if layers.opened_game() { layers.top() } else { layers.base()? })
}

fn stamp(pack: &VpkArchive) -> Option<Stamp> {
    Some((pack.dir_path().to_path_buf(), vpk_signature(pack.dir_path())?))
}

/// Every script that names effects, beside the one of the abilities. One that a game version lacks is left out.
const SCRIPTS: [&str; 6] = ["heroes", "npc_units", "misc", "modifiers", "generic_data", "explosion_types"];

/// The scripts, that of the abilities first.
pub(super) fn scripts(state: &AppState) -> Result<Arc<Vec<Value>>, String> {
    let (layers, edits) = layers(state)?;
    let changed = edits.data_edits.get(ability_data::path()).map(|d| d.bytes.clone());
    let from: Read = ([Some(layers.top()), layers.base()].into_iter().flatten().filter_map(stamp).collect(), changed);
    let mut kept = held(&state.effect.scripts);
    if let Some((_, s)) = kept.as_ref().filter(|(s, _)| *s == from) {
        return Ok(s.clone());
    }
    let abilities = &dl_data::newest().paths.scripts.abilities;
    let mut all = vec![match &from.1 {
        Some(b) => ability_data::read(b)?,
        None => select::vdata(&layers, abilities)?,
    }];
    // An edit changes only the abilities.
    match kept.as_ref().filter(|((at, _), _)| *at == from.0) {
        Some((_, old)) => all.extend(old.iter().skip(1).cloned()),
        None => all.extend(SCRIPTS.iter().filter_map(|n| select::vdata(&layers, &abilities.replace("abilities", n)).ok())),
    }
    let all = Arc::new(all);
    *kept = Some((from, all.clone()));
    Ok(all)
}

/// The effects one ability names in the game's scripts.
#[derive(Serialize)]
pub struct Ability {
    code: String,
    /// The name players know, from the game's English text.
    name: Option<String>,
    /// Code names of the heroes that have it; none for an item.
    pub(super) heroes: Vec<String>,
    pub(super) effects: Vec<String>,
}

#[tauri::command(async)]
pub fn effect_abilities(state: State<AppState>) -> Result<Vec<Ability>, String> {
    let (layers, _) = layers(&state)?;
    let scripts = &dl_data::newest().paths.scripts;
    let (heroes, all) = (select::vdata(&layers, &scripts.heroes)?, self::scripts(&state)?);
    let mut owners: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (hero, h) in heroes.as_object().unwrap_or_default() {
        let Some(code) = hero.strip_prefix("hero_") else { continue };
        for (_, a) in h.get("m_mapBoundAbilities").and_then(Value::as_object).unwrap_or_default() {
            if let Some(a) = a.as_str() {
                owners.entry(a).or_default().push(code.to_owned());
            }
        }
    }
    let names = game_dir(&layers).map(|g| english_names(&g.join("citadel"))).unwrap_or_default();
    let mut out = Vec::new();
    for (code, a) in all.first().and_then(Value::as_object).unwrap_or_default() {
        let mut effects = BTreeSet::new();
        effects_in(a, &mut effects);
        if !effects.is_empty() {
            let name = names.get(&code.to_ascii_lowercase()).cloned();
            out.push(Ability {
                heroes: owners.get(code.as_str()).cloned().unwrap_or_default(),
                code: code.clone(),
                name,
                effects: effects.into_iter().collect(),
            });
        }
    }
    Ok(out)
}

/// Where the names of abilities and items are; the first one that has a name counts.
const NAME_TEXTS: [&str; 4] = ["citadel_heroes", "citadel_gc_mod_names", "citadel_main", "citadel_seasonal"];

/// The English names in the text files below `citadel`, by code name in lower case.
fn english_names(citadel: &Path) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for t in NAME_TEXTS {
        let text = std::fs::read(citadel.join(format!("resource/localization/{t}/{t}_english.txt"))).unwrap_or_default();
        let Ok(file) = s2_loc::LocFile::parse(&text, &s2_loc::Options::default()) else { continue };
        for t in file.tokens().filter(|t| !t.value.trim().is_empty()) {
            names.entry(t.name.to_ascii_lowercase()).or_insert_with(|| t.value.into_owned());
        }
    }
    names
}

/// Every effect named anywhere in `v`.
pub(super) fn effects_in(v: &Value, out: &mut BTreeSet<String>) {
    if let Some(s) = v.as_str().filter(|s| s.ends_with(".vpcf")) {
        let name = s.rsplit(':').next().unwrap_or(s).trim_matches('"');
        out.insert(format!("{}_c", name.to_ascii_lowercase()));
    }
    v.as_object().unwrap_or_default().iter().for_each(|(_, v)| effects_in(v, out));
    v.as_array().unwrap_or_default().iter().for_each(|v| effects_in(v, out));
}

fn session(state: &AppState, id: u32) -> Result<Arc<Session>, String> {
    let open = [&state.effect.session, &state.effect.still].into_iter().find_map(|s| held(s).as_ref().filter(|(i, _)| *i == id).map(|(_, s)| s.clone()));
    open.or_else(|| state.effect.beside.get(id)).ok_or_else(|| "This effect is no longer open.".into())
}

/// Frames from number `from` on, in the layout of `dl_effect::packet`. `camera`: where the page looks from now.
#[tauri::command(async)]
pub fn effect_frames(session: u32, from: u32, count: u32, camera: Option<Camera>, state: State<AppState>) -> Result<Response, String> {
    let session = self::session(&state, session)?;
    if let Some(from) = camera {
        session.look(from);
    }
    session.frames(from, count).map(Response::new)
}

/// What the page changes; the rest stays as it is.
#[derive(Deserialize)]
pub struct ChangeArg {
    /// Frames simulated a second.
    rate: Option<f32>,
    cast: Option<u32>,
    /// `cast` is a seed, not a play as the game deals it.
    seeded: bool,
    points: Option<Vec<Placed>>,
    off: Option<Vec<Off>>,
    /// Seconds into the effect to go on from, when that costs little.
    shown: Option<f64>,
}

/// Plays the effect with other settings from now on.
#[tauri::command(async)]
pub fn effect_change(session: u32, change: ChangeArg, state: State<AppState>) -> Result<Changed, String> {
    let ChangeArg { rate, cast, seeded, points, off, shown } = change;
    let cast = cast.map(|n| if seeded { Cast::Seeded(n) } else { Cast::Game(n) });
    self::session(&state, session)?.change(Change { rate, cast, points, off, shown })
}

/// Tells the effect to end at frame `at`, or not at all; returns the number its frames carry now.
#[tauri::command(async)]
pub fn effect_stop(session: u32, at: Option<u32>, how: Ending, state: State<AppState>) -> Result<u32, String> {
    self::session(&state, session)?.stop(at.map(|at| Stop { at, how }))
}

/// A texture, no side longer than `most`.
#[tauri::command(async)]
pub fn effect_texture(session: u32, index: usize, most: Option<u32>, state: State<AppState>) -> Result<Response, String> {
    self::session(&state, session)?.texture(index, most.unwrap_or(MOST_PIXELS)).map(Response::new)
}

/// A model that particles are drawn as, by its number in the effect's `models`.
#[tauri::command(async)]
pub fn effect_model(session: u32, model: usize, state: State<AppState>) -> Result<Response, String> {
    self::session(&state, session)?.model(model).map(Response::new)
}

/// How the hero of an effect stands, over and over; empty when nobody is there or moves.
#[tauri::command(async)]
pub fn effect_hero(session: u32, state: State<AppState>) -> Result<Response, String> {
    self::session(&state, session).map(|s| Response::new(s.hero()))
}

#[tauri::command]
pub fn effect_close(session: u32, state: State<AppState>) {
    held(&state.effect.session).take_if(|(id, _)| *id == session);
    held(&state.effect.still).take_if(|(id, _)| *id == session);
    state.effect.beside.close(session);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::Files;

    #[test]
    fn a_name_comes_from_the_first_text_that_has_it() {
        let f = Files::new();
        let put = |t: &str, tokens: &str| {
            let dir = f.0.join("resource/localization").join(t);
            std::fs::create_dir_all(&dir).unwrap();
            let text = format!("\"lang\"\n{{\n\"Language\" \"English\"\n\"Tokens\"\n{{\n{tokens}\n}}\n}}\n");
            std::fs::write(dir.join(format!("{t}_english.txt")), text).unwrap();
        };
        put("citadel_heroes", "\"Ability_Beam\" \"Beam\"\n\"upgrade_clip\" \"\"");
        put("citadel_gc_mod_names", "\"upgrade_clip\" \"Extended Magazine\"\n\"ability_beam\" \"Other\"");
        let names = english_names(&f.0);
        let of = |c: &str| names.get(c).map(String::as_str);
        assert_eq!((of("ability_beam"), of("upgrade_clip"), of("upgrade_gone")), (Some("Beam"), Some("Extended Magazine"), None));
    }

    #[test]
    fn a_folder_with_an_older_name_is_that_hero() {
        assert_eq!(["sumo", "digger", "archer", "haze"].map(renamed), ["dynamo", "krill", "orion", "haze"]);
    }

    #[test]
    fn a_hero_does_not_stand_in_for_a_creature() {
        let who = |stands_in: bool, fault: Option<&str>| OnHero {
            code: "haze".into(),
            model: String::new(),
            fault: fault.map(str::to_owned),
            stands_in,
            idles: true,
        };
        let of = |path: &str, hero: &OnHero| wrong_hero(path, None, Some(hero), true);
        let (picked, any) = (who(false, None), who(true, None));
        for creature in ["particles/npc/mother/mother_dot_body_glow.vpcf_c", "particles/generic/titan_invunerable_start.vpcf_c"] {
            assert_eq!([&picked, &any].map(|h| of(creature, h)), [Some(NO_HERO); 2]);
            assert_eq!(wrong_hero(creature, None, Some(&picked), false), None, "it takes no hero");
        }
        let own = "particles/abilities/sumo/sumo_charge_glow.vpcf_c";
        assert_eq!([&picked, &any, &who(false, Some("no model"))].map(|h| of(own, h)), [None, Some(STANDS_IN), None]);
    }

    #[test]
    fn without_a_mod_a_hero_comes_from_the_game() {
        let f = Files::new();
        let pak = f.0.join("game_dir.vpk");
        s2_vpk::write_vpk(&pak, &[("models/a.vmdl_c".into(), b"no model".to_vec())]).unwrap();
        let h = Harness::new();
        h.state().game.found_at(pak);
        let Reply::Err(e) = h.call("model_thumb_glb", json!({ "path": "models/a.vmdl_c" })) else { panic!("that is no model") };
        assert_ne!(e, json!("no VPK open"));
    }

    #[test]
    fn a_pack_of_the_same_size_and_time_is_told_from_the_one_before() {
        let dir = std::env::temp_dir().join(format!("df-effect-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (pak, next) = (dir.join("pak01_dir.vpk"), dir.join("next_dir.vpk"));
        let at = |p: &Path| super::stamp(&s2_vpk::VpkArchive::open(p).unwrap()).unwrap();
        s2_vpk::write_vpk(&pak, &[("a.txt".into(), b"one".to_vec())]).unwrap();
        let (before, was) = (at(&pak), std::fs::metadata(&pak).unwrap());
        assert!(at(&pak) == before);
        s2_vpk::write_vpk(&next, &[("a.txt".into(), b"two".to_vec())]).unwrap();
        std::fs::File::options().write(true).open(&next).unwrap().set_modified(was.modified().unwrap()).unwrap();
        std::fs::rename(&next, &pak).unwrap();
        let now = std::fs::metadata(&pak).unwrap();
        assert_eq!((now.len(), now.modified().unwrap()), (was.len(), was.modified().unwrap()));
        let after = at(&pak);
        assert!(after != before);
        std::fs::write(dir.join("pak01_000.vpk"), "a part").unwrap();
        assert!(at(&pak) != after);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
