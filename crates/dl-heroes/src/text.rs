//! A title out of text: a font's letters as outlines.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::title::plain_svg;
use crate::{unread, HeroError};

fn bad(why: impl Into<String>) -> HeroError {
    HeroError::Title(why.into())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Font {
    pub name: String,
    pub path: String,
    /// Which font of the file.
    pub index: u32,
}

/// A font file's names, reading only its header and name table.
fn font_names(path: &Path) -> std::io::Result<Vec<(u32, String)>> {
    let mut f = std::fs::File::open(path)?;
    let mut at = |pos: u64, len: usize| -> std::io::Result<Vec<u8>> {
        let mut b = vec![0; len];
        f.seek(SeekFrom::Start(pos))?;
        f.read_exact(&mut b)?;
        Ok(b)
    };
    let be = |b: &[u8], i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let head = at(0, 12)?;
    let starts = if &head[..4] == b"ttcf" {
        let n = be(&head, 8).min(64) as usize;
        let t = at(12, n * 4)?;
        (0..n).map(|i| be(&t, i * 4)).collect()
    } else {
        vec![0]
    };
    let mut out = Vec::new();
    for (index, start) in starts.into_iter().enumerate() {
        let h = at(start.into(), 12)?;
        let n = usize::from(u16::from_be_bytes([h[4], h[5]]));
        let dir = at(u64::from(start) + 12, n * 16)?;
        let Some(t) = dir.as_chunks::<16>().0.iter().find(|t| &t[..4] == b"name") else { continue };
        let names = at(be(t, 8).into(), (be(t, 12) as usize).min(1 << 20))?;
        let Some(table) = ttf_parser::name::Table::parse(&names) else { continue };
        let full = |id| table.names.into_iter().filter(|n| n.name_id == id && n.is_unicode()).find_map(|n| n.to_string());
        if let Some(name) = full(ttf_parser::name_id::FULL_NAME).or_else(|| full(ttf_parser::name_id::FAMILY)) {
            out.push((index as u32, name));
        }
    }
    Ok(out)
}

/// Fonts installed on this computer.
pub fn installed() -> Vec<Font> {
    let mut dirs = vec![];
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(w).join("Fonts"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join("Microsoft/Windows/Fonts"));
    }
    in_folders(&dirs)
}

/// The fonts in `dirs` by name, each name once.
fn in_folders(dirs: &[PathBuf]) -> Vec<Font> {
    let mut out = Vec::new();
    for e in dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if ["ttf", "otf", "ttc"].contains(&ext.as_str()) {
            let path = p.display().to_string();
            out.extend(font_names(&p).unwrap_or_default().into_iter().map(|(index, name)| Font { name, path: path.clone(), index }));
        }
    }
    out.sort_by_key(|f| f.name.to_lowercase());
    out.dedup_by(|a, b| a.name == b.name);
    out
}

/// Draws glyphs into SVG path data, y down, and keeps track of the edges.
struct Pen {
    d: String,
    x: f32,
    scale: f32,
    edges: Option<[f32; 4]>,
}

impl Pen {
    fn put(&mut self, op: char, points: &[(f32, f32)]) {
        self.d.push(op);
        for (i, (x, y)) in points.iter().enumerate() {
            let (x, y) = (self.x + x * self.scale, -y * self.scale);
            let e = self.edges.get_or_insert([x, y, x, y]);
            *e = [e[0].min(x), e[1].min(y), e[2].max(x), e[3].max(y)];
            self.d.push_str(&format!("{}{x:.1} {y:.1}", if i > 0 { " " } else { "" }));
        }
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.put('M', &[(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.put('L', &[(x, y)]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.put('Q', &[(x1, y1), (x, y)]);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.put('C', &[(x1, y1), (x2, y2), (x, y)]);
    }
    fn close(&mut self) {
        self.d.push('Z');
    }
}

/// `text` as a title's SVG, in font `index` of the file at `font`.
pub fn draw(font: &str, index: u32, text: &str, color: &str, spacing: f32) -> Result<String, HeroError> {
    draw_text(&std::fs::read(font).map_err(|e| unread(font, e))?, index, text, color, spacing)
}

/// `text` as outlines. `spacing` is extra room between letters, in hundredths of the size.
fn draw_text(font: &[u8], index: u32, text: &str, color: &str, spacing: f32) -> Result<String, HeroError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 40 {
        return Err(bad("type a title of 1 to 40 letters"));
    }
    if color.len() != 7 || !color.starts_with('#') || !color[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("bad color"));
    }
    let face = ttf_parser::Face::parse(font, index).map_err(|e| bad(format!("can't read that font: {e}")))?;
    const SIZE: f32 = 400.0;
    let mut pen = Pen { d: String::new(), x: 0.0, scale: SIZE / f32::from(face.units_per_em()), edges: None };
    let missing: String = text.chars().filter(|c| face.glyph_index(*c).is_none()).collect();
    if !missing.is_empty() {
        return Err(bad(format!("this font has no {missing}: pick another font")));
    }
    let mut last = None;
    for g in text.chars().filter_map(|c| face.glyph_index(c)) {
        if let Some(l) = last {
            let pair = face.tables().kern.iter().flat_map(|k| k.subtables).filter(|s| s.horizontal && !s.variable).find_map(|s| s.glyphs_kerning(l, g));
            pen.x += f32::from(pair.unwrap_or(0)) * pen.scale + spacing.clamp(-30.0, 100.0) / 100.0 * SIZE;
        }
        face.outline_glyph(g, &mut pen);
        pen.x += f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * pen.scale;
        last = Some(g);
    }
    let [l, t, r, b] = pen.edges.ok_or_else(|| bad("that font draws nothing for this text"))?;
    let pad = 8.0;
    let (w, h) = (r - l + pad * 2.0, b - t + pad * 2.0);
    plain_svg(&format!(
        "<svg width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"0 0 {w:.0} {h:.0}\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\n<g transform=\"translate({:.1} {:.1})\">\n<path d=\"{}\" fill=\"{color}\"/>\n</g>\n</svg>\n",
        pad - l,
        pad - t,
        pen.d
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title::tests::like_the_game;

    #[test]
    fn text_becomes_outlines() {
        let Ok(font) = std::fs::read("C:/Windows/Fonts/arial.ttf") else { return };
        let svg = draw_text(&font, 0, " Bob ", "#ffffff", 0.0).unwrap();
        assert!(like_the_game(&svg) && !svg.contains("NaN"), "{svg}");
        let width = |s: &str| s.split("width=\"").nth(1).unwrap().split('"').next().unwrap().parse::<f32>().unwrap();
        assert!(width(&draw_text(&font, 0, "Bob", "#ffffff", 20.0).unwrap()) > width(&svg));
        assert!(draw_text(&font, 0, "", "#ffffff", 0.0).is_err());
        assert!(draw_text(&font, 0, "\u{e000}", "#ffffff", 0.0).is_err());
        assert!(draw_text(&font, 0, "Bob", "red\"/>", 0.0).is_err());
    }

    #[test]
    fn installed_fonts_are_listed_once_by_name() {
        let Ok(font) = std::fs::read("C:/Windows/Fonts/arial.ttf") else { return };
        let dir = std::env::temp_dir().join(format!("dl-heroes-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [("a.TTF", &font[..]), ("b.ttf", &font), ("c.txt", &font), ("broken.otf", b"no")] {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let found = in_folders(&[dir.join("none"), dir.clone()]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.iter().map(|f| (f.name.as_str(), f.index)).collect::<Vec<_>>(), [("Arial", 0)]);
    }
}
