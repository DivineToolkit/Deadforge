//! Put a PNG's transparency into a compiled texture (`.vtex_c`).
//!
//! Some mod build pipelines compile a color texture without its alpha (the material's
//! translucency slot was left empty), so alpha-tested parts such as hair cards render as
//! solid black. This keeps the texture's own colors and only replaces its alpha with the
//! PNG's, scaled to the texture's size, then re-encodes every mip in the original format.

use image::{imageops::FilterType, GrayImage};
use s2_texture::{Error, Flags, Format, Image, MipFilters, Pixels, Texture};

use crate::PreviewError;
use std::io::Cursor;

/// A padded picture, and the size of the one it was made from.
pub type Fitted = (Vec<u8>, (u32, u32));

/// The texture, refused on its header alone when it cannot be written.
fn parsed<'a>(vtex_c: &'a [u8], hdr: &str) -> Result<Texture<'a>, PreviewError> {
    let tex = Texture::parse(vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let h = tex.header();
    let refused = |t: String| Err(PreviewError::Refused(t));
    if matches!(h.format, Format::BC6H | Format::RGBA16161616F) {
        return Err(PreviewError::Decode(hdr.into()));
    }
    if h.flags.contains(Flags::VOLUME) {
        return refused(Error::Volume.to_string());
    }
    if matches!(h.format, Format::JPEG_RGBA8888 | Format::JPEG_DXT5) {
        return refused("this texture holds an inline JPEG, which cannot be replaced yet".into());
    }
    let writable = matches!(h.format, Format::RGBA8888 | Format::BGRA8888 | Format::DXT1 | Format::DXT5 | Format::ATI1N | Format::ATI2N | Format::BC7);
    if !writable && !h.format.is_inline() {
        return refused(format!("this texture is {}, a format that cannot be written", h.format));
    }
    Ok(tex)
}

/// The first layer of `tex` at the stored size, as 8-bit pixels; compressed mips are read as they are.
fn stored(tex: &Texture<'_>, hdr: &str) -> Result<(Vec<u8>, u32, u32), PreviewError> {
    let img = tex.decode(0, 0).map_err(|e| PreviewError::Decode(crate::described(tex, e)))?;
    match img.pixels {
        Pixels::Rgba8(px) => Ok((px, img.width, img.height)),
        _ => Err(PreviewError::Decode(hdr.into())),
    }
}

/// How `tex` is named when it keeps no transparency in game, and the refusal of a picture with some.
fn opaque_only(tex: &Texture<'_>) -> Option<(String, String)> {
    let h = tex.header();
    if (h.format == Format::DXT5 && tex.is_ycocg()) || (h.format.is_inline() && h.flags.contains(Flags::YCOCG_DXT5)) {
        let name =
            if h.format.is_inline() { format!("{} (the game makes it YCoCg DXT5)", h.format) } else { "YCoCg DXT5 (its alpha holds the brightness)".into() };
        return Some((name, Error::YcocgAlpha.to_string()));
    }
    match h.format {
        Format::DXT1 => Some((h.format.to_string(), Error::Dxt1Alpha.to_string())),
        Format::ATI1N | Format::ATI2N => Some((h.format.to_string(), format!("an {} texture keeps no transparency, so the image must be opaque", h.format))),
        _ => None,
    }
}

/// A failed write: what the game's format cannot hold as the crate says it, anything else as a failed re-encode of `text`.
fn failed(text: &str) -> impl Fn(Error) -> PreviewError + '_ {
    move |e| match e {
        Error::YcocgAlpha | Error::Dxt1Alpha | Error::Volume => PreviewError::Refused(e.to_string()),
        e => PreviewError::Refused(format!("re-encoding the {text} failed: {e}")),
    }
}

/// `image` (the stored size) written as the game reads it: an inline picture as a new inline PNG with the original's
/// flags, any other texture with every mip of its first layer rebuilt, with `filters` when given.
fn written(tex: &Texture<'_>, image: &Image, filters: Option<MipFilters>) -> Result<Vec<u8>, PreviewError> {
    let h = tex.header();
    // The compiler refuses other filters on a side that is not a power of two.
    let filters = filters.filter(|f| f.is_box() || (h.width.is_power_of_two() && h.height.is_power_of_two()));
    match filters {
        _ if h.format.is_inline() => tex.png_replacement(image),
        Some(f) => tex.replace_filtered(0, image, f),
        None => tex.replace(0, image),
    }
    .map_err(failed("texture"))
}

/// A texture of a few pixels made big enough for a picture of `pw` x `ph`, all in `colour`.
fn enlarged(colour: [u8; 4], pw: u32, ph: u32) -> (Vec<u8>, u32, u32) {
    let side = |n: u32| n.next_power_of_two().clamp(FLAT, 2048);
    let (w, h) = (side(pw), side(ph));
    (colour.repeat((w * h) as usize), w, h)
}

/// [`written`] for an `image` that is not of the texture's size.
fn resized(tex: &Texture<'_>, image: &Image, filters: Option<MipFilters>) -> Result<Vec<u8>, PreviewError> {
    if tex.header().format.is_inline() {
        return written(tex, image, filters);
    }
    tex.resize_filtered(image, filters.unwrap_or_else(|| tex.mip_filters())).map_err(failed("texture"))
}

/// The mip filters the compiler gives `texture` as the colour texture of `vmat_c`, from what its alpha means there;
/// `None` when the material is not read, its shader not covered, or `texture` is not its colour texture.
pub fn color_mip_filters(vmat_c: &[u8], texture: &str) -> Option<MipFilters> {
    let m = s2_material::Material::parse(vmat_c).ok()?;
    let c = s2_material::alpha::color_alpha(&m)?;
    let named = c.texture?;
    if !texture.strip_suffix("_c").unwrap_or(texture).eq_ignore_ascii_case(named) {
        return None;
    }
    c.packing?.texture_filters()
}

/// What gives the colour texture its new alpha: a PNG's alpha alone, or a whole new picture.
#[derive(Clone, Copy)]
pub enum ColorInput<'a> {
    /// `png`'s transparency over the colours of `picture`, or of the texture itself.
    Alpha {
        png: &'a [u8],
        picture: Option<&'a [u8]>,
    },
    Picture(&'a [u8]),
}

/// Whether `png` has transparency a patch keeps (an alpha below 250 somewhere).
pub fn picture_has_alpha(png: &[u8]) -> bool {
    image::load_from_memory(png).is_ok_and(|src| src.color().has_alpha() && src.to_rgba8().pixels().any(|p| p.0[3] < 250))
}

/// A see-through `png` of another shape than the texture, fitted whole into a clear picture of the texture's own size
/// and so not stretched. None when it needs none.
pub fn fit_picture(vtex_c: &[u8], png: &[u8]) -> Result<Option<Fitted>, PreviewError> {
    // What cannot be read is told by the replacement.
    let Ok(src) = image::load_from_memory(png) else { return Ok(None) };
    if !src.color().has_alpha() {
        return Ok(None);
    }
    let src = src.into_rgba8();
    // A few clear pixels do not make a cut-out: from one in a hundred on.
    if src.pixels().filter(|p| p.0[3] < 250).count() * 100 < src.pixels().len() {
        return Ok(None);
    }
    let (w, h) = crate::shown_size(&parsed(vtex_c, "HDR textures cannot take a PNG")?);
    let (pw, ph) = src.dimensions();
    let (wide, tall) = (u64::from(pw) * u64::from(h), u64::from(ph) * u64::from(w));
    // A flat texture grows to the picture's size; within a hundredth the shape is the same.
    if w.max(h) <= FLAT || wide.abs_diff(tall) * 100 <= wide.max(tall) {
        return Ok(None);
    }
    // Made small first: a clear picture at the picked one's scale could take gigabytes.
    let part = |of: u32, by: u32, over: u32| ((u64::from(of) * u64::from(by) + u64::from(over) / 2) / u64::from(over)).max(1) as u32;
    let (nw, nh) = if wide > tall { (w, part(ph, w, pw).min(h)) } else { (part(pw, h, ph).min(w), h) };
    // Nothing would be left clear.
    if (nw, nh) == (w, h) {
        return Ok(None);
    }
    let small = image::imageops::resize(&src, nw, nh, FilterType::Lanczos3);
    let mut canvas = image::RgbaImage::new(w, h);
    image::imageops::replace(&mut canvas, &small, i64::from((w - nw) / 2), i64::from((h - nh) / 2));
    let mut out = Cursor::new(Vec::new());
    canvas.write_to(&mut out, image::ImageFormat::Png).map_err(|e| PreviewError::Picture(e.to_string()))?;
    Ok(Some((out.into_inner(), (pw, ph))))
}

/// The colour alpha of the material, when `texture` is its colour texture.
fn color_of<'m>(m: &'m s2_material::Material<'_>, texture: &str) -> Option<s2_material::alpha::ColorAlpha<'m>> {
    let c = s2_material::alpha::color_alpha(m)?;
    c.texture.is_some_and(|t| t.eq_ignore_ascii_case(texture.strip_suffix("_c").unwrap_or(texture))).then_some(c)
}

/// An alpha that holds something other than transparency.
fn opaque_meaning(c: &s2_material::alpha::ColorAlpha<'_>) -> bool {
    use s2_material::alpha::AlphaMeaning;
    !matches!(c.meaning, AlphaMeaning::Translucency(_) | AlphaMeaning::Conflicting)
}

/// Whether `texture` is the colour texture of `vmat_c` and its alpha means no transparency there.
pub fn opaque_color(vmat_c: &[u8], texture: &str) -> bool {
    s2_material::Material::parse(vmat_c).is_ok_and(|m| color_of(&m, texture).is_some_and(|c| opaque_meaning(&c)))
}

/// What a material that is not see-through does with its colour texture's alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlphaUse {
    /// Another meaning, which the alpha patch can change.
    Patchable,
    /// Another meaning, which the patch does not take.
    Fixed,
    /// It names the texture and could not be read.
    Unreadable,
}

/// Whether the raw bytes of a material can name a texture called `name` (lower case).
fn may_name(b: &[u8], name: &str) -> bool {
    b.windows(name.len().max(1)).any(|w| w.eq_ignore_ascii_case(name.as_bytes()))
}

fn has_reference_list(b: &[u8]) -> bool {
    s2_resource::Resource::parse(b).is_ok_and(|r| r.find(s2_resource::FourCC::RERL).is_some())
}

/// Materials whose colour texture is `texture` with an alpha that is no transparency, and those that name it and cannot be read.
pub fn opaque_color_users<B: AsRef<[u8]>>(materials: impl Iterator<Item = (String, B)>, texture: &str) -> Vec<(String, AlphaUse)> {
    use s2_material::alpha::{plan, AlphaMode};
    let mut out = std::collections::BTreeMap::<String, AlphaUse>::new();
    let name = texture.rsplit('/').next().unwrap_or(texture).to_ascii_lowercase();
    for (path, bytes) in materials {
        let b = bytes.as_ref();
        let named = may_name(b, &name);
        if !named && has_reference_list(b) {
            continue;
        }
        let used = match s2_material::Material::parse(b) {
            Err(_) if named => AlphaUse::Unreadable,
            Err(_) => continue,
            Ok(m) if !color_of(&m, texture).is_some_and(|c| opaque_meaning(&c)) => continue,
            Ok(m) if plan(&m, AlphaMode::AlphaTest).is_ok_and(|p| p.blockers.is_empty()) => AlphaUse::Patchable,
            Ok(_) => AlphaUse::Fixed,
        };
        let worst = out.entry(path).or_insert(used);
        *worst = used.max(*worst);
    }
    out.into_iter().collect()
}

/// An alpha patch on a material: the material as its alpha plan leaves it and the textures the plan asks for.
pub struct MaterialPatch {
    pub mode: s2_material::alpha::AlphaMode,
    /// The rebuilt material; `None` when the plan leaves it as it was.
    pub material: Option<Vec<u8>>,
    /// Where the colour texture goes (`.vtex_c`): its own path, or a new one when other materials share it.
    pub color_path: String,
    pub color: AlphaPatch,
    /// The metalness texture the material names now (`.vtex_c`), with its bytes when built here.
    pub metalness: Option<(String, Option<Vec<u8>>)>,
    /// The rebuilt outline mask (`.vtex_c`): its own path, or a new one when other materials share it.
    pub outline: Option<(String, Vec<u8>)>,
}

/// The slot of the outline mask an alpha patch rebuilds.
const OUTLINE_SLOT: &str = "g_tNprOutlineMask";
const TRANSMISSIVE_SLOT: &str = "g_tNprTransmissiveColor";

fn refused(text: String) -> PreviewError {
    PreviewError::Refused(format!("{text}; nothing was written"))
}

/// The materials that name a texture.
#[derive(Default)]
pub struct TextureUse {
    pub read: s2_material::alpha::TextureUsers,
    /// Those that could not be read: they count as users.
    pub unreadable: Vec<String>,
}

impl TextureUse {
    /// Whether materials other than `path` name `texture`.
    fn others(&self, texture: &str, path: &str) -> bool {
        self.read.users(texture).iter().chain(&self.unreadable).any(|p| !p.eq_ignore_ascii_case(path))
    }
}

/// Which of `materials` (path, bytes) name `texture` (a `.vtex` reference).
pub fn texture_users<B: AsRef<[u8]>>(materials: impl Iterator<Item = (String, B)>, texture: &str) -> TextureUse {
    let mut users = TextureUse::default();
    let name = texture.rsplit('/').next().unwrap_or(texture).to_ascii_lowercase();
    for (path, bytes) in materials {
        let b = bytes.as_ref();
        let named = may_name(b, &name);
        if !named && has_reference_list(b) {
            continue;
        }
        match s2_material::Material::parse(b) {
            Ok(m) if m.textures().any(|(_, t)| t.eq_ignore_ascii_case(texture)) => users.read.add(&path, &m),
            Err(_) if named => users.unreadable.push(path),
            _ => {}
        }
    }
    users
}

/// The outline mask of `vmat_c` (`.vtex_c`) that an alpha patch rebuilds.
pub fn outline_texture(vmat_c: &[u8]) -> Option<String> {
    let m = s2_material::Material::parse(vmat_c).ok()?;
    outline_slot(&m).map(|t| format!("{t}_c"))
}

fn outline_slot(m: &s2_material::Material<'_>) -> Option<String> {
    match m.get(s2_material::Kind::Texture, OUTLINE_SLOT) {
        Some(s2_material::Value::Texture(t)) if !t.to_ascii_lowercase().starts_with("materials/default/") => Some(t.to_owned()),
        _ => None,
    }
}

/// `base` with `.vtex_c`, else the first of `_2`, `_3`, ... that `free` says no other file holds.
fn new_texture_path(base: &str, free: &dyn Fn(&str) -> bool) -> Result<String, PreviewError> {
    (1..1000)
        .map(|n| if n == 1 { format!("{base}.vtex_c") } else { format!("{base}_{n}.vtex_c") })
        .find(|p| free(p))
        .ok_or_else(|| refused(format!("no free name for {base}.vtex_c")))
}

/// The image the compiler's default metalness is made from.
const DEFAULT_METAL_INPUT: &str = "materials/default/default_metal.tga";

/// The most that compression leaves of the default metalness, which is 0.
const DEFAULT_METAL_NOISE: u8 = 4;
/// A colour texture at most this wide and high is one flat colour, with no room for a pattern or a picture.
const FLAT: u32 = 4;

/// Whether the edit info of a colour texture names the default metalness image among its inputs; `None` without inputs.
fn default_metal_input(vtex_c: &[u8]) -> Option<bool> {
    let r = s2_resource::Resource::parse(vtex_c).ok()?;
    let v = s2_kv3::decode(r.find(s2_resource::FourCC::RED2)?.1).ok()?.to_value();
    let files: Vec<&str> = ["m_InputDependencies", "m_AdditionalInputDependencies"]
        .iter()
        .filter_map(|k| v.get(k).and_then(|a| a.as_array()))
        .flatten()
        .filter_map(|o| o.get("m_RelativeFilename").and_then(|s| s.as_str()))
        .collect();
    (!files.is_empty()).then(|| files.iter().any(|f| f.replace('\\', "/").eq_ignore_ascii_case(DEFAULT_METAL_INPUT)))
}

/// Gives the colour texture of `vmat_c` a new alpha and applies the material's alpha plan so it shows in game.
pub fn patch_material_alpha(
    vmat_c: &[u8],
    material_path: &str,
    read: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    input: ColorInput<'_>,
    outline: bool,
    users: &dyn Fn(&str) -> TextureUse,
    free: &dyn Fn(&str) -> bool,
) -> Result<MaterialPatch, PreviewError> {
    use s2_material::alpha::{self, AlphaMeaning, AlphaMode, PlanNote, PlanOptions};
    use s2_material::{Material, TextureOrigin};
    // The texture alone can still take it.
    const BY_PATH: &str = "you can open its color texture and add the transparency there";
    let mut m = Material::parse(vmat_c).map_err(|e| refused(format!("this material could not be read ({e}); {BY_PATH}")))?;
    let c = alpha::color_alpha(&m).ok_or_else(|| refused(format!("{} is not a shader the alpha rules cover; {BY_PATH}", m.shader())))?;
    let mode = match c.meaning {
        AlphaMeaning::Translucency(mode) => mode,
        AlphaMeaning::Conflicting => return Err(refused("this material sets both alpha test and translucency, which its shader forbids".into())),
        _ => AlphaMode::AlphaTest,
    };
    let index = c.texture.map(users).unwrap_or_default();
    let plan = alpha::plan_with(&m, mode, PlanOptions::new().users(&index.read, material_path)).map_err(|e| refused(e.to_string()))?;
    if !plan.blockers.is_empty() {
        return Err(refused(format!("its shader forbids {} with translucency", plan.blockers.join(", "))));
    }
    let texture = plan.color.texture.clone().ok_or_else(|| refused(format!("this material names no {}", plan.color.slot)))?;
    let mask = outline_slot(&m).filter(|_| outline);
    if mask.as_ref().is_some_and(|t| t.eq_ignore_ascii_case(&texture)) {
        return Err(refused(format!("this material names {texture} as its color texture and its outline mask")));
    }
    let orig_path = format!("{texture}_c");
    let orig = read(&orig_path).map_err(|e| refused(format!("{orig_path}: {e}")))?;
    let color = match input {
        ColorInput::Alpha { png, picture } => patch_alpha(&orig, png, picture, plan.color.packing.texture_filters())?,
        ColorInput::Picture(png) => {
            let (p, alpha) = replaced(&orig, png, true, plan.color.packing.texture_filters())?;
            AlphaPatch {
                vtex_c: p.vtex_c,
                width: p.width,
                height: p.height,
                png_width: p.png_width,
                png_height: p.png_height,
                transparent: p.transparent,
                alpha,
            }
        }
    };
    let stem = material_path.strip_suffix(".vmat_c").unwrap_or(material_path).to_ascii_lowercase();
    let shared = !index.unreadable.is_empty() || plan.notes.iter().any(|n| matches!(n, PlanNote::SharedColorTexture { .. }));
    let color_path = if shared { new_texture_path(&format!("{stem}_color"), free)? } else { orig_path };
    // A mask other materials name is written under a new name, as the colour texture.
    let mut mask_moved = false;
    let outline = match &mask {
        None => None,
        Some(t) => {
            let at = format!("{t}_c");
            let bytes = outline_mask(&read(&at).map_err(|e| refused(format!("{at}: {e}")))?, &color.alpha)?;
            mask_moved = users(t).others(t, material_path);
            Some((if mask_moved { new_texture_path(&format!("{stem}_outline"), free)? } else { at }, bytes))
        }
    };
    let metalness = match &plan.metalness {
        None => None,
        Some(mp) => {
            let tex = parsed(&orig, "HDR textures cannot take a PNG alpha")?;
            let (rgba, w, h) = stored(&tex, "HDR textures cannot take a PNG alpha")?;
            // The compiler names the default where the input was its default image, whatever compression left.
            // Anything above that noise was painted in later.
            let most = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).max().unwrap_or(0);
            let default = match default_metal_input(&orig) {
                Some(named) => named && most <= DEFAULT_METAL_NOISE,
                None => most == 0,
            };
            if default {
                Some((format!("{}_c", mp.zero_texture), None))
            } else {
                let red: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[3], 0, 0, 255]).collect();
                let img = Image::rgba8(w, h, red).map_err(failed("metalness texture"))?;
                let bytes = s2_texture::ati1n_texture(&img).map_err(failed("metalness texture"))?;
                Some((new_texture_path(&format!("{stem}_metal"), free)?, Some(bytes)))
            }
        }
    };
    let unc = |p: &str| p.strip_suffix("_c").unwrap_or(p).to_owned();
    plan.apply(&mut m, metalness.as_ref().map(|(p, _)| unc(p)).as_deref()).map_err(|e| refused(e.to_string()))?;
    // The game's alpha-tested materials list the default as a child, as the compiler built it for them.
    if let (Some(mp), Some((_, None))) = (&plan.metalness, &metalness) {
        m.set_texture_as(mp.slot, mp.zero_texture, TextureOrigin::Compiled).map_err(|e| refused(e.to_string()))?;
    }
    if shared {
        // The light that shines through is coloured by the same picture.
        let mut slots = vec![plan.color.slot.to_owned()];
        slots.extend(m.textures().filter(|(s, t)| s.starts_with(TRANSMISSIVE_SLOT) && t.eq_ignore_ascii_case(&texture)).map(|(s, _)| s.to_owned()));
        for slot in slots {
            m.set_texture_as(&slot, &unc(&color_path), TextureOrigin::Standalone).map_err(|e| refused(e.to_string()))?;
        }
    }
    if let Some((p, _)) = outline.as_ref().filter(|_| mask_moved) {
        m.set_texture_as(OUTLINE_SLOT, &unc(p), TextureOrigin::Standalone).map_err(|e| refused(e.to_string()))?;
    }
    let material = if plan.edits.is_empty() && !shared && !mask_moved { None } else { Some(m.to_bytes().map_err(|e| refused(e.to_string()))?) };
    Ok(MaterialPatch { mode, material, color_path, color, metalness, outline })
}

/// The rebuilt texture and how much of it is now see-through.
pub struct AlphaPatch {
    pub vtex_c: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub png_width: u32,
    pub png_height: u32,
    /// Share of pixels with alpha below 50%, 0..1.
    pub transparent: f32,
    /// The new alpha at the texture's size, for [`outline_mask`].
    pub alpha: GrayImage,
}

/// `vtex_c`: the compiled texture. `png`: an image whose alpha channel is the wanted mask
/// (any size; it is scaled to the texture, but a flat colour texture of a few pixels is written at the PNG's size).
/// `picture`: an image whose colours it gets too. `filters`: the mips its material asks for, else its own.
/// Fails when nothing of the PNG's transparency would be left.
pub fn patch_alpha(vtex_c: &[u8], png: &[u8], picture: Option<&[u8]>, filters: Option<MipFilters>) -> Result<AlphaPatch, PreviewError> {
    let hdr = "HDR textures cannot take a PNG alpha";
    let tex = parsed(vtex_c, hdr)?;
    // These keep no transparency in game: the patch would show nothing.
    if let Some((what, _)) = opaque_only(&tex) {
        return Err(PreviewError::Refused(format!("this texture is {what}, which keeps no transparency, so it cannot take a PNG alpha")));
    }

    let src = image::load_from_memory(png).map_err(|e| PreviewError::Picture(e.to_string()))?;
    if !src.color().has_alpha() {
        return Err(PreviewError::Refused("this PNG has no alpha channel (save it as RGBA)".into()));
    }
    let src = src.to_rgba8();
    let (pw, ph) = src.dimensions();
    let mask = GrayImage::from_fn(pw, ph, |x, y| image::Luma([src.get_pixel(x, y).0[3]]));
    if mask.pixels().all(|p| p.0[0] >= 250) {
        return Err(PreviewError::Refused("this PNG is fully opaque, so there is no transparency to copy".into()));
    }
    let (mut rgba, mut w, mut h) = stored(&tex, hdr)?;

    // Non power-of-two textures are padded; the picture fills only the top-left part.
    let (dw, dh) = crate::shown_size(&tex);
    let (mut aw, mut ah) = (dw.clamp(1, w), dh.clamp(1, h));
    let grown = aw.max(ah) <= FLAT && (pw > aw || ph > ah);
    if grown {
        let colour = [rgba[0], rgba[1], rgba[2], rgba[3]];
        let flat = (0..ah).all(|y| (0..aw).all(|x| rgba[((y * w + x) * 4) as usize..][..3] == colour[..3]));
        if !flat && picture.is_none() {
            return Err(PreviewError::Refused(format!("this texture is only {aw}x{ah} pixels, too small to hold the pattern of this PNG")));
        }
        (rgba, w, h) = enlarged(colour, pw, ph);
        (aw, ah) = (w, h);
    }
    let mask = if (pw, ph) == (aw, ah) { mask } else { image::imageops::resize(&mask, aw, ah, FilterType::Triangle) };
    if mask.pixels().all(|p| p.0[0] >= 250) {
        return Err(PreviewError::Refused(format!("this PNG's transparency is too fine for a texture of {aw}x{ah} pixels, so nothing would change")));
    }

    if let Some(picture) = picture {
        let src = image::load_from_memory(picture).map_err(|e| PreviewError::Picture(e.to_string()))?.to_rgba8();
        let src = if src.dimensions() == (aw, ah) { src } else { image::imageops::resize(&src, aw, ah, FilterType::Lanczos3) };
        for (x, y, p) in src.enumerate_pixels() {
            let i = ((y * w + x) * 4) as usize;
            rgba[i..i + 3].copy_from_slice(&p.0[..3]);
        }
    }

    let mut clear = 0usize;
    for y in 0..ah {
        for x in 0..aw {
            let a = mask.get_pixel(x, y).0[0];
            rgba[((y * w + x) * 4 + 3) as usize] = a;
            if a < 128 {
                clear += 1;
            }
        }
    }

    bleed_colors(&mut rgba, w, h);
    let alpha = GrayImage::from_fn(w, h, |x, y| image::Luma([rgba[((y * w + x) * 4 + 3) as usize]]));

    // Every mip is written raw; a compressed mip table then lists the raw sizes.
    let image = Image::rgba8(w, h, rgba).map_err(failed("texture"))?;
    let out = if grown { resized(&tex, &image, filters)? } else { written(&tex, &image, filters)? };
    Ok(AlphaPatch { vtex_c: out, width: aw, height: ah, png_width: pw, png_height: ph, transparent: clear as f32 / (aw * ah) as f32, alpha })
}

/// The rebuilt texture after [`replace_image`].
pub struct ImagePatch {
    pub vtex_c: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub png_width: u32,
    pub png_height: u32,
    /// The PNG's own transparency was used (else the texture kept its alpha).
    pub png_alpha: bool,
    /// Share of pixels with alpha below 50%, 0..1.
    pub transparent: f32,
}

/// Replace a compiled texture's picture with a PNG, scaled to the texture's size and
/// re-encoded in its own format. A PNG with transparency brings its alpha; an opaque one
/// keeps the texture's alpha (so cut-outs such as hair keep working).
pub fn replace_image(vtex_c: &[u8], png: &[u8]) -> Result<ImagePatch, PreviewError> {
    replace_image_shaped(vtex_c, png, true)
}

/// [`replace_image`], where `keep_shape` says whether a picture without transparency of its own
/// is cut to the outline the texture had.
pub fn replace_image_shaped(vtex_c: &[u8], png: &[u8], keep_shape: bool) -> Result<ImagePatch, PreviewError> {
    replace_image_filtered(vtex_c, png, keep_shape, None)
}

/// [`replace_image_shaped`] with the mips its material asks for (`filters`), else its own.
pub fn replace_image_filtered(vtex_c: &[u8], png: &[u8], keep_shape: bool, filters: Option<MipFilters>) -> Result<ImagePatch, PreviewError> {
    replaced(vtex_c, png, keep_shape, filters).map(|(p, _)| p)
}

/// [`replace_image_filtered`] and the new alpha at the texture's size.
fn replaced(vtex_c: &[u8], png: &[u8], keep_shape: bool, filters: Option<MipFilters>) -> Result<(ImagePatch, GrayImage), PreviewError> {
    let hdr = "HDR textures cannot take a PNG";
    let tex = parsed(vtex_c, hdr)?;
    let src = image::load_from_memory(png).map_err(|e| PreviewError::Picture(e.to_string()))?;
    let has_alpha = src.color().has_alpha();
    let src = src.to_rgba8();
    let (pw, ph) = src.dimensions();
    let png_alpha = has_alpha && src.pixels().any(|p| p.0[3] < 250);
    if let Some((_, refusal)) = opaque_only(&tex).filter(|_| png_alpha) {
        return Err(PreviewError::Refused(refusal));
    }
    let (mut rgba, mut w, mut h) = stored(&tex, hdr)?;
    let (dw, dh) = crate::shown_size(&tex);
    let (mut aw, mut ah) = (dw.clamp(1, w), dh.clamp(1, h));
    let grown = aw.max(ah) <= FLAT && (pw > aw || ph > ah);
    if grown {
        (rgba, w, h) = enlarged([rgba[0], rgba[1], rgba[2], rgba[3]], pw, ph);
        (aw, ah) = (w, h);
    }
    let src = if (pw, ph) == (aw, ah) { src } else { image::imageops::resize(&src, aw, ah, FilterType::Lanczos3) };
    // A format that keeps no alpha has no outline to keep.
    let flat = opaque_only(&tex).is_some();
    let mut clear = 0usize;
    for y in 0..ah {
        for x in 0..aw {
            let i = ((y * w + x) * 4) as usize;
            let p = src.get_pixel(x, y).0;
            rgba[i..i + 3].copy_from_slice(&p[..3]);
            // A picture taken as opaque is written opaque.
            if png_alpha {
                rgba[i + 3] = p[3];
            } else if !keep_shape || flat {
                rgba[i + 3] = 255;
            }
            if rgba[i + 3] < 128 {
                clear += 1;
            }
        }
    }
    if clear > 0 {
        bleed_colors(&mut rgba, w, h);
    }
    let alpha = GrayImage::from_fn(w, h, |x, y| image::Luma([rgba[((y * w + x) * 4 + 3) as usize]]));
    // A few pictures (Vindicta's small portrait) are a PNG inside: they get a new inline PNG.
    let image = Image::rgba8(w, h, rgba).map_err(failed("texture"))?;
    let out = if grown { resized(&tex, &image, filters)? } else { written(&tex, &image, filters)? };
    let p = ImagePatch { vtex_c: out, width: aw, height: ah, png_width: pw, png_height: ph, png_alpha, transparent: clear as f32 / (aw * ah) as f32 };
    Ok((p, alpha))
}

/// See-through pixels usually hold black. Mip levels and texture filtering blend that black
/// into the edges of what stays visible (hair strands turn into dark blobs from a distance), so
/// grow the visible colors outward into the see-through area first. Alpha is not touched.
fn bleed_colors(rgba: &mut [u8], w: u32, h: u32) {
    let (w, h) = (w as usize, h as usize);
    let mut known: Vec<bool> = (0..w * h).map(|i| rgba[i * 4 + 3] >= 128).collect();
    let mut frontier: Vec<usize> = Vec::new();
    // Up to 32 rings of growth; whatever is left gets the average visible color.
    for _ in 0..32 {
        frontier.clear();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if known[i] {
                    continue;
                }
                let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if known[j] {
                        r += rgba[j * 4] as u32;
                        g += rgba[j * 4 + 1] as u32;
                        b += rgba[j * 4 + 2] as u32;
                        n += 1;
                    }
                }
                if let (Some(r), Some(g), Some(b)) = (r.checked_div(n), g.checked_div(n), b.checked_div(n)) {
                    rgba[i * 4] = r as u8;
                    rgba[i * 4 + 1] = g as u8;
                    rgba[i * 4 + 2] = b as u8;
                    frontier.push(i);
                }
            }
        }
        if frontier.is_empty() {
            break;
        }
        for &i in &frontier {
            known[i] = true;
        }
    }
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for i in 0..w * h {
        if rgba[i * 4 + 3] >= 128 {
            r += rgba[i * 4] as u64;
            g += rgba[i * 4 + 1] as u64;
            b += rgba[i * 4 + 2] as u64;
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    let avg = [(r / n) as u8, (g / n) as u8, (b / n) as u8];
    for i in 0..w * h {
        if !known[i] {
            rgba[i * 4..i * 4 + 3].copy_from_slice(&avg);
        }
    }
}

/// Rebuild a material's NPR outline mask (`g_tNprOutlineMask`) so the solid outline stays off the
/// cut-out parts. Deadlock draws a dark outline around every edge it finds; on alpha-tested hair
/// cards that is every strand, which turns the hair into a black mass. The mask keeps its old
/// strength everywhere except within a few pixels of see-through areas, where it becomes 0.
pub fn outline_mask(mask_vtex_c: &[u8], alpha: &GrayImage) -> Result<Vec<u8>, PreviewError> {
    let hdr = "unexpected HDR outline mask";
    let tex = parsed(mask_vtex_c, hdr)?;
    let (old, ow, oh) = stored(&tex, hdr)?;
    let old = image::RgbaImage::from_raw(ow, oh, old).ok_or_else(|| PreviewError::Decode("outline mask size".into()))?;

    // At most 1024 px: plenty for a mask, and a quarter of the memory of 2048.
    let size = alpha.width().max(alpha.height()).min(1024);
    let a = image::imageops::resize(alpha, size, size, FilterType::Triangle);
    let old = image::imageops::resize(&old, size, size, FilterType::Triangle);
    let s = size as i32;
    const R: i32 = 3; // pixels at 1024 around a see-through pixel that lose the outline
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..s {
        for x in 0..s {
            let mut near_clear = false;
            'n: for dy in -R..=R {
                for dx in -R..=R {
                    let (nx, ny) = ((x + dx).clamp(0, s - 1), (y + dy).clamp(0, s - 1));
                    if a.get_pixel(nx as u32, ny as u32).0[0] < 200 {
                        near_clear = true;
                        break 'n;
                    }
                }
            }
            let o = old.get_pixel(x as u32, y as u32).0;
            let i = ((y * s + x) * 4) as usize;
            let v = if near_clear { 0 } else { o[0] };
            out[i..i + 4].copy_from_slice(&[v, if near_clear { 0 } else { o[1] }, if near_clear { 0 } else { o[2] }, 255]);
        }
    }
    // The mips are written raw; a compressed mip table must have as many entries as the new chain.
    tex.resize(&Image::rgba8(size, size, out).map_err(failed("outline mask"))?).map_err(failed("outline mask"))
}

#[cfg(test)]
mod shape_tests {
    use super::*;

    fn png(alpha: u8) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(16, 16, |x, _| image::Rgba([200, 30, 30, if x < 8 { alpha } else { 255 }]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    // A PNG of `img`.
    fn encoded(img: &image::RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn an_inline_picture_keeps_its_flags_and_the_games_size_field() {
        // A 16x16 inline PNG with the alpha bleed flag, as the game's PNG_RGBA8888 pictures are.
        let inline = crate::tests::vtex(16, 0x88, (16, 16), 1, &[], &png(255));
        let out = replace_image_shaped(&inline, &png(0), true).unwrap().vtex_c;
        // The loader reads the picture from the size field on: the end of DATA, not the end of the file.
        assert_eq!(&out[..4], &80u32.to_le_bytes());
        let tex = s2_texture::Texture::parse(&out).unwrap();
        assert_eq!((tex.header().flags, tex.header().format), (s2_texture::Flags(0x88), s2_texture::Format::PNG_RGBA8888));
        let back = tex.decode(0, 0).unwrap();
        let s2_texture::Pixels::Rgba8(px) = back.pixels else { panic!("8-bit pixels") };
        assert_eq!((back.width, &px[..4], px[8 * 4 + 3]), (16, &[0, 0, 0, 0][..], 255));
    }

    #[test]
    fn textures_that_keep_no_alpha_refuse_transparency() {
        let dxt1 = crate::tests::vtex(1, 0, (4, 4), 1, &[], &[0; 8]);
        let e = replace_image(&dxt1, &png(0)).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("DXT1") && e.contains("must be opaque"), "{e}");
        assert!(replace_image(&dxt1, &png(255)).is_ok());
        let ati1n = crate::tests::vtex(27, 0, (4, 4), 1, &[], &[0; 8]);
        let e = patch_alpha(&ati1n, &png(0), None, None).err().map(|e| e.to_string()).unwrap_or_default();
        assert_eq!(e, "this texture is ATI1N, which keeps no transparency, so it cannot take a PNG alpha");
    }

    // BGRA8888 of one colour, one mip.
    fn flat(w: u16, h: u16) -> Vec<u8> {
        crate::tests::vtex(28, 0, (w, h), 1, &[], &[30, 20, 10, 255].repeat(usize::from(w) * usize::from(h)))
    }

    /// The pattern cannot live in one pixel, so the texture grows to hold it, in its own colour.
    #[test]
    fn a_flat_texture_of_one_pixel_is_written_at_the_size_of_the_png() {
        let p = patch_alpha(&flat(1, 1), &png(0), None, None).unwrap();
        assert_eq!((p.width, p.height, p.transparent), (16, 16, 0.5));
        let tex = s2_texture::Texture::parse(&p.vtex_c).unwrap();
        assert_eq!((tex.header().width, tex.header().height, tex.header().mip_count), (16, 16, 5));
        let px = pixels(&p.vtex_c);
        assert!(px.chunks(4).enumerate().all(|(i, c)| c[..3] == [10, 20, 30] && c[3] == if i % 16 < 8 { 0 } else { 255 }), "{:?}", &px[..64]);
    }

    #[test]
    fn a_picture_given_to_a_texture_of_one_pixel_keeps_its_own_size() {
        let p = replace_image(&flat(1, 1), &png(0)).unwrap();
        assert_eq!((p.width, p.height, p.png_alpha, p.transparent), (16, 16, true, 0.5));
        let px = pixels(&p.vtex_c);
        assert!(px[8 * 4..12 * 4].chunks(4).all(|c| c == [200, 30, 30, 255]), "{:?}", &px[..64]);
        // An opaque one keeps the texture's own transparency, which is that of its one pixel.
        let opaque = replace_image(&flat(1, 1), &png(255)).unwrap();
        assert_eq!((opaque.width, opaque.png_alpha, pixels(&opaque.vtex_c)[3]), (16, false, 255));
    }

    #[test]
    fn transparency_that_would_vanish_is_refused() {
        let one = encoded(&image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba([0, 0, 0, if (x, y) == (0, 0) { 0 } else { 255 }])));
        let e = refusal(patch_alpha(&flat(8, 8), &one, None, None));
        assert!(e.contains("too fine") && e.contains("8x8"), "{e}");
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn the_one_pixel_materials_of_the_game_keep_the_pattern() {
        for name in ["mcginnis/materials/mcginnis_greenglass", "baba/materials/baba_glasses"] {
            let path = format!("models/heroes_wip/{name}.vmat_c");
            let Some(vmat_c) = crate::tests::game_file(&path) else { return };
            let read = |p: &str| crate::tests::game_file(p).ok_or_else(|| "no game".to_string());
            let mask = encoded(&image::RgbaImage::from_fn(64, 64, |x, _| image::Rgba([0, 0, 0, if x < 32 { 0 } else { 255 }])));
            let input = ColorInput::Alpha { png: &mask, picture: None };
            let p = patch_material_alpha(&vmat_c, &path, &read, input, false, &|_| TextureUse::default(), &|_| true).unwrap();
            let c = &p.color;
            assert_eq!((c.width, c.height, c.transparent), (64, 64, 0.5), "{path}");
            let px = pixels(&c.vtex_c);
            assert!((px[3], px[63 * 4 + 3]) == (0, 255), "{path}: {} {}", px[3], px[63 * 4 + 3]);
        }
    }

    #[test]
    fn zstd_mips_take_a_png_alpha() {
        // 4x4 RGBA8888 whose one mip is a Zstd frame: 64 bytes of 0x80.
        let frame = [0x28, 0xB5, 0x2F, 0xFD, 0x20, 64, 0x03, 0x02, 0x00, 0x80];
        let table = [2, 0, 0, 0, 8, 0, 0, 0, 1, 0, 0, 0, 10, 0, 0, 0];
        let t = crate::tests::vtex(4, 0, (4, 4), 1, &[(4, &table)], &frame);
        let mask = encoded(&image::RgbaImage::from_fn(4, 4, |x, _| image::Rgba([0, 0, 0, if x < 2 { 0 } else { 255 }])));
        let p = patch_alpha(&t, &mask, None, None).unwrap();
        assert_eq!(p.transparent, 0.5);
        let back = s2_texture::Texture::parse(&p.vtex_c).unwrap().decode(0, 0).unwrap();
        let want: Vec<u8> = (0..16).flat_map(|i| [0x80, 0x80, 0x80, if i % 4 < 2 { 0 } else { 255 }]).collect();
        assert_eq!(back.pixels, s2_texture::Pixels::Rgba8(want));
    }

    #[test]
    fn a_replaced_picture_gets_its_own_thumbnail() {
        // Opaque black 32x32 BGRA8888 with a 1,024-byte streaming thumbnail of opaque black DXT5 blocks.
        let old = [255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].repeat(64);
        let t = crate::tests::vtex(28, 0, (32, 32), 1, &[(1, &old)], &[0, 0, 0, 255].repeat(1024));
        let red = encoded(&image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 255])));
        let out = replace_image(&t, &red).unwrap().vtex_c;
        let tex = s2_texture::Texture::parse(&out).unwrap();
        let thumb = tex.extra(s2_texture::ExtraKind::FALLBACK_BITS).unwrap();
        // A DXT5 block of opaque red: alpha 255, then the colour endpoints 0xF800.
        assert_eq!((thumb[0], &thumb[8..10]), (255, &[0x00, 0xF8][..]));
    }

    #[test]
    fn a_see_through_picture_of_another_shape_is_fitted_and_not_stretched() {
        let card = crate::tests::vtex(28, 0, (28, 38), 1, &[], &[0, 0, 0, 255].repeat(28 * 38));
        let icon = |w, h, a| encoded(&image::RgbaImage::from_pixel(w, h, image::Rgba([255, 0, 0, a])));
        let (out, picked) = fit_picture(&card, &icon(56, 56, 200)).unwrap().unwrap();
        assert_eq!(picked, (56, 56));
        let out = image::load_from_memory(&out).unwrap().to_rgba8();
        // The card's size, with the picture across it in the middle.
        assert_eq!(out.dimensions(), (28, 38));
        assert_eq!((out.get_pixel(0, 4).0[3], out.get_pixel(0, 5).0[3], out.get_pixel(27, 32).0[3], out.get_pixel(0, 33).0[3]), (0, 200, 200, 0));
        // The card's own shape and an opaque picture stay as they are.
        assert!(fit_picture(&card, &icon(56, 76, 200)).unwrap().is_none());
        assert!(fit_picture(&card, &icon(56, 56, 255)).unwrap().is_none());
        // Of one that is off by just over a hundredth no clear row would be left.
        assert!(fit_picture(&card, &icon(100, 134, 200)).unwrap().is_none());
        // Nor is a solid one with a few clear pixels: 31 of 3,136 are too few, 32 are enough.
        let holed = |n| encoded(&image::RgbaImage::from_fn(56, 56, |x, y| image::Rgba([255, 0, 0, if y * 56 + x < n { 0 } else { 255 }])));
        assert!(fit_picture(&card, &holed(31)).unwrap().is_none());
        assert!(fit_picture(&card, &holed(32)).unwrap().is_some());
    }

    /// Checksums of the transparency and of the colors of what can be seen: a disc, soft stripes and a small mark.
    #[test]
    fn a_fitted_picture_keeps_its_pixels() {
        let card = |w: u16, h: u16| crate::tests::vtex(28, 0, (w, h), 1, &[], &vec![255; usize::from(w) * usize::from(h) * 4]);
        let disc = |x: u32, y: u32| if x.abs_diff(150).pow(2) + y.abs_diff(150).pow(2) < 120 * 120 { [(x / 2) as u8, 90, (y / 2) as u8, 255] } else { [0; 4] };
        let stripes = |x: u32, y: u32| [200, (y * 2) as u8, 40, (x * 5) as u8];
        let mark = |x: u32, y: u32| if (x / 3 + y / 5) % 2 == 0 { [240, 240, 20, 255] } else { [255, 255, 255, 0] };
        let pictures = [(300, 300, &disc as &dyn Fn(u32, u32) -> [u8; 4]), (96, 20, &stripes), (18, 40, &mark)];
        let mut sums = Vec::new();
        for (w, h) in [(28, 38), (256, 128), (100, 300)] {
            for (pw, ph, of) in &pictures {
                let png = encoded(&image::RgbaImage::from_fn(*pw, *ph, |x, y| image::Rgba(of(x, y))));
                let out = image::load_from_memory(&fit_picture(&card(w, h), &png).unwrap().unwrap().0).unwrap().into_rgba8();
                let alpha: Vec<u8> = out.pixels().map(|p| p.0[3]).collect();
                let seen: Vec<u8> = out.pixels().filter(|p| p.0[3] > 0).flat_map(|p| p.0).collect();
                sums.push((crc32fast::hash(&alpha), crc32fast::hash(&seen)));
            }
        }
        let was = [
            (0xc1d8_8902, 0xdefa_ebc7),
            (0xc8cf_d320, 0x9788_6c94),
            (0xdac6_c408, 0x98b3_d2d0),
            (0xb7ad_9584, 0xfc47_2e04),
            (0xda22_c5c9, 0x85b3_c2fe),
            (0xff22_c3bc, 0x0aea_2ca8),
            (0xf07e_233e, 0xadc8_a3ca),
            (0x4b66_007f, 0x4b4a_f168),
            (0x4715_57fd, 0x45e6_ebaf),
        ];
        assert_eq!(sums, was);
    }

    #[test]
    fn a_large_picture_into_a_long_thin_texture_is_made_small_before_it_is_padded() {
        let line = crate::tests::vtex(28, 0, (1024, 64), 1, &[], &vec![255; 1024 * 64 * 4]);
        let square = |side| encoded(&image::RgbaImage::from_fn(side, side, |x, _| image::Rgba([255, 0, 0, if x < side / 2 { 0 } else { 255 }])));
        // Padded at their own scale these took 0.3 GB and 1 GB, and the larger was refused.
        let (two, four) = (square(2048), square(4096));
        let began = std::time::Instant::now();
        for png in [&two, &four] {
            let (padded, _) = fit_picture(&line, png).unwrap().unwrap();
            assert_eq!(replace_image(&line, &padded).map(|p| (p.width, p.height)).unwrap(), (1024, 64));
            assert_eq!(image::load_from_memory(&padded).unwrap().to_rgba8().dimensions(), (1024, 64));
        }
        assert!(began.elapsed().as_secs() < 30, "{:?}", began.elapsed());
    }

    // The text of a refusal, or what came instead.
    fn refusal<T>(r: Result<T, PreviewError>) -> String {
        match r {
            Err(PreviewError::Refused(t)) => t,
            Err(e) => format!("not refused: {e}"),
            Ok(_) => "not refused: written".into(),
        }
    }

    // The first layer of mip 0 as 8-bit pixels.
    fn pixels(vtex_c: &[u8]) -> Vec<u8> {
        let s2_texture::Pixels::Rgba8(px) = s2_texture::Texture::parse(vtex_c).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
        px
    }

    // A 4x4 DXT5 texture the compiler marked as YCoCg.
    fn ycocg(pixels: &[u8]) -> Vec<u8> {
        crate::tests::vtex_after(&[(s2_resource::FourCC::REDI, b"YCoCg Conversion")], 2, 0, (4, 4), 1, &[], pixels)
    }

    #[test]
    fn masks_refuse_a_transparent_picture_and_take_an_opaque_one_as_it_is() {
        for (format, name, block) in [(27u8, "ATI1N", 8usize), (21, "ATI2N", 16)] {
            let t = crate::tests::vtex(format, 0, (4, 4), 1, &[], &vec![0; block]);
            let want = format!("an {name} texture keeps no transparency, so the image must be opaque");
            assert_eq!(refusal(replace_image(&t, &png(0))), want);
            assert_eq!(refusal(replace_image_shaped(&t, &png(0), false)), want);
            let p = replace_image_shaped(&t, &png(255), false).unwrap();
            assert_eq!((p.png_alpha, p.transparent), (false, 0.0));
            let px = pixels(&p.vtex_c);
            assert_eq!(px[0], 200);
            if format == 21 {
                assert_eq!(px[1], 30);
            }
        }
    }

    #[test]
    fn an_opaque_picture_goes_through_a_format_without_alpha_even_with_the_old_outline() {
        // A DXT1 block with a punch-through pixel: the old outline must not refuse an opaque picture.
        let dxt1 = crate::tests::vtex(1, 0, (4, 4), 1, &[], &[0, 0, 0, 0, 255, 255, 255, 255]);
        let p = replace_image_shaped(&dxt1, &png(255), true).unwrap();
        assert_eq!((p.png_alpha, p.transparent), (false, 0.0));
    }

    #[test]
    fn a_nearly_opaque_picture_is_written_opaque() {
        // Alpha 252 counts as opaque, so without the old outline it is written as 255.
        let dxt1 = crate::tests::vtex(1, 0, (4, 4), 1, &[], &[0; 8]);
        let p = replace_image_shaped(&dxt1, &png(252), false).unwrap();
        assert_eq!((p.png_alpha, p.transparent), (false, 0.0));
        let bgra = crate::tests::vtex(28, 0, (16, 16), 1, &[], &[0; 16 * 16 * 4]);
        let p = replace_image_shaped(&bgra, &png(252), false).unwrap();
        assert!(pixels(&p.vtex_c).chunks(4).all(|p| p[3] == 255));
    }

    #[test]
    fn formats_that_cannot_be_written_are_refused_before_decoding() {
        // No pixels follow these headers, so a decode would fail first.
        let ati1n = crate::tests::vtex(27, 0, (4, 4), 1, &[], &[]);
        assert_eq!(refusal(patch_alpha(&ati1n, &png(0), None, None)), "this texture is ATI1N, which keeps no transparency, so it cannot take a PNG alpha");
        assert_eq!(refusal(replace_image(&ati1n, &png(0))), "an ATI1N texture keeps no transparency, so the image must be opaque");
        let volume = crate::tests::vtex(28, 0x20, (4, 4), 1, &[], &[]);
        assert_eq!(refusal(replace_image(&volume, &png(255))), "volume textures cannot be replaced layer by layer");
        assert_eq!(refusal(patch_alpha(&volume, &png(0), None, None)), "volume textures cannot be replaced layer by layer");
        for (format, name) in [(33u8, "R8_UNORM"), (32, "A8")] {
            let t = crate::tests::vtex(format, 0, (4, 4), 1, &[], &[0; 16]);
            assert_eq!(refusal(replace_image(&t, &png(255))), format!("this texture is {name}, a format that cannot be written"));
        }
        // The game holds no inline JPEG; one from a mod is not rewritten.
        let jpeg = crate::tests::vtex(15, 0, (16, 16), 1, &[], &png(255));
        assert_eq!(refusal(replace_image(&jpeg, &png(255))), "this texture holds an inline JPEG, which cannot be replaced yet");
        assert_eq!(
            refusal(patch_alpha(&ycocg(&[]), &png(0), None, None)),
            "this texture is YCoCg DXT5 (its alpha holds the brightness), which keeps no transparency, so it cannot take a PNG alpha"
        );
    }

    #[test]
    fn ycocg_textures_take_only_an_opaque_picture_and_write_it_as_ycocg() {
        let t = ycocg(&[0; 16]);
        let e = refusal(replace_image(&t, &png(0)));
        assert!(e.contains("YCoCg") && e.contains("must be opaque"), "{e}");
        let red = encoded(&image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 40, 40, 255])));
        let out = replace_image(&t, &red).unwrap().vtex_c;
        // Read back through the YCoCg inverse, the picture is what was given.
        let px = pixels(&out);
        assert!(px.chunks(4).all(|p| p[0].abs_diff(200) <= 8 && p[1].abs_diff(40) <= 8 && p[2].abs_diff(40) <= 8 && p[3] == 255), "{px:?}");
    }

    #[test]
    fn an_inline_picture_the_game_compresses_to_ycocg_refuses_transparency() {
        let inline = crate::tests::vtex(18, 0x100, (16, 16), 1, &[], &png(255));
        let e = refusal(replace_image(&inline, &png(0)));
        assert!(e.contains("YCoCg") && e.contains("must be opaque"), "{e}");
        assert!(replace_image(&inline, &png(255)).is_ok());
    }

    #[test]
    fn an_outline_mask_of_one_block_gets_the_whole_new_chain() {
        let mask = crate::tests::vtex(27, 0, (4, 4), 1, &[], &[0; 8]);
        let out = outline_mask(&mask, &GrayImage::from_pixel(64, 64, image::Luma([255]))).unwrap();
        let tex = s2_texture::Texture::parse(&out).unwrap();
        let h = tex.header();
        assert_eq!((h.width, h.height, h.mip_count, h.format), (64, 64, 5, s2_texture::Format::ATI1N));
    }

    #[test]
    fn a_solid_picture_can_drop_or_keep_the_old_outline() {
        let old = s2_texture::png_texture_from(&png(0), s2_texture::Flags(0)).unwrap();
        assert_eq!(replace_image(&old, &png(255)).unwrap().transparent, 0.5);
        assert_eq!(replace_image_shaped(&old, &png(255), false).unwrap().transparent, 0.0);
        // A picture with its own outline brings it either way.
        assert_eq!(replace_image(&old, &png(0)).unwrap().transparent, 0.5);
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
    use s2_material::alpha::{AlphaMode, TextureUsers};
    use s2_texture::MipFilters;

    fn kv3(v: Value) -> Vec<u8> {
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        Document::new(header, Node::from_value(&v, Version::V5).unwrap()).encode().unwrap()
    }

    fn item(name: &str, key: &str, v: Value) -> Value {
        Value::Object(vec![("m_name".into(), Value::String(name.into())), (key.into(), v)])
    }

    // A pbr material with these features naming `m/a.vtex` as its colour texture.
    fn material(features: &[(&str, i64)]) -> Vec<u8> {
        material_of("pbr.vfx", features, &[])
    }

    fn material_of(shader: &str, features: &[(&str, i64)], floats: &[(&str, f64)]) -> Vec<u8> {
        let slot = if shader == "environment_texture_set.vfx" { "g_tColor1" } else { "g_tColor" };
        let v = Value::Object(vec![
            ("m_materialName".into(), Value::String("m/a.vmat".into())),
            ("m_shaderName".into(), Value::String(shader.into())),
            ("m_intParams".into(), Value::Array(features.iter().map(|(n, v)| item(n, "m_nValue", Value::Int(*v))).collect())),
            ("m_floatParams".into(), Value::Array(floats.iter().map(|(n, v)| item(n, "m_flValue", Value::Double(*v))).collect())),
            ("m_textureParams".into(), Value::Array(vec![item(slot, "m_pValue", Value::String("m/a.vtex".into()))])),
        ]);
        let mut buf = s2_resource::ResourceBuf::new(1);
        buf.push(s2_resource::FourCC::DATA, kv3(v)).unwrap();
        buf.encode()
    }

    // A BGRA8888 texture of `w` x `h` with every mip, whose edit info names `Mip Box`.
    fn texture(w: u16, h: u16) -> Vec<u8> {
        texture_alpha(w, h, 255)
    }

    fn texture_alpha(w: u16, h: u16, alpha: u8) -> Vec<u8> {
        texture_inputs(w, h, alpha, &[])
    }

    // As `texture_alpha`, built from these input files.
    fn texture_inputs(w: u16, h: u16, alpha: u8, inputs: &[&str]) -> Vec<u8> {
        let input = |f: &&str| Value::Object(vec![("m_RelativeFilename".into(), Value::String((*f).into())), ("m_nFileCRC".into(), Value::Int(1))]);
        let dep = Value::Object(vec![
            ("m_String".into(), Value::String("Texture Compiler Version Mip Box".into())),
            ("m_CompilerIdentifier".into(), Value::String("CompileTexture".into())),
            ("m_nFingerprint".into(), Value::Int(1)),
            ("m_nUserData".into(), Value::Int(0)),
        ]);
        let mut red2 = vec![("m_SpecialDependencies".into(), Value::Array(vec![dep]))];
        if !inputs.is_empty() {
            red2.insert(0, ("m_AdditionalInputDependencies".into(), Value::Array(inputs.iter().map(input).collect())));
        }
        let red2 = kv3(Value::Object(red2));
        let (mut sizes, mut s) = (vec![], (u32::from(w), u32::from(h)));
        loop {
            sizes.push(s);
            if s == (1, 1) {
                break;
            }
            s = ((s.0 / 2).max(1), (s.1 / 2).max(1));
        }
        let bytes: u32 = sizes.iter().map(|(a, b)| a * b * 4).sum();
        let px: Vec<u8> = (0..bytes / 4).flat_map(|_| [255, 255, 255, alpha]).collect();
        crate::tests::vtex_after(&[(s2_resource::FourCC::RED2, &red2)], 28, 0, (w, h), sizes.len() as u8, &[], &px)
    }

    fn half_clear(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, _| image::Rgba([90, 160, 40, if x < w / 2 { 0 } else { 255 }]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn filters(vtex_c: &[u8]) -> MipFilters {
        Texture::parse(vtex_c).unwrap().mip_filters()
    }

    #[test]
    fn a_colour_texture_takes_the_mip_filters_its_material_gives_its_alpha() {
        assert_eq!(color_mip_filters(&material(&[("F_ALPHA_TEST", 1)]), "m/a.vtex_c"), Some(MipFilters::ALPHA_TEST));
        assert_eq!(color_mip_filters(&material(&[("F_TRANSLUCENT", 1)]), "M/A.vtex_c"), Some(MipFilters::TRANSLUCENT));
        assert_eq!(color_mip_filters(&material(&[]), "m/a.vtex_c"), Some(MipFilters::BOX));
        assert_eq!(color_mip_filters(&material(&[("F_ALPHA_TEST", 1)]), "m/other.vtex_c"), None);
        assert_eq!(color_mip_filters(&material(&[("F_ALPHA_TEST", 1), ("F_TRANSLUCENT", 1)]), "m/a.vtex_c"), None);
        assert_eq!(color_mip_filters(b"not a material", "m/a.vtex_c"), None);
    }

    #[test]
    fn an_alpha_patch_builds_and_names_the_filters_it_is_given() {
        let t = texture(16, 16);
        assert_eq!(filters(&patch_alpha(&t, &half_clear(16, 16), None, None).unwrap().vtex_c), MipFilters::BOX);
        assert_eq!(filters(&patch_alpha(&t, &half_clear(16, 16), None, Some(MipFilters::ALPHA_TEST)).unwrap().vtex_c), MipFilters::ALPHA_TEST);
        assert_eq!(filters(&patch_alpha(&t, &half_clear(16, 16), None, Some(MipFilters::TRANSLUCENT)).unwrap().vtex_c), MipFilters::TRANSLUCENT);
        // The compiler filters only power-of-two sides that way; others keep the texture's own filters.
        let t = texture(12, 16);
        assert_eq!(filters(&patch_alpha(&t, &half_clear(12, 16), None, Some(MipFilters::ALPHA_TEST)).unwrap().vtex_c), MipFilters::BOX);
    }

    #[test]
    fn a_replaced_picture_builds_and_names_the_filters_it_is_given() {
        let t = texture(16, 16);
        assert_eq!(filters(&replace_image_filtered(&t, &half_clear(16, 16), true, None).unwrap().vtex_c), MipFilters::BOX);
        assert_eq!(filters(&replace_image_filtered(&t, &half_clear(16, 16), true, Some(MipFilters::ALPHA_TEST)).unwrap().vtex_c), MipFilters::ALPHA_TEST);
        assert_eq!(filters(&replace_image_filtered(&t, &half_clear(16, 16), false, Some(MipFilters::TRANSLUCENT)).unwrap().vtex_c), MipFilters::TRANSLUCENT);
        assert_eq!(
            replace_image_filtered(&t, &half_clear(16, 16), true, None).unwrap().vtex_c,
            replace_image_shaped(&t, &half_clear(16, 16), true).unwrap().vtex_c
        );
    }

    // The patch of `m/a.vmat_c` over a colour texture of 16x16 with `alpha`; `taken` paths hold other files.
    fn patched(vmat_c: &[u8], alpha: u8, users: Option<&TextureUsers>, taken: &[&str]) -> Result<MaterialPatch, PreviewError> {
        patched_with(vmat_c, ColorInput::Alpha { png: &half_clear(16, 16), picture: None }, alpha, users, taken)
    }

    fn patched_with(vmat_c: &[u8], input: ColorInput<'_>, alpha: u8, users: Option<&TextureUsers>, taken: &[&str]) -> Result<MaterialPatch, PreviewError> {
        patched_on(vmat_c, input, texture_alpha(16, 16, alpha), users, taken)
    }

    fn patched_on(vmat_c: &[u8], input: ColorInput<'_>, color: Vec<u8>, users: Option<&TextureUsers>, taken: &[&str]) -> Result<MaterialPatch, PreviewError> {
        let read = |p: &str| if p == "m/a.vtex_c" { Ok(color.clone()) } else { Err(format!("{p}: not here")) };
        patch_material_alpha(
            vmat_c,
            "m/a.vmat_c",
            &read,
            input,
            false,
            &|_| TextureUse { read: users.cloned().unwrap_or_default(), unreadable: vec![] },
            &|p| !taken.contains(&p),
        )
    }

    fn reread(m: &MaterialPatch) -> Vec<u8> {
        m.material.clone().expect("the material is written")
    }

    #[test]
    fn an_opaque_material_becomes_alpha_tested_and_keeps_its_metalness() {
        use s2_material::{alpha, Kind, Material, Value as MValue};
        let p = patched(&material(&[]), 200, None, &[]).unwrap();
        assert_eq!((p.mode, p.color_path.as_str()), (AlphaMode::AlphaTest, "m/a.vtex_c"));
        assert_eq!(filters(&p.color.vtex_c), MipFilters::ALPHA_TEST);
        let bytes = reread(&p);
        let m = Material::parse(&bytes).unwrap();
        assert_eq!(alpha::color_alpha(&m).unwrap().meaning, alpha::AlphaMeaning::Translucency(AlphaMode::AlphaTest));
        assert_eq!(m.get(Kind::Float, "g_flAlphaTestReference1"), Some(MValue::Float(0.5)));
        assert_eq!(m.get(Kind::Texture, "g_tMetalness"), Some(MValue::Texture("m/a_metal.vtex")));
        // The old colour alpha, texel for texel, as ATI1N.
        let (path, built) = p.metalness.clone().unwrap();
        assert_eq!(path, "m/a_metal.vtex_c");
        let metal = built.unwrap();
        let t = Texture::parse(&metal).unwrap();
        assert_eq!((t.header().format, t.header().width, t.header().height), (s2_texture::Format::ATI1N, 16, 16));
        let Pixels::Rgba8(px) = t.decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
        assert!(px.chunks(4).all(|c| c[0].abs_diff(200) <= 1), "{:?}", &px[..8]);
        // A path another file holds is not taken.
        let p = patched(&material(&[]), 200, None, &["m/a_metal.vtex_c"]).unwrap();
        assert_eq!(p.metalness.unwrap().0, "m/a_metal_2.vtex_c");
    }

    // A pbr material whose edit info lists its colour texture as a child.
    fn material_listed() -> Vec<u8> {
        let mut buf = s2_resource::ResourceBuf::new(1);
        let red2 = kv3(Value::Object(vec![("m_ChildResourceList".into(), Value::Array(vec![Value::String("m/a.vtex".into())]))]));
        let m = material(&[]);
        let data = s2_resource::Resource::parse(&m).unwrap().find(s2_resource::FourCC::DATA).unwrap().1.to_vec();
        buf.push(s2_resource::FourCC::RED2, red2).unwrap();
        buf.push(s2_resource::FourCC::DATA, data).unwrap();
        buf.encode()
    }

    #[test]
    fn metalness_built_from_the_default_input_names_the_default() {
        use s2_material::{alpha::DEFAULT_METAL, Kind, Material, Value as MValue};
        let png = half_clear(16, 16);
        let input = ColorInput::Alpha { png: &png, picture: None };
        // Compression noise over the default input: named as the game's alpha-tested materials name it.
        let noisy = texture_inputs(16, 16, 3, &["m/a_color.png", "materials/default/default_metal.tga"]);
        let p = patched_on(&material_listed(), input, noisy, None, &[]).unwrap();
        assert_eq!(p.metalness, Some((format!("{DEFAULT_METAL}_c"), None)));
        let m = Material::parse(p.material.as_ref().unwrap()).unwrap().to_bytes().unwrap();
        let m = Material::parse(&m).unwrap();
        assert_eq!(m.get(Kind::Texture, "g_tMetalness"), Some(MValue::Texture(DEFAULT_METAL)));
        assert_eq!(m.child_resources(), ["m/a.vtex", DEFAULT_METAL]);
        // Metalness painted into the alpha later is no default, whatever the inputs say.
        let painted = texture_inputs(16, 16, 200, &["m/a_color.png", "materials/default/default_metal.tga"]);
        let (_, built) = patched_on(&material_listed(), input, painted, None, &[]).unwrap().metalness.unwrap();
        let Pixels::Rgba8(px) = Texture::parse(&built.unwrap()).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
        assert!(px.chunks(4).all(|c| c[0].abs_diff(200) <= 1), "{:?}", &px[..8]);
        // A real input is carried over, zero or not.
        let real = texture_inputs(16, 16, 0, &["m/a_color.png", "m/a_metal.tga"]);
        let p = patched_on(&material_listed(), input, real, None, &[]).unwrap();
        let (path, built) = p.metalness.unwrap();
        assert_eq!((path.as_str(), built.is_some()), ("m/a_metal.vtex_c", true));
        // Without inputs to read, a zero alpha is the default too.
        let p = patched_on(&material_listed(), input, texture_alpha(16, 16, 0), None, &[]).unwrap();
        assert!(Material::parse(p.material.as_ref().unwrap()).unwrap().child_resources().contains(&DEFAULT_METAL));
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn the_recorded_heroes_name_the_default_metalness() {
        use s2_material::alpha::DEFAULT_METAL;
        for path in ["models/heroes_staging/hornet_v3/materials/vindicta_headv2.vmat_c", "models/heroes_staging/haze/materials/hazev2_head.vmat_c"] {
            let vmat_c = crate::tests::game_file(path).expect("this test reads the game");
            let read = |p: &str| crate::tests::game_file(p).ok_or_else(|| "no game".to_string());
            let p = patch_material_alpha(
                &vmat_c,
                path,
                &read,
                ColorInput::Alpha { png: &half_clear(64, 64), picture: None },
                false,
                &|_| TextureUse::default(),
                &|_| true,
            )
            .unwrap();
            assert_eq!(p.metalness, Some((format!("{DEFAULT_METAL}_c"), None)), "{path}");
        }
    }

    #[test]
    fn no_metalness_names_the_games_zero_texture() {
        use s2_material::{alpha::DEFAULT_METAL, Kind, Material, Value as MValue};
        let p = patched(&material(&[]), 0, None, &[]).unwrap();
        assert_eq!(p.metalness, Some((format!("{DEFAULT_METAL}_c"), None)));
        let bytes = reread(&p);
        assert_eq!(Material::parse(&bytes).unwrap().get(Kind::Texture, "g_tMetalness"), Some(MValue::Texture(DEFAULT_METAL)));
    }

    #[test]
    fn a_shared_colour_texture_moves_to_a_path_of_its_own() {
        use s2_material::{Kind, Material, Value as MValue};
        let mut users = TextureUsers::new();
        let mine = material(&[]);
        let other = material(&[("F_ALPHA_TEST", 1)]);
        users.add("m/a.vmat_c", &Material::parse(&mine).unwrap());
        assert_eq!(patched(&mine, 0, Some(&users), &[]).unwrap().color_path, "m/a.vtex_c");
        users.add("m/other.vmat_c", &Material::parse(&other).unwrap());
        let p = patched(&mine, 0, Some(&users), &[]).unwrap();
        assert_eq!(p.color_path, "m/a_color.vtex_c");
        let bytes = reread(&p);
        let m = Material::parse(&bytes).unwrap();
        assert_eq!(m.get(Kind::Texture, "g_tColor"), Some(MValue::Texture("m/a_color.vtex")));
        // An alpha-tested material sharing it moves too, its plan having nothing else to do.
        let p = patched(&other, 0, Some(&users), &[]).unwrap();
        assert_eq!((p.color_path.as_str(), p.metalness.is_none()), ("m/a_color.vtex_c", true));
    }

    #[test]
    fn texture_users_are_the_materials_naming_the_texture() {
        let named = material(&[]);
        let mut other = material(&[]);
        let at = other.windows(8).position(|w| w == b"m/a.vtex").unwrap_or(0);
        let users = texture_users([("m/a.vmat_c".to_string(), named.clone()), ("m/b.vmat_c".to_string(), named)].into_iter(), "m/a.vtex");
        assert_eq!(users.read.users("m/a.vtex"), ["m/a.vmat_c", "m/b.vmat_c"]);
        // A file that does not read as a material is a user when it names the texture.
        other.truncate(at.max(16));
        let users = texture_users([("m/c.vmat_c".to_string(), other), ("m/d.vmat_c".to_string(), b"m/a.vtex".to_vec())].into_iter(), "m/a.vtex");
        assert!(users.read.users("m/a.vtex").is_empty());
        assert_eq!(users.unreadable, ["m/d.vmat_c"]);
        assert!(users.others("m/a.vtex", "m/a.vmat_c") && !users.others("m/a.vtex", "m/d.vmat_c"));
    }

    #[test]
    fn a_material_that_cannot_be_read_makes_the_texture_a_shared_one() {
        let read = |_: &str| Ok(texture_alpha(16, 16, 0));
        let png = half_clear(16, 16);
        let users = |_: &str| TextureUse { read: TextureUsers::new(), unreadable: vec!["m/broken.vmat_c".into()] };
        let p = patch_material_alpha(&material(&[]), "m/a.vmat_c", &read, ColorInput::Alpha { png: &png, picture: None }, false, &users, &|_| true).unwrap();
        assert_eq!(p.color_path, "m/a_color.vtex_c");
    }

    #[test]
    fn a_patch_with_no_name_left_for_its_texture_is_refused() {
        let read = |_: &str| Ok(texture_alpha(16, 16, 200));
        let png = half_clear(16, 16);
        let tried = std::cell::Cell::new(0);
        let free = |_: &str| {
            tried.set(tried.get() + 1);
            false
        };
        let r =
            patch_material_alpha(&material(&[]), "m/a.vmat_c", &read, ColorInput::Alpha { png: &png, picture: None }, false, &|_| TextureUse::default(), &free);
        let e = r.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("m/a_metal") && e.contains("free name"), "{e}");
        assert!(tried.get() > 900);
    }

    #[test]
    fn a_file_that_is_no_picture_is_called_that() {
        let t = texture(16, 16);
        for e in [replace_image(&t, b"plain text").err(), patch_alpha(&t, b"plain text", None, None).err()] {
            assert!(e.unwrap().to_string().starts_with("Could not read this picture: "));
        }
        let solid = patch_alpha(&t, &half_clear(16, 16), Some(b"plain text"), None).err();
        assert!(solid.unwrap().to_string().starts_with("Could not read this picture: "));
    }

    #[test]
    fn a_material_already_in_its_mode_keeps_its_bytes() {
        let at = material_of("pbr.vfx", &[("F_ALPHA_TEST", 1)], &[("g_flAlphaAnglePower1", 0.0), ("g_flAlphaTestReference1", 0.3)]);
        let p = patched(&at, 0, None, &[]).unwrap();
        assert_eq!((p.mode, p.material.is_none(), p.metalness.is_none()), (AlphaMode::AlphaTest, true, true));
        assert_eq!(filters(&p.color.vtex_c), MipFilters::ALPHA_TEST);
        let tr = material_of("pbr.vfx", &[("F_TRANSLUCENT", 1)], &[("g_flAlphaAnglePower1", 0.0), ("g_flOpacityScale1", 1.0)]);
        let p = patched(&tr, 0, None, &[]).unwrap();
        assert_eq!((p.mode, p.material.is_none()), (AlphaMode::Translucent, true));
        assert_eq!(filters(&p.color.vtex_c), MipFilters::TRANSLUCENT);
        // Missing defaults are added.
        let p = patched(&material(&[("F_ALPHA_TEST", 1)]), 0, None, &[]).unwrap();
        assert!(p.material.is_some());
    }

    #[test]
    fn a_colour_texture_that_is_also_the_outline_mask_is_refused() {
        let named = |slot: &str| item(slot, "m_pValue", Value::String("m/a.vtex".into()));
        let v = Value::Object(vec![
            ("m_materialName".into(), Value::String("m/a.vmat".into())),
            ("m_shaderName".into(), Value::String("pbr.vfx".into())),
            ("m_intParams".into(), Value::Array(vec![])),
            ("m_floatParams".into(), Value::Array(vec![])),
            ("m_textureParams".into(), Value::Array(vec![named("g_tColor"), named("g_tNprOutlineMask")])),
        ]);
        let mut buf = s2_resource::ResourceBuf::new(1);
        buf.push(s2_resource::FourCC::DATA, kv3(v)).unwrap();
        let vmat_c = buf.encode();
        let color = texture_alpha(16, 16, 0);
        let read = |p: &str| if p == "m/a.vtex_c" { Ok(color.clone()) } else { Err(format!("{p}: not here")) };
        let png = half_clear(16, 16);
        let patch = |outline| {
            patch_material_alpha(&vmat_c, "m/a.vmat_c", &read, ColorInput::Alpha { png: &png, picture: None }, outline, &|_| TextureUse::default(), &|_| true)
        };
        match patch(true) {
            Err(PreviewError::Refused(t)) => assert!(t.contains("as its color texture and its outline mask"), "{t}"),
            Err(e) => panic!("not refused: {e}"),
            Ok(p) => panic!("not refused: wrote {:?}", p.outline.map(|o| o.0)),
        }
        assert!(patch(false).is_ok());
    }

    #[test]
    fn a_material_the_rules_do_not_cover_is_refused() {
        let refused = |vmat_c: &[u8]| match patched(vmat_c, 0, None, &[]) {
            Err(PreviewError::Refused(t)) => t,
            Err(e) => format!("not refused: {e}"),
            Ok(_) => "not refused: written".into(),
        };
        assert!(refused(b"not a material").starts_with("this material could not be read"));
        assert!(refused(&material_of("sky.vfx", &[], &[])).contains("sky.vfx is not a shader"));
        assert!(refused(&material_of("environment_texture_set.vfx", &[], &[])).contains("tint mask"));
        assert!(refused(&material(&[("F_ALPHA_TEST", 1), ("F_TRANSLUCENT", 1)])).contains("both"));
        assert!(refused(&material(&[("F_TRANSLUCENT", 1), ("F_SHEEN", 1)])).contains("F_SHEEN"));
    }

    #[test]
    fn a_picture_on_an_opaque_material_brings_its_colours_and_its_cut() {
        use s2_material::{alpha, Material};
        let picture = half_clear(16, 16);
        let p = patched_with(&material(&[]), ColorInput::Picture(&picture), 200, None, &[]).unwrap();
        let m = Material::parse(p.material.as_ref().unwrap()).unwrap();
        assert_eq!(alpha::color_alpha(&m).unwrap().meaning, alpha::AlphaMeaning::Translucency(AlphaMode::AlphaTest));
        let Pixels::Rgba8(px) = Texture::parse(&p.color.vtex_c).unwrap().decode(0, 0).unwrap().pixels else { panic!("8-bit pixels") };
        assert_eq!((&px[15 * 4..16 * 4], px[3]), (&[90, 160, 40, 255][..], 0));
        assert_eq!(p.color.alpha.get_pixel(0, 0).0[0], 0);
        // The old alpha is still the metalness.
        assert!(p.metalness.unwrap().1.is_some());
    }

    #[test]
    fn transparency_is_an_alpha_below_250() {
        let png = |a: u8| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, a])).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        assert!(picture_has_alpha(&half_clear(16, 16)) && picture_has_alpha(&png(249)));
        assert!(!picture_has_alpha(&png(250)) && !picture_has_alpha(&png(255)) && !picture_has_alpha(b"not a picture"));
    }

    #[test]
    fn an_opaque_colour_is_one_whose_alpha_means_no_transparency() {
        assert!(opaque_color(&material(&[]), "m/a.vtex_c"));
        assert!(opaque_color(&material_of("generic.vfx", &[], &[]), "M/A.vtex_c"));
        assert!(!opaque_color(&material(&[("F_ALPHA_TEST", 1)]), "m/a.vtex_c"));
        assert!(!opaque_color(&material(&[("F_TRANSLUCENT", 1)]), "m/a.vtex_c"));
        assert!(!opaque_color(&material(&[]), "m/b.vtex_c"));
        assert!(!opaque_color(&material_of("ui.vfx", &[], &[]), "m/a.vtex_c"));
        assert!(!opaque_color(b"not a material", "m/a.vtex_c"));
    }

    #[test]
    fn opaque_colour_users_say_whether_the_patch_can_take_them() {
        let all = [
            ("m/opaque.vmat_c", material(&[])),
            ("m/tested.vmat_c", material(&[("F_ALPHA_TEST", 1)])),
            ("m/tint.vmat_c", material_of("environment_texture_set.vfx", &[], &[])),
            ("m/ui.vmat_c", material_of("ui.vfx", &[], &[])),
            // A material seen before and after an edit counts once, as opaque.
            ("m/both.vmat_c", material(&[("F_ALPHA_TEST", 1)])),
            ("m/both.vmat_c", material(&[])),
        ];
        let users = opaque_color_users(all.iter().map(|(p, b)| (p.to_string(), b.clone())), "m/a.vtex");
        assert_eq!(
            users,
            [
                ("m/both.vmat_c".to_string(), AlphaUse::Patchable),
                ("m/opaque.vmat_c".to_string(), AlphaUse::Patchable),
                ("m/tint.vmat_c".to_string(), AlphaUse::Fixed)
            ]
        );
        assert!(opaque_color_users(all.iter().map(|(p, b)| (p.to_string(), b.clone())), "m/other.vtex").is_empty());
    }
}
