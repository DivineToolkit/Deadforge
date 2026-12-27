//! Models as the pages and the viewer window show them.

use dl_preview::ModelSession;
use dl_workspace::View;
use std::sync::Arc;
use tauri::{Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use super::{clips_of_model, edited, extra, held, view, AppState, VpkResolver};

fn open_session(state: &State<AppState>) -> Result<Arc<Prepared>, String> {
    held(&state.viewer).model.clone().ok_or_else(|| "no model open".to_string())
}

/// A model decoded and drawn ahead of time.
pub(crate) struct Prepared {
    pub(crate) path: String,
    /// Opened when an animation is asked for, if the rest came from the disk cache.
    pub(crate) session: std::sync::OnceLock<Arc<ModelSession>>,
    pub(crate) summary: dl_preview::SessionSummary,
    pub(crate) glb: Vec<u8>,
}

impl Prepared {
    pub(crate) fn session(&self, state: &State<AppState>) -> Result<Arc<ModelSession>, String> {
        if let Some(s) = self.session.get() {
            return Ok(s.clone());
        }
        let v = view(state)?;
        let bytes = v.current(&self.path).map_err(|e| e.to_string())?;
        let clips = clips_of_model(state, v.layers(), &self.path);
        let mut s = ModelSession::open(&bytes, &self.path, &VpkResolver(v)).map_err(|e| e.to_string())?;
        s.add_clips(&clips);
        Ok(self.session.get_or_init(|| Arc::new(s)).clone())
    }
}

/// Decode a model and build its textured mesh, keeping the result for the viewer.
pub(crate) fn prepare(state: &State<AppState>, path: &str) -> Result<Arc<Prepared>, String> {
    state.previews.once(path, || {
        let v = view(state)?;
        let kept = state.cache.model(path, v.layers(), &|p| edited(&v, p));
        let clips = clips_of_model(state, v.layers(), path);
        if let Some((mut summary, glb)) = kept {
            summary.add_clips(path, &clips);
            return Ok(Arc::new(Prepared { path: path.to_string(), session: Default::default(), summary, glb }));
        }
        let bytes = v.current(path).map_err(|e| e.to_string())?;
        let src = VpkResolver(v);
        let mut session = ModelSession::open(&bytes, path, &src).map_err(|e| e.to_string())?;
        session.add_clips(&clips);
        let summary = session.summary(&src);
        let glb = session.glb(&src, 1024).map_err(|e| e.to_string())?;
        Ok(Arc::new(Prepared { path: path.to_string(), session: Arc::new(session).into(), summary, glb }))
    })
}

/// A model's details for an inline preview (built once, shared with the viewer window).
#[tauri::command(async)]
pub(crate) fn model_preview(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    Ok(prepare(&state, &path)?.summary.clone())
}

/// The textured mesh of `path` (bind pose) for an inline preview.
#[tauri::command(async)]
pub(crate) fn model_preview_glb(path: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(prepare(&state, &path)?.glb.clone()))
}

/// Build a model in the background so the viewer can show it at once later. Also gets the
/// (hidden) viewer window ready, so opening it doesn't wait for a new window either.
#[tauri::command(async)]
pub(crate) fn model_prepare<R: tauri::Runtime>(app: tauri::AppHandle<R>, path: String, state: State<AppState>) {
    ensure_viewer_window(&app, false);
    let _ = prepare(&state, &path);
}

/// Open a model for the viewer window: decode it and list its clips and materials.
#[tauri::command(async)]
pub(crate) fn model_open(path: String, state: State<AppState>) -> Result<dl_preview::SessionSummary, String> {
    let p = prepare(&state, &path)?;
    held(&state.viewer).model = Some(p.clone());
    Ok(p.summary.clone())
}

/// The open model's textured mesh in bind pose, as raw `.glb` bytes.
#[tauri::command(async)]
pub(crate) fn model_glb(state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let target = held(&state.viewer).target.clone().ok_or("no model open")?;
    let p = prepare(&state, &target)?;
    Ok(tauri::ipc::Response::new(p.glb.clone()))
}

/// One clip of the open model. Reply layout: `u32 LE json_len`, clip info as JSON,
/// then a skeleton-only `.glb` holding just that animation.
#[tauri::command(async)]
pub(crate) fn model_clip_glb(index: usize, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let (v, session) = (view(&state)?, open_session(&state)?.session(&state)?);
    clip_reply(session.clip_glb(index, &VpkResolver(v)).map_err(|e| e.to_string())?)
}

/// The clip the hero select shows `path` in, laid out like `model_clip_glb`; empty when there is none.
/// `game`: the model as the extractor opened it, not the mod's.
#[tauri::command(async)]
pub(crate) fn model_opening_glb(path: String, game: bool, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    let (v, session) = if game {
        let v = View::new(extra::extractor(&state)?);
        let bytes = v.current(&path).map_err(|e| e.to_string())?;
        let mut s = ModelSession::open(&bytes, &path, &VpkResolver(v.clone())).map_err(|e| e.to_string())?;
        s.add_clips(&s.opening().map(|o| o.file).into_iter().collect::<Vec<_>>());
        (v, Arc::new(s))
    } else {
        let p = prepare(&state, &path)?;
        if p.summary.opening.as_ref().is_none_or(|o| o.index.is_none()) {
            return Ok(tauri::ipc::Response::new(Vec::new()));
        }
        (view(&state)?, p.session(&state)?)
    };
    let Some((looping, index)) = session.opening().and_then(|o| Some((o.looping, o.index?))) else {
        return Ok(tauri::ipc::Response::new(Vec::new()));
    };
    let mut clip = session.clip_glb(index, &VpkResolver(v)).map_err(|e| e.to_string())?;
    clip.info.looping = Some(looping);
    clip_reply(clip)
}

fn clip_reply(clip: dl_preview::ClipGlb) -> Result<tauri::ipc::Response, String> {
    let json = serde_json::to_vec(&clip.info).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(4 + json.len() + clip.glb.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&clip.glb);
    Ok(tauri::ipc::Response::new(out))
}

/// Show a model in the viewer window, creating the window the first time.
/// `async` because creating a window from a sync command can deadlock on Windows.
#[tauri::command(async)]
pub(crate) fn open_viewer_window<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    path: String,
    clip: Option<String>,
    state: State<AppState>,
) -> Result<(), String> {
    let has_clip = clip.is_some();
    let same = {
        let mut v = held(&state.viewer);
        v.clip = clip;
        v.target.replace(path.clone()).as_ref() == Some(&path)
    };
    if let Some(w) = app.get_webview_window("viewer") {
        if same {
            // Same model already loaded: just show it (and play the clip, if one was asked).
            if has_clip {
                app.emit_to("viewer", "viewer-play", ()).map_err(|e| e.to_string())?;
            }
        } else {
            app.emit_to("viewer", "viewer-open", path).map_err(|e| e.to_string())?;
        }
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    } else {
        ensure_viewer_window(&app, true);
    }
    Ok(())
}

/// Create the viewer window if it isn't there yet (`visible` false keeps it hidden, ready).
fn ensure_viewer_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>, visible: bool) {
    if app.get_webview_window("viewer").is_some() {
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "viewer", WebviewUrl::App("index.html".into()))
        .title("Deadforge - Model Viewer")
        .inner_size(1360.0, 860.0)
        .min_inner_size(900.0, 560.0)
        .visible(visible)
        .disable_drag_drop_handler() // same as the main window: the page handles drops
        .build();
}

/// The clip the viewer should play now (asked from the Animations page), taken once.
#[tauri::command]
pub(crate) fn viewer_take_clip(state: State<AppState>) -> Option<String> {
    held(&state.viewer).clip.take()
}

/// The model the viewer window should show right now, if any.
#[tauri::command]
pub(crate) fn viewer_target(state: State<AppState>) -> Option<String> {
    held(&state.viewer).target.clone()
}
