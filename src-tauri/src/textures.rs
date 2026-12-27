//! Pictures and transparency of textures.

use dl_images::material::{color_texture as material_color_texture, picture_textures as material_picture_textures};
use dl_images::picture::TexturePreview;
use dl_workspace::{Blob, Kind, View};
use serde::Serialize;
use tauri::{Emitter, State};

use super::error::AppError;
use super::images::{Ask, Source};
use super::{change, held, open_archive, put, view_of, AppState, Edits, MatEdit, TexEdit};

/// Puts the picture of `material`, whose colour texture is `main`, in the texture at `path`.
pub(crate) fn give(e: &mut Edits, material: &str, main: &str, path: String, mut x: TexEdit) {
    x.given = e.tex_edits.get(&path).map(|old| old.given.clone()).unwrap_or_default();
    // What was the texture's own picture is written over.
    x.given.retain(|_, t| *t != path);
    x.given.insert(material.to_owned(), main.to_owned());
    e.tex_edits.insert(path, x);
}

/// A `.vtex_c` of the open VPK for the preview pane.
/// `async` so decoding runs on a worker thread, not the UI thread.
#[tauri::command(async)]
pub(crate) fn preview_texture(path: String, max_dim: Option<u32>, opaque: Option<bool>, state: State<AppState>) -> Result<TexturePreview, AppError> {
    Ask { source: Source::Mod, path, max: max_dim.unwrap_or(2048), opaque: opaque == Some(true) }.preview(&state)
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

/// Every material of the mod, the game and the edits, as it is now and as it was before any texture edit.
fn material_versions(v: &View) -> impl Iterator<Item = (String, Blob)> + '_ {
    let mut paths: std::collections::BTreeSet<String> = v.layers().entries().map(|(_, e)| e.path().to_owned()).filter(|p| p.ends_with(".vmat_c")).collect();
    paths.extend(v.edits().into_keys().filter(|p| p.ends_with(".vmat_c")));
    let versions = move |p: String| {
        let mut out: Vec<Blob> = vec![];
        let reads = if v.is_edited(&p) { vec![v.original(&p), v.below(Kind::Texture, &p), v.current(&p)] } else { vec![v.original(&p)] };
        for b in reads.into_iter().flatten() {
            if !out.contains(&b) {
                out.push(b);
            }
        }
        out.into_iter().map(move |b| (p.clone(), b))
    };
    paths.into_iter().flat_map(versions)
}

/// Which materials name `texture` (a `.vtex` reference), now or before any texture edit.
fn material_users(v: &View, texture: &str) -> dl_preview::TextureUse {
    dl_preview::texture_users(material_versions(v), texture)
}

/// The refusal of a transparency given to `texture` while materials read its alpha as something else. `by` is the
/// material it was given through, when it was not given by path.
pub(crate) fn opaque_users_refusal(v: &View, texture: &str, by: Option<&str>) -> Option<String> {
    let mut users = dl_preview::opaque_color_users(material_versions(v), texture.strip_suffix("_c").unwrap_or(texture));
    users.retain(|(p, _)| Some(p.as_str()) != by);
    dl_images::material::alpha_refusal(&users, by)
}

/// The alpha patch of the material at `path`, read from `v`, the view of the store `e`.
pub(crate) fn material_patch(v: &View, e: &Edits, path: &str, input: dl_preview::ColorInput<'_>, outline: bool) -> Result<dl_preview::MaterialPatch, String> {
    let m = v.below(Kind::Texture, path).map_err(|e| e.to_string())?;
    let read = |p: &str| v.below(Kind::Texture, p).map(Vec::from).map_err(|e| e.to_string());
    // The material's last patch is replaced, so its files are free again.
    let own = e.mat_edits.get(path).map(|x| x.textures.clone()).unwrap_or_default();
    let free = |p: &str| !v.layers().contains(p) && (own.contains(p) || !v.is_edited(p));
    dl_preview::patch_material_alpha(&m, path, &read, input, outline, &|t| material_users(v, t), &free).map_err(|e| e.to_string())
}

/// The image file given to the material at `path`: to its colour texture as it is now, or as it was before a patch.
fn material_picture(v: &View, e: &Edits, path: &str) -> Option<Blob> {
    let given = |m: Blob| material_color_texture(&m).and_then(|t| e.tex_edits.get(&t)).and_then(|x| x.picture.clone());
    v.upto(Kind::Texture, path).ok().and_then(given).or_else(|| v.below(Kind::Texture, path).ok().and_then(given))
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
#[tauri::command(async)]
pub(crate) fn texture_alpha<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    path: String,
    png_path: String,
    outline: Option<bool>,
    state: State<AppState>,
) -> Result<TexAlpha, String> {
    let of = state.mod_no();
    let e = state.edits();
    let v = view_of(open_archive(&state)?, &e);
    let png = std::fs::read(&png_path).map_err(|e| format!("{png_path}: {e}"))?;
    if !path.ends_with(".vmat_c") {
        if let Some((m, _)) = e.mat_edits.iter().find(|(_, m)| m.textures.contains(&path)).filter(|_| !v.layers().contains(&path)) {
            return Err(format!("This texture was made for {m}. Open that material and add the transparency there."));
        }
        if let Some(refusal) = if dl_preview::picture_has_alpha(&png) { opaque_users_refusal(&v, &path, None) } else { None } {
            return Err(refusal);
        }
        // Always start from the original and the picture put on it, so doing it again replaces the last patch.
        let orig = v.below(Kind::Texture, &path).map_err(|e| format!("{path}: {e}"))?;
        let (picture, given) = e.tex_edits.get(&path).map(|x| (x.picture.clone(), x.given.clone())).unwrap_or_default();
        let p = dl_preview::patch_alpha(&orig, &png, picture.as_deref(), None).map_err(|e| e.to_string())?;
        let edit = TexEdit { picture, given, alpha: true, ..TexEdit::new(p.vtex_c.into(), p.transparent) };
        put(&state, of, |e| e.tex_edits.insert(path.clone(), edit))?;
        state.previews.clear();
        let _ = app.emit_to("viewer", "textures-changed", ()); // the viewer may not be open
        let written = vec![path.clone()];
        return Ok(TexAlpha {
            texture: path,
            outline: None,
            width: p.width,
            height: p.height,
            png_width: p.png_width,
            png_height: p.png_height,
            transparent: p.transparent,
            written,
        });
    }
    let picture = material_picture(&v, &e, &path);
    let mp = material_patch(&v, &e, &path, dl_preview::ColorInput::Alpha { png: &png, picture: picture.as_deref() }, outline.unwrap_or(true))?;
    let p = &mp.color;
    let (texture, outline) = (mp.color_path.clone(), mp.outline.as_ref().map(|(p, _)| p.clone()));
    let (width, height, png_width, png_height, transparent) = (p.width, p.height, p.png_width, p.png_height, p.transparent);
    // Copies of the picture that an earlier patch took along stay with the new one.
    let own = e.mat_edits.get(&path).map(|x| x.textures.clone()).unwrap_or_default();
    let copies = v.below(Kind::Texture, &path).map(|m| material_picture_textures(&m)).unwrap_or_default().into_iter().skip(1);
    let copies = copies.filter(|t| own.contains(t)).filter_map(|t| e.tex_edits.get(&t).map(|x| (t.clone(), x.clone()))).collect();
    let written = put(&state, of, |e| store_patch(e, &path, mp, picture, copies))?;
    state.previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ()); // the viewer may not be open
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
    /// The material made to show the picture's transparency, when it was opaque.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) material: Option<String>,
    /// Every file the alpha patch wrote, the material last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) written: Vec<String>,
}

/// Replace a texture's picture (or a material's color texture) with a PNG/JPG. Builds on the
/// current edit, so an alpha patched in earlier stays when the new image is opaque, unless
/// `keep_shape` is false.
#[tauri::command(async)]
pub(crate) fn texture_image<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    path: String,
    png_path: String,
    keep_shape: Option<bool>,
    state: State<AppState>,
) -> Result<TexImage, String> {
    let of = state.mod_no();
    let e = state.edits();
    let v = view_of(open_archive(&state)?, &e);
    let png = std::fs::read(&png_path).map_err(|e| format!("{png_path}: {e}"))?;
    let see_through = dl_preview::picture_has_alpha(&png);
    let (texture, extra, filters) = if path.ends_with(".vmat_c") {
        // The material as an alpha patch left it: its colour texture may have moved.
        let m = v.upto(Kind::Texture, &path).map_err(|e| e.to_string())?;
        let mut all = material_picture_textures(&m);
        if all.is_empty() {
            return Err(format!("{path}: no color texture in this material"));
        }
        let main = all.remove(0);
        let before = v.below(Kind::Texture, &path).map_err(|e| e.to_string())?;
        // On an opaque material the transparency shows only once the material tests alpha; a patched one is patched again.
        if see_through && (dl_preview::opaque_color(&m, &main) || e.mat_edits.contains_key(&path)) {
            // The outline stays out of it when the creator left it out.
            let mask = dl_preview::outline_texture(&m);
            let outline = e.mat_edits.get(&path).is_none_or(|x| mask.is_none_or(|t| x.textures.contains(&t)));
            let mp = material_patch(&v, &e, &path, dl_preview::ColorInput::Picture(&png), outline)?;
            let copies = material_picture_textures(&before).into_iter().skip(1).filter(|t| *t != mp.color_path).collect::<Vec<_>>();
            let c = &mp.color;
            let (texture, width, height, png_width, png_height, transparent) =
                (mp.color_path.clone(), c.width, c.height, c.png_width, c.png_height, c.transparent);
            let (copies, skipped) = image_copies(&v, &path, &copies, &png);
            let also = copies.iter().map(|(p, _)| p.clone()).collect();
            let written = put(&state, of, |e| store_patch(e, &path, mp, Some(png.into()), copies))?;
            let material = written.contains(&path).then_some(path);
            state.previews.clear();
            let _ = app.emit_to("viewer", "textures-changed", ());
            return Ok(TexImage { texture, also, skipped, width, height, png_width, png_height, png_alpha: true, transparent, material, written });
        }
        if let Some(refusal) = if see_through { opaque_users_refusal(&v, &main, Some(&path)) } else { None } {
            return Err(refusal);
        }
        let filters = dl_preview::color_mip_filters(&m, &main);
        (main, all, filters)
    } else {
        if let Some(refusal) = if see_through { opaque_users_refusal(&v, &path, None) } else { None } {
            return Err(refusal);
        }
        (path.clone(), vec![], None)
    };
    let cur = v.upto(Kind::Texture, &texture).map_err(|e| format!("{texture}: {e}"))?;
    let p = dl_preview::replace_image_filtered(&cur, &png, keep_shape.unwrap_or(true), filters).map_err(|e| e.to_string())?;
    let (copies, skipped) = image_copies(&v, &path, &extra, &png);
    let also: Vec<String> = copies.iter().map(|(p, _)| p.clone()).collect();
    // The transparency put in before stays under an opaque picture.
    let alpha = !p.png_alpha && keep_shape.unwrap_or(true) && e.tex_edits.get(&texture).is_some_and(|x| x.alpha);
    let edit = TexEdit { picture: Some(png.into()), alpha, ..TexEdit::new(p.vtex_c.into(), p.transparent) };
    put(&state, of, |e| {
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
    state.previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(TexImage {
        texture,
        also,
        skipped,
        width: p.width,
        height: p.height,
        png_width: p.png_width,
        png_height: p.png_height,
        png_alpha: p.png_alpha,
        transparent: p.transparent,
        material: None,
        written: vec![],
    })
}

/// The shader's other copies of the picture in the material at `path`, or the old one shows through in game: those
/// that take `png`, and those that do not with why.
fn image_copies(v: &View, path: &str, copies: &[String], png: &[u8]) -> (Vec<(String, TexEdit)>, Vec<String>) {
    let see_through = dl_preview::picture_has_alpha(png);
    let picture = Blob::from(png.to_vec());
    let made = |t: &String| -> Result<TexEdit, String> {
        if let Some(refusal) = if see_through { opaque_users_refusal(v, t, Some(path)) } else { None } {
            return Err(refusal);
        }
        let b = v.upto(Kind::Texture, t).map_err(|e| e.to_string())?;
        let x = dl_preview::replace_image(&b, png).map_err(|e| e.to_string())?;
        Ok(TexEdit { picture: Some(picture.clone()), ..TexEdit::new(x.vtex_c.into(), x.transparent) })
    };
    let (mut done, mut skipped) = (vec![], vec![]);
    for t in copies {
        match made(t) {
            Ok(x) => done.push((t.clone(), x)),
            Err(e) => skipped.push(format!("{t}: {e}")),
        }
    }
    (done, skipped)
}

/// What the picture and transparency of a texture or material are now.
#[derive(Debug, Default, Serialize)]
pub(crate) struct TexCards {
    /// The creator's image is in it, and the files to take back for it.
    pub(crate) picture: bool,
    picture_files: Vec<String>,
    /// A PNG's transparency is in it, with the see-through share.
    pub(crate) alpha: bool,
    pub(crate) transparent: f32,
    alpha_files: Vec<String>,
    /// The outline mask was rebuilt with it.
    pub(crate) outline: bool,
}

/// What the Image and Transparency cards of the file at `path` say, read from the edits themselves.
#[tauri::command(async)]
pub(crate) fn texture_cards(path: String, state: State<AppState>) -> Result<TexCards, String> {
    let e = state.edits();
    if !path.ends_with(".vmat_c") {
        let Some(x) = e.tex_edits.get(&path) else { return Ok(TexCards::default()) };
        let files = |on: bool| if on { vec![path.clone()] } else { Vec::new() };
        // Undone together: one file holds both.
        let (picture, alpha) = (x.picture.is_some(), x.alpha);
        return Ok(TexCards { picture, picture_files: files(picture), alpha, transparent: x.transparent, alpha_files: files(alpha), outline: false });
    }
    let v = view_of(open_archive(&state)?, &e);
    let m = v.upto(Kind::Texture, &path).map_err(|e| e.to_string())?;
    // Under a patch the picture may still be on the material's first texture.
    let mut given = material_picture_textures(&m);
    given.extend(v.below(Kind::Texture, &path).map(|m| material_picture_textures(&m)).unwrap_or_default());
    given.sort();
    given.dedup();
    given.retain(|t| e.tex_edits.get(t).is_some_and(|x| x.picture.is_some() && x.shows(t, &path)));
    let main = material_color_texture(&m).and_then(|t| e.tex_edits.get(&t).map(|x| (t, x)));
    let patch = e.mat_edits.get(&path);
    let alpha = patch.is_some() || main.as_ref().is_some_and(|(_, x)| x.alpha);
    let outline = dl_preview::outline_texture(&m).is_some_and(|t| e.tex_edits.contains_key(&t));
    let alpha_files = match patch {
        Some(p) => p.textures.iter().cloned().collect(),
        None => main.iter().filter(|_| alpha).map(|(t, _)| t.clone()).chain(dl_preview::outline_texture(&m).filter(|_| alpha && outline)).collect(),
    };
    Ok(TexCards { picture: !given.is_empty(), picture_files: given, alpha, transparent: main.map_or(0.0, |(_, x)| x.transparent), alpha_files, outline })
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
fn also_given(e: &Edits, path: &str, by: Option<&str>, going: &std::collections::BTreeSet<String>) -> Vec<(String, String)> {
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
    let mut asked = std::collections::BTreeSet::new();
    for p in paths {
        let with = patches_with(e, p);
        match by {
            Some(m) => asked.extend(with.into_iter().filter(|x| x == m)),
            None if with.len() == 1 => asked.extend(with),
            None => {}
        }
    }
    let who = by.map(str::to_owned).or_else(|| asked.first().filter(|_| asked.len() == 1).cloned());
    let mut theirs = std::collections::BTreeSet::new();
    for m in asked {
        theirs.extend(e.mat_edits.remove(&m).into_iter().flat_map(|x| x.textures));
    }
    let going: std::collections::BTreeSet<String> = theirs.iter().chain(paths).cloned().collect();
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
#[tauri::command(async)]
pub(crate) fn texture_revert<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    paths: Option<Vec<String>>,
    material: Option<String>,
    state: State<AppState>,
) -> Result<(), String> {
    let of = state.mod_no();
    let layers = held(&state.vpk).clone();
    change(&state, of, |e| {
        for p in revert_textures(e, paths.as_deref(), material.as_deref()) {
            let (Some(layers), Some(old)) = (layers.clone(), e.tex_edits.get(&p).cloned()) else { continue };
            let v = view_of(layers.clone(), e);
            let given = old.given.iter().filter(|(_, t)| **t != p).map(|(m, t)| (m.clone(), e.tex_edits.get(t).and_then(|x| x.picture.clone())));
            let patched = patches_with(e, &p).into_iter().map(|m| (m.clone(), material_picture(&v, e, &m)));
            let users: Vec<(String, Blob)> = given.chain(patched).filter_map(|(m, b)| Some((m, b?))).collect();
            let own = old.given.values().any(|t| *t == p);
            if own || users.iter().any(|(_, b)| Some(b) == old.picture.as_ref()) {
                continue;
            }
            // It shows the picture that was taken back: made again from the material's own bytes.
            let Some((m, b)) = users.first() else { continue };
            e.tex_edits.remove(&p);
            let made = image_copies(&view_of(layers, e), m, std::slice::from_ref(&p), b).0.pop();
            let given = old.given.clone();
            e.tex_edits.insert(p, made.map_or(old, |(_, x)| TexEdit { given, ..x }));
        }
        Ok(())
    })?;
    state.previews.clear();
    let _ = app.emit_to("viewer", "textures-changed", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let unread = |path: &str| crate::view(&h.state()).unwrap().current(path).unwrap_err().to_string();
        let (no_texture, no_material) = ("m/none.vtex_c", "m/none.vmat_c");
        for cmd in ["texture_alpha", "texture_image"] {
            assert!(give(&h, cmd, SKIN, "gone.png").starts_with("gone.png: "), "{cmd}");
            assert!(give(&h, cmd, SKIN, &junk).starts_with("Could not read this picture: "), "{cmd}");
            assert_eq!(give(&h, cmd, no_texture, &whole), format!("{no_texture}: {}", unread(no_texture)), "{cmd}");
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
