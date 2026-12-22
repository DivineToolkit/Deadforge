//! Preview helpers: Source 2 resource bytes in, UI-friendly bytes out.
//! Heavy lifting is done by `morphic` (MIT, from the vpkmerge project).

pub mod constraints;
pub use alpha_patch::{
    color_mip_filters, opaque_color, opaque_color_users, outline_mask, outline_texture, patch_alpha, patch_material_alpha, picture_has_alpha, replace_image,
    replace_image_filtered, replace_image_shaped, texture_users, AlphaPatch, AlphaUse, ColorInput, ImagePatch, MaterialPatch, TextureUse,
};
use std::fmt;
use std::io::Cursor;

mod alpha_patch;
pub use s2_material::alpha::TextureUsers;
mod equivalent;
mod glb;
pub mod glb_pack;
mod guard;
mod motion;
mod rig;
mod session;
mod sheet;
#[cfg(test)]
mod testing;
pub use equivalent::same_ui_image;
pub use session::*;
pub use sheet::{sprite_sheet, SheetSequence};

use std::collections::HashSet;

use image::{imageops::FilterType, ImageFormat, RgbaImage};
use morphic::model::{GlbOptions, Model};
use s2_texture::{Flags, Image, Pixels, Texture};

/// Looks up a compiled resource (`.vmat_c`, `.vtex_c`) by its path inside the game.
/// Implement this over your open VPK so models can find their textures.
pub trait FileResolver: Sync {
    fn resolve(&self, compiled_path: &str) -> Option<Vec<u8>>;
}

#[derive(Debug)]
pub enum PreviewError {
    Decode(String),
    Png(String),
    /// The creator's picture cannot be read.
    Picture(String),
    /// The texture cannot hold what was asked in game: the text says why.
    Refused(String),
}

impl fmt::Display for PreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PreviewError::Decode(e) => write!(f, "decode failed: {e}"),
            PreviewError::Png(e) => write!(f, "png encode failed: {e}"),
            PreviewError::Picture(e) => write!(f, "Could not read this picture: {e}"),
            PreviewError::Refused(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PreviewError {}

#[derive(Debug, Clone)]
pub struct PngPreview {
    pub width: u32,
    pub height: u32,
    /// Size of the original texture before any preview downscale.
    pub source_width: u32,
    pub source_height: u32,
    pub png: Vec<u8>,
}

/// Decode a `.vtex_c` (top mip) to PNG bytes. Textures larger than `max_dim`
/// on either side are downscaled so the preview stays fast.
pub fn texture_to_png(vtex_c: &[u8], max_dim: u32) -> Result<PngPreview, PreviewError> {
    texture_png(vtex_c, max_dim, false)
}

/// The same without its transparency: in model textures that channel is often a mask for
/// something else, and the picture would look empty.
pub fn texture_to_png_opaque(vtex_c: &[u8], max_dim: u32) -> Result<PngPreview, PreviewError> {
    texture_png(vtex_c, max_dim, true)
}

fn texture_png(vtex_c: &[u8], max_dim: u32, opaque: bool) -> Result<PngPreview, PreviewError> {
    let (out, sw, sh) = texture_pixels(vtex_c, max_dim, opaque)?;
    let (width, height) = out.dimensions();
    let mut png = Vec::new();
    out.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|e| PreviewError::Png(e.to_string()))?;
    Ok(PngPreview { width, height, source_width: sw, source_height: sh, png })
}

/// A small picture to keep on disk: `png` holds a JPEG when nothing in it is see-through
/// (the returned flag says which).
pub fn texture_small(vtex_c: &[u8], max_dim: u32, opaque: bool) -> Result<(PngPreview, bool), PreviewError> {
    // The texture carries smaller copies of itself, which are much faster to read. One at least
    // twice as big as asked: in the smallest ones the color under see-through parts spreads out.
    let quick = || {
        let tex = Texture::parse(vtex_c).ok()?;
        let head = tex.header();
        // Cube maps, volumes and deep textures take the whole first mip, as before.
        if head.flags.contains(Flags::CUBE) || head.flags.contains(Flags::VOLUME) || head.depth > 1 {
            return None;
        }
        let (w, h) = shown_size(&tex);
        let mip = (1..head.mip_count).take_while(|m| w.max(h) >> m >= max_dim * 2).last()?;
        Some((sized(&picture(&tex, mip).ok()?, max_dim, opaque).ok()?, w, h))
    };
    let (out, source_width, source_height) = match quick() {
        Some(x) => x,
        None => texture_pixels(vtex_c, max_dim, opaque)?,
    };
    let (width, height) = out.dimensions();
    let (png, jpeg) = glb_pack::smaller(&out, None, 88).ok_or_else(|| PreviewError::Png("cannot write the picture".into()))?;
    Ok((PngPreview { width, height, source_width, source_height, png }, jpeg))
}

/// How far two pictures (PNG or JPEG) are apart, 0 to 255 on average. For tests.
pub fn picture_difference(a: &[u8], b: &[u8]) -> Option<f32> {
    let a = image::load_from_memory(a).ok()?.to_rgba8();
    let b = image::load_from_memory(b).ok()?.to_rgba8();
    let a = if a.dimensions() == b.dimensions() { a } else { image::imageops::resize(&a, b.width(), b.height(), FilterType::Triangle) };
    let sum: u64 = a.as_raw().iter().zip(b.as_raw()).map(|(x, y)| u64::from(x.abs_diff(*y))).sum();
    Some(sum as f32 / a.as_raw().len() as f32)
}

/// The pixels, at most `max_dim` on the long side, and the size they had.
fn texture_pixels(vtex_c: &[u8], max_dim: u32, opaque: bool) -> Result<(RgbaImage, u32, u32), PreviewError> {
    let tex = Texture::parse(vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let img = picture(&tex, 0).map_err(|e| PreviewError::Decode(described(&tex, e)))?;
    Ok((sized(&img, max_dim, opaque)?, img.width, img.height))
}

/// A decode error with the texture it came from.
pub(crate) fn described(tex: &Texture<'_>, e: s2_texture::Error) -> String {
    let h = tex.header();
    format!("{e} (texture: {} {}x{}, {} mips, flags 0x{:x})", h.format, h.width, h.height, h.mip_count, h.flags.0)
}

/// The picture's own size: textures that are no power of two are padded to one on disk. One packed from
/// several pictures has the size of the first there, often a single pixel, and is all picture.
pub(crate) fn shown_size(tex: &Texture<'_>) -> (u32, u32) {
    let ((w, h), (fw, fh)) = ((tex.header().width, tex.header().height), tex.display_size());
    let padded = |full: u16, own: u16| full == own || u32::from(full) == u32::from(own).next_power_of_two().max(4);
    let (w, h) = if padded(w, fw) && padded(h, fh) { (fw, fh) } else { (w, h) };
    (w.into(), h.into())
}

/// One mip of the first layer, cut to the picture's size.
fn picture(tex: &Texture<'_>, mip: u8) -> s2_texture::Result<Image> {
    let half = |v: u32| v.checked_shr(mip.into()).unwrap_or(0).max(1);
    let (w, h) = shown_size(tex);
    tex.decode(mip, 0)?.crop(half(w), half(h))
}

/// 8-bit pixels of a decoded texture, at most `max_dim` on the long side.
fn sized(img: &Image, max_dim: u32, opaque: bool) -> Result<RgbaImage, PreviewError> {
    let rgba: Vec<u8> = match &img.pixels {
        Pixels::Rgba8(px) => px.clone(),
        // HDR: clamp and gamma-encode colour so it is viewable; alpha stays linear.
        Pixels::Rgba16F(px) => px
            .chunks_exact(4)
            .flat_map(|p| {
                let f = |v: u16| half::f16::from_bits(v).to_f32().clamp(0.0, 1.0);
                let enc = |v: u16| (f(v).powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
                [enc(p[0]), enc(p[1]), enc(p[2]), (f(p[3]) * 255.0 + 0.5) as u8]
            })
            .collect(),
        _ => return Err(PreviewError::Decode("unknown pixel kind".into())),
    };

    let rgba = if opaque { rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect() } else { rgba };
    let (sw, sh) = (img.width, img.height);
    let mut out = RgbaImage::from_raw(sw, sh, rgba).ok_or_else(|| PreviewError::Decode("pixel buffer size mismatch".into()))?;

    if max_dim > 0 && (sw > max_dim || sh > max_dim) {
        let scale = f64::from(max_dim) / f64::from(sw.max(sh));
        let nw = ((f64::from(sw) * scale).round() as u32).max(1);
        let nh = ((f64::from(sh) * scale).round() as u32).max(1);
        out = image::imageops::resize(&out, nw, nh, FilterType::Triangle);
    }

    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ModelStats {
    pub vertices: usize,
    pub triangles: usize,
    pub bones: usize,
    pub materials: usize,
    /// Animation clips the model carries (not included in the preview file).
    pub clips: usize,
}

#[derive(Debug, Clone)]
pub struct ModelPreview {
    /// Binary glTF, textures embedded.
    pub glb: Vec<u8>,
    pub stats: ModelStats,
}

/// Decode a `.vmdl_c` and write it as a textured `.glb` for the 3D viewer.
///
/// Shows the bind pose (animation clips are left out to keep the file small).
/// Textures are embedded at most `max_texture_edge` pixels on the long side
/// (0 = full size). Materials or textures that cannot be found fall back to a
/// plain default material instead of failing the whole model.
pub fn model_to_glb(vmdl_c: &[u8], files: &dyn FileResolver, max_texture_edge: u32) -> Result<ModelPreview, PreviewError> {
    guard::check_model(vmdl_c, None)?;
    guard::contained(|| {
        let model = morphic::model::decode(vmdl_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
        glb_from_model(model, files, max_texture_edge)
    })
}

pub(crate) fn model_stats(model: &Model, clips: usize) -> ModelStats {
    let materials: HashSet<&str> = model.meshes.iter().flat_map(|m| &m.primitives).map(|p| p.material.as_str()).collect();
    ModelStats {
        vertices: model.total_vertices(),
        triangles: model.meshes.iter().flat_map(|m| &m.primitives).map(|p| p.indices.len() / 3).sum(),
        bones: model.skeleton.bones.len(),
        materials: materials.len(),
        clips,
    }
}

/// A `.vtex_c` the model exporter can read: textures with compressed mips are
/// re-wrapped as plain PNG textures (largest mip within `max_edge`).
/// `None` means the original already decodes (or cannot be fixed).
pub(crate) fn transcode_texture(bytes: &[u8], max_edge: u32) -> Option<Vec<u8>> {
    if morphic::decode(bytes).is_ok() {
        return None;
    }
    // Smallest mip index whose longer edge fits `max_edge` (0 = full size).
    let tex = Texture::parse(bytes).ok()?;
    let (w, h) = tex.display_size();
    let longest = u32::from(w.max(h)).max(1);
    let mut mip = 0u8;
    while max_edge > 0 && (longest >> mip) > max_edge && mip + 1 < tex.header().mip_count {
        mip += 1;
    }
    s2_texture::png_texture(&picture(&tex, mip).ok()?, Flags(0)).ok()
}

/// Wraps a resolver so every texture it hands out is one morphic can decode.
struct Transcoding<'a> {
    inner: &'a dyn FileResolver,
    max_edge: u32,
}

impl morphic::model::FileResolver for Transcoding<'_> {
    fn resolve(&self, path: &str) -> Option<Vec<u8>> {
        let bytes = self.inner.resolve(path)?;
        if path.ends_with(".vtex_c") {
            if let Some(fixed) = transcode_texture(&bytes, self.max_edge) {
                return Some(fixed);
            }
        }
        Some(bytes)
    }
}

pub(crate) fn glb_from_model(mut model: Model, files: &dyn FileResolver, max_texture_edge: u32) -> Result<ModelPreview, PreviewError> {
    let clips = model.animations.len();
    model.animations.clear();
    let stats = model_stats(&model, clips);

    let opts = GlbOptions { max_texture_edge: (max_texture_edge > 0).then_some(max_texture_edge), ..GlbOptions::default() };
    let files = Transcoding { inner: files, max_edge: max_texture_edge };
    let glb = morphic::model::to_glb_textured(&model, &files, opts).map_err(|e| PreviewError::Decode(e.to_string()))?;
    Ok(ModelPreview { glb, stats })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Make a real vtex_c from known pixels, so decode is tested end to end.
    fn make_vtex(w: u32, h: u32) -> Vec<u8> {
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&[(x * 30) as u8, (y * 60) as u8, 200, 255]);
            }
        }
        let img = Image::rgba8(w, h, px).expect("pixels");
        s2_texture::png_texture(&img, Flags(0)).expect("encode vtex")
    }

    /// A texture with one DATA block: the header, the `extra` entries and their payloads, then `pixels`.
    pub(crate) fn vtex(format: u8, flags: u16, size: (u16, u16), mips: u8, extra: &[(u32, &[u8])], pixels: &[u8]) -> Vec<u8> {
        vtex_after(&[], format, flags, size, mips, extra, pixels)
    }

    /// [`vtex`] with `blocks` before its DATA block.
    pub(crate) fn vtex_after(
        blocks: &[(s2_resource::FourCC, &[u8])],
        format: u8,
        flags: u16,
        (w, h): (u16, u16),
        mips: u8,
        extra: &[(u32, &[u8])],
        pixels: &[u8],
    ) -> Vec<u8> {
        let mut data = vec![1, 0];
        data.extend_from_slice(&flags.to_le_bytes());
        data.extend_from_slice(&[0; 16]);
        for v in [w, h, 1] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[format, mips, 0, 0, 0, 0]);
        let table = if extra.is_empty() { 0u32 } else { 8 };
        data.extend_from_slice(&table.to_le_bytes());
        data.extend_from_slice(&(extra.len() as u32).to_le_bytes());
        // Offsets count from their own field; the payloads follow the table.
        let mut at = 40 + 12 * extra.len();
        for (i, (kind, p)) in extra.iter().enumerate() {
            data.extend_from_slice(&kind.to_le_bytes());
            data.extend_from_slice(&((at - (44 + 12 * i)) as u32).to_le_bytes());
            data.extend_from_slice(&(p.len() as u32).to_le_bytes());
            at += p.len();
        }
        for (_, p) in extra {
            data.extend_from_slice(p);
        }
        let mut buf = s2_resource::ResourceBuf::new(1);
        for (kind, b) in blocks {
            buf.push(*kind, b.to_vec()).expect("block");
        }
        buf.push(s2_resource::FourCC::DATA, data).expect("block");
        buf.set_tail(pixels.to_vec());
        buf.encode()
    }

    #[test]
    fn half_float_textures_preview_and_padding_is_cut() {
        // 2x1 RGBA16161616F: white, then half grey at half alpha.
        let px: Vec<u8> = [0x3C00u16, 0x3C00, 0x3C00, 0x3C00, 0x3800, 0x3800, 0x3800, 0x3800].iter().flat_map(|v| v.to_le_bytes()).collect();
        let p = texture_to_png(&vtex(10, 0, (2, 1), 1, &[], &px), 0).unwrap();
        let img = image::load_from_memory(&p.png).unwrap().to_rgba8();
        assert_eq!((img.get_pixel(0, 0).0, img.get_pixel(1, 0).0), ([255, 255, 255, 255], [186, 186, 186, 128]));
        // A 4x4 canvas holding a 3x2 picture shows only the picture.
        let p = texture_to_png(&vtex(4, 0, (4, 4), 1, &[(3, &[0, 0, 3, 0, 2, 0])], &[9; 64]), 0).unwrap();
        assert_eq!((p.width, p.height, p.source_width, p.source_height), (3, 2, 3, 2));
        // One packed from a single pixel and a picture is 8x8, and all of it takes a new picture.
        let packed = vtex(4, 0, (8, 8), 1, &[(3, &[0, 0, 1, 0, 1, 0])], &[9; 256]);
        assert_eq!(texture_to_png(&packed, 0).unwrap().width, 8);
        let red = texture_to_png(&vtex(4, 0, (8, 8), 1, &[], &[255, 0, 0, 255].repeat(64)), 0).unwrap();
        let new = texture_to_png(&replace_image(&packed, &red.png).unwrap().vtex_c, 0).unwrap();
        assert!(image::load_from_memory(&new.png).unwrap().to_rgb8().pixels().all(|p| p.0 == [255, 0, 0]));
    }

    #[test]
    fn small_pictures_come_from_a_smaller_mip() {
        // 16x16 RGBA8888 with 3 mips, smallest first: blue 4x4, green 8x8, red 16x16.
        let mut px = [0, 0, 255, 255].repeat(16);
        px.extend([0, 255, 0, 255].repeat(64));
        px.extend([255, 0, 0, 255].repeat(256));
        let (p, jpeg) = texture_small(&vtex(4, 0, (16, 16), 3, &[], &px), 4, false).unwrap();
        assert_eq!((p.width, p.height, p.source_width, p.source_height, jpeg), (4, 4, 16, 16, false));
        let c = image::load_from_memory(&p.png).unwrap().to_rgba8().get_pixel(1, 1).0;
        assert!(c[0] < 40 && c[1] > 210 && c[2] < 40, "{c:?}");
    }

    #[test]
    fn a_failed_decode_names_the_texture() {
        let e = texture_to_png(&vtex(28, 0x88, (4, 2), 1, &[], &[]), 0).err().map(|e| e.to_string()).unwrap_or_default();
        assert_eq!(e, "decode failed: the mips need 32 bytes, 0 follow the DATA block (texture: BGRA8888 4x2, 1 mips, flags 0x88)");
    }

    #[test]
    fn vtex_roundtrips_to_png() {
        let vtex = make_vtex(8, 4);
        let p = texture_to_png(&vtex, 2048).unwrap();
        assert_eq!((p.width, p.height), (8, 4));
        assert_eq!((p.source_width, p.source_height), (8, 4));

        let back = image::load_from_memory(&p.png).unwrap().to_rgba8();
        assert_eq!(back.dimensions(), (8, 4));
        assert_eq!(back.get_pixel(3, 2).0, [90, 120, 200, 255]);
        assert_eq!(back.get_pixel(0, 0).0, [0, 0, 200, 255]);
    }

    /// Optional: run real game textures through the decoder.
    /// `DL_REAL_VTEX=a.vtex_c;b.vtex_c cargo test real_game_textures -- --nocapture`
    #[test]
    fn real_game_textures_decode_when_provided() {
        let Ok(list) = std::env::var("DL_REAL_VTEX") else { return };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts/real");
        std::fs::create_dir_all(&dir).unwrap();
        for (i, f) in list.split(';').enumerate() {
            let bytes = std::fs::read(f).unwrap();
            let p = texture_to_png(&bytes, 512).unwrap_or_else(|e| panic!("{f}: {e}"));
            println!("{f}: {}x{} (source {}x{})", p.width, p.height, p.source_width, p.source_height);
            std::fs::write(dir.join(format!("tex{i}.png")), &p.png).unwrap();
            let Some(t) = transcode_texture(&bytes, 1024) else {
                println!("  decodes plainly, no transcode needed");
                continue;
            };
            let q = texture_to_png(&t, 4096).unwrap();
            println!("  transcoded for model: {}x{}", q.width, q.height);
            assert!(q.width.max(q.height) <= 1024);
        }
    }

    #[test]
    fn readable_textures_are_not_transcoded_and_garbage_is_left_alone() {
        assert!(transcode_texture(&make_vtex(8, 4), 1024).is_none());
        assert!(transcode_texture(&[0u8; 64], 1024).is_none());
    }

    #[test]
    fn large_textures_are_downscaled_for_preview() {
        let vtex = make_vtex(8, 4);
        let p = texture_to_png(&vtex, 4).unwrap();
        assert_eq!((p.width, p.height), (4, 2));
        assert_eq!((p.source_width, p.source_height), (8, 4));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(texture_to_png(&[0u8; 100], 2048).is_err());
        assert!(texture_to_png(&[], 2048).is_err());
    }

    // ---- model -------------------------------------------------------------

    use morphic::model::{Bone, Mat4, MeshPart, Primitive, Quat, Skeleton, Vec3, VertexBuffer};

    // A pbr.vfx material whose textures resolve through `Fixtures`.
    fn fixture_vmat() -> Vec<u8> {
        let params = morphic::PbrVmatParams {
            material_name: "test/sphere.vmat".into(),
            color_texture: "test/sphere_color.vtex".into(),
            representative_width: 128,
            representative_height: 64,
        };
        morphic::encode_pbr_vmat_c(&params).expect("encode vmat")
    }

    /// Any `.vmat_c` -> a built material, any `.vtex_c` -> a built 128x64 texture.
    pub(crate) struct Fixtures;
    impl FileResolver for Fixtures {
        fn resolve(&self, path: &str) -> Option<Vec<u8>> {
            if path.ends_with(".vmat_c") {
                Some(fixture_vmat())
            } else if path.ends_with(".vtex_c") {
                Some(make_vtex(128, 64))
            } else {
                None
            }
        }
    }

    // A file from the installed game; `None` (no install) skips the test, any other failure panics.
    pub(crate) fn game_file(path: &str) -> Option<Vec<u8>> {
        let corpus = s2_testkit::Corpus::open()?;
        let archive = corpus.install().game_vpk();
        let vpk = s2_vpk::VpkArchive::open(&archive).unwrap_or_else(|e| panic!("cannot open {}: {e}", archive.display()));
        let entry = vpk.get(path).unwrap_or_else(|| panic!("{path} not found in {}", archive.display()));
        Some(vpk.read(entry).unwrap_or_else(|e| panic!("cannot read {path} from {}: {e}", archive.display())))
    }
    pub(crate) struct Nothing;
    impl FileResolver for Nothing {
        fn resolve(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
    }

    /// UV sphere, one root bone, one material. Source space is Z-up.
    pub(crate) fn sphere_model(stacks: usize, slices: usize) -> Model {
        let (mut pos, mut nrm, mut uv) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..=stacks {
            let v = i as f32 / stacks as f32;
            let phi = v * std::f32::consts::PI;
            for j in 0..=slices {
                let u = j as f32 / slices as f32;
                let th = u * std::f32::consts::TAU;
                let n = [phi.sin() * th.cos(), phi.sin() * th.sin(), phi.cos()];
                pos.push([n[0] * 40.0, n[1] * 40.0, n[2] * 40.0 + 40.0]);
                nrm.push(n);
                uv.push([u, v]);
            }
        }
        let mut idx = Vec::new();
        let row = (slices + 1) as u32;
        for i in 0..stacks as u32 {
            for j in 0..slices as u32 {
                let a = i * row + j;
                idx.extend_from_slice(&[a, a + row, a + 1, a + 1, a + row, a + row + 1]);
            }
        }
        let n = pos.len();
        let vb = VertexBuffer {
            element_count: n,
            stride: 0,
            positions: pos,
            normals: nrm,
            tangents: Vec::new(),
            texcoords: vec![uv],
            colors: Vec::new(),
            joints: vec![[0, 0, 0, 0]; n],
            weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
            layout: Vec::new(),
        };
        let part = MeshPart {
            name: "sphere".into(),
            mesh_index: 0,
            vertex_buffers: vec![vb],
            primitives: vec![Primitive {
                vertex_buffer: 0,
                vertex_buffers: vec![0],
                material: "test/sphere.vmat".into(),
                vertex_count: n,
                indices: idx,
                tint: None,
            }],
            min_bounds: [-40.0, -40.0, 0.0],
            max_bounds: [40.0, 40.0, 80.0],
            bone_weight_count: 1,
        };
        let root = Bone {
            name: "root".into(),
            parent: None,
            flags: 0,
            position: Vec3::default(),
            rotation: Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
            local_bind: Mat4::IDENTITY,
            global_bind: Mat4::IDENTITY,
            inverse_bind: Mat4::IDENTITY,
        };
        Model { skeleton: Skeleton { bones: vec![root] }, meshes: vec![part], animations: Vec::new(), cloth: None }
    }

    #[test]
    #[ignore = "reads the installed game"]
    fn real_bc7_texture_decodes_to_png() {
        let Some(vtex) = game_file("materials/particle/generic/generic_sleep_icon.vtex_c") else { return };
        let p = texture_to_png(&vtex, 2048).unwrap();
        assert_eq!((p.width, p.height), (128, 64));
        let img = image::load_from_memory(&p.png).unwrap().to_rgba8();
        let distinct: HashSet<[u8; 4]> = img.pixels().map(|p| p.0).collect();
        assert!(distinct.len() > 8, "decoded image should not be flat, got {}", distinct.len());
    }

    #[test]
    fn model_glb_is_valid_and_textured() {
        let out = glb_from_model(sphere_model(12, 16), &Fixtures, 1024).unwrap();
        assert_eq!(out.stats, ModelStats { vertices: 13 * 17, triangles: 12 * 16 * 2, bones: 1, materials: 1, clips: 0 });

        let g = gltf::Gltf::from_slice(&out.glb).expect("valid glb");
        let doc = &g.document;
        assert_eq!(doc.meshes().count(), 1);
        assert!(doc.images().count() > 0, "texture embedded");
        let mat = doc.materials().next().unwrap();
        assert!(mat.pbr_metallic_roughness().base_color_texture().is_some());
        assert_eq!(&out.glb[..4], b"glTF");
    }

    #[test]
    fn missing_textures_fall_back_instead_of_failing() {
        let out = glb_from_model(sphere_model(4, 6), &Nothing, 1024).unwrap();
        let g = gltf::Gltf::from_slice(&out.glb).expect("valid glb");
        assert_eq!(g.document.images().count(), 0);
        assert_eq!(g.document.meshes().count(), 1);
    }

    #[test]
    fn model_garbage_is_an_error_not_a_panic() {
        assert!(model_to_glb(&[0u8; 64], &Nothing, 1024).is_err());
        assert!(model_to_glb(&[], &Nothing, 1024).is_err());
    }

    /// Writes the sphere to `target/test-artifacts/` so the viewer can be tried on it.
    #[test]
    fn write_sample_glb_for_viewer() {
        let out = glb_from_model(sphere_model(24, 32), &Fixtures, 1024).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-artifacts");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sphere.glb"), &out.glb).unwrap();
        // Same sphere with no textures found: shows the viewer's own lighting.
        let plain = glb_from_model(sphere_model(24, 32), &Nothing, 1024).unwrap();
        std::fs::write(dir.join("sphere_plain.glb"), &plain.glb).unwrap();
    }
}

/// Test support: a KV3 block with an empty typed list, as older tools wrote them.
#[cfg(test)]
pub(crate) mod empty_typed {
    use s2_kv3::{Typed, Val, Value, Version, WireType};

    /// A typed list of `n` items, to be put in a document next to the real content.
    pub fn list(n: usize) -> s2_kv3::Node {
        s2_kv3::Node::new(WireType::ArrayTypedByteLength, Val::Typed(Typed { elem: WireType::True, flag: None, items: vec![Val::None; n] }))
    }

    /// The block `build(1)` makes with its list emptied: the count is the only byte that differs from `build(2)`.
    pub fn block(build: impl Fn(usize) -> Vec<u8>) -> Vec<u8> {
        let (one, two) = (build(1), build(2));
        let at = (0..one.len()).find(|&i| one[i] != two[i]).expect("the two blocks differ");
        let mut empty = one;
        empty[at] = 0;
        assert!(s2_kv3::decode(&empty).is_err(), "the default reader refuses it");
        empty
    }

    /// `v` as an uncompressed v4 block with a typed list of `n` items added to its root object.
    pub fn document(v: &Value, n: usize) -> Vec<u8> {
        let header = s2_kv3::Header { version: Version::V4, format: s2_kv3::Guid::GENERIC, compression: s2_kv3::Compression::None, dict_id: 0 };
        let mut root = s2_kv3::Node::from_value(v, Version::V4).unwrap();
        if let Val::Object(m) = &mut root.value {
            m.push(("m_extra".into(), list(n)));
        }
        s2_kv3::Document::new(header, root).encode().unwrap()
    }
}
