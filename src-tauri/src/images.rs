//! Pictures for the page, sent as bytes through the `df` scheme.

use std::sync::Mutex;

#[cfg(test)]
use base64::{engine::general_purpose::STANDARD, Engine as _};
use dl_images::picture::{self, TexturePreview};
use dl_images::ImageError;
use dl_workspace::{Blob, Kind, View};
use tauri::http::{header, HeaderValue, Response, StatusCode};
use tauri::{AppHandle, Manager, Runtime, State, UriSchemeResponder, Url};

use super::error::AppError;
use super::{cache, edited, extra, held, jobs, material_color_texture, AppState};

pub const SCHEME: &str = "df";
#[cfg(windows)]
const BASE: &str = "http://df.localhost";
#[cfg(not(windows))]
const BASE: &str = "df://localhost";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// As packed.
    Mod,
    /// Without your texture changes.
    Below,
    /// In the extractor's archive.
    Game,
}

impl Source {
    const ALL: [(Source, &'static str); 3] = [(Source::Mod, "mod"), (Source::Below, "below"), (Source::Game, "game")];
}

/// A picture the page can ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub source: Source,
    /// A texture, or a material: its color texture.
    pub path: String,
    pub max: u32,
    pub opaque: bool,
}

impl Ask {
    /// The picture `url` names, and the version it was made for.
    fn read(url: &str) -> Option<(Ask, String)> {
        let url = Url::parse(url).ok()?;
        let source = Source::ALL.iter().find(|(_, n)| *n == url.path().trim_matches('/'))?.0;
        let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
        let ask = Ask { source, path: get("path")?, max: get("max")?.parse().ok()?, opaque: get("opaque")? == "1" };
        Some((ask, get("v").unwrap_or_default()))
    }

    /// Where the page finds this picture. It changes when the picture does.
    pub fn url(&self, v: &View) -> Result<String, AppError> {
        let name = Source::ALL.iter().find(|(s, _)| *s == self.source).map_or("", |(_, n)| n);
        let (max, opaque) = (self.max.to_string(), if self.opaque { "1" } else { "0" });
        let query = [("path", self.path.as_str()), ("max", &max), ("opaque", opaque), ("v", &self.version(v)?)];
        Url::parse_with_params(&format!("{BASE}/{name}"), query).map(String::from).map_err(|e| AppError::internal(e.to_string()).because(&self.path))
    }

    fn view(&self, state: &AppState) -> Result<View, AppError> {
        match self.source {
            Source::Game => extra::extractor(state).map(View::new),
            Source::Mod | Source::Below => super::view(state),
        }
        .map_err(|e| AppError::from(e).because(&self.path))
    }

    fn file(&self, v: &View, path: &str) -> Result<Blob, AppError> {
        match self.source {
            Source::Mod | Source::Game => v.current(path),
            Source::Below => v.below(Kind::Texture, path),
        }
        .map_err(|e| {
            let words = crate::error::vpk_words(&e);
            let text = if path == self.path || crate::error::not_held(&e).is_some() { words } else { format!("{path}: {words}") };
            AppError::refused(text).because(format_args!("{}: {e:?}", self.path))
        })
    }

    /// The texture to draw.
    fn texture(&self, v: &View) -> Result<String, AppError> {
        if !self.path.ends_with(".vmat_c") {
            return Ok(self.path.clone());
        }
        let none = || AppError::refused(format!("{}: no color texture in this material", self.path)).because(&self.path);
        material_color_texture(&self.file(v, &self.path)?).ok_or_else(none)
    }

    /// Changes when the bytes at `path` do.
    fn stamp(&self, v: &View, path: &str) -> Result<u64, AppError> {
        match v.layers().get(path) {
            // Some packers leave the checksum at 0: then the bytes tell pictures apart.
            Some((_, e)) if !v.is_edited(path) && e.crc() != 0 => Ok(u64::from(e.crc()) << 32 | (e.size() & 0xffff_ffff)),
            _ => Ok(cache::fnv(&self.file(v, path)?)),
        }
    }

    fn version(&self, v: &View) -> Result<String, AppError> {
        let texture = self.texture(v)?;
        let made_of = format!("{} {:x} {:x}", env!("CARGO_PKG_VERSION"), self.stamp(v, &self.path)?, self.stamp(v, &texture)?);
        Ok(format!("{:016x}", cache::fnv(made_of.as_bytes())))
    }

    /// The small picture kept on disk, if there is one.
    fn kept(&self, state: &AppState, v: &View) -> Option<(cache::PicMeta, Vec<u8>)> {
        let small = self.source != Source::Below && self.max <= 256 && self.opaque == cache::opaque(&self.path);
        small.then(|| state.cache.picture(&self.path, v.layers(), &|p| edited(v, p)))?
    }

    fn draw(&self, state: &AppState, v: &View) -> Result<Vec<u8>, AppError> {
        if let Some((_, b)) = self.kept(state, v) {
            return Ok(b);
        }
        let bytes = self.file(v, &self.texture(v)?)?;
        picture::png(&self.path, &bytes, self.max, self.opaque).map_err(|e| self.broken(e))
    }

    /// The picture's size, frames and URL. Drawn now, so what cannot be drawn is said here.
    pub fn preview(&self, state: &AppState) -> Result<TexturePreview, AppError> {
        let v = self.view(state)?;
        let url = self.url(&v)?;
        let (shown, png) = if let Some((m, b)) = self.kept(state, &v) {
            (TexturePreview { width: m.0, height: m.1, source_width: m.2, source_height: m.3, data_url: url, sheet: m.4 }, b)
        } else {
            let bytes = self.file(&v, &self.texture(&v)?)?;
            picture::preview(&self.path, &bytes, self.max, self.opaque, url).map_err(|e| self.broken(e))?
        };
        state.drawn.put(&shown.data_url, png);
        Ok(shown)
    }

    /// The picture's URL, once it is drawn.
    pub fn ready(&self, state: &AppState) -> Result<String, AppError> {
        let v = self.view(state)?;
        let url = self.url(&v)?;
        state.drawn.put(&url, self.draw(state, &v)?);
        Ok(url)
    }

    /// The file is there but cannot be drawn.
    fn broken(&self, e: ImageError) -> AppError {
        AppError::internal(e.to_string()).because(&self.path)
    }
}

/// Pictures a command drew, until the page fetches them; the oldest go first when they are too many.
#[derive(Default)]
pub struct Drawn(Mutex<Vec<(Ask, String, Vec<u8>)>>);

impl Drawn {
    /// How many bytes may wait, but for the newest picture.
    const MOST: usize = 16 << 20;

    fn put(&self, url: &str, picture: Vec<u8>) {
        let Some((ask, version)) = Ask::read(url) else { return };
        let mut all = held(&self.0);
        all.retain(|(a, _, _)| *a != ask);
        all.push((ask, version, picture));
        while all.len() > 1 && all.iter().map(|(_, _, b)| b.len()).sum::<usize>() > Self::MOST {
            all.remove(0);
        }
    }

    fn take(&self, ask: &Ask, version: &str) -> Option<Vec<u8>> {
        let mut all = held(&self.0);
        let at = all.iter().position(|(a, v, _)| a == ask && v == version)?;
        Some(all.remove(at).2)
    }
}

fn kind(picture: &[u8]) -> &'static str {
    if picture.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else {
        "image/png"
    }
}

/// Whether the scheme answers to `url`.
#[cfg(test)]
pub fn is_url(url: &str) -> bool {
    url.starts_with(BASE)
}

#[cfg(test)]
pub fn data_url(picture: &[u8]) -> String {
    format!("data:{};base64,{}", kind(picture), STANDARD.encode(picture))
}

/// The picture at `url`, and whether it is the version `url` asks for.
fn find(state: &AppState, url: &str) -> Result<(Vec<u8>, bool), AppError> {
    let (ask, version) = Ask::read(url).ok_or("not a picture")?;
    let v = ask.view(state)?;
    let now = ask.version(&v)?;
    let picture = state.drawn.take(&ask, &now).map_or_else(|| ask.draw(state, &v), Ok)?;
    Ok((picture, now == version))
}

fn reply(status: StatusCode, kind: &'static str, keep: bool, body: Vec<u8>) -> Response<Vec<u8>> {
    let mut r = Response::new(body);
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(if keep { "private, max-age=31536000, immutable" } else { "no-store" }));
    // For the canvas and masks.
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    r
}

fn failed(status: StatusCode, why: impl ToString) -> Response<Vec<u8>> {
    reply(status, "text/plain; charset=utf-8", false, why.to_string().into_bytes())
}

/// What the scheme answers to `url`.
pub fn answer(state: &AppState, url: &str) -> Response<Vec<u8>> {
    match find(state, url) {
        Ok((b, same)) => reply(StatusCode::OK, kind(&b), same, b),
        Err(e) => {
            e.log();
            failed(StatusCode::NOT_FOUND, e)
        }
    }
}

/// Draws what `url` names on the pool; a large picture goes ahead of waiting thumbnails.
async fn in_turn<T: Send + 'static>(pool: &jobs::Pool, url: String, draw: impl FnOnce(&str) -> T + Send + 'static) -> Result<T, AppError> {
    let large = Ask::read(&url).is_some_and(|(ask, _)| ask.max > 256);
    let work = move || Ok::<_, AppError>(draw(&url));
    if large {
        pool.run_first(work).await
    } else {
        pool.run(work).await
    }
}

/// Answers one request of the page, away from the window's thread.
pub fn serve<R: Runtime>(app: AppHandle<R>, url: String, out: UriSchemeResponder) {
    tauri::async_runtime::spawn(async move {
        let drawn = in_turn(jobs::thumbnails(), url, move |url| answer(&app.state::<AppState>(), url)).await;
        out.respond(drawn.unwrap_or_else(|e| failed(StatusCode::INTERNAL_SERVER_ERROR, e)));
    });
}

/// Where the page finds the picture of a texture or material, at most `max` on a side.
#[tauri::command(async)]
pub fn picture_url(path: String, max: u32, opaque: Option<bool>, state: State<AppState>) -> Result<String, AppError> {
    let ask = Ask { source: Source::Mod, path, max, opaque: opaque == Some(true) };
    ask.url(&ask.view(&state)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{view, TexEdit};
    use s2_vpk::{Layers, VpkArchive};
    use std::future::{poll_fn, Future as _};
    use std::pin::pin;
    use std::sync::{mpsc, Arc};
    use std::task::Poll;

    const TEX: &str = "panorama/images/a b&c_psd.vtex_c";

    /// A plain texture, 4 by 2, of one color.
    fn vtex(color: [u8; 4]) -> Vec<u8> {
        let mut data = vec![1, 0, 0, 0];
        data.extend([0; 16]);
        data.extend([4u16, 2, 1].iter().flat_map(|n| n.to_le_bytes()));
        data.extend([4, 1, 0, 0, 0, 0]);
        data.extend([0; 8]);
        let mut b = s2_resource::ResourceBuf::new(1);
        b.push(s2_resource::FourCC::DATA, data).unwrap();
        b.set_tail(color.repeat(8));
        b.encode()
    }

    fn opened(name: &str, color: [u8; 4]) -> (AppState, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("df-images-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpk = dir.join("mod_dir.vpk");
        s2_vpk::write_vpk(&vpk, &[(TEX.to_string(), vtex(color)), ("a/bad.vtex_c".to_string(), b"no".to_vec())]).unwrap();
        let state = AppState::default();
        *held(&state.vpk) = Some(Arc::new(Layers::new(VpkArchive::open(&vpk).unwrap(), None)));
        (state, dir)
    }

    fn ask(source: Source, path: &str) -> Ask {
        // Over 256, so no kept picture is looked for.
        Ask { source, path: path.into(), max: 300, opaque: false }
    }

    fn url(state: &AppState, source: Source) -> String {
        ask(source, TEX).url(&view(state).unwrap()).unwrap()
    }

    fn head<'a>(r: &'a Response<Vec<u8>>, name: &str) -> &'a str {
        r.headers()[name].to_str().unwrap()
    }

    fn color(r: &Response<Vec<u8>>) -> [u8; 4] {
        image::load_from_memory(r.body()).unwrap().to_rgba8().get_pixel(0, 0).0
    }

    #[test]
    fn a_url_says_which_picture_whatever_is_in_its_name() {
        let (state, dir) = opened("url", [1, 2, 3, 255]);
        let u = url(&state, Source::Mod);
        assert!(u.starts_with(&format!("{BASE}/mod?path=")) && !u.contains(' ') && !u.contains('"'), "{u}");
        let (got, v) = Ask::read(&u).unwrap();
        assert_eq!((got, v.len()), (ask(Source::Mod, TEX), 16));
        // The window hands it over under the scheme's own name.
        assert_eq!(Ask::read(&u.replace(BASE, "df://localhost")), Ask::read(&u));
        for bad in ["", "http://df.localhost/", "http://df.localhost/other?path=a&max=1&opaque=0", "http://df.localhost/mod?path=a"] {
            assert_eq!(Ask::read(bad), None, "{bad}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_large_picture_is_sent_ahead_of_waiting_thumbnails() {
        let pool = jobs::Pool::new(1);
        let (started, running) = mpsc::channel();
        let (go, held_up) = mpsc::channel::<()>();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let fetch = |max: u32| {
            let sent = sent.clone();
            in_turn(&pool, format!("{BASE}/mod?path=a&max={max}&opaque=0"), move |_| held(&sent).push(max))
        };
        let mut busy = pin!(pool.run(move || {
            started.send(()).unwrap();
            held_up.recv().map_err(|e| e.to_string())
        }));
        let mut all = [192, 256, 257, 96, 4096].map(|max| Box::pin(fetch(max)));
        tauri::async_runtime::block_on(async {
            // The one thread is busy until all wait.
            poll_fn(|cx| {
                assert!(busy.as_mut().poll(cx).is_pending());
                running.recv().unwrap();
                assert!(all.iter_mut().all(|f| f.as_mut().poll(cx).is_pending()));
                Poll::Ready(())
            })
            .await;
            go.send(()).unwrap();
            busy.await.unwrap();
            for f in all {
                f.await.unwrap();
            }
        });
        assert_eq!(*held(&sent), [257, 4096, 192, 256, 96]);
    }

    #[test]
    fn an_edit_gives_another_url_and_undo_the_old_one() {
        let (state, dir) = opened("edit", [10, 20, 30, 255]);
        let before = url(&state, Source::Mod);
        let r = answer(&state, &before);
        assert_eq!((r.status(), head(&r, "content-type"), head(&r, "access-control-allow-origin")), (StatusCode::OK, "image/png", "*"));
        assert!(head(&r, "cache-control").contains("immutable"));
        assert_eq!(color(&r), [10, 20, 30, 255]);

        held(&state.store).tex_edits.insert(TEX.into(), TexEdit::new(vtex([200, 0, 0, 255]).into(), 0.0));
        let after = url(&state, Source::Mod);
        assert_ne!(before, after);
        assert_eq!(color(&answer(&state, &after)), [200, 0, 0, 255]);
        // An old address shows the picture as it is now, and that is not kept.
        let r = answer(&state, &before);
        assert_eq!((color(&r), head(&r, "cache-control")), ([200, 0, 0, 255], "no-store"));
        assert_eq!(color(&answer(&state, &url(&state, Source::Below))), [10, 20, 30, 255]);

        held(&state.store).tex_edits.remove(TEX);
        assert_eq!(url(&state, Source::Mod), before);

        // The extractor has an archive of its own.
        let game = url(&state, Source::Game);
        assert_eq!(answer(&state, &game).body(), b"the game files are not open");
        let (other, there) = opened("game", [0, 0, 90, 255]);
        *held(&state.history.extractor) = held(&other.vpk).clone();
        assert_eq!(color(&answer(&state, &game)), [0, 0, 90, 255]);
        drop(other);
        let _ = std::fs::remove_dir_all(there);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_picture_drawn_by_a_command_waits_once_and_is_never_an_old_one() {
        let (state, dir) = opened("drawn", [5, 6, 7, 255]);
        let waiting = || held(&state.drawn.0).len();
        let shown = ask(Source::Mod, TEX).preview(&state).unwrap();
        assert_eq!((shown.width, shown.source_height, waiting()), (4, 2, 1));
        assert_eq!(color(&answer(&state, &shown.data_url)), [5, 6, 7, 255]);
        assert_eq!(waiting(), 0);
        assert_eq!(color(&answer(&state, &shown.data_url)), [5, 6, 7, 255]);

        let u = ask(Source::Mod, TEX).ready(&state).unwrap();
        held(&state.store).tex_edits.insert(TEX.into(), TexEdit::new(vtex([200, 0, 0, 255]).into(), 0.0));
        assert_eq!(color(&answer(&state, &u)), [200, 0, 0, 255]);

        for n in 0..5 {
            state.drawn.put(&Ask { max: n, ..ask(Source::Mod, TEX) }.url(&view(&state).unwrap()).unwrap(), vec![0; Drawn::MOST / 2]);
        }
        assert_eq!(waiting(), 2);
        assert!(ask(Source::Mod, "a/bad.vtex_c").preview(&state).err().unwrap().to_string().starts_with("a/bad.vtex_c: "));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_cannot_be_drawn_is_not_found_and_says_why() {
        let none = answer(&AppState::default(), &format!("{BASE}/mod?path=a&max=1&opaque=0&v="));
        assert_eq!((none.status(), none.body().as_slice()), (StatusCode::NOT_FOUND, b"no VPK open".as_slice()));
        let (state, dir) = opened("bad", [0; 4]);
        let v = view(&state).unwrap();
        assert!(ask(Source::Mod, "a/gone.vtex_c").url(&v).is_err());
        let r = answer(&state, &ask(Source::Mod, "a/bad.vtex_c").url(&v).unwrap());
        assert_eq!((r.status(), head(&r, "cache-control")), (StatusCode::NOT_FOUND, "no-store"));
        assert!(r.body().starts_with(b"a/bad.vtex_c: "));

        // Only a file that is there and cannot be drawn is a fault of the app.
        let log = |path: &str| {
            let u = format!("{BASE}/mod?path={path}&max=300&opaque=0&v=");
            crate::logging::heard(|| drop(answer(&state, &u)))
        };
        let (bad, gone) = (log("a/bad.vtex_c"), log("a/gone.vtex_c"));
        assert!(bad.contains("ERROR") && bad.contains("cause=\"a/bad.vtex_c\""), "{bad}");
        assert!(gone.contains("WARN") && !gone.contains("ERROR") && gone.contains("a/gone.vtex_c"), "{gone}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
