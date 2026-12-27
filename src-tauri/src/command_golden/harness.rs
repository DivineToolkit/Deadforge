//! The real app on Tauri's mock runtime, driven by command name with the page's payloads.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use tauri::{Listener, WebviewWindow};

/// Every event the backend sends.
const EVENTS: [&str; 9] =
    ["effect-index", "game-cache", "vpk-changed", "mod-moved", "extract-progress", "viewer-open", "viewer-play", "textures-changed", "close-asked"];

/// Commands that start a program or a window: never called by a recording.
const REFUSED: [&str; 6] = ["start_game", "open_kofi", "open_link", "library_reveal", "open_viewer_window", "quit"];

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Json(Value),
    Raw(Vec<u8>),
    Err(Value),
}

impl Reply {
    /// The JSON reply; panics on an error or a binary reply.
    pub fn ok(&self) -> &Value {
        match self {
            Reply::Json(v) => v,
            other => panic!("expected a JSON reply, got {other:?}"),
        }
    }

    /// The binary reply; panics on any other.
    pub fn raw(&self) -> &[u8] {
        match self {
            Reply::Raw(b) => b,
            other => panic!("expected bytes, got {other:?}"),
        }
    }
}

pub struct Harness {
    _app: tauri::App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Harness {
    /// The app as `main` builds it, on the mock runtime, with a `main` window.
    pub fn new() -> Harness {
        let app = crate::app(mock_builder()).build(mock_context(noop_assets())).unwrap();
        let window = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        for name in EVENTS {
            let sink = events.clone();
            app.listen_any(name, move |e| {
                let payload = serde_json::from_str(e.payload()).unwrap_or(Value::Null);
                sink.lock().unwrap().push((name.to_string(), payload));
            });
        }
        Harness { _app: app, window, events }
    }

    /// One IPC call, as `invoke(cmd, args)` sends it.
    pub fn call(&self, cmd: &str, args: Value) -> Reply {
        reply(invoke(&self.window, cmd, InvokeBody::Json(args), &[]))
    }

    /// One IPC call with raw bytes and headers, as `invoke(cmd, bytes, { headers })` sends it.
    pub fn call_bytes(&self, cmd: &str, body: Vec<u8>, headers: &[(&str, &str)]) -> Reply {
        reply(invoke(&self.window, cmd, InvokeBody::Raw(body), headers))
    }

    /// Events sent since the last call to this.
    pub fn take_events(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    /// The size of the reply as the page receives it: JSON text, or the bytes.
    pub fn reply_len(&self, cmd: &str, args: Value) -> usize {
        match invoke(&self.window, cmd, InvokeBody::Json(args), &[]) {
            Ok(InvokeResponseBody::Json(s)) => s.len(),
            Ok(InvokeResponseBody::Raw(b)) => b.len(),
            Err(e) => panic!("{cmd}: {e}"),
        }
    }

    /// The picture at `url` as a data URL, or why there is none; nothing when `url` is not a picture's.
    pub fn picture(&self, url: &str) -> Option<String> {
        let r = crate::images::is_url(url).then(|| crate::images::answer(&self.state(), url))?;
        Some(if r.status().is_success() { crate::images::data_url(r.body()) } else { format!("no picture: {}", String::from_utf8_lossy(r.body())) })
    }

    /// The clip file the edits hold at `path`.
    pub fn clip_edit(&self, path: &str) -> Option<Vec<u8>> {
        self.state().edits().clip_edits.get(path).map(|b| b.to_vec())
    }

    /// The app's own state.
    pub fn state(&self) -> tauri::State<'_, crate::AppState> {
        tauri::Manager::state(&self.window)
    }

    /// What `open_viewer_window` leaves for the viewer to ask, without its window.
    pub fn show_in_viewer(&self, model: &str, clip: Option<&str>) {
        let state = self.state();
        let mut v = crate::held(&state.viewer);
        (v.target, v.clip) = (Some(model.to_owned()), clip.map(str::to_owned));
    }

    /// The window, to call from other threads (the app itself stays on this one).
    pub fn window(&self) -> WebviewWindow<MockRuntime> {
        self.window.clone()
    }
}

fn reply(r: Result<InvokeResponseBody, Value>) -> Reply {
    match r {
        Ok(InvokeResponseBody::Json(s)) => Reply::Json(serde_json::from_str(&s).unwrap()),
        Ok(InvokeResponseBody::Raw(b)) => Reply::Raw(b),
        Err(e) => Reply::Err(e),
    }
}

/// One IPC call to `window`; refuses anything that would start a program or a window.
pub fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, body: InvokeBody, headers: &[(&str, &str)]) -> Result<InvokeResponseBody, Value> {
    refuse(cmd, &body);
    let mut map = tauri::http::HeaderMap::new();
    for (k, v) in headers {
        map.insert(tauri::http::HeaderName::from_bytes(k.as_bytes()).unwrap(), tauri::http::HeaderValue::from_str(v).unwrap());
    }
    let request = tauri::webview::InvokeRequest {
        cmd: cmd.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body,
        headers: map,
        invoke_key: INVOKE_KEY.to_string(),
    };
    get_ipc_response(window, request)
}

fn refuse(cmd: &str, body: &InvokeBody) {
    assert!(!REFUSED.contains(&cmd), "{cmd} starts a program or a window; a recording never calls it");
    if cmd == "test_in_game" {
        let launch = match body {
            InvokeBody::Json(v) => v.get("launch").and_then(Value::as_bool),
            InvokeBody::Raw(_) => None,
        };
        assert_eq!(launch, Some(false), "test_in_game must be sent with launch: false");
    }
}

#[test]
fn the_mock_app_answers_by_command_name() {
    let h = Harness::new();
    assert_eq!(h.call("edit_state", json!({})).ok(), &json!({ "edits": 0, "dirty": false, "undo": null, "redo": null, "saved": false }));
    assert_eq!(h.call("search_vpk", json!({ "query": "" })), Reply::Err(json!("no VPK open")));
    assert_eq!(h.call("model_glb", json!({})), Reply::Err(json!("no model open")));
    assert_eq!(h.call("voice_stage_file", json!({})), Reply::Err(json!("expected the file's bytes")));
    assert_eq!(h.call_bytes("edit_state", vec![1, 2, 3], &[("x-ext", "wav")]).ok()["edits"], 0);
    assert_eq!(h.call("nope", json!({})), Reply::Err(json!("Command nope not found")));
    h.take_events();
    assert_eq!(h.call("texture_revert", json!({ "paths": null })), Reply::Json(Value::Null));
    assert_eq!(h.take_events(), [("textures-changed".to_string(), Value::Null)]);
}

#[test]
#[should_panic(expected = "starts a program or a window")]
fn launching_commands_are_refused() {
    refuse("start_game", &InvokeBody::Json(json!({})));
}

#[test]
#[should_panic(expected = "launch: false")]
fn test_in_game_must_not_launch() {
    refuse("test_in_game", &InvokeBody::Json(json!({ "name": "pak42_dir.vpk", "launch": true })));
}
