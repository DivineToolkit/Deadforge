//! The sound library's commands. The work is in `dl_audio::library`.

use dl_audio::library::{Imported, Library, LibraryError, SoundLibrary};
use tauri::ipc::{InvokeBody, Request, Response};

use super::data_root;
use crate::error::{AppError, ErrorKind};
use crate::jobs::run_blocking;

impl From<LibraryError> for AppError {
    fn from(e: LibraryError) -> AppError {
        let kind = match &e {
            LibraryError::Sound(_) => ErrorKind::UserMistake,
            LibraryError::File(_) => ErrorKind::Internal,
            _ => ErrorKind::Refused,
        };
        AppError::new(kind, e.to_string())
    }
}

fn library() -> Result<Library, LibraryError> {
    Library::open(data_root().join("sounds"))
}

/// A voiceline can use it.
fn usable(bytes: &[u8]) -> Result<(), String> {
    dl_voice::prepare(bytes).map(drop).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sounds_list() -> Result<SoundLibrary, AppError> {
    run_blocking(|| Ok::<_, LibraryError>(library()?.list())).await
}

#[tauri::command]
pub async fn sounds_mkdir(path: String) -> Result<(), AppError> {
    run_blocking(move || library()?.make_folder(&path)).await
}

/// Copy files from disk into a library folder.
#[tauri::command]
pub async fn sounds_import(dir: String, paths: Vec<String>) -> Result<Imported, AppError> {
    run_blocking(move || library()?.import(&dir, &paths, &usable)).await
}

/// A file dropped from the desktop: its bytes, with `x-name` and `x-dir` (library folder) headers.
#[tauri::command]
pub async fn sounds_add(request: Request<'_>) -> Result<String, AppError> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let (name, dir) = (header("x-name").unwrap_or_else(|| "sound.mp3".into()), header("x-dir").unwrap_or_default());
    let bytes = bytes.clone();
    run_blocking(move || library()?.add(&dir, &name, &bytes, &usable).map(|p| p.display().to_string())).await
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| std::str::from_utf8(h).ok());
        if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
pub async fn sounds_delete(path: String) -> Result<(), AppError> {
    run_blocking(move || library()?.delete(&path)).await
}

/// Move a sound or folder into another folder ("" = the top).
#[tauri::command]
pub async fn sounds_move(path: String, to_dir: String) -> Result<(), AppError> {
    run_blocking(move || library()?.move_into(&path, &to_dir)).await
}

#[tauri::command]
pub async fn sounds_rename(path: String, name: String) -> Result<(), AppError> {
    run_blocking(move || library()?.rename(&path, &name)).await
}

#[tauri::command]
pub async fn sounds_read(path: String) -> Result<Response, AppError> {
    run_blocking(move || library()?.read(&path).map(Response::new)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn my_sounds_takes_sounds_only() {
        assert_eq!(usable(&dl_voice::testdata::wav(44100, 1, 4410)), Ok(()));
        assert!(usable(b"this is a text file, not a sound").is_err());
    }

    #[test]
    fn header_names_are_read_as_the_page_writes_them() {
        for (sent, name) in [("a%20b.mp3", "a b.mp3"), ("%C3%A9.mp3", "é.mp3"), ("100%", "100%"), ("%zz%2", "%zz%2"), ("", "")] {
            assert_eq!(percent_decode(sent), name);
        }
    }
}
