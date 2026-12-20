use s2_texture::{ExtraKind, Flags, Pixels, Texture};
use std::borrow::Cow;

/// Compare every mip at its native resolution, including alpha. Never use a
/// preview or similarity threshold for an automatic packaging decision.
pub fn same_ui_image(a: &[u8], b: &[u8]) -> bool {
    compare(a, b).unwrap_or(false)
}

fn normalized(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    let tex = Texture::parse(bytes).ok()?;
    let h = tex.header();
    if h.depth != 1
        || h.flags.contains(Flags::CUBE)
        || h.flags.contains(Flags::VOLUME)
        || !(1..=15).contains(&h.mip_count)
        || u32::from(h.width) * u32::from(h.height) > 4096 * 4096
        || h.extra.len() > 16
    {
        return None;
    }
    // Compressed mips are compared raw, with the table listing the raw sizes.
    if h.find(ExtraKind::COMPRESSED_MIP_SIZE).is_some() {
        return tex.unpacked().ok().map(Cow::Owned);
    }
    Some(Cow::Borrowed(bytes))
}

fn compare(a: &[u8], b: &[u8]) -> Option<bool> {
    let a = normalized(a)?;
    let b = normalized(b)?;
    let x = Texture::parse(&a).ok()?;
    let y = Texture::parse(&b).ok()?;
    let (left, right) = (x.data(), y.data());
    // Only the storage format byte may differ. This also protects sprite
    // sequences, dimensions, sampling flags and other texture extra data.
    if left.get(..26)? != right.get(..26)? || left.get(27..)? != right.get(27..)? {
        return Some(false);
    }
    for mip in 0..x.header().mip_count {
        let l = x.decode(mip, 0).ok()?;
        let r = y.decode(mip, 0).ok()?;
        if l.width != r.width || l.height != r.height || l.width == 0 || l.height == 0 {
            return Some(false);
        }
        match (l.pixels, r.pixels) {
            (Pixels::Rgba8(p), Pixels::Rgba8(q)) if p == q && !p.is_empty() => {}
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
        PngEncoder::new_with_quality(&mut png, compression, FilterType::NoFilter).write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8).unwrap();
        s2_texture::png_texture_from(&png, Flags(0)).unwrap()
    }

    #[test]
    fn zstd_mips_are_compared_by_their_pixels() {
        // 4x4 RGBA8888: one mip stored as a Zstd frame of 64 bytes of 0x80, and the same mip raw under a table that says so.
        let frame = [0x28, 0xB5, 0x2F, 0xFD, 0x20, 64, 0x03, 0x02, 0x00, 0x80];
        let packed = crate::tests::vtex(4, 0, (4, 4), 1, &[(4, &[2, 0, 0, 0, 8, 0, 0, 0, 1, 0, 0, 0, 10, 0, 0, 0])], &frame);
        let raw = |byte| crate::tests::vtex(4, 0, (4, 4), 1, &[(4, &[2, 0, 0, 0, 8, 0, 0, 0, 1, 0, 0, 0, 64, 0, 0, 0])], &[byte; 64]);
        assert!(same_ui_image(&packed, &raw(0x80)));
        assert!(!same_ui_image(&packed, &raw(0x81)));
    }

    #[test]
    fn png_encoding_can_change_but_a_single_alpha_value_matters() {
        let stock = image_bytes(255, CompressionType::Fast);
        let repacked = image_bytes(255, CompressionType::Best);
        assert_ne!(stock, repacked);
        assert!(same_ui_image(&stock, &repacked));
        assert!(!same_ui_image(&stock, &image_bytes(254, CompressionType::Best)));
        assert!(!same_ui_image(&stock, &repacked[..20]));
    }
}
