//! Watching the opened file, and closing the app.

use s2_vpk::Layers;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

use super::game::{vpk_signature, Signature};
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

/// The opened VPK on disk as the watcher last saw it.
#[derive(Default)]
pub(crate) struct Watch {
    pub(crate) last: Option<(std::path::PathBuf, Signature)>,
    pending: Option<Signature>,
}

impl Watch {
    /// One look at the opened file: when another program rewrote it, reads it again and returns its path.
    pub(crate) fn look(&mut self, state: &AppState) -> Option<std::path::PathBuf> {
        let Some(cur) = held(&state.vpk).clone() else {
            self.last = None;
            return None;
        };
        let path = backups::opened_path(state, &cur);
        let sig = vpk_signature(&path)?;
        match &self.last {
            Some((p, s)) if *p == path && *s == sig => return None,
            Some((p, _)) if *p == path => {}
            _ => {
                self.last = Some((path, sig));
                self.pending = None;
                return None;
            }
        }
        // Changed: wait until the writer is done (same signature twice in a row).
        if self.pending.as_ref() != Some(&sig) {
            self.pending = Some(sig);
            return None;
        }
        self.pending = None;
        // Our own pack of this mod: what is shown is the same.
        if held(&state.packed).iter().any(|(p, w)| w.mine && w.stamp == stamp(&path) && is_same_file(p, &path)) {
            self.last = Some((path, sig));
            return None;
        }
        // Turned off or packed since: the next look.
        let _one = held(&state.files);
        if backups::opened_path(state, &cur) != path || vpk_signature(&path).as_ref() != Some(&sig) {
            return None;
        }
        // Half-written: the next look.
        let read = read_opened_again(state, &cur, &path).ok()?;
        self.last = read.then(|| (path.clone(), sig));
        read.then_some(path)
    }
}

/// Watch the opened VPK on disk and tell the windows when it was read again (the model viewer reloads itself).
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
