//! Panorama draws an image at the size the game's styles and layouts record for it, unless the texture carries a fill
//! size of its own.

use crate::ImageError;
use s2_texture::Texture;
use s2_vpk::Layers;

/// `bytes` with a fill size of its own size when it is a Panorama texture larger than the game's copy on a side: without
/// it Panorama keeps the size the game's styles record and shows only the top-left part. `None` when it needs none; an image whose game copy cannot be checked gets its own size.
// Inline pictures are left alone: a PNG_DXT5 one carries its own size, the others are not checked in game.
pub fn filled(layers: &Layers, path: &str, bytes: &[u8]) -> Result<Option<Vec<u8>>, ImageError> {
    if !(path.starts_with("panorama/") && path.ends_with(".vtex_c")) {
        return Ok(None);
    }
    // Not a texture: nothing here can size it.
    let Ok(tex) = Texture::parse(bytes) else { return Ok(None) };
    let h = tex.header();
    if h.format.is_inline() || matches!(tex.fill_size(), Some((w, h)) if w > 0 && h > 0) {
        return Ok(None);
    }
    let game = if layers.opened_game() { Some(layers.top()) } else { layers.base() };
    // The game's copy cannot be checked (no game, unreadable, unparsable): the image's own size fills it whole.
    let own = || tex.with_fill_size(h.width, h.height).map(Some).map_err(|e| ImageError::Size { path: path.into(), why: e.to_string() });
    let Some(game) = game else { return own() };
    let Some(entry) = game.get(path) else { return Ok(None) };
    let Ok(stock) = game.read(entry) else { return own() };
    let Ok(stock) = Texture::parse(&stock) else { return own() };
    // Not larger on either side and the same shape: Panorama already draws it whole at the recorded size.
    let (sw, sh) = (u32::from(stock.header().width), u32::from(stock.header().height));
    let (w, hh) = (u32::from(h.width), u32::from(h.height));
    if w <= sw && hh <= sh && u64::from(w) * u64::from(sh) == u64::from(hh) * u64::from(sw) {
        return Ok(None);
    }
    own()
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_vpk::VpkArchive;

    fn fill_resized(layers: &Layers, files: &mut [(String, Vec<u8>)]) -> Result<(), ImageError> {
        for (path, bytes) in files.iter_mut() {
            if let Some(f) = filled(layers, path, bytes)? {
                *bytes = f;
            }
        }
        Ok(())
    }

    // A BGRA8888 texture of one mip and no extra data.
    fn bgra(w: u16, h: u16) -> Vec<u8> {
        bgra_filled(w, h, None)
    }

    // The same with a fill size entry when `fill` is given.
    fn bgra_filled(w: u16, h: u16, fill: Option<(u16, u16)>) -> Vec<u8> {
        let mut data = vec![1, 0, 0, 0];
        data.extend_from_slice(&[0; 16]);
        for v in [w, h, 1] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[28, 1, 0, 0, 0, 0]);
        match fill {
            None => data.extend_from_slice(&[0; 8]),
            Some((fw, fh)) => {
                data.extend_from_slice(&[8, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 8, 0, 0, 0, 128, 0, 0, 0, 0, 0]);
                data.extend_from_slice(&fw.to_le_bytes());
                data.extend_from_slice(&fh.to_le_bytes());
                data.extend_from_slice(&[0; 122]);
            }
        }
        let mut buf = s2_resource::ResourceBuf::new(1);
        buf.push(s2_resource::FourCC::DATA, data).unwrap();
        buf.set_tail(vec![255; usize::from(w) * usize::from(h) * 4]);
        buf.encode()
    }

    fn fill(file: &[u8]) -> Option<(u16, u16)> {
        s2_texture::Texture::parse(file).unwrap().fill_size()
    }

    #[test]
    fn a_resized_panorama_image_gets_a_fill_size_of_its_new_size() {
        let d = std::env::temp_dir().join(format!("df-panorama-fill-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (game, mod_vpk) = (d.join("pak01_dir.vpk"), d.join("pak02_dir.vpk"));
        let image = "panorama/images/hud/a_psd.vtex_c";
        let same = "panorama/images/hud/b_psd.vtex_c";
        let material = "materials/c.vtex_c";
        let stock: Vec<(String, Vec<u8>)> = [image, same, material].iter().map(|p| (p.to_string(), bgra(4, 4))).collect();
        s2_vpk::write_vpk(&game, &stock).unwrap();
        s2_vpk::write_vpk(&mod_vpk, &[("readme.txt".to_string(), b"x".to_vec())]).unwrap();
        let layers = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), Some(VpkArchive::open(&game).unwrap()));
        let new = "panorama/images/hud/new_psd.vtex_c";
        let mut files =
            vec![(image.to_string(), bgra(8, 6)), (same.to_string(), bgra(4, 4)), (material.to_string(), bgra(8, 8)), (new.to_string(), bgra(8, 8))];
        fill_resized(&layers, &mut files).unwrap();
        // Only the Panorama image the game has at another size; the pixels stay.
        let got: Vec<_> = files.iter().map(|(_, b)| fill(b)).collect();
        assert_eq!(got, [Some((8, 6)), None, None, None]);
        assert_eq!(s2_texture::Texture::parse(&files[0].1).unwrap().pixels(), &[255; 8 * 6 * 4][..]);
        drop(layers);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_sized_texture_keeps_its_bytes() {
        let d = std::env::temp_dir().join(format!("df-panorama-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mod_vpk = d.join("pak02_dir.vpk");
        s2_vpk::write_vpk(&mod_vpk, &[("readme.txt".to_string(), b"x".to_vec())]).unwrap();
        let layers = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), None);
        let got = filled(&layers, "panorama/images/a_psd.vtex_c", &bgra(8, 6)).unwrap().unwrap();
        assert_eq!((got.len(), crc32fast::hash(&got)), (404, 47_058_424));
        drop(layers);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_an_image_larger_on_a_side_gets_a_fill_size() {
        let d = std::env::temp_dir().join(format!("df-panorama-sides-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (game, mod_vpk) = (d.join("pak01_dir.vpk"), d.join("pak02_dir.vpk"));
        let names = ["larger", "smaller", "mixed", "filled", "zero_fill", "inline", "same", "flat", "tall"].map(|n| format!("panorama/images/{n}_psd.vtex_c"));
        let stock: Vec<(String, Vec<u8>)> = names.iter().map(|p| (p.clone(), bgra(4, 4))).collect();
        s2_vpk::write_vpk(&game, &stock).unwrap();
        s2_vpk::write_vpk(&mod_vpk, &[("readme.txt".to_string(), b"x".to_vec())]).unwrap();
        let layers = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), Some(VpkArchive::open(&game).unwrap()));
        let inline = s2_texture::png_texture(&s2_texture::Image::rgba8(8, 8, vec![255; 256]).unwrap(), s2_texture::Flags(0)).unwrap();
        let new =
            [bgra(8, 6), bgra(2, 2), bgra(8, 2), bgra_filled(8, 8, Some((6, 6))), bgra_filled(8, 8, Some((0, 0))), inline, bgra(4, 4), bgra(4, 2), bgra(2, 3)];
        let mut files: Vec<(String, Vec<u8>)> = names.iter().cloned().zip(new).collect();
        fill_resized(&layers, &mut files).unwrap();
        let got: Vec<_> = files.iter().map(|(_, b)| fill(b)).collect();
        // Not larger and the same shape: it already draws whole at the recorded size; a new shape is filled. A fill of 0 is none to the engine.
        assert_eq!(got, [Some((8, 6)), None, Some((8, 2)), Some((6, 6)), Some((8, 8)), None, None, Some((4, 2)), Some((2, 3))]);
        drop(layers);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_image_whose_size_cannot_be_checked_gets_a_fill_size_of_its_own() {
        let d = std::env::temp_dir().join(format!("df-panorama-fails-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (game, mod_vpk) = (d.join("pak01_dir.vpk"), d.join("pak02_dir.vpk"));
        let image = "panorama/images/a_psd.vtex_c";
        s2_vpk::write_vpk(&game, &[(image.to_string(), b"not a texture".to_vec())]).unwrap();
        s2_vpk::write_vpk(&mod_vpk, &[("readme.txt".to_string(), b"x".to_vec())]).unwrap();
        let with_game = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), Some(VpkArchive::open(&game).unwrap()));
        let got = filled(&with_game, image, &bgra(8, 6)).unwrap().unwrap();
        assert_eq!(fill(&got), Some((8, 6)));
        let alone = Layers::new(VpkArchive::open(&mod_vpk).unwrap(), None);
        let got = filled(&alone, image, &bgra(8, 8)).unwrap().unwrap();
        assert_eq!(fill(&got), Some((8, 8)));
        // Other files need no game.
        assert_eq!(filled(&alone, "materials/b.vtex_c", &bgra(8, 8)), Ok(None));
        drop((with_game, alone));
        let _ = std::fs::remove_dir_all(&d);
    }
}
