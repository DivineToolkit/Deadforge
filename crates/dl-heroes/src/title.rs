//! A hero's title: an SVG inside a compiled vector image.

use s2_resource::{FourCC, Resource};
use s2_vpk::Layers;

use crate::list::Hero;
use crate::{unread, HeroError};

fn bad(why: impl Into<String>) -> HeroError {
    HeroError::Title(why.into())
}

/// A title file's SVG, read as the engine reads a vector image: past its image table.
pub fn title_svg(file: &[u8]) -> Option<String> {
    s2_panorama::File::parse(file, s2_panorama::Kind::VectorImage).ok()?.svg().ok().map(str::to_owned)
}

/// The donor with its DATA made new for `svg`; the engine reads nothing else of a vector image.
pub fn title_file(donor: &[u8], svg: &str) -> Result<Vec<u8>, HeroError> {
    let r = Resource::parse(donor).map_err(|e| HeroError::Donor(e.to_string()))?;
    let data = s2_panorama::Data::vector_image(svg, r.version()).to_bytes();
    let mut out = r.to_buf();
    out.replace_kind(FourCC::DATA, data).map_err(|e| HeroError::Donor(e.to_string()))?;
    out.set_tail(Vec::new());
    Ok(out.encode())
}

/// The title files of `hero` with `svg`, already plain, in them.
pub fn titled(l: &Layers, hero: &Hero, svg: &str) -> Result<Vec<(String, Vec<u8>)>, HeroError> {
    if hero.titles.is_empty() {
        return Err(HeroError::Missing("the game has no title picture for this hero"));
    }
    hero.titles.iter().map(|p| Ok((p.clone(), title_file(&l.read(p).map_err(|e| unread(p, e))?, svg)?))).collect()
}

/// Writes a path the way the game's own files do: `M`, `L`, `C` and `Z` only. The game draws `Q`
/// curves wrong, and none of its SVGs has one.
struct Plain {
    d: String,
    at: (f32, f32),
}

impl Plain {
    fn put(&mut self, op: char, points: &[(f32, f32)]) {
        self.d.push(op);
        for (i, (x, y)) in points.iter().enumerate() {
            let sep = if i > 0 { " " } else { "" };
            // `+ 0.0` turns -0 into 0.
            self.d.push_str(&format!("{sep}{} {}", (x * 100.0).round() / 100.0 + 0.0, (y * 100.0).round() / 100.0 + 0.0));
            self.at = (*x, *y);
        }
    }
    fn quad(&mut self, c: (f32, f32), to: (f32, f32)) {
        let third = |a: (f32, f32)| (a.0 + (c.0 - a.0) * 2.0 / 3.0, a.1 + (c.1 - a.1) * 2.0 / 3.0);
        let (a, b) = (third(self.at), third(to));
        self.put('C', &[a, b, to]);
    }
    fn path(path: &usvg::tiny_skia_path::Path) -> String {
        use usvg::tiny_skia_path::PathSegment::{Close, CubicTo, LineTo, MoveTo, QuadTo};
        let mut p = Plain { d: String::new(), at: (0.0, 0.0) };
        for s in path.segments() {
            match s {
                MoveTo(a) => p.put('M', &[(a.x, a.y)]),
                LineTo(a) => p.put('L', &[(a.x, a.y)]),
                QuadTo(c, a) => p.quad((c.x, c.y), (a.x, a.y)),
                CubicTo(c, d, a) => p.put('C', &[(c.x, c.y), (d.x, d.y), (a.x, a.y)]),
                Close => p.d.push('Z'),
            }
        }
        p.d
    }
}

/// `svg` redrawn as plain filled paths, like the game's titles: shapes, strokes, styles and
/// transforms are worked into the paths.
pub fn plain_svg(svg: &str) -> Result<String, HeroError> {
    let svg = clean_svg(svg)?;
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default()).map_err(|e| bad(format!("can't read that SVG: {e}")))?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let mut out = String::new();
    let page = usvg::Rect::from_xywh(0.0, 0.0, w, h).ok_or_else(|| bad("the SVG has no size"))?;
    paths(tree.root(), 1.0, page, &mut out)?;
    if out.is_empty() {
        return Err(bad("there is nothing to see in that SVG"));
    }
    let (w, h) = (w.ceil(), h.ceil());
    Ok(format!("<svg width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\n{out}</svg>\n"))
}

/// The box a clip path is, if it is just an upright box.
fn clip_box(c: &usvg::ClipPath) -> Option<usvg::Rect> {
    let mut g = c.root();
    let p = loop {
        match g.children() {
            [usvg::Node::Path(p)] => break p,
            [usvg::Node::Group(inner)] => g = inner, // a box that was moved
            _ => return None,
        }
    };
    let path = p.data().clone().transform(p.abs_transform())?;
    let b = path.bounds();
    let edge = |v: f32, a: f32, b: f32| (v - a).abs() < 0.01 || (v - b).abs() < 0.01;
    path.points().iter().all(|q| edge(q.x, b.left(), b.right()) && edge(q.y, b.top(), b.bottom())).then_some(b)
}

fn paths(g: &usvg::Group, opacity: f32, page: usvg::Rect, out: &mut String) -> Result<(), HeroError> {
    if g.mask().is_some() || !g.filters().is_empty() {
        return Err(bad("it uses a mask or an effect (shadow, blur): flatten it to plain shapes first"));
    }
    // Drawing programs like to clip everything to the page, which cuts nothing off.
    if let Some(c) = g.clip_path() {
        let inside = |a: usvg::Rect, b: usvg::Rect| {
            a.left() >= b.left() - 1.0 && a.top() >= b.top() - 1.0 && a.right() <= b.right() + 1.0 && a.bottom() <= b.bottom() + 1.0
        };
        let harmless = c.clip_path().is_none() && clip_box(c).zip(g.abs_bounding_box()).is_some_and(|(b, all)| inside(page, b) || inside(all, b));
        if !harmless {
            return Err(bad("it uses a clipping shape: cut the shapes themselves first"));
        }
    }
    let opacity = opacity * g.opacity().get();
    for n in g.children() {
        let p = match n {
            usvg::Node::Group(g) => {
                paths(g, opacity, page, out)?;
                continue;
            }
            usvg::Node::Path(p) if p.is_visible() => p,
            usvg::Node::Path(_) => continue,
            usvg::Node::Image(_) | usvg::Node::Text(_) => return Err(bad("only shapes work in a title")),
        };
        let mut add = |path: Option<usvg::tiny_skia_path::Path>, paint: &usvg::Paint, alpha: f32, even: bool| -> Result<(), HeroError> {
            let usvg::Paint::Color(c) = paint else {
                return Err(bad("it uses a gradient or pattern: use plain colors"));
            };
            let d = path.and_then(|x| x.transform(p.abs_transform())).map(|x| Plain::path(&x)).unwrap_or_default();
            if !d.is_empty() {
                let alpha = alpha * opacity;
                let see = if alpha < 0.995 { format!(" fill-opacity=\"{alpha:.2}\"") } else { String::new() };
                let rule = if even { " fill-rule=\"evenodd\" clip-rule=\"evenodd\"" } else { "" };
                out.push_str(&format!("<path{rule} d=\"{d}\" fill=\"#{:02X}{:02X}{:02X}\"{see}/>\n", c.red, c.green, c.blue));
            }
            Ok(())
        };
        if let Some(f) = p.fill() {
            add(Some(p.data().clone()), f.paint(), f.opacity().get(), f.rule() == usvg::FillRule::EvenOdd)?;
        }
        if let Some(s) = p.stroke() {
            add(p.data().stroke(&s.to_tiny_skia(), 1.0), s.paint(), s.opacity().get(), false)?;
        }
    }
    Ok(())
}

/// The SVG file at `path`, redrawn as [`plain_svg`] does.
pub fn read_svg(path: &str) -> Result<String, HeroError> {
    let b = std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => unread(path, "this picture is not there any more. Pick it again from where it is now."),
        _ => unread(path, e),
    })?;
    plain_svg(&String::from_utf8(b).map_err(|_| bad("that SVG is not plain text"))?)
}

/// The `<svg>` element alone. Refuses what cannot work inside the game.
fn clean_svg(text: &str) -> Result<String, HeroError> {
    if text.len() > 4 << 20 {
        return Err(bad("that SVG is over 4 MB: simplify it first"));
    }
    let lower = text.to_ascii_lowercase();
    let (Some(a), Some(b)) = (lower.find("<svg"), lower.rfind("</svg>")) else {
        return Err(bad("that is not an SVG picture"));
    };
    let body = lower.get(a..b).ok_or_else(|| bad("that is not an SVG picture"))?;
    for (tag, why) in [
        ("text", "it has text in a font: turn the text into outlines (paths) in your drawing program first"),
        ("image", "it has a picture inside: only shapes work in a title"),
        ("script", "it has a script inside"),
        ("foreignobject", "it has a web page inside"),
    ] {
        if body.match_indices(&format!("<{tag}")).any(|(i, m)| !body[i + m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())) {
            return Err(bad(why));
        }
    }
    let head = &body[..body.find('>').unwrap_or(body.len())];
    if !head.contains("viewbox") && !(head.contains("width") && head.contains("height")) {
        return Err(bad("the SVG has no size (viewBox)"));
    }
    Ok(format!("{}\n", &text[a..b + "</svg>".len()]))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_picture_that_is_gone_is_said_in_words() {
        let said = read_svg("no/such.svg").unwrap_err().to_string();
        assert_eq!(said, "no/such.svg: this picture is not there any more. Pick it again from where it is now.");
    }

    #[test]
    fn svgs_are_checked_and_trimmed() {
        let ok = "<svg viewBox=\"0 0 9 9\"><path d=\"M0 0Z\"/></svg>";
        assert_eq!(clean_svg(&format!("<?xml version=\"1.0\"?><!-- é -->{ok}  ")).unwrap(), format!("{ok}\n"));
        assert!(clean_svg(&ok.replace("<path", "<textPath><path")).is_ok(), "only whole tag names count");
        for bad in ["hello", "<svg><path/></svg>", &ok.replace("<path", "<text>a</text><path"), &ok.replace("<path", "<image href=\"x\"/><path")] {
            assert!(clean_svg(bad).is_err(), "{bad}");
        }
    }

    /// Only what the game's own titles are made of.
    pub(crate) fn like_the_game(svg: &str) -> bool {
        let tags = svg.split('<').skip(1).all(|t| ["svg ", "path ", "/svg>"].iter().any(|k| t.starts_with(k)));
        let d: String = svg.split(" d=\"").skip(1).map(|p| p.split('"').next().unwrap()).collect();
        tags && !d.is_empty() && d.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| "MLCZ".contains(c))
    }

    #[test]
    fn every_svg_is_redrawn_as_the_game_draws_its_own() {
        let wrap = |x: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 50\">{x}</svg>");
        for x in [
            "<path d=\"M0 0Q10 20 30 0T60 0\"/>",
            "<path d=\"m0 0q10 20 30 0t60 0a5 5 0 0 1 9 9s1 2 3 4h5v5z\"/>",
            "<style>.a{fill:#e52b43}</style><circle class=\"a\" cx=\"9\" cy=\"9\" r=\"5\"/><rect width=\"9\" height=\"9\" rx=\"2\"/>",
            "<g transform=\"translate(5 5) scale(1 -1)\"><polygon points=\"0,0 5,5 9,0\" fill=\"none\" stroke=\"#fff\"/></g>",
            "<defs><clipPath id=\"c\"><rect width=\"100\" height=\"50\"/></clipPath></defs><g clip-path=\"url(#c)\"><path d=\"M0 0H9V9Z\"/></g>",
        ] {
            let y = plain_svg(&wrap(x)).unwrap();
            assert!(like_the_game(&y), "{x} -> {y}");
            assert_eq!(plain_svg(&y).unwrap(), y, "redrawing again changes nothing");
        }
        assert!(plain_svg(&wrap("<path d=\"M0 0Q30 60 60 0\"/>")).unwrap().contains("d=\"M0 0C20 40 40 40 60 0\""));
        assert!(plain_svg(&wrap("<circle class=\"a\" r=\"5\" style=\"fill:#e52b43\"/>")).unwrap().contains("#E52B43"));
        for x in [
            "<defs><clipPath id=\"c\"><rect width=\"10\" height=\"9\"/></clipPath></defs><g clip-path=\"url(#c)\"><path d=\"M0 0H90V9Z\"/></g>",
            "<defs><linearGradient id=\"g\"><stop/><stop offset=\"1\" stop-color=\"red\"/></linearGradient></defs><path fill=\"url(#g)\" d=\"M0 0H9V9Z\"/>",
            "<g/>",
        ] {
            assert!(plain_svg(&wrap(x)).is_err(), "{x}");
        }
    }

    #[test]
    fn a_title_is_read_past_the_image_table() {
        let mut data = 0u32.to_le_bytes().to_vec();
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(b"a.vsvg\0");
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(b"<svg/>");
        let mut donor = s2_resource::ResourceBuf::new(2);
        donor.push(FourCC::DATA, data).unwrap();
        let donor = donor.encode();
        assert_eq!(title_svg(&donor).as_deref(), Some("<svg/>"));
        let out = title_file(&donor, "<svg/>").unwrap();
        let mut want = crc32fast::hash(b"<svg/>").to_le_bytes().to_vec();
        want.extend_from_slice(&[0, 0]);
        want.extend_from_slice(b"<svg/>");
        assert_eq!(Resource::parse(&out).unwrap().data().unwrap(), &want[..]);
    }

    #[test]
    fn a_title_file_drops_the_donor_tail() {
        let mut donor = s2_resource::ResourceBuf::new(0);
        donor.push(FourCC::DATA, vec![1u8; 20]).unwrap();
        donor.set_tail(b"after the last block".to_vec());
        let donor = donor.encode();
        assert!(!Resource::parse(&donor).unwrap().trailing().is_empty());
        let out = title_file(&donor, "<svg/>").unwrap();
        let r = Resource::parse(&out).unwrap();
        assert!(r.trailing().is_empty());
        assert_eq!(title_svg(&out).as_deref(), Some("<svg/>"));
    }
}
