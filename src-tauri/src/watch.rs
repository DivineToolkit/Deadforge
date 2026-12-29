//! Watching the opened file, and closing the app.

use s2_vpk::{Layers, VpkArchive};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use tauri::{Emitter, Manager, State};

use super::game::{vpk_signature, Game, Signature};
use super::{archive_changed, backups, held, is_same_file, stamp, AppState};

/// Reads the opened mod again from `path`, under its edits. False when another mod was opened meanwhile.
pub(crate) fn read_opened_again(state: &AppState, cur: &Arc<Layers>, path: &std::path::Path) -> Result<bool, String> {
    let top = state.game.opened(path).map_err(|e| e.to_string())?;
    let base = state.game.under(cur);
    {
        let mut g = held(&state.vpk);
        if !g.as_ref().is_some_and(|x| Arc::ptr_eq(x, cur)) {
            return Ok(false);
        }
        *g = Some(Arc::new(Layers::shared(top, base)));
        *held(&state.replaced) = None;
    }
    archive_changed(state);
    state.previews.clear();
    Ok(true)
}

/// Puts the game as it is on disk now under the opened mod, which stays as it is. False when another mod was opened meanwhile.
fn read_game_again(state: &AppState, cur: &Arc<Layers>) -> Option<bool> {
    let base = state.game.under(cur)?;
    {
        let mut g = held(&state.vpk);
        if !g.as_ref().is_some_and(|x| Arc::ptr_eq(x, cur)) {
            return Some(false);
        }
        *g = Some(Arc::new(Layers::shared(cur.top_arc().clone(), Some(base))));
    }
    archive_changed(state);
    state.previews.clear();
    Some(true)
}

/// A VPK on disk as the watcher last saw it.
#[derive(Default)]
struct Seen {
    /// The archive that is shown for it.
    of: Weak<VpkArchive>,
    last: Option<(PathBuf, Signature)>,
    pending: Option<Signature>,
}

impl Seen {
    /// How the file at `path`, shown as `of`, is now, when it was changed and its writer is done (same signature twice in a row).
    fn changed(&mut self, game: &Game, of: &Arc<VpkArchive>, path: &Path) -> Option<Signature> {
        let sig = vpk_signature(path)?;
        if self.of.as_ptr() != Arc::as_ptr(of) {
            self.of = Arc::downgrade(of);
            // It may have changed between being read and this look.
            if let Some(read) = game.as_read(of).filter(|_| of.dir_path() == path) {
                self.last = Some((path.to_path_buf(), read));
                self.pending = None;
            }
        }
        match &self.last {
            Some((p, s)) if p == path && *s == sig => return None,
            Some((p, _)) if p == path => {}
            _ => {
                self.last = Some((path.to_path_buf(), sig));
                self.pending = None;
                return None;
            }
        }
        if self.pending.as_ref() != Some(&sig) {
            self.pending = Some(sig);
            return None;
        }
        self.pending.take()
    }
}

/// The opened VPK, and the game under it.
#[derive(Default)]
pub(crate) struct Watch {
    opened: Seen,
    game: Seen,
}

impl Watch {
    /// One look at the files: when another program rewrote one, reads it again and returns its path.
    pub(crate) fn look(&mut self, state: &AppState) -> Option<PathBuf> {
        let Some(cur) = held(&state.vpk).clone() else {
            *self = Watch::default();
            return None;
        };
        self.look_at_opened(state, &cur).or_else(|| self.look_at_game(state, &cur))
    }

    fn look_at_game(&mut self, state: &AppState, cur: &Arc<Layers>) -> Option<PathBuf> {
        let base = cur.base_arc()?;
        let path = base.dir_path().to_path_buf();
        self.game.changed(&state.game, base, &path)?;
        let _one = held(&state.files);
        // Half-written: the next look.
        read_game_again(state, cur)?.then_some(path)
    }

    fn look_at_opened(&mut self, state: &AppState, cur: &Arc<Layers>) -> Option<PathBuf> {
        let path = backups::opened_path(state, cur);
        let sig = self.opened.changed(&state.game, cur.top_arc(), &path)?;
        // Our own pack of this mod: what is shown is the same.
        if held(&state.packed).iter().any(|(p, w)| w.mine && w.stamp == stamp(&path) && is_same_file(p, &path)) {
            self.opened.last = Some((path, sig));
            return None;
        }
        // Turned off or packed since: the next look.
        let _one = held(&state.files);
        if backups::opened_path(state, cur) != path || vpk_signature(&path).as_ref() != Some(&sig) {
            return None;
        }
        // Half-written: the next look.
        read_opened_again(state, cur, &path).ok()?.then_some(path)
    }
}

/// Watch the opened VPK and the game on disk and tell the windows when it was read again (the model viewer reloads itself).
pub(crate) fn watch_opened_vpk<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    let mut watch = Watch::default();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(800));
        if let Some(path) = watch.look(&app.state::<AppState>()) {
            let _ = app.emit("vpk-changed", path.to_string_lossy().to_string());
            let _ = app.emit_to("viewer", "textures-changed", ());
        }
    }
}

/// The page has changes it has not applied yet, or no longer has.
#[tauri::command]
pub(crate) fn page_pending(on: bool, state: State<AppState>) {
    state.page_pending.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Closing the main window now may lose work, also that of a change still running: the page then looks closer.
pub(crate) fn has_unsaved(state: &AppState) -> bool {
    held(&state.history.steps).dirty() || state.page_pending.load(std::sync::atomic::Ordering::Relaxed)
}

/// The page asked what to do with the changes: end the app.
#[tauri::command]
pub(crate) fn quit<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    app.exit(0);
}
