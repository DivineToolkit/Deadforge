//! The Effects page: the list of effects and the one that plays. `dl-effect` does the work.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use dl_effect::{Cast, Change, Effect, EffectInfo, Files, Session, Tables};
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::State;

use super::{extra, held, view_of, AppState, Edits, View};

/// Where `particles.dll` is below the folder `game`.
const LIBRARY: &str = "bin/win64/particles.dll";

#[derive(Default)]
pub struct Playing {
    /// One effect at a time: opening another ends this one.
    session: Mutex<Option<(u32, Arc<Session>)>>,
    count: AtomicU32,
    /// The game alone, while no VPK is open.
    game: Mutex<Option<Arc<Layers>>>,
    /// The random numbers and the file they were read from.
    tables: Mutex<Option<(Stamp, Tables)>>,
}

type Stamp = (PathBuf, u64, Option<SystemTime>);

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
        self.view.current(path).map(Vec::from).map_err(|e| e.to_string())
    }

    fn has(&self, path: &str) -> bool {
        self.view.contains(path) || self.core.as_ref().is_some_and(|c| c.get(path).is_some())
    }
}

/// The open mod over the game; the game alone when no VPK is open.
fn layers(state: &AppState) -> Result<(Arc<Layers>, Edits), String> {
    if let Some(l) = held(&state.vpk).clone() {
        return Ok((l, state.edits()));
    }
    let mut game = held(&state.effect.game);
    if let Some(l) = game.as_ref() {
        return Ok((l.clone(), Edits::default()));
    }
    let path = extra::game_pak().ok_or("Deadlock was not found on this computer. Open a mod or the game's pak01_dir.vpk first.")?;
    let v = VpkArchive::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let l = Arc::new(Layers::new(v, None));
    *game = Some(l.clone());
    Ok((l, Edits::default()))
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
    let meta = std::fs::metadata(&path).map_err(read)?;
    let stamp = (path.clone(), meta.len(), meta.modified().ok());
    let mut kept = held(&state.effect.tables);
    if let Some((_, t)) = kept.as_ref().filter(|(s, _)| *s == stamp) {
        return Ok(t.clone());
    }
    let t = Tables::from_game(&std::fs::read(&path).map_err(read)?).map_err(|e| format!("{}: {e}", path.display()))?;
    *kept = Some((stamp, t.clone()));
    Ok(t)
}

#[derive(Serialize)]
pub struct EffectList {
    mod_files: Vec<String>,
    game_files: Vec<String>,
}

/// Every effect of the open mod and of the game, each once, by path.
#[tauri::command(async)]
pub fn effect_list(state: State<AppState>) -> Result<EffectList, String> {
    let (layers, _) = layers(&state)?;
    let mut list = EffectList { mod_files: Vec::new(), game_files: Vec::new() };
    for (origin, e) in layers.entries().filter(|(_, e)| e.extension() == "vpcf_c") {
        let own = matches!(origin, s2_vpk::Origin::Mod) && !layers.opened_game();
        if own { &mut list.mod_files } else { &mut list.game_files }.push(e.path().to_owned());
    }
    list.mod_files.sort_unstable();
    list.game_files.sort_unstable();
    Ok(list)
}

#[derive(Serialize)]
pub struct Opened {
    /// `None` when it does not play for want of the game's random numbers.
    session: Option<u32>,
    #[serde(flatten)]
    info: EffectInfo,
}

/// Opens an effect and starts it. `inexact`: play with other random numbers when the game's are not found.
#[tauri::command(async)]
pub fn effect_open(path: String, inexact: bool, state: State<AppState>) -> Result<Opened, String> {
    let playing = &state.effect;
    let id = playing.count.fetch_add(1, Ordering::Relaxed) + 1;
    held(&playing.session).take();
    let (layers, edits) = layers(&state)?;
    let game = game_dir(&layers);
    let (tables, why) = match tables(&state, game.as_deref()) {
        Ok(t) => (Some(t), None),
        Err(e) => (inexact.then(Tables::stand_in), Some(e)),
    };
    let core = game.and_then(|g| VpkArchive::open(g.join("core").join("pak01_dir.vpk")).ok());
    let mut effect = Effect::open(&path, Arc::new(Now { view: view_of(layers, &edits), core }), tables, why)?;
    let started = effect.play()?;
    let mut open = held(&playing.session);
    // A later click wins, whichever is ready first.
    if playing.count.load(Ordering::Relaxed) != id {
        return Err("Another effect was opened.".into());
    }
    *open = started.map(|s| (id, Arc::new(s)));
    Ok(Opened { session: open.as_ref().map(|_| id), info: effect.info })
}

fn session(state: &AppState, id: u32) -> Result<Arc<Session>, String> {
    let open = held(&state.effect.session);
    open.as_ref().filter(|(i, _)| *i == id).map(|(_, s)| s.clone()).ok_or_else(|| "This effect is no longer open.".into())
}

/// Frames from number `from` on, in the layout of `dl_effect::packet`.
#[tauri::command(async)]
pub fn effect_frames(session: u32, from: u32, count: u32, state: State<AppState>) -> Result<Response, String> {
    self::session(&state, session)?.frames(from, count).map(Response::new)
}

/// Starts the effect over at `rate` frames a second or as cast `cast`, `seeded` or as the game plays it; returns the
/// number its frames carry now.
#[tauri::command(async)]
pub fn effect_change(session: u32, rate: Option<f32>, cast: Option<u32>, seeded: bool, state: State<AppState>) -> Result<u32, String> {
    let cast = cast.map(|n| if seeded { Cast::Seeded(n) } else { Cast::Game(n) });
    self::session(&state, session)?.change(Change { rate, cast })
}

#[tauri::command(async)]
pub fn effect_texture(session: u32, index: usize, state: State<AppState>) -> Result<Response, String> {
    self::session(&state, session)?.texture(index).map(Response::new)
}

#[tauri::command]
pub fn effect_close(session: u32, state: State<AppState>) {
    held(&state.effect.session).take_if(|(id, _)| *id == session);
}
