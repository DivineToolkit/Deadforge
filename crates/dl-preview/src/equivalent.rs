use morphic::{resource::Resource, ImageData, TextureFlags};
use std::borrow::Cow;

/// Compare every mip at its native resolution, including alpha. Never use a
/// preview or similarity threshold for an automatic packaging decision.
pub fn same_ui_image(a: &[u8], b: &[u8]) -> bool {
    compare(a, b).unwrap_or(false)
}

fn normalized(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    let info = morphic::inspect(bytes).ok()?;
    if info.depth != 1
        || info
            .flags
            .intersects(TextureFlags::CUBE_TEXTURE | TextureFlags::VOLUME_TEXTURE)
        || !(1..=15).contains(&info.mip_count)
        || u32::from(info.width) * u32::from(info.height) > 4096 * 4096
    {
        return None;
    }
    let resource = Resource::parse(bytes).ok()?;
    let data = resource.data_block().ok()?;
    let word = |i| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize);
    let table = 32 + word(32)?;
    let count = word(36)?;
    if count > 16 {
        return None;
    }
    for i in 0..count {
        if word(table + i * 12)? == 4 {
            let mut raw = crate::texture_fix::unpack_mips(bytes)?;
            if crate::texture_fix::mark_mips_raw(&mut raw) != crate::texture_fix::MipTable::Fixed {
                return None;
            }
            return Some(Cow::Owned(raw));
        }
    }
    Some(Cow::Borrowed(bytes))
}

fn compare(a: &[u8], b: &[u8]) -> Option<bool> {
    let a = normalized(a)?;
    let b = normalized(b)?;
    let x = Resource::parse(&a).ok()?;
    let y = Resource::parse(&b).ok()?;
    let left = x.data_block().ok()?;
    let right = y.data_block().ok()?;
    // Only the storage format byte may differ. This also protects sprite
    // sequences, dimensions, sampling flags and other texture extra data.
    if left.get(..26)? != right.get(..26)? || left.get(27..)? != right.get(27..)? {
        return Some(false);
    }
    for mip in 0..morphic::inspect(&a).ok()?.mip_count {
        let options = morphic::DecodeOptions {
            mip,
            ..Default::default()
        };
        let l = morphic::decode_at(&a, &options).ok()?;
        let r = morphic::decode_at(&b, &options).ok()?;
        if l.width != r.width || l.height != r.height || l.width == 0 || l.height == 0 {
            return Some(false);
        }
        match (l.data, r.data) {
            (ImageData::Rgba8(p), ImageData::Rgba8(q)) if p == q && !p.is_empty() => {}
            _ => return Some(false),
        }
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{
        codecs::png::{CompressionType, FilterType, PngEncoder},
        ImageEncoder,
    };

    fn image_bytes(pixel: u8, compression: CompressionType) -> Vec<u8> {
        let mut pixels = vec![255; 32 * 32 * 4];
        pixels[3] = pixel;
        let mut png = Vec::new();
        PngEncoder::new_with_quality(&mut png, compression, FilterType::NoFilter)
            .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8)
            .unwrap();
        morphic::encode_vtex_png_rgba8888_from_png(&png, TextureFlags::empty()).unwrap()
    }

    #[test]
    fn png_encoding_can_change_but_a_single_alpha_value_matters() {
        let stock = image_bytes(255, CompressionType::Fast);
        let repacked = image_bytes(255, CompressionType::Best);
        assert_ne!(stock, repacked);
        assert!(same_ui_image(&stock, &repacked));
        assert!(!same_ui_image(
            &stock,
            &image_bytes(254, CompressionType::Best)
        ));
        assert!(!same_ui_image(&stock, &repacked[..20]));
    }
}
