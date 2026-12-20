//! Panorama draws an image at the size the game's styles and layouts record for it, unless the texture carries a fill
//! size of its own.

use s2_texture::Texture;
use s2_vpk::{Layers, VpkArchive};

/// Gives every Panorama texture in `files` whose size differs from the game's copy a fill size of its own size:
/// without it Panorama keeps the size the game's styles record and shows only the top-left part of a larger image.
pub(crate) fn fill_resized(layers: &Layers, files: &mut [(String, Vec<u8>)]) {
    let game = if layers.opened_game() { Some(layers.top()) } else { layers.base() };
    let Some(game) = game else { return };
    for (path, bytes) in files.iter_mut().filter(|(p, _)| p.starts_with("panorama/") && p.ends_with(".vtex_c")) {
        if let Some(filled) = filled(game, path, bytes) {
            *bytes = filled;
        }
    }
}

// Inline pictures are left alone: a PNG_DXT5 one carries its own size, the others are not checked in game.
fn filled(game: &VpkArchive, path: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let tex = Texture::parse(bytes).ok()?;
    let h = tex.header();
    if h.format.is_inline() || tex.fill_size().is_some() {
        return None;
    }
    let stock = game.get(path).and_then(|e| game.read(e).ok())?;
    let stock = Texture::parse(&stock).ok()?;
    if (stock.header().width, stock.header().height) == (h.width, h.height) {
        return None;
    }
    tex.with_fill_size(h.width, h.height).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_vpk::VpkArchive;

    // A BGRA8888 texture of one mip and no extra data.
    fn bgra(w: u16, h: u16) -> Vec<u8> {
        let mut data = vec![1, 0, 0, 0];
        data.extend_from_slice(&[0; 16]);
        for v in [w, h, 1] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[28, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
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
        fill_resized(&layers, &mut files);
        // Only the Panorama image the game has at another size; the pixels stay.
        let got: Vec<_> = files.iter().map(|(_, b)| fill(b)).collect();
        assert_eq!(got, [Some((8, 6)), None, None, None]);
        assert_eq!(s2_texture::Texture::parse(&files[0].1).unwrap().pixels(), &[255; 8 * 6 * 4][..]);
        drop(layers);
        let _ = std::fs::remove_dir_all(&d);
    }
}
