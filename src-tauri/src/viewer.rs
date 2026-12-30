//! Models as the pages and the viewer window show them.

use dl_preview::{ClipGlb, ModelSession, SessionSummary};
use dl_workspace::View;
use std::sync::{Arc, OnceLock};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindowBuilder};

use super::error::AppError;
use super::jobs::run_blocking;
use super::{clips_of_model, edited, extra, held, view, AppState, VpkResolver};

/// A model decoded and drawn ahead of time.
pub(crate) struct Prepared {
    pub(crate) path: String,
    /// Opened when an animation is asked for, if the rest came from the disk cache.
    pub(crate) session: OnceLock<Arc<ModelSession>>,
    pub(crate) summary: SessionSummary,
    pub(crate) glb: Vec<u8>,
}

impl Prepared {
    pub(crate) fn session(&self, state: &State<AppState>) -> Result<Arc<ModelSession>, AppError> {
        if let Some(s) = self.session.get() {
            return Ok(s.clone());
        }
        let v = view(state)?;
        let clips = clips_of_model(state, v.layers(), &self.path);
        let (s, _) = decode(v, &self.path, &clips)?;
        Ok(self.session.get_or_init(|| Arc::new(s)).clone())
    }
}

/// The model at `path` as `v` has it, playing `clips` too, and the files to draw it with.
fn decode(v: View, path: &str, clips: &[String]) -> Result<(ModelSession, VpkResolver), AppError> {
    let bytes = v.current(path)?;
    let files = VpkResolver(v);
    let mut session = ModelSession::open(&bytes, path, &files)?;
    session.add_clips(clips);
    Ok((session, files))
}

/// Decode a model and build its textured mesh, keeping the result for the viewer.
pub(crate) fn prepare(state: &State<AppState>, path: &str) -> Result<Arc<Prepared>, AppError> {
    Ok(state.previews.once(path, || build(state, path).map(Arc::new).map_err(String::from))?)
}

fn build(state: &State<AppState>, path: &str) -> Result<Prepared, AppError> {
    let v = view(state)?;
    let kept = state.cache.model(path, v.layers(), &|p| edited(&v, p));
    let clips = clips_of_model(state, v.layers(), path);
    if let Some((mut summary, glb)) = kept {
        summary.add_clips(path, &clips);
        return Ok(Prepared { path: path.to_string(), session: OnceLock::new(), summary, glb });
    }
    let (session, files) = decode(v, path, &clips)?;
    let summary = session.summary(&files);
    let glb = session.glb(&files, 1024)?;
    Ok(Prepared { path: path.to_string(), session: Arc::new(session).into(), summary, glb })
}

/// A model's details for an inline preview (built once, shared with the viewer window).
#[tauri::command]
pub(crate) async fn model_preview<R: Runtime>(app: AppHandle<R>, path: String) -> Result<SessionSummary, AppError> {
    run_blocking(move || prepare(&app.state(), &path).map(|p| p.summary.clone())).await
}

/// The textured mesh of `path` (bind pose) for an inline preview.
#[tauri::command]
pub(crate) async fn model_preview_glb<R: Runtime>(app: AppHandle<R>, path: String) -> Result<Response, AppError> {
    run_blocking(move || prepare(&app.state(), &path).map(|p| Response::new(p.glb.clone()))).await
}

/// Build a model in the background so the viewer can show it at once later. Also gets the
/// (hidden) viewer window ready, so opening it doesn't wait for a new window either.
#[tauri::command]
pub(crate) async fn model_prepare<R: Runtime>(app: AppHandle<R>, path: String) {
    let work = move || {
        ensure_viewer_window(&app, false);
        prepare(&app.state(), &path).map(drop)
    };
    // A model that cannot be built says so when it is opened.
    let _ = run_blocking(work).await;
}

/// Open a model for the viewer window: decode it and list its clips and materials.
#[tauri::command]
pub(crate) async fn model_open<R: Runtime>(app: AppHandle<R>, path: String) -> Result<SessionSummary, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let p = prepare(&state, &path)?;
        held(&state.viewer).model = Some(p.clone());
        Ok::<_, AppError>(p.summary.clone())
    })
    .await
}

/// The open model's textured mesh in bind pose, as raw `.glb` bytes.
#[tauri::command]
pub(crate) async fn model_glb<R: Runtime>(app: AppHandle<R>) -> Result<Response, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let target = held(&state.viewer).target.clone().ok_or("no model open")?;
        Ok::<_, AppError>(Response::new(prepare(&state, &target)?.glb.clone()))
    })
    .await
}

/// One clip of the open model. Reply layout: `u32 LE json_len`, clip info as JSON,
/// then a skeleton-only `.glb` holding just that animation.
#[tauri::command]
pub(crate) async fn model_clip_glb<R: Runtime>(app: AppHandle<R>, index: usize) -> Result<Response, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let v = view(&state)?;
        let model = held(&state.viewer).model.clone().ok_or("no model open")?;
        clip_reply(&model.session(&state)?.clip_glb(index, &VpkResolver(v))?)
    })
    .await
}

/// The clip the hero select shows `path` in, laid out like `model_clip_glb`; empty when there is none.
/// `game`: the model as the extractor opened it, not the mod's.
#[tauri::command]
pub(crate) async fn model_opening_glb<R: Runtime>(app: AppHandle<R>, path: String, game: bool) -> Result<Response, AppError> {
    run_blocking(move || match opening_clip(&app.state(), &path, game)? {
        Some(clip) => clip_reply(&clip),
        None => Ok(Response::new(Vec::new())),
    })
    .await
}

fn opening_clip(state: &State<AppState>, path: &str, game: bool) -> Result<Option<ClipGlb>, AppError> {
    let (session, files) = if game {
        let (mut s, files) = decode(View::new(extra::extractor(state)?), path, &[])?;
        s.add_clips(&s.opening().map(|o| o.file).into_iter().collect::<Vec<_>>());
        (Arc::new(s), files)
    } else {
        let p = prepare(state, path)?;
        if p.summary.opening.as_ref().is_none_or(|o| o.index.is_none()) {
            return Ok(None);
        }
        let v = view(state)?;
        (p.session(state)?, VpkResolver(v))
    };
    let Some((looping, index)) = session.opening().and_then(|o| Some((o.looping, o.index?))) else { return Ok(None) };
    let mut clip = session.clip_glb(index, &files)?;
    clip.info.looping = Some(looping);
    Ok(Some(clip))
}

/// A clip as the pages get it, laid out as `model_clip_glb` says.
pub(crate) fn clip_reply(clip: &ClipGlb) -> Result<Response, AppError> {
    let json = serde_json::to_vec(&clip.info).map_err(|e| AppError::internal(e.to_string()))?;
    let mut out = Vec::with_capacity(4 + json.len() + clip.glb.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&clip.glb);
    Ok(Response::new(out))
}

/// Show a model in the viewer window, creating the window the first time.
/// `async` because creating a window from a sync command can deadlock on Windows.
#[tauri::command]
pub(crate) async fn open_viewer_window<R: Runtime>(app: AppHandle<R>, path: String, clip: Option<String>) -> Result<(), AppError> {
    run_blocking(move || show(&app, path, clip).map_err(|e| AppError::internal(e.to_string()))).await
}

fn show<R: Runtime>(app: &AppHandle<R>, path: String, clip: Option<String>) -> tauri::Result<()> {
    let has_clip = clip.is_some();
    let same = {
        let state = app.state::<AppState>();
        let mut v = held(&state.viewer);
        v.clip = clip;
        v.target.replace(path.clone()).as_ref() == Some(&path)
    };
    if let Some(w) = app.get_webview_window("viewer") {
        if same {
            // Same model already loaded: just show it (and play the clip, if one was asked).
            if has_clip {
                app.emit_to("viewer", "viewer-play", ())?;
            }
        } else {
            app.emit_to("viewer", "viewer-open", path)?;
        }
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    } else {
        ensure_viewer_window(app, true);
    }
    Ok(())
}

/// Create the viewer window if it isn't there yet (`visible` false keeps it hidden, ready).
fn ensure_viewer_window<R: Runtime>(app: &AppHandle<R>, visible: bool) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_golden::harness::{Harness, Reply};
    use crate::creator_tests::{error, open, Files};
    use serde_json::json;

    const HAT: &str = "models/hat.vmdl_c";

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        f.game(vec![(HAT.into(), b"no model".to_vec())]);
        let h = Harness::new();
        let of_a_model = ["model_preview", "model_preview_glb", "model_open", "model_opening_glb"];
        let fails = |cmd: &str, path: &str| error(h.call(cmd, json!({ "path": path, "game": false })));
        for cmd in of_a_model {
            assert_eq!(fails(cmd, HAT), "no VPK open", "{cmd}");
        }
        assert_eq!(error(h.call("model_clip_glb", json!({ "index": 0 }))), "no VPK open");
        assert_eq!(error(h.call("model_opening_glb", json!({ "path": HAT, "game": true }))), "the game files are not open");
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        assert_eq!(error(h.call("model_clip_glb", json!({ "index": 0 }))), "no model open");
        assert_eq!(error(h.call("model_glb", json!({}))), "no model open");
        // The extractor's way to a model asks no cache on disk.
        h.call("extractor_open", json!({ "path": f.game_vpk() })).ok();
        let v = View::new(extra::extractor(&h.state()).unwrap());
        let gone = crate::error::vpk_words(&v.current("models/none.vmdl_c").unwrap_err());
        let broken = ModelSession::open(b"no model", HAT, &VpkResolver(v)).err().unwrap().to_string();
        for (path, why) in [("models/none.vmdl_c", gone), (HAT, broken)] {
            assert_eq!(error(h.call("model_opening_glb", json!({ "path": path, "game": true }))), why);
        }
        assert!(held(&h.state().viewer).model.is_none());
    }

    #[test]
    fn a_model_built_before_is_the_one_every_page_gets() {
        let f = Files::new();
        let h = Harness::new();
        open(&h, &f, &f.a_mod("one_dir.vpk"));
        let none = json!({ "vertices": 0, "triangles": 0, "bones": 0, "materials": 0, "clips": 0 });
        let summary: SessionSummary = serde_json::from_value(json!({ "stats": none, "clips": [], "materials": [], "constraints": [] })).unwrap();
        let shown = serde_json::to_value(&summary).unwrap();
        let built = Prepared { path: HAT.into(), session: OnceLock::new(), summary, glb: vec![1, 2, 3] };
        h.state().previews.once(HAT, || Ok(built.into())).unwrap();
        assert_eq!(h.call("model_preview", json!({ "path": HAT })).ok(), &shown);
        assert_eq!(h.call("model_preview_glb", json!({ "path": HAT })).raw(), [1, 2, 3]);
        assert_eq!(h.call("model_opening_glb", json!({ "path": HAT, "game": false })), Reply::Raw(vec![]), "it has no opening clip");
        assert!(held(&h.state().viewer).model.is_none(), "a preview is not the viewer's model");
        assert_eq!(h.call("model_open", json!({ "path": HAT })).ok(), &shown);
        assert_eq!(held(&h.state().viewer).model.as_ref().unwrap().path, HAT);
        h.show_in_viewer(HAT, None);
        assert_eq!(h.call("model_glb", json!({})).raw(), [1, 2, 3]);
    }

    #[test]
    fn a_clip_is_its_length_its_info_and_its_bytes() {
        let info = json!({ "index": 2, "name": "run", "kind": "loose", "frames": 3, "fps": 30.0, "duration": 0.5, "looping": true, "additive": false });
        let clip = ClipGlb { glb: vec![7, 8], info: serde_json::from_value(info.clone()).unwrap() };
        let tauri::ipc::InvokeResponseBody::Raw(b) = tauri::ipc::IpcResponse::body(clip_reply(&clip).unwrap()).unwrap() else { panic!("not bytes") };
        let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&b[4..4 + n]).unwrap(), info);
        assert_eq!(b[4 + n..], [7, 8]);
    }
}
