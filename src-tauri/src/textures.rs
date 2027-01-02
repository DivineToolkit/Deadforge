//! The texture commands, and their edits in the store. The work is in `dl_images::retexture`.

use std::collections::BTreeSet;

use dl_images::picture::TexturePreview;
#[cfg(test)]
pub(crate) use dl_images::retexture::opaque_users_refusal;
use dl_images::retexture::{fitted, framed, image, image_copies, material_alpha, material_picture, texture_alpha as plain_alpha, unpatched_copies};
use dl_images::retexture::{Copied, Imaged, Put, TexCards, TextureError};
use dl_workspace::{Blob, View};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use super::error::AppError;
use super::images::{Ask, Source};
use super::jobs::run_blocking;
use super::{change, held, open_archive, put, view_of, AppState, Edits, MatEdit, TexEdit};

impl From<TextureError> for AppError {
    fn from(e: TextureError) -> AppError {
        match e {
            TextureError::Preview(e) => e.into(),
            TextureError::Unread(e) => e.into(),
            TextureError::Texture { why, .. } if crate::error::not_held(&why).is_some() => why.into(),
            e => AppError::refused(e.to_string()),
        }
    }
}

/// The creator's image file at `path`.
fn image_file(path: &str) -> Result<Blob, AppError> {
    std::fs::read(path).map(Blob::from).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => AppError::user(format!("{path}: this picture is not there any more. Pick it again from where it is now.")),
        _ => AppError::user(format!("{path}: {e}")),
    })
}

/// Shows the textures as they are now, here and in the viewer.
fn show<R: Runtime>(app: &AppHandle<R>) {
    app.state::<AppState>().previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ()); // the viewer may not be open
}

/// Puts the picture of `material`, whose colour texture is `main`, in the texture at `path`.
pub(crate) fn give(e: &mut Edits, material: &str, main: &str, path: String, mut x: TexEdit) {
    x.given = e.tex_edits.get(&path).map(|old| old.given.clone()).unwrap_or_default();
    // What was the texture's own picture is written over.
    x.given.retain(|_, t| *t != path);
    x.given.insert(material.to_owned(), main.to_owned());
    e.tex_edits.insert(path, x);
}

/// A `.vtex_c` of the open VPK for the preview pane.
#[tauri::command]
pub(crate) async fn preview_texture<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    max_dim: Option<u32>,
    opaque: Option<bool>,
) -> Result<TexturePreview, AppError> {
    let ask = Ask { source: Source::Mod, path, max: max_dim.unwrap_or(2048), opaque: opaque == Some(true) };
    run_blocking(move || ask.preview(&app.state::<AppState>())).await
}

#[derive(Serialize)]
pub(crate) struct TexAlpha {
    /// The `.vtex_c` that changed (a material's color texture when a `.vmat_c` was given).
    pub(crate) texture: String,
    /// The material's outline mask, when it was rebuilt too.
    pub(crate) outline: Option<String>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    png_width: u32,
    png_height: u32,
    /// Share of the texture that is now see-through, 0..1.
    pub(crate) transparent: f32,
    /// Every file written: textures, and the material when it changed.
    pub(crate) written: Vec<String>,
}

/// The alpha patch of the material at `path`, read from `v`, the view of the store `e`.
pub(crate) fn material_patch(
    v: &View,
    e: &Edits,
    path: &str,
    input: dl_preview::ColorInput<'_>,
    outline: bool,
) -> Result<dl_preview::MaterialPatch, TextureError> {
    let own = e.mat_edits.get(path).map(|x| x.textures.clone()).unwrap_or_default();
    material_alpha(v, path, input, outline, &own)
}

/// The image file given to the material at `path`.
fn picture_of(v: &View, e: &Edits, path: &str) -> Option<Blob> {
    material_picture(v, path, |t| e.tex_edits.get(t).and_then(|x| x.picture.clone()))
}

/// The edits that put `picture` in `copies`.
fn copy_edits(copies: Vec<Copied>, picture: &Blob) -> Vec<(String, TexEdit)> {
    let edit = |c: Copied| (c.path, TexEdit { picture: Some(picture.clone()), ..TexEdit::new(c.vtex_c.into(), c.transparent) });
    copies.into_iter().map(edit).collect()
}

/// Puts `mp` in the store in place of the last patch of the material at `path`, with the image file its colours came
/// from and the material's other copies of it; returns every file of the patch itself.
pub(crate) fn store_patch(e: &mut Edits, path: &str, mp: dl_preview::MaterialPatch, picture: Option<Blob>, copies: Vec<(String, TexEdit)>) -> Vec<String> {
    let main = mp.color_path;
    let color = TexEdit { picture, alpha: true, ..TexEdit::new(mp.color.vtex_c.into(), mp.color.transparent) };
    let mut files = vec![(main.clone(), color)];
    if let Some((p, bytes)) = mp.outline {
        files.push((p, TexEdit::new(bytes.into(), 0.0)));
    }
    if let Some((p, Some(bytes))) = mp.metalness {
        files.push((p, TexEdit::new(bytes.into(), 0.0)));
    }
    let mut written: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
    if let Some(old) = e.mat_edits.get(path).map(|x| x.textures.iter().cloned().collect::<Vec<_>>()) {
        revert_textures(e, Some(&old), Some(path));
    }
    let own = files.len();
    files.extend(copies);
    if let Some(bytes) = mp.material {
        e.mat_edits.insert(path.to_owned(), MatEdit { bytes: bytes.into(), textures: files.iter().map(|(p, _)| p.clone()).collect() });
        written.push(path.to_owned());
    }
    for (i, (p, x)) in files.into_iter().enumerate() {
        if i == 0 || i >= own {
            give(e, path, &main, p, x);
        } else {
            e.tex_edits.insert(p, x);
        }
    }
    written
}

/// Give a texture (or a material's color texture) the alpha of a PNG, keeping the texture's own
/// colors. On a material its alpha plan is applied too, so the alpha shows in game. The rebuilt
/// files are kept until packed, like the other edits, and show right away in the previews and
/// the model viewer.
#[tauri::command]
pub(crate) async fn texture_alpha<R: Runtime>(app: AppHandle<R>, path: String, png_path: String, outline: Option<bool>) -> Result<TexAlpha, AppError> {
    run_blocking(move || {
        let state = app.state::<AppState>();
        let made = if path.ends_with(".vmat_c") {
            alpha_on_material(&state, path, &png_path, outline.unwrap_or(true))
        } else {
            alpha_on_texture(&state, path, &png_path)
        }?;
        show(&app);
        Ok::<_, AppError>(made)
    })
    .await
}

fn alpha_on_texture(state: &AppState, path: String, png_path: &str) -> Result<TexAlpha, AppError> {
    let (of, layers, e) = state.now()?;
    let v = view_of(layers, &e);
    let png = image_file(png_path)?;
    if let Some((m, _)) = e.mat_edits.iter().find(|(_, m)| m.textures.contains(&path)).filter(|_| !v.layers().contains(&path)) {
        return Err(format!("This texture was made for {m}. Open that material and add the transparency there.").into());
    }
    let (picture, given) = e.tex_edits.get(&path).map(|x| (x.picture.clone(), x.given.clone())).unwrap_or_default();
    let p = plain_alpha(&v, &path, &png, picture.as_deref())?;
    let edit = TexEdit { picture, given, alpha: true, ..TexEdit::new(p.vtex_c.into(), p.transparent) };
    put(state, of, |e| e.tex_edits.insert(path.clone(), edit))?;
    Ok(TexAlpha {
        texture: path.clone(),
        outline: None,
        width: p.width,
        height: p.height,
        png_width: p.png_width,
        png_height: p.png_height,
        transparent: p.transparent,
        written: vec![path],
    })
}

fn alpha_on_material(state: &AppState, path: String, png_path: &str, outline: bool) -> Result<TexAlpha, AppError> {
    let (of, layers, e) = state.now()?;
    let v = view_of(layers, &e);
    let png = image_file(png_path)?;
    let picture = picture_of(&v, &e, &path);
    let mp = material_patch(&v, &e, &path, dl_preview::ColorInput::Alpha { png: &png, picture: picture.as_deref() }, outline)?;
    let p = &mp.color;
    let (texture, outline) = (mp.color_path.clone(), mp.outline.as_ref().map(|(p, _)| p.clone()));
    let (width, height, png_width, png_height, transparent) = (p.width, p.height, p.png_width, p.png_height, p.transparent);
    // Copies of the picture that an earlier patch took along stay with the new one.
    let own = e.mat_edits.get(&path).map(|x| x.textures.clone()).unwrap_or_default();
    let copies = unpatched_copies(&v, &path).into_iter().filter(|t| own.contains(t));
    let copies = copies.filter_map(|t| e.tex_edits.get(&t).cloned().map(|x| (t, x))).collect();
    let written = put(state, of, |e| store_patch(e, &path, mp, picture, copies))?;
    Ok(TexAlpha { texture, outline, width, height, png_width, png_height, transparent, written })
}

#[derive(Serialize)]
pub(crate) struct TexImage {
    pub(crate) texture: String,
    /// Other copies of the picture in the material that changed too.
    also: Vec<String>,
    /// Copies that keep the old picture, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) skipped: Vec<String>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    png_width: u32,
    png_height: u32,
    png_alpha: bool,
    pub(crate) transparent: f32,
    /// The picture was of another shape and got clear space around it instead of being stretched.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    fitted: bool,
    /// The material made to show the picture's transparency, when it was opaque.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) material: Option<String>,
    /// Every file the alpha patch wrote, the material last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) written: Vec<String>,
}

/// Replace a texture's picture (or a material's color texture) with a PNG/JPG. Builds on the
/// current edit, so an alpha patched in earlier stays when the new image is opaque, unless
/// `keep_shape` is false. `frame`: the part of the picture to use; without it a picture of another shape is stretched.
#[tauri::command]
pub(crate) async fn texture_image<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    png_path: String,
    keep_shape: Option<bool>,
    frame: Option<dl_preview::Frame>,
) -> Result<TexImage, AppError> {
    run_blocking(move || {
        let made = put_image(&app.state::<AppState>(), path, &png_path, keep_shape.unwrap_or(true), frame)?;
        show(&app);
        Ok::<_, AppError>(made)
    })
    .await
}

fn put_image(state: &AppState, path: String, png_path: &str, keep_shape: bool, frame: Option<dl_preview::Frame>) -> Result<TexImage, AppError> {
    let (of, layers, e) = state.now()?;
    let v = view_of(layers, &e);
    let mut png = image_file(png_path)?;
    // What is kept is the padded one, so that it goes in the same way again.
    let mut picked = None;
    if let Some(frame) = frame {
        let (part, size) = framed(&v, &path, &png, frame)?;
        (png, picked) = (part.into(), Some(size));
    } else if let Some((padded, size)) = fitted(&v, &path, &png)? {
        (png, picked) = (padded.into(), Some(size));
    }
    let new = image(&v, &path, &png, keep_shape, e.mat_edits.get(&path).map(|x| &x.textures))?;
    let (copies, skipped) = (copy_edits(new.copies, &png), new.skipped);
    let also: Vec<String> = copies.iter().map(|(p, _)| p.clone()).collect();
    let (texture, p) = match new.made {
        Imaged::Material(mp) => {
            let c = &mp.color;
            let (texture, width, height, png_width, png_height, transparent) =
                (mp.color_path.clone(), c.width, c.height, c.png_width, c.png_height, c.transparent);
            let written = put(state, of, |e| store_patch(e, &path, *mp, Some(png), copies))?;
            let material = written.contains(&path).then_some(path);
            return Ok(TexImage {
                texture,
                also,
                skipped,
                width,
                height,
                png_width,
                png_height,
                png_alpha: true,
                transparent,
                fitted: false,
                material,
                written,
            });
        }
        Imaged::Texture(texture, p) => (texture, p),
    };
    let (png_width, png_height) = picked.unwrap_or((p.png_width, p.png_height));
    // The transparency put in before stays under an opaque picture.
    let alpha = !p.png_alpha && keep_shape && e.tex_edits.get(&texture).is_some_and(|x| x.alpha);
    let edit = TexEdit { picture: Some(png), alpha, ..TexEdit::new(p.vtex_c.into(), p.transparent) };
    put(state, of, |e| {
        if path == texture {
            e.tex_edits.insert(texture.clone(), edit);
        } else {
            give(e, &path, &texture, texture.clone(), edit);
        }
        if let Some(m) = e.mat_edits.get(&path).cloned() {
            let textures = m.textures.into_iter().chain(also.iter().cloned()).collect();
            e.mat_edits.insert(path.clone(), MatEdit { bytes: m.bytes, textures });
        }
        for (p, x) in copies {
            give(e, &path, &texture, p, x);
        }
    })?;
    Ok(TexImage {
        texture,
        also,
        skipped,
        width: p.width,
        height: p.height,
        png_width,
        png_height,
        png_alpha: p.png_alpha,
        transparent: p.transparent,
        fitted: picked.is_some() && frame.is_none(),
        material: None,
        written: vec![],
    })
}

/// What the Image and Transparency cards of the file at `path` say, read from the edits themselves.
#[tauri::command]
pub(crate) async fn texture_cards<R: Runtime>(app: AppHandle<R>, path: String) -> Result<TexCards, AppError> {
    run_blocking(move || cards(&app.state(), &path)).await
}

fn cards(state: &State<AppState>, path: &str) -> Result<TexCards, AppError> {
    let e = state.edits();
    let of = |x: &TexEdit, picture: bool| Put { picture, alpha: x.alpha, transparent: x.transparent };
    if !path.ends_with(".vmat_c") {
        return Ok(TexCards::of_texture(path, e.tex_edits.get(path).map(|x| of(x, x.picture.is_some()))));
    }
    let v = view_of(open_archive(state)?, &e);
    let in_it = |t: &str| e.tex_edits.get(t).map(|x| of(x, x.picture.is_some() && x.shows(t, path)));
    Ok(TexCards::of_material(&v, path, e.mat_edits.get(path).map(|x| &x.textures), in_it)?)
}

#[derive(Serialize)]
pub(crate) struct TexEditInfo {
    pub(crate) path: String,
    pub(crate) transparent: f32,
}

/// Textures with a patched alpha, waiting to be packed.
#[tauri::command]
pub(crate) fn texture_edits(state: State<AppState>) -> Vec<TexEditInfo> {
    state.edits().tex_edits.iter().map(|(p, e)| TexEditInfo { path: p.clone(), transparent: e.transparent }).collect()
}

/// The materials whose patch goes with the texture at `path`.
fn patches_with(e: &Edits, path: &str) -> Vec<String> {
    e.mat_edits.iter().filter(|(_, m)| m.textures.contains(path)).map(|(p, _)| p.clone()).collect()
}

/// The materials besides `by` whose picture stays in the texture at `path` once those at `going` are taken back.
fn also_given(e: &Edits, path: &str, by: Option<&str>, going: &BTreeSet<String>) -> Vec<(String, String)> {
    let Some(x) = e.tex_edits.get(path) else { return Vec::new() };
    let theirs = by.is_some_and(|m| x.given.contains_key(m));
    let lives = |t: &str| if t == path { theirs } else { !going.contains(t) && e.tex_edits.get(t).is_some_and(|x| x.picture.is_some()) };
    x.given.iter().filter(|(m, t)| Some(m.as_str()) != by && lives(t)).map(|(m, t)| (m.clone(), t.clone())).collect()
}

/// Drops `paths` (`None` = every texture) with their patch: that of `by`, else the only one. Returns what others still use.
pub(crate) fn revert_textures(e: &mut Edits, paths: Option<&[String]>, by: Option<&str>) -> Vec<String> {
    let Some(paths) = paths else {
        e.tex_edits.clear();
        e.mat_edits.clear();
        return Vec::new();
    };
    let mut asked = BTreeSet::new();
    for p in paths {
        let with = patches_with(e, p);
        match by {
            Some(m) => asked.extend(with.into_iter().filter(|x| x == m)),
            None if with.len() == 1 => asked.extend(with),
            None => {}
        }
    }
    let who = by.map(str::to_owned).or_else(|| asked.first().filter(|_| asked.len() == 1).cloned());
    let mut theirs = BTreeSet::new();
    for m in asked {
        theirs.extend(e.mat_edits.remove(&m).into_iter().flat_map(|x| x.textures));
    }
    let going: BTreeSet<String> = theirs.iter().chain(paths).cloned().collect();
    let mut kept = Vec::new();
    for p in &going {
        let left = patches_with(e, p);
        let used = !left.is_empty() || !also_given(e, p, who.as_deref(), &going).is_empty();
        if used && (by.is_some() || theirs.contains(p)) {
            if let Some(x) = who.as_ref().and_then(|m| e.tex_edits.get(p).filter(|x| x.given.contains_key(m)).cloned().map(|x| (m, x))) {
                let (m, mut x) = x;
                x.given.remove(m);
                e.tex_edits.insert(p.clone(), x);
            }
            kept.push(p.clone());
            continue;
        }
        for m in left {
            if let Some(x) = e.mat_edits.get_mut(&m) {
                x.textures.remove(p);
            }
        }
        if e.tex_edits.contains_key(p) {
            e.tex_edits.remove(p);
        }
    }
    kept
}

/// Drops patched textures (`None` = all of them); a copy another material uses stays, with that one's picture.
#[tauri::command]
pub(crate) async fn texture_revert<R: Runtime>(app: AppHandle<R>, paths: Option<Vec<String>>, material: Option<String>) -> Result<(), AppError> {
    run_blocking(move || {
        take_back(&app.state::<AppState>(), paths.as_deref(), material.as_deref())?;
        show(&app);
        Ok::<_, AppError>(())
    })
    .await
}

fn take_back(state: &AppState, paths: Option<&[String]>, material: Option<&str>) -> Result<(), String> {
    let of = state.mod_no();
    let layers = held(&state.vpk).clone();
    change(state, of, |e| {
        for p in revert_textures(e, paths, material) {
            let (Some(layers), Some(old)) = (layers.clone(), e.tex_edits.get(&p).cloned()) else { continue };
            let v = view_of(layers.clone(), e);
            let given = old.given.iter().filter(|(_, t)| **t != p).map(|(m, t)| (m.clone(), e.tex_edits.get(t).and_then(|x| x.picture.clone())));
            let patched = patches_with(e, &p).into_iter().map(|m| (m.clone(), picture_of(&v, e, &m)));
            let users: Vec<(String, Blob)> = given.chain(patched).filter_map(|(m, b)| Some((m, b?))).collect();
            let own = old.given.values().any(|t| *t == p);
            if own || users.iter().any(|(_, b)| Some(b) == old.picture.as_ref()) {
                continue;
            }
            // It shows the picture that was taken back: made again from the material's own bytes.
            let Some((m, b)) = users.first() else { continue };
            e.tex_edits.remove(&p);
            let made = copy_edits(image_copies(&view_of(layers, e), m, std::slice::from_ref(&p), b).0, b).pop();
            let given = old.given.clone();
            e.tex_edits.insert(p, made.map_or(old, |(_, x)| TexEdit { given, ..x }));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use crate::command_golden::harness::Harness;
    use crate::creator_tests::{edit, error, open, Files};
    use serde_json::{json, Value};

    const SKIN: &str = "m/skin.vtex_c";
    const BARE: &str = "m/bare.vmat_c";

    fn png(alpha: impl Fn(u32) -> u8) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(16, 16, |x, _| image::Rgba([200, 60, 40, alpha(x)])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn picture(f: &Files, name: &str, bytes: &[u8]) -> String {
        let p = f.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p.display().to_string()
    }

    /// The app with a mod of one texture and one material that names none.
    fn opened(f: &Files) -> Harness {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Version};
        let v = s2_kv3::Value::Object(vec![("m_textureParams".into(), s2_kv3::Value::Array(vec![]))]);
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let mut bare = s2_resource::ResourceBuf::new(1);
        bare.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap()).unwrap();
        let skin = s2_texture::png_texture_from(&png(|_| 255), s2_texture::Flags(0)).unwrap();
        let vpk = f.0.join("mods").join("textures_dir.vpk");
        s2_vpk::write_vpk(&vpk, &[(SKIN.into(), skin), (BARE.into(), bare.encode())]).unwrap();
        let h = Harness::new();
        open(&h, f, &vpk);
        h
    }

    #[test]
    fn the_page_gets_the_reason_as_text() {
        let f = Files::new();
        let (whole, junk) = (picture(&f, "whole.png", &png(|_| 255)), picture(&f, "junk.png", b"no"));
        let h = Harness::new();
        let give = |h: &Harness, cmd: &str, path: &str, png: &str| error(h.call(cmd, json!({ "path": path, "pngPath": png })));
        for cmd in ["texture_alpha", "texture_image"] {
            assert_eq!(give(&h, cmd, SKIN, "gone.png"), "no VPK open", "{cmd}");
        }
        for cmd in ["preview_texture", "texture_cards"] {
            assert_eq!(error(h.call(cmd, json!({ "path": BARE }))), "no VPK open", "{cmd}");
        }
        let none = json!({ "picture": false, "picture_files": [], "alpha": false, "transparent": 0.0, "alpha_files": [], "outline": false });
        assert_eq!(h.call("texture_cards", json!({ "path": SKIN })).ok(), &none);

        let h = opened(&f);
        let unread = |path: &str| crate::error::vpk_words(&crate::view(&h.state()).unwrap().current(path).unwrap_err());
        let (no_texture, no_material) = ("m/none.vtex_c", "m/none.vmat_c");
        for cmd in ["texture_alpha", "texture_image"] {
            assert_eq!(give(&h, cmd, SKIN, "gone.png"), "gone.png: this picture is not there any more. Pick it again from where it is now.", "{cmd}");
            assert!(give(&h, cmd, SKIN, &junk).starts_with("Could not read this picture: "), "{cmd}");
            assert_eq!(give(&h, cmd, no_texture, &whole), unread(no_texture), "{cmd}");
            assert_eq!(give(&h, cmd, no_material, &whole), unread(no_material), "{cmd}");
        }
        assert_eq!(error(h.call("texture_cards", json!({ "path": no_material }))), unread(no_material));
        assert_eq!(give(&h, "texture_image", BARE, &whole), format!("{BARE}: no color texture in this material"));
        assert!(h.state().edits().is_empty());
    }

    #[test]
    fn a_texture_takes_a_picture_and_a_transparency() {
        let f = Files::new();
        let (whole, cut) = (picture(&f, "whole.png", &png(|_| 255)), picture(&f, "cut.png", &png(|x| if x < 8 { 0 } else { 255 })));
        let h = opened(&f);
        let image = |keep: Option<bool>| edit(&h, "texture_image", json!({ "path": SKIN, "pngPath": whole, "keepShape": keep })).ok().clone();
        let cards = || h.call("texture_cards", json!({ "path": SKIN })).ok().clone();
        let picture_reply = |transparent: f32| json!({ "texture": SKIN, "also": [], "width": 16, "height": 16, "png_width": 16, "png_height": 16, "png_alpha": false, "transparent": transparent });
        assert_eq!(image(None), picture_reply(0.0));
        let shown = json!({ "picture": true, "picture_files": [SKIN], "alpha": false, "transparent": 0.0, "alpha_files": [], "outline": false });
        assert_eq!(cards(), shown);
        let r = edit(&h, "texture_alpha", json!({ "path": SKIN, "pngPath": cut })).ok().clone();
        let sizes =
            json!({ "texture": SKIN, "outline": null, "width": 16, "height": 16, "png_width": 16, "png_height": 16, "transparent": 0.5, "written": [SKIN] });
        assert_eq!(r, sizes);
        assert_eq!(h.call("texture_edits", json!({})).ok(), &json!([{ "path": SKIN, "transparent": 0.5 }]));
        // An opaque picture keeps the cut-out unless told not to.
        assert_eq!((image(None), cards()["alpha"].clone()), (picture_reply(0.5), json!(true)));
        assert_eq!((image(Some(false)), cards()), (picture_reply(0.0), shown));
        assert_eq!(edit(&h, "texture_revert", json!({ "paths": [SKIN] })).ok(), &Value::Null);
        assert_eq!(h.call("texture_edits", json!({})).ok(), &json!([]));
    }
}
