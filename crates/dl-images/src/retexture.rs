//! A creator's picture or transparency put into a texture or a material: what to write, read from a view of the mod.

use std::collections::BTreeSet;
use std::fmt;

use dl_preview::{AlphaPatch, ColorInput, ImagePatch, MaterialPatch, PreviewError, TextureUse};
use dl_workspace::{Blob, Kind, View};
use s2_vpk::VpkError;
use serde::Serialize;

use crate::material::{alpha_refusal, color_texture, picture_textures};

/// Why a texture or material takes no picture or transparency.
#[derive(Debug)]
#[non_exhaustive]
pub enum TextureError {
    /// The texture at `path` cannot be read.
    Texture {
        path: String,
        why: VpkError,
    },
    /// A file cannot be read; nothing is said of which.
    Unread(VpkError),
    /// The material at this path has no color texture.
    NoColor(String),
    /// Other materials would show it wrong.
    Refused(String),
    Preview(PreviewError),
}

impl fmt::Display for TextureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TextureError::Texture { path, why } => write!(f, "{path}: {why}"),
            TextureError::Unread(why) => write!(f, "{why}"),
            TextureError::NoColor(path) => write!(f, "{path}: no color texture in this material"),
            TextureError::Refused(why) => write!(f, "{why}"),
            TextureError::Preview(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for TextureError {}

impl From<PreviewError> for TextureError {
    fn from(e: PreviewError) -> Self {
        TextureError::Preview(e)
    }
}

/// Every material of the mod, the game and the edits, as it is now and as it was before any texture edit.
fn material_versions(v: &View) -> impl Iterator<Item = (String, Blob)> + '_ {
    let mut paths: BTreeSet<String> = v.layers().entries().map(|(_, e)| e.path().to_owned()).filter(|p| p.ends_with(".vmat_c")).collect();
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
fn material_users(v: &View, texture: &str) -> TextureUse {
    dl_preview::texture_users(material_versions(v), texture)
}

/// The refusal of a transparency given to `texture` while materials read its alpha as something else. `by` is the
/// material it was given through, when it was not given by path.
pub fn opaque_users_refusal(v: &View, texture: &str, by: Option<&str>) -> Option<String> {
    let mut users = dl_preview::opaque_color_users(material_versions(v), texture.strip_suffix("_c").unwrap_or(texture));
    users.retain(|(p, _)| Some(p.as_str()) != by);
    alpha_refusal(&users, by)
}

/// Fails when a picture brings a transparency that `texture` must not get.
fn allowed(v: &View, texture: &str, by: Option<&str>, see_through: bool) -> Result<(), TextureError> {
    match see_through.then(|| opaque_users_refusal(v, texture, by)).flatten() {
        Some(why) => Err(TextureError::Refused(why)),
        None => Ok(()),
    }
}

/// The texture at `path` with the alpha of `png`, over the colours of `picture` or its own. It starts from the
/// original, so doing it again replaces the last patch.
pub fn texture_alpha(v: &View, path: &str, png: &[u8], picture: Option<&[u8]>) -> Result<AlphaPatch, TextureError> {
    allowed(v, path, None, dl_preview::picture_has_alpha(png))?;
    let orig = v.below(Kind::Texture, path).map_err(|why| TextureError::Texture { path: path.into(), why })?;
    Ok(dl_preview::patch_alpha(&orig, png, picture, None)?)
}

/// The alpha patch of the material at `path`. `own` are the textures of its last patch.
pub fn material_alpha(v: &View, path: &str, input: ColorInput<'_>, outline: bool, own: &BTreeSet<String>) -> Result<MaterialPatch, TextureError> {
    let m = v.below(Kind::Texture, path).map_err(TextureError::Unread)?;
    let read = |p: &str| v.below(Kind::Texture, p).map(Vec::from).map_err(|e| e.to_string());
    // The material's last patch is replaced, so its files are free again.
    let free = |p: &str| !v.layers().contains(p) && (own.contains(p) || !v.is_edited(p));
    Ok(dl_preview::patch_material_alpha(&m, path, &read, input, outline, &|t| material_users(v, t), &free)?)
}

/// The image file given to the material at `path`: to its colour texture as it is now, or as it was before a patch.
/// `given` tells the image file put into a texture.
pub fn material_picture(v: &View, path: &str, given: impl Fn(&str) -> Option<Blob>) -> Option<Blob> {
    let of = |m: Blob| color_texture(&m).and_then(|t| given(&t));
    v.upto(Kind::Texture, path).ok().and_then(of).or_else(|| v.below(Kind::Texture, path).ok().and_then(of))
}

/// The other copies of its picture that the material at `path` names without its patch.
pub fn unpatched_copies(v: &View, path: &str) -> Vec<String> {
    v.below(Kind::Texture, path).map(|m| picture_textures(&m)).unwrap_or_default().into_iter().skip(1).collect()
}

/// A copy of a material's picture with the new one in it.
pub struct Copied {
    pub path: String,
    pub vtex_c: Vec<u8>,
    pub transparent: f32,
}

/// The shader's other copies of the picture in the material at `path`, or the old one shows through in game: those
/// that take `png`, and those that do not with why.
pub fn image_copies(v: &View, path: &str, copies: &[String], png: &[u8]) -> (Vec<Copied>, Vec<String>) {
    let see_through = dl_preview::picture_has_alpha(png);
    let made = |t: &str| -> Result<Copied, TextureError> {
        allowed(v, t, Some(path), see_through)?;
        let b = v.upto(Kind::Texture, t).map_err(TextureError::Unread)?;
        let x = dl_preview::replace_image(&b, png)?;
        Ok(Copied { path: t.to_owned(), vtex_c: x.vtex_c, transparent: x.transparent })
    };
    let (mut done, mut skipped) = (vec![], vec![]);
    for t in copies {
        match made(t) {
            Ok(x) => done.push(x),
            Err(e) => skipped.push(format!("{t}: {e}")),
        }
    }
    (done, skipped)
}

/// How a picture gets into the game.
pub enum Imaged {
    /// Through the material, which had to be made see-through or was before.
    Material(Box<MaterialPatch>),
    /// In this texture alone.
    Texture(String, ImagePatch),
}

/// A picture put into a texture or a material.
pub struct NewImage {
    pub made: Imaged,
    /// The other copies of the picture in the material that changed too.
    pub copies: Vec<Copied>,
    /// Copies that keep the old picture, with why.
    pub skipped: Vec<String>,
}

/// The picture `png` in the texture or material at `path`, built on the edits so far. An opaque one keeps the
/// transparency when `keep_shape`. `patched` are the textures of the material's alpha patch, when it has one.
pub fn image(v: &View, path: &str, png: &[u8], keep_shape: bool, patched: Option<&BTreeSet<String>>) -> Result<NewImage, TextureError> {
    let see_through = dl_preview::picture_has_alpha(png);
    let (texture, extra, filters) = if path.ends_with(".vmat_c") {
        // The material as an alpha patch left it: its colour texture may have moved.
        let m = v.upto(Kind::Texture, path).map_err(TextureError::Unread)?;
        let mut all = picture_textures(&m);
        if all.is_empty() {
            return Err(TextureError::NoColor(path.into()));
        }
        let main = all.remove(0);
        // On an opaque material the transparency shows only once the material tests alpha; a patched one is patched again.
        if see_through && (dl_preview::opaque_color(&m, &main) || patched.is_some()) {
            return through_material(v, path, png, &m, patched);
        }
        allowed(v, &main, Some(path), see_through)?;
        let filters = dl_preview::color_mip_filters(&m, &main);
        (main, all, filters)
    } else {
        allowed(v, path, None, see_through)?;
        (path.to_owned(), vec![], None)
    };
    let cur = v.upto(Kind::Texture, &texture).map_err(|why| TextureError::Texture { path: texture.clone(), why })?;
    let p = dl_preview::replace_image_filtered(&cur, png, keep_shape, filters)?;
    let (copies, skipped) = image_copies(v, path, &extra, png);
    Ok(NewImage { made: Imaged::Texture(texture, p), copies, skipped })
}

/// A see-through picture for a UI image of another shape, padded so that it is not stretched. None: it goes in as it is.
pub fn fitted(v: &View, path: &str, png: &[u8]) -> Result<Option<dl_preview::Fitted>, TextureError> {
    if !(path.starts_with("panorama/") && path.ends_with(".vtex_c")) {
        return Ok(None);
    }
    let cur = v.upto(Kind::Texture, path).map_err(|why| TextureError::Texture { path: path.to_owned(), why })?;
    Ok(dl_preview::fit_picture(&cur, png)?)
}

/// The part `frame` of a picture, as large as the texture at `path`, or the color texture of the material there.
pub fn framed(v: &View, path: &str, png: &[u8], frame: dl_preview::Frame) -> Result<dl_preview::Fitted, TextureError> {
    let texture = if path.ends_with(".vmat_c") {
        let m = v.upto(Kind::Texture, path).map_err(TextureError::Unread)?;
        picture_textures(&m).into_iter().next().ok_or_else(|| TextureError::NoColor(path.into()))?
    } else {
        path.to_owned()
    };
    let cur = v.upto(Kind::Texture, &texture).map_err(|why| TextureError::Texture { path: texture.clone(), why })?;
    Ok(dl_preview::frame_picture(&cur, png, frame)?)
}

/// A see-through picture given to the material at `path`, which is `m` now.
fn through_material(v: &View, path: &str, png: &[u8], m: &[u8], patched: Option<&BTreeSet<String>>) -> Result<NewImage, TextureError> {
    // The outline stays out of it when the creator left it out.
    let outline = patched.is_none_or(|own| dl_preview::outline_texture(m).is_none_or(|t| own.contains(&t)));
    let none = BTreeSet::new();
    let mp = material_alpha(v, path, ColorInput::Picture(png), outline, patched.unwrap_or(&none))?;
    let copies: Vec<String> = unpatched_copies(v, path).into_iter().filter(|t| *t != mp.color_path).collect();
    let (copies, skipped) = image_copies(v, path, &copies, png);
    Ok(NewImage { made: Imaged::Material(Box::new(mp)), copies, skipped })
}

/// What was put into a texture.
#[derive(Debug, Clone, Copy, Default)]
pub struct Put {
    /// The creator's image is in it; for a material, the image that material was given.
    pub picture: bool,
    /// A PNG's transparency is in it.
    pub alpha: bool,
    pub transparent: f32,
}

/// What the picture and transparency of a texture or material are now.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct TexCards {
    /// The creator's image is in it, and the files to take back for it.
    pub picture: bool,
    pub picture_files: Vec<String>,
    /// A PNG's transparency is in it, with the see-through share.
    pub alpha: bool,
    pub transparent: f32,
    pub alpha_files: Vec<String>,
    /// The outline mask was rebuilt with it.
    pub outline: bool,
}

impl TexCards {
    /// Of the texture at `path`.
    pub fn of_texture(path: &str, put: Option<Put>) -> TexCards {
        let Some(x) = put else { return TexCards::default() };
        let files = |on: bool| if on { vec![path.to_owned()] } else { Vec::new() };
        // Undone together: one file holds both.
        TexCards {
            picture: x.picture,
            picture_files: files(x.picture),
            alpha: x.alpha,
            transparent: x.transparent,
            alpha_files: files(x.alpha),
            outline: false,
        }
    }

    /// Of the material at `path`. `patched` are the textures of its alpha patch, `put` tells what is in a texture.
    pub fn of_material(v: &View, path: &str, patched: Option<&BTreeSet<String>>, put: impl Fn(&str) -> Option<Put>) -> Result<TexCards, TextureError> {
        let m = v.upto(Kind::Texture, path).map_err(TextureError::Unread)?;
        // Under a patch the picture may still be on the material's first texture.
        let mut given = picture_textures(&m);
        given.extend(v.below(Kind::Texture, path).map(|m| picture_textures(&m)).unwrap_or_default());
        given.sort();
        given.dedup();
        given.retain(|t| put(t).is_some_and(|x| x.picture));
        let main = color_texture(&m).and_then(|t| put(&t).map(|x| (t, x)));
        let alpha = patched.is_some() || main.as_ref().is_some_and(|(_, x)| x.alpha);
        let mask = dl_preview::outline_texture(&m).filter(|t| put(t).is_some());
        let outline = mask.is_some();
        let transparent = main.as_ref().map_or(0.0, |(_, x)| x.transparent);
        let alpha_files = match patched {
            Some(own) => own.iter().cloned().collect(),
            None if alpha => main.into_iter().map(|(t, _)| t).chain(mask).collect(),
            None => Vec::new(),
        };
        Ok(TexCards { picture: !given.is_empty(), picture_files: given, alpha, transparent, alpha_files, outline })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::tests::material;
    use s2_vpk::{Layers, VpkArchive};

    const A: &str = "m/a.vmat_c";
    const SKIN: &str = "m/skin.vtex_c";
    const COPY: &str = "m/copy.vtex_c";
    const MASK: &str = "m/mask.vtex_c";

    struct Dir(std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn texture(px: [u8; 4]) -> Vec<u8> {
        s2_texture::png_texture(&s2_texture::Image::rgba8(8, 8, px.repeat(64)).unwrap(), s2_texture::Flags(0)).unwrap()
    }

    fn png(px: [u8; 4]) -> Vec<u8> {
        dl_preview::texture_to_png(&texture(px), 8).unwrap().png
    }

    /// A mod of a material with a colour texture, a copy of it and an outline mask, and one material without any.
    fn mod_of(name: &str) -> (Dir, View) {
        let d = Dir(std::env::temp_dir().join(format!("df-retexture-{name}-{}", std::process::id())));
        std::fs::create_dir_all(&d.0).unwrap();
        let textures = [("g_tColor", "m/skin.vtex"), ("g_tNprTransmissiveColor", "m/copy.vtex"), ("g_tNprOutlineMask", "m/mask.vtex")];
        let mut files = vec![(A.to_string(), material(&textures)), ("m/bare.vmat_c".into(), material(&[]))];
        files.extend([SKIN, COPY].map(|p| (p.to_string(), texture([10, 20, 30, 255]))));
        let vpk = d.0.join("mod_dir.vpk");
        s2_vpk::write_vpk(&vpk, &files).unwrap();
        let v = View::new(std::sync::Arc::new(Layers::new(VpkArchive::open(&vpk).unwrap(), None)));
        (d, v)
    }

    fn first_pixel(vtex_c: &[u8]) -> [u8; 4] {
        let s2_texture::Pixels::Rgba8(px) = s2_texture::Texture::parse(vtex_c).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
        [px[0], px[1], px[2], px[3]]
    }

    #[test]
    fn a_picture_goes_into_the_colour_texture_and_its_copies() {
        let (_d, v) = mod_of("image");
        let new = image(&v, A, &png([200, 60, 40, 255]), true, None).unwrap();
        let Imaged::Texture(texture, p) = new.made else { panic!("an opaque picture needs no patch") };
        assert_eq!((texture.as_str(), first_pixel(&p.vtex_c)), (SKIN, [200, 60, 40, 255]));
        assert_eq!(new.copies.iter().map(|c| (c.path.as_str(), first_pixel(&c.vtex_c))).collect::<Vec<_>>(), [(COPY, [200, 60, 40, 255])]);
        assert!(new.skipped.is_empty());
    }

    #[test]
    fn a_copy_that_cannot_be_read_is_told_and_left() {
        let (_d, v) = mod_of("copies");
        let (done, skipped) = image_copies(&v, A, &["m/none.vtex_c".into(), COPY.into()], &png([200, 60, 40, 255]));
        assert_eq!(done.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), [COPY]);
        assert!(skipped.len() == 1 && skipped[0].starts_with("m/none.vtex_c: "), "{skipped:?}");
    }

    #[test]
    fn what_cannot_take_a_picture_says_why() {
        let (_d, v) = mod_of("refusals");
        let whole = png([200, 60, 40, 255]);
        let said = |path: &str, png: &[u8]| image(&v, path, png, true, None).err().map(|e| e.to_string()).unwrap_or_default();
        let unread = |path: &str| v.current(path).unwrap_err().to_string();
        assert_eq!(said("m/bare.vmat_c", &whole), "m/bare.vmat_c: no color texture in this material");
        assert_eq!(said("m/none.vmat_c", &whole), unread("m/none.vmat_c"));
        assert_eq!(said("m/none.vtex_c", &whole), format!("m/none.vtex_c: {}", unread("m/none.vtex_c")));
        assert!(said(SKIN, b"no").starts_with("Could not read this picture: "));
        let e = texture_alpha(&v, "m/none.vtex_c", &whole, None).err().map(|e| e.to_string());
        assert_eq!(e, Some(format!("m/none.vtex_c: {}", unread("m/none.vtex_c"))));
    }

    #[test]
    fn the_image_given_before_a_patch_is_still_found() {
        let (_d, v) = mod_of("given");
        let moved = material(&[("g_tColor", "m/skin_2.vtex")]);
        let v = v.with(Kind::Texture, [(A.to_string(), Blob::from(moved))]);
        let on = |at: &'static str| material_picture(&v, A, move |t| (t == at).then(|| Blob::from_static(b"png")));
        assert!(on("m/skin_2.vtex_c").is_some() && on(SKIN).is_some() && on(COPY).is_none());
        assert_eq!(unpatched_copies(&v, A), [COPY]);
    }

    #[test]
    fn the_cards_name_the_files_to_take_back() {
        let (_d, v) = mod_of("cards");
        assert_eq!(TexCards::of_texture(SKIN, None), TexCards::default());
        let both = Put { picture: true, alpha: true, transparent: 0.5 };
        let c = TexCards::of_texture(SKIN, Some(both));
        assert_eq!((c.picture_files, c.alpha_files, c.outline), (vec![SKIN.to_string()], vec![SKIN.to_string()], false));
        let of = |patched: Option<&BTreeSet<String>>, on: &[&str], x: Put| TexCards::of_material(&v, A, patched, |t| on.contains(&t).then_some(x)).unwrap();
        assert_eq!(of(None, &[], both), TexCards::default());
        let c = of(None, &[SKIN, COPY, MASK], both);
        assert_eq!((c.picture_files, c.alpha_files), (vec![COPY.to_string(), SKIN.into()], vec![SKIN.to_string(), MASK.into()]));
        assert_eq!((c.picture, c.alpha, c.outline, c.transparent), (true, true, true, 0.5));
        // An opaque picture: nothing to take back for the transparency.
        let c = of(None, &[SKIN], Put { alpha: false, ..both });
        assert_eq!((c.picture, c.alpha, c.alpha_files), (true, false, vec![]));
        // A patch takes all of its textures back.
        let own = BTreeSet::from(["m/a_2.vtex_c".to_string(), "m/b_2.vtex_c".into()]);
        let c = of(Some(&own), &[], both);
        assert_eq!((c.alpha, c.alpha_files), (true, own.into_iter().collect()));
    }
}
