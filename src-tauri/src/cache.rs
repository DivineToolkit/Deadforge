//! The cache of the whole game's pictures and models (see `dl_preview::cache`), as the page uses it.

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;

use dl_preview::cache::{CacheInfo, CacheMode, Ended, Filling, Host};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::error::AppError;
use super::jobs::{run_blocking, Job, Jobs, Progress};
use super::{extra, AppState};

pub use dl_preview::cache::{fnv, opaque, PicMeta};

pub struct Cache(Arc<dl_preview::cache::Cache>);

impl Default for Cache {
    fn default() -> Self {
        let host = Host { settings: || home("APPDATA"), folder: || home("LOCALAPPDATA"), color_texture: super::material_color_texture };
        Cache(Arc::new(dl_preview::cache::Cache::new(host)))
    }
}

impl Deref for Cache {
    type Target = Arc<dl_preview::cache::Cache>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Where the settings and the cache are. `DEADFORGE_CACHE` moves both (for tests).
fn home(var: &str) -> PathBuf {
    moved_to(std::env::var_os("DEADFORGE_CACHE")).unwrap_or_else(|| super::app_folder(var))
}

fn moved_to(var: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let p = var.map(PathBuf::from);
    // Only one inside its sandbox counts for a test, not that of the shell it runs in.
    #[cfg(test)]
    let p = p.filter(|p| super::held(&super::seams::HOME).as_ref().is_some_and(|h| p.starts_with(h)));
    p
}

fn info(c: &Cache) -> CacheInfo {
    c.info(extra::game_pak().is_some())
}

/// Runs `f` with the cache, off the threads that answer the page.
async fn with<R: Runtime, T: Send + 'static>(app: AppHandle<R>, f: impl FnOnce(&AppState) -> Result<T, AppError> + Send + 'static) -> Result<T, AppError> {
    run_blocking(move || f(&app.state::<AppState>())).await
}

#[tauri::command]
pub async fn cache_info<R: Runtime>(app: AppHandle<R>) -> Result<CacheInfo, AppError> {
    with(app, |state| Ok(info(&state.cache))).await
}

/// Choose what to keep (nothing = as chosen before) and make what is
/// missing in the background, as a `cache` job. `launch`: nobody asked, so what the user paused stays so.
/// Sends `game-cache` with a [`CacheInfo`] as it goes.
#[tauri::command]
pub async fn cache_start<R: Runtime>(app: AppHandle<R>, mode: Option<CacheMode>, launch: Option<bool>) -> Result<CacheInfo, AppError> {
    let page = app.clone();
    with(app, move |state| {
        if let Some(m) = mode {
            state.cache.choose(m)?;
        }
        let open = || {
            let pak = extra::game_pak().ok_or("Deadlock was not found on this computer")?;
            state.game.alone(&pak).map_err(|e| AppError::refused(format!("{}: {e}", pak.display())).because(format_args!("{e:?}")))
        };
        if launch == Some(true) && state.cache.is_paused() {
            state.cache.count(&open()?);
            return Ok(info(&state.cache));
        }
        let filling = state.cache.start(open)?;
        let now = info(&state.cache);
        if let Some(filling) = filling {
            let bar = page.clone();
            let job = page.state::<Jobs>().start("cache", move |e| drop(bar.emit("job", e)));
            std::thread::spawn(move || fill(&page, filling, job));
        }
        Ok(now)
    })
    .await
}

fn fill<R: Runtime>(app: &AppHandle<R>, filling: Filling, job: Job) {
    let state = app.state::<AppState>();
    let tell = || drop(app.emit("game-cache", info(&state.cache)));
    let ended = filling.run(&|done, total| {
        tell();
        job.step(done, total, "")
    });
    job.end(&match ended {
        Ended::Done => Ok(()),
        Ended::Stopped => Err(AppError::cancelled()),
        Ended::Failed(e) => {
            let e = AppError::internal(e);
            // It goes to no page, which would log it.
            e.log();
            Err(e)
        }
    });
    tell();
}

/// Pause, also over a restart. What is done stays; it goes on from there when asked.
#[tauri::command]
pub async fn cache_stop<R: Runtime>(app: AppHandle<R>) -> Result<CacheInfo, AppError> {
    with(app, |state| {
        state.cache.pause()?;
        Ok(info(&state.cache))
    })
    .await
}

/// Delete everything kept, and don't make it again until asked.
#[tauri::command]
pub async fn cache_delete<R: Runtime>(app: AppHandle<R>) -> Result<CacheInfo, AppError> {
    with(app, |state| {
        state.cache.delete()?;
        Ok(info(&state.cache))
    })
    .await
}

/// Keep it in another folder (nothing = the usual place). What was in the old one is deleted.
#[tauri::command]
pub async fn cache_folder<R: Runtime>(app: AppHandle<R>, folder: Option<PathBuf>) -> Result<CacheInfo, AppError> {
    with(app, move |state| {
        state.cache.move_to(folder.as_deref())?;
        Ok(info(&state.cache))
    })
    .await
}

/// The next model the window should draw: `u32 LE length`, its path, then its mesh. Empty when
/// there is none waiting.
#[tauri::command]
pub async fn cache_model_next<R: Runtime>(app: AppHandle<R>) -> Result<Response, AppError> {
    with(app, |state| {
        let Some(m) = state.cache.next_to_draw() else { return Ok(Response::new(vec![])) };
        let mut out = (m.path.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(m.path.as_bytes());
        out.extend_from_slice(&m.glb);
        Ok(Response::new(out))
    })
    .await
}

/// Keep the picture the window drew of `path` (a data URL; empty when it has nothing to show).
#[tauri::command]
pub async fn cache_model_put<R: Runtime>(app: AppHandle<R>, path: String, picture: String) -> Result<(), AppError> {
    with(app, move |state| {
        state.cache.put_drawing(&path, &picture);
        Ok(())
    })
    .await
}

/// The kept picture of a model (a data URL, empty when it has nothing to show), if there is one.
#[tauri::command]
pub async fn model_thumb_kept<R: Runtime>(app: AppHandle<R>, path: String) -> Result<Option<String>, AppError> {
    with(app, move |state| {
        // Without an open mod there is none.
        let Ok(v) = super::view(state) else { return Ok(None) };
        Ok(state.cache.drawing(&path, v.layers(), &|p| super::edited(&v, p)))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_ignores_the_cache_folder_of_the_shell() {
        assert_eq!(moved_to(Some("C:/Users/me/AppData/Local/Deadforge".into())), None);
    }
}
