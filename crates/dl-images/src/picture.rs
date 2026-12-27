//! Textures as PNG: for the page and as files.

use crate::ImageError;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
pub struct TexturePreview {
    pub width: u32,
    pub height: u32,
    pub source_width: u32,
    pub source_height: u32,
    pub data_url: String,
    /// Sprite-sheet frames, when the texture is cut into frames (particle textures).
    pub sheet: Option<Vec<dl_preview::SheetSequence>>,
}

fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(png))
}

/// The texture of `path` as the preview pane shows it.
pub fn preview(path: &str, vtex_c: &[u8], max: u32, opaque: bool) -> Result<TexturePreview, ImageError> {
    let png = if opaque { dl_preview::texture_to_png_opaque } else { dl_preview::texture_to_png };
    let p = png(vtex_c, max).map_err(|e| ImageError::Preview { path: path.into(), why: e.to_string(), bytes: vtex_c.len() })?;
    Ok(TexturePreview {
        width: p.width,
        height: p.height,
        source_width: p.source_width,
        source_height: p.source_height,
        data_url: data_url(&p.png),
        sheet: dl_preview::sprite_sheet(vtex_c),
    })
}

/// The texture of `path` as a PNG, at most `max` on a side.
pub fn png(path: &str, vtex_c: &[u8], max: u32, opaque: bool) -> Result<Vec<u8>, ImageError> {
    let png = if opaque { dl_preview::texture_to_png_opaque } else { dl_preview::texture_to_png };
    png(vtex_c, max).map(|p| p.png).map_err(|e| ImageError::Image { path: path.into(), why: e.to_string() })
}

/// The texture of `path` as a PNG data URL, at most `max` on a side.
pub fn url(path: &str, vtex_c: &[u8], max: u32) -> Result<String, ImageError> {
    png(path, vtex_c, max, false).map(|p| data_url(&p))
}

/// Writes the texture of `path` to the PNG file `out`.
pub fn save(path: &str, vtex_c: &[u8], out: &str) -> Result<(), ImageError> {
    let p = png(path, vtex_c, 8192, false)?;
    std::fs::write(out, p).map_err(|e| ImageError::Write { out: out.into(), why: e.to_string() })
}

/// Saves the textures `paths` as PNG files in `dir`. Returns how many were saved; fails only when none was.
pub fn save_all<B: AsRef<[u8]>>(paths: &[String], dir: &str, read: impl Fn(&str) -> Result<B, String>) -> Result<usize, ImageError> {
    let mut used = std::collections::HashSet::new();
    let mut n = 0;
    let mut last = None;
    for path in paths {
        let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vtex_c");
        let stem = ["_psd", "_png", "_tga"].iter().find_map(|x| stem.strip_suffix(x)).unwrap_or(stem);
        let mut name = stem.to_string();
        let mut k = 2;
        // Never over a file that is already there.
        while !used.insert(name.clone()) || Path::new(dir).join(format!("{name}.png")).exists() {
            name = format!("{stem}_{k}");
            k += 1;
        }
        let done = read(path)
            .and_then(|b| dl_preview::texture_to_png(b.as_ref(), 8192).map_err(|e| e.to_string()))
            .and_then(|p| std::fs::write(Path::new(dir).join(format!("{name}.png")), p.png).map_err(|e| e.to_string()));
        match done {
            Ok(()) => n += 1,
            Err(why) => last = Some(ImageError::Image { path: path.clone(), why }),
        }
    }
    match last {
        Some(e) if n == 0 => Err(e),
        _ => Ok(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_drawn_says_which_and_why() {
        let e = preview("a.vtex_c", b"no", 64, false).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.starts_with("a.vtex_c: ") && e.ends_with(" (2 bytes)"), "{e}");
        let e = url("a.vtex_c", b"no", 64).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.starts_with("a.vtex_c: ") && !e.ends_with(" bytes)"), "{e}");
    }

    #[test]
    fn saving_fails_only_when_nothing_was_saved() {
        let read = |_: &str| Err::<Vec<u8>, _>("gone".to_string());
        assert_eq!(save_all(&["a/b_psd.vtex_c".to_string()], "nowhere", read).map_err(String::from), Err("a/b_psd.vtex_c: gone".to_string()));
        assert_eq!(save_all(&[], "nowhere", read), Ok(0));
    }
}
