//! The hero select screen: which files make up a hero's page, their title (an SVG) and name.
//! Changes are kept with the image edits, so undo, save and packing need nothing special.

use std::collections::BTreeSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use s2_kv3::Value;
use s2_loc::LocFile;
use s2_panorama::link::{game_file, resolve, style_urls, NamedPaths};
use s2_panorama::style::{ItemKind, Sheet};
use s2_resource::{FourCC, Resource};
use s2_vpk::{Layers, VpkArchive};
use serde::Serialize;
use tauri::State;

use super::{open_archive, view, AppState, TexEdit};
use dl_workspace::{Kind, View};

/// The folder of the hero name files.
fn names() -> &'static str {
    dl_data::newest().paths.localization.hero_names.as_str()
}

// ---- What the game shows for a hero ---------------------------------------------------------

#[derive(Clone, Serialize)]
pub struct Picture {
    /// `tile`, `background`, `card`, `card_critical`, `card_gloat`, `small`, `minimap`, `gun` or `ability`.
    role: String,
    path: String,
}

#[derive(Clone, Serialize)]
pub struct Hero {
    code: String,
    /// The opened mod has files of this hero.
    in_mod: bool,
    /// Title files: the English one, then the one for other languages.
    titles: Vec<String>,
    pictures: Vec<Picture>,
}

/// Read once for an opened VPK.
pub type Cached = Mutex<Option<(Arc<Layers>, Arc<Vec<Hero>>)>>;

/// The game file a link names, as the engine resolves it: `file://{images}/heroes/hornet_sm.png` ->
/// `panorama/images/heroes/hornet_sm_png.vtex_c`.
fn game_path(text: &str) -> Option<String> {
    let path = resolve(text, &NamedPaths::game()).ok()?;
    Some(game_file(&path).to_ascii_lowercase())
}

pub(crate) fn vdata(l: &Layers, path: &str) -> Result<Value, String> {
    let b = l.read(path).map_err(|e| format!("{path}: {e}"))?;
    s2_resource::kv3::data_document(&b, Default::default()).map(|d| d.to_value()).map_err(|e| format!("{path}: {e}"))
}

/// The first text under `key`, at any depth.
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    if let Some(o) = v.as_object() {
        return v.get(key).and_then(Value::as_str).or_else(|| o.iter().find_map(|(_, x)| find(x, key)));
    }
    None
}

/// The picture the `background-image` of `.hero_x #CustomHeroBackground #HeroBackground` names; the last one wins, as in the cascade.
fn background(styles: &Sheet<'_>, code: &str) -> Option<String> {
    let selector = format!(".hero_{code} #CustomHeroBackground #HeroBackground");
    let (_, _, d) = styles
        .declarations()
        .filter(|(i, b, d)| {
            styles.items()[*i].kind == ItemKind::Rule && styles.get(&b.selector) == selector && styles.get(&d.name).eq_ignore_ascii_case("background-image")
        })
        .last()?;
    style_urls(styles.get(&d.value)).first().and_then(|u| game_path(u.text))
}

fn heroes(l: &Layers) -> Result<Vec<Hero>, String> {
    let p = &dl_data::newest().paths;
    let all = vdata(l, &p.scripts.heroes)?;
    let abilities = vdata(l, &p.scripts.abilities).ok();
    let styles = l.search(&format!("/{}", p.panorama.hero_background)).next().and_then(|(_, e)| l.read(e.path()).ok()).unwrap_or_default();
    // A style the engine cannot load names no background.
    let file = s2_panorama::File::parse(&styles, s2_panorama::Kind::Style).ok();
    let styles = file.as_ref().and_then(|f| f.style().ok());
    let mut out = Vec::new();
    for (key, h) in all.as_object().unwrap_or_default() {
        let Some(code) = key.strip_prefix("hero_") else { continue };
        let there = |link: Option<&str>| link.and_then(game_path).filter(|p| l.contains(p));
        let titles: Vec<String> = ["m_strLogoImageEnglish", "m_strLogoImageLocalized"].iter().filter_map(|k| there(find(h, k))).collect();
        let mut pictures = Vec::new();
        let mut add = |role: &str, path: Option<String>| {
            if let Some(path) = path.filter(|p| p.ends_with(".vtex_c")) {
                pictures.push(Picture { role: role.into(), path });
            }
        };
        add("tile", there(find(h, "m_strTopBarVertical")));
        add("background", styles.as_ref().and_then(|s| background(s, code)).filter(|p| l.contains(p)));
        add("card", there(find(h, "m_strIconHeroCard")));
        for (role, k) in [
            ("card_critical", "m_strIconHeroCardCritical"),
            ("card_gloat", "m_strIconHeroCardGloat"),
            ("small", "m_strIconImageSmall"),
            ("minimap", "m_strMinimapImage"),
            ("gun", "m_strWeaponImage"),
        ] {
            add(role, there(find(h, k)));
        }
        if let (Some(bound), Some(a)) = (h.get("m_mapBoundAbilities"), &abilities) {
            for n in 1..=4 {
                let name = bound.get(&format!("ESlot_Signature_{n}")).and_then(Value::as_str);
                add("ability", there(name.and_then(|n| a.get(n)).and_then(|x| find(x, "m_strAbilityImage"))));
            }
        }
        if titles.is_empty() || code == "testhero" {
            continue; // not out yet: the select screen does not show them
        }
        let folder = find(h, "m_strModelName").and_then(|m| m.rsplit_once('/')).map(|(d, _)| format!("{d}/"));
        let own = |p: &str| l.top().get(p).is_some();
        let in_mod = !l.opened_game()
            && (titles.iter().any(|t| own(t))
                || pictures.iter().any(|p| own(&p.path))
                || folder.is_some_and(|d| l.top().entries().iter().any(|e| e.path().starts_with(&d))));
        out.push(Hero { code: code.into(), in_mod, titles, pictures });
    }
    Ok(out)
}

fn hero_list(state: &State<AppState>) -> Result<Arc<Vec<Hero>>, String> {
    let l = open_archive(state)?;
    if let Some((of, list)) = &*state.select.lock().unwrap() {
        if Arc::ptr_eq(of, &l) {
            return Ok(list.clone());
        }
    }
    let list = Arc::new(heroes(&l)?);
    *state.select.lock().unwrap() = Some((l, list.clone()));
    Ok(list)
}

/// Code names of the heroes the select screen shows; none when the game's lists cannot be read.
pub(crate) fn hero_codes(state: &State<AppState>) -> BTreeSet<String> {
    hero_list(state).map(|l| l.iter().map(|h| h.code.clone()).collect()).unwrap_or_default()
}

fn hero(state: &State<AppState>, code: &str) -> Result<Hero, String> {
    hero_list(state)?.iter().find(|h| h.code == code).cloned().ok_or_else(|| format!("no hero called {code}"))
}

#[tauri::command(async)]
pub fn select_heroes(state: State<AppState>) -> Result<Vec<Hero>, String> {
    Ok(hero_list(&state)?.to_vec())
}

#[derive(Serialize)]
pub struct HeroText {
    /// The title's SVG as it will be packed.
    title: Option<String>,
    name: Option<String>,
    title_edited: bool,
    name_edited: bool,
}

#[tauri::command(async)]
pub fn select_text(code: String, state: State<AppState>) -> Result<HeroText, String> {
    let h = hero(&state, &code)?;
    let v = view(&state)?;
    let l = v.layers();
    let title = h.titles.first().and_then(|p| v.current(p).ok()).and_then(|b| title_svg(&b));
    let files = name_files(l);
    let path = files.iter().find(|p| p.ends_with("_english.txt"));
    let token = format!("hero_{code}");
    let base = path.and_then(|p| name_bytes(l, p));
    let now = path.and_then(|p| edited_bytes(&v, p)).or_else(|| base.clone());
    let value = |t: &Option<Vec<u8>>| path.zip(t.as_ref()).and_then(|(p, t)| loc_file(p, t).ok()).and_then(|f| token_value(&f, &token));
    let title_edited = h.titles.iter().any(|t| v.edit(Kind::Texture, t).is_some());
    Ok(HeroText { title, name_edited: value(&now) != value(&base), name: value(&now), title_edited })
}

// ---- The title ------------------------------------------------------------------------------

/// A title file's SVG, read as the engine reads a vector image: past its image table.
fn title_svg(file: &[u8]) -> Option<String> {
    s2_panorama::File::parse(file, s2_panorama::Kind::VectorImage).ok()?.svg().ok().map(str::to_owned)
}

/// The donor with its DATA made new for `svg`; the engine reads nothing else of a vector image.
pub(crate) fn title_file(donor: &[u8], svg: &str) -> Result<Vec<u8>, String> {
    let r = Resource::parse(donor).map_err(|e| e.to_string())?;
    let data = s2_panorama::Data::vector_image(svg, r.version()).to_bytes();
    let mut out = r.to_buf();
    out.replace_kind(FourCC::DATA, data).map_err(|e| e.to_string())?;
    out.set_tail(Vec::new());
    Ok(out.encode())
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
pub(crate) fn plain_svg(svg: &str) -> Result<String, String> {
    let svg = clean_svg(svg)?;
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default()).map_err(|e| format!("can't read that SVG: {e}"))?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let mut out = String::new();
    let page = usvg::Rect::from_xywh(0.0, 0.0, w, h).ok_or("the SVG has no size")?;
    paths(tree.root(), 1.0, page, &mut out)?;
    if out.is_empty() {
        return Err("there is nothing to see in that SVG".into());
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

fn paths(g: &usvg::Group, opacity: f32, page: usvg::Rect, out: &mut String) -> Result<(), String> {
    if g.mask().is_some() || !g.filters().is_empty() {
        return Err("it uses a mask or an effect (shadow, blur): flatten it to plain shapes first".into());
    }
    // Drawing programs like to clip everything to the page, which cuts nothing off.
    if let Some(c) = g.clip_path() {
        let inside = |a: usvg::Rect, b: usvg::Rect| {
            a.left() >= b.left() - 1.0 && a.top() >= b.top() - 1.0 && a.right() <= b.right() + 1.0 && a.bottom() <= b.bottom() + 1.0
        };
        let harmless = c.clip_path().is_none() && clip_box(c).zip(g.abs_bounding_box()).is_some_and(|(b, all)| inside(page, b) || inside(all, b));
        if !harmless {
            return Err("it uses a clipping shape: cut the shapes themselves first".into());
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
            usvg::Node::Image(_) | usvg::Node::Text(_) => return Err("only shapes work in a title".into()),
        };
        let mut add = |path: Option<usvg::tiny_skia_path::Path>, paint: &usvg::Paint, alpha: f32, even: bool| -> Result<(), String> {
            let usvg::Paint::Color(c) = paint else {
                return Err("it uses a gradient or pattern: use plain colors".into());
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

/// The `<svg>` element alone. Refuses what cannot work inside the game.
fn clean_svg(text: &str) -> Result<String, String> {
    if text.len() > 4 << 20 {
        return Err("that SVG is over 4 MB: simplify it first".into());
    }
    let lower = text.to_ascii_lowercase();
    let (Some(a), Some(b)) = (lower.find("<svg"), lower.rfind("</svg>")) else {
        return Err("that is not an SVG picture".into());
    };
    let body = lower.get(a..b).ok_or("that is not an SVG picture")?;
    for (tag, why) in [
        ("text", "it has text in a font: turn the text into outlines (paths) in your drawing program first"),
        ("image", "it has a picture inside: only shapes work in a title"),
        ("script", "it has a script inside"),
        ("foreignobject", "it has a web page inside"),
    ] {
        if body.match_indices(&format!("<{tag}")).any(|(i, m)| !body[i + m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())) {
            return Err(why.into());
        }
    }
    let head = &body[..body.find('>').unwrap_or(body.len())];
    if !head.contains("viewbox") && !(head.contains("width") && head.contains("height")) {
        return Err("the SVG has no size (viewBox)".into());
    }
    Ok(format!("{}\n", &text[a..b + "</svg>".len()]))
}

/// Use `svg` (its text) as the hero's title. The game shows it in English, German, Czech,
/// Indonesian, Thai and Japanese. In other languages it looks for a picture made for that
/// language, has none, and writes the hero's name instead.
#[tauri::command(async)]
pub fn hero_title_set(code: String, svg: String, state: State<AppState>) -> Result<(), String> {
    let of = state.mod_no();
    let svg = plain_svg(&svg)?;
    let h = hero(&state, &code)?;
    if h.titles.is_empty() {
        return Err("the game has no title picture for this hero".into());
    }
    let l = open_archive(&state)?;
    let mut made = Vec::new();
    for p in &h.titles {
        made.push((p.clone(), title_file(&l.read(p).map_err(|e| format!("{p}: {e}"))?, &svg)?));
    }
    super::put(&state, of, |e| e.tex_edits.extend(made.into_iter().map(|(p, bytes)| (p, TexEdit::new(bytes.into(), 0.0)))))
}

#[tauri::command(async)]
pub fn svg_read(path: String) -> Result<String, String> {
    let b = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    plain_svg(&String::from_utf8(b).map_err(|_| "that SVG is not plain text")?)
}

// ---- A title out of text --------------------------------------------------------------------

#[derive(Serialize)]
pub struct Font {
    name: String,
    path: String,
    index: u32,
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
        let Some(t) = dir.chunks_exact(16).find(|t| &t[..4] == b"name") else { continue };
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
#[tauri::command(async)]
pub fn title_fonts() -> Vec<Font> {
    let mut dirs = vec![];
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(w).join("Fonts"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join("Microsoft/Windows/Fonts"));
    }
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

/// `text` as outlines. `spacing` is extra room between letters, in hundredths of the size.
fn draw_text(font: &[u8], index: u32, text: &str, color: &str, spacing: f32) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 40 {
        return Err("type a title of 1 to 40 letters".into());
    }
    if color.len() != 7 || !color.starts_with('#') || !color[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("bad color".into());
    }
    let face = ttf_parser::Face::parse(font, index).map_err(|e| format!("can't read that font: {e}"))?;
    const SIZE: f32 = 400.0;
    let mut pen = Pen { d: String::new(), x: 0.0, scale: SIZE / f32::from(face.units_per_em()), edges: None };
    let missing: String = text.chars().filter(|c| face.glyph_index(*c).is_none()).collect();
    if !missing.is_empty() {
        return Err(format!("this font has no {missing}: pick another font"));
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
    let [l, t, r, b] = pen.edges.ok_or("that font draws nothing for this text")?;
    let pad = 8.0;
    let (w, h) = (r - l + pad * 2.0, b - t + pad * 2.0);
    plain_svg(&format!(
        "<svg width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"0 0 {w:.0} {h:.0}\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\">\n<g transform=\"translate({:.1} {:.1})\">\n<path d=\"{}\" fill=\"{color}\"/>\n</g>\n</svg>\n",
        pad - l,
        pad - t,
        pen.d
    ))
}

#[tauri::command(async)]
pub fn title_draw(text: String, font: String, index: u32, color: String, spacing: f32) -> Result<String, String> {
    let b = std::fs::read(&font).map_err(|e| format!("{font}: {e}"))?;
    draw_text(&b, index, &text, &color, spacing)
}

// ---- The name -------------------------------------------------------------------------------

/// The folder of the game's loose text files.
fn citadel(l: &Layers) -> Option<PathBuf> {
    let of = |v: &VpkArchive| v.dir_path().parent().map(Path::to_path_buf);
    if l.opened_game() {
        of(l.top())
    } else {
        l.base().and_then(of)
    }
}

/// The name file of every language, as the game names them.
pub(crate) fn name_files(l: &Layers) -> Vec<String> {
    let mut out: BTreeSet<String> = l.search(names()).map(|(_, e)| e.path().to_owned()).filter(|p| p.ends_with(".txt")).collect();
    if let Some(d) = citadel(l).and_then(|c| std::fs::read_dir(c.join(names())).ok()) {
        out.extend(
            d.flatten().map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).filter(|n| n.ends_with(".txt")).map(|n| format!("{}{n}", names())),
        );
    }
    out.into_iter().collect()
}

/// A name file without edits: the mod's, else the game's loose one.
pub(crate) fn name_bytes(l: &Layers, path: &str) -> Option<Vec<u8>> {
    l.read(path).ok().or_else(|| std::fs::read(citadel(l)?.join(path)).ok())
}

/// The English name file as it is now.
pub(crate) fn english_names(v: &View) -> Option<Vec<u8>> {
    let path = name_files(v.layers()).into_iter().find(|p| p.ends_with("_english.txt"))?;
    edited_bytes(v, &path).or_else(|| name_bytes(v.layers(), &path))
}

fn edited_bytes(v: &View, path: &str) -> Option<Vec<u8>> {
    v.edit(Kind::Texture, path).map(|b| b.to_vec())
}

/// A name file read as the game reads it, in the language its name ends in.
fn loc_file(path: &str, bytes: &[u8]) -> Result<LocFile, String> {
    let lang = s2_loc::language_of(path).unwrap_or("english");
    let options = s2_loc::Options::default().with_language(lang).with_symbols(s2_loc::Symbols::default().with_language(lang));
    LocFile::parse(bytes, &options).map_err(|e| format!("{path}: {e}"))
}

/// The value the game holds for a stored name (`hero_bull`), case ignored.
fn token_value(file: &LocFile, name: &str) -> Option<String> {
    file.get(name).map(std::borrow::Cow::into_owned)
}

/// The grammar mark some languages put before a name: `#|m|#` in `#|m|#Абрамс`.
fn grammar(value: &str) -> &str {
    let end = value.strip_prefix("#|").and_then(|v| v.find("|#"));
    end.map_or("", |i| &value[..i + 4])
}

/// Space-separated `aliases` with the hero's own name swapped for `name`, else `name` added at the end.
fn search_value(aliases: &str, own: &str, name: &str) -> String {
    let word = |w: &str| {
        let whole = |i: usize| (i == 0 || aliases[..i].ends_with(' ')) && (aliases.len() == i + w.len() || aliases[i + w.len()..].starts_with(' '));
        aliases.match_indices(w).map(|(i, _)| i).find(|&i| !w.is_empty() && whole(i)).map(|i| (i, w.len()))
    };
    // A no-break space in the name is often a plain one in the aliases.
    match word(own).or_else(|| word(&own.replace('\u{a0}', " "))) {
        Some((i, len)) => format!("{}{name}{}", &aliases[..i], &aliases[i + len..]),
        None if aliases.is_empty() => name.into(),
        None => format!("{aliases} {name}"),
    }
}

/// `file` with the hero called `name`, else with `base`'s own bytes. Refuses a file the game dies on, and an edit that adds a load error.
pub(crate) fn renamed(path: &str, file: &[u8], base: &[u8], code: &str, name: Option<&str>) -> Result<Vec<u8>, String> {
    let tokens = ["", "_search", "_sort"].map(|s| format!("hero_{code}{s}"));
    // The game reads nothing of a file it ignores: the English file names the hero there.
    let (Ok(base), Ok(mut f)) = (loc_file(path, base), loc_file(path, file)) else { return Ok(file.to_vec()) };
    // Any key naming the hero counts, also one past where reading stops.
    let holds = |x: &LocFile| {
        let text = match x.as_bytes() {
            [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
            b => String::from_utf8_lossy(b).into_owned(),
        }
        .to_ascii_lowercase();
        tokens.iter().any(|t| text.contains(&format!("\"{t}\"")) || text.contains(&format!("\"{t}:")))
    };
    if !holds(&base) && !holds(&f) {
        return Ok(file.to_vec());
    }
    if let Some(d) = base.fatal().or(f.fatal()) {
        return Err(format!("{path}: the game stops with an error on line {} of this file", d.line));
    }
    let old = |t: &str| token_value(&base, t);
    let main = old(&tokens[0]).or_else(|| token_value(&f, &tokens[0])).unwrap_or_default();
    let own = &main[grammar(&main).len()..];
    for (i, token) in tokens.iter().enumerate() {
        let Some(now) = token_value(&f, token) else { continue };
        let want = name.map(|n| {
            let was = old(token).unwrap_or(now);
            let mark = grammar(&was);
            let text = if i == 1 { search_value(&was[mark.len()..], own, n) } else { n.to_string() };
            format!("{mark}{text}")
        });
        let done = match want {
            Some(w) if old(token).as_deref() != Some(&w) => f.set_against(&base, token, &w),
            _ if old(token).is_some() => f.restore(&base, token),
            _ => continue,
        };
        done.map_err(|e| format!("{path}: the game would not read that name as meant ({e})"))?;
    }
    Ok(f.to_bytes())
}

/// Every name file `(path, now, base)` with the hero called `name`; `None` or the English original undoes the rename.
pub(crate) fn renamed_all(files: &[(String, Vec<u8>, Vec<u8>)], code: &str, name: Option<&str>) -> Result<Vec<Vec<u8>>, String> {
    let english = files.iter().find(|(p, ..)| p.ends_with("_english.txt")).and_then(|(p, _, b)| loc_file(p, b).ok());
    let original = english.and_then(|f| token_value(&f, &format!("hero_{code}")));
    let name = name.filter(|n| original.as_deref() != Some(*n));
    files.iter().map(|(path, now, base)| renamed(path, now, base, code, name)).collect()
}

fn name_check(n: &str) -> Result<(), String> {
    if n.contains("#|") {
        return Err("leave out #| marks: each language's grammar mark is kept for you".into());
    }
    if n.is_empty() || n.chars().count() > 40 || n.chars().any(|c| c.is_control() || "\"\\{}".contains(c)) {
        return Err("use a name of 1 to 40 letters, without quotes or brackets".into());
    }
    Ok(())
}

/// Call the hero `name` in every language (`None`: what it was).
#[tauri::command(async)]
pub fn hero_name_set(code: String, name: Option<String>, state: State<AppState>) -> Result<(), String> {
    let name = name.map(|n| n.trim().to_string());
    if let Some(n) = &name {
        name_check(n)?;
    }
    let of = state.mod_no();
    let v = view(&state)?;
    let l = v.layers();
    let mut found = false;
    let mut files = Vec::new();
    for path in name_files(l) {
        let Some(base) = name_bytes(l, &path) else { continue };
        let now = edited_bytes(&v, &path).unwrap_or_else(|| base.clone());
        found |= loc_file(&path, &now).is_ok_and(|f| f.get(&format!("hero_{code}")).is_some());
        files.push((path, now, base));
    }
    if !found {
        return Err("the game's name files were not found: link the game VPK first".into());
    }
    let made = renamed_all(&files, &code, name.as_deref())?;
    super::put(&state, of, |e| {
        for ((path, _, base), new) in files.into_iter().zip(made) {
            if new == base {
                e.tex_edits.remove(&path);
            } else {
                e.tex_edits.insert(path, TexEdit::new(new.into(), 0.0));
            }
        }
    })
}

/// How many changes `paths` are to a person: a rename is one, though it is a file per language,
/// and so is a title, though it is two files.
pub fn edit_count<'a>(paths: impl Iterator<Item = &'a String>) -> usize {
    paths
        .map(|p| if p.starts_with(names()) { names() } else { p.strip_suffix("_localized.vsvg_c").or(p.strip_suffix(".vsvg_c")).unwrap_or(p) })
        .collect::<BTreeSet<_>>()
        .len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// names\r\n\t\t\"hero_hornet:n\" \"Vindicta\"\r\n\t\t\"hero_hornet_sort:n\"\t\"Vindicta\" // \"x\"\r\n\t\t\"hero_bull:n\" \"Abrams\"\r\n\t}\r\n}\r\n";

    const EN: &str = "resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_english.txt";
    const RU: &str = "resource/localization/citadel_gc_hero_names/citadel_gc_hero_names_russian.txt";

    fn ren(path: &str, text: &str, base: &str, code: &str, name: Option<&str>) -> String {
        String::from_utf8(renamed(path, text.as_bytes(), base.as_bytes(), code, name).unwrap()).unwrap()
    }

    fn value(text: &str, name: &str) -> Option<String> {
        token_value(&loc_file(EN, text.as_bytes()).unwrap(), name)
    }

    #[test]
    fn a_rename_touches_one_hero_and_can_be_taken_back() {
        let one = ren(EN, TEXT, TEXT, "hornet", Some("Alexandrina é"));
        assert_eq!(one, TEXT.replace("Vindicta", "Alexandrina é"));
        let two = ren(EN, &one, TEXT, "bull", Some("Bob"));
        assert_eq!(value(&two, "hero_bull").as_deref(), Some("Bob"));
        assert_eq!(ren(EN, &ren(EN, &two, TEXT, "hornet", None), TEXT, "bull", None), TEXT);
        assert_eq!(ren(EN, TEXT, TEXT, "nobody", Some("X")), TEXT);
        assert_eq!(value(TEXT, "hero_horn"), None);
        let marked = TEXT.replace("Abrams", "#|m|#Абрамс");
        let bob = ren(RU, &marked, &marked, "bull", Some("Bob"));
        assert_eq!(token_value(&loc_file(RU, bob.as_bytes()).unwrap(), "hero_bull").as_deref(), Some("#|m|#Bob"));
        assert_eq!(ren(RU, &bob, &marked, "bull", None), marked);
    }

    #[test]
    fn names_are_read_and_written_as_the_game_reads_them() {
        let text = "\u{feff}\"lang\"\r\n{\r\n\t\"Language\"\t\"english\"\r\n\t\"Tokens\"\r\n\t{\r\n\t\t// \"hero_bull_search:n\" \"Fake\"\r\n\t\t\"hero_bull:n\"\r\n\t\t\t\"Ab\\\"rams\" // x\r\n\t\t\"HERO_BULL_SORT:n\" \"Abrams\"\r\n\t}\r\n}\r\n";
        assert_eq!(value(text, "hero_bull").as_deref(), Some("Ab\"rams"));
        assert_eq!(value(text, "hero_bull_search"), None);
        let bob = ren(EN, text, text, "bull", Some("Bob"));
        assert_eq!(bob, text.replace("\"Ab\\\"rams\"", "\"Bob\"").replace("\" \"Abrams\"", "\" \"Bob\""));
        assert_eq!(ren(EN, &bob, text, "bull", None), text);
    }

    #[test]
    fn names_are_looked_up_and_edited_as_the_engine_stores_them() {
        let text = "\u{feff}\"lang\"\r\n{\r\n\t\"Tokens\"\r\n\t{\r\n\t\t\"HERO_BULL:n\" \"Old\"\r\n\t\t\"hero_bull:n\" \"A\\\\tb\"\r\n\t\t\"hero_bull_sort:n\" \"x\\ty\"\r\n\t}\r\n}\r\n";
        assert_eq!(value(text, "hero_bull").as_deref(), Some("A\\tb"));
        assert_eq!(value(text, "HERO_BULL_SORT").as_deref(), Some("x\\ty"));
        let bob = ren(EN, text, text, "bull", Some("Bob"));
        assert_eq!(bob, text.replace("\"A\\\\tb\"", "\"Bob\"").replace("\"x\\ty\"", "\"Bob\""));
        assert_eq!(ren(EN, &bob, text, "bull", None), text);
        let back = ren(EN, &bob, text, "bull", Some("A\\tb"));
        assert!(back.contains("\"hero_bull:n\" \"A\\\\tb\""), "the original name gives the original bytes: {back}");
    }

    #[test]
    fn files_the_game_would_not_read_as_meant_are_never_written() {
        let err = |path: &str, text: &[u8], name: &str| renamed(path, text, text, "bull", Some(name)).unwrap_err();
        assert!(err(EN, TEXT.as_bytes(), "#|m|#A#|f|#B").contains("LOCFAIL"), "two variants in English");
        let fatal = TEXT.replace("hero_hornet:n", "hero_hornet:N");
        let hornet = renamed(EN, fatal.as_bytes(), fatal.as_bytes(), "hornet", Some("Bob")).unwrap_err();
        assert!(hornet.contains("line 6"), "{hornet}");
        assert!(err(EN, fatal.as_bytes(), "Bob").contains("line 6"), "a hero past the fatal line");
        // A file without the hero, or one the game ignores, is left as it is.
        let other = fatal.replace("\t\t\"hero_bull:n\" \"Abrams\"\r\n", "");
        for bad in [other.as_bytes(), b"lang { }"] {
            for name in [Some("Bob"), None] {
                assert_eq!(renamed(EN, bad, bad, "bull", name).unwrap(), bad);
            }
        }
        let mut wide = vec![0xFF, 0xFE];
        wide.extend(TEXT.trim_start_matches('\u{feff}').encode_utf16().flat_map(u16::to_le_bytes));
        let bob = renamed(EN, &wide, &wide, "bull", Some("Bob")).unwrap();
        let mut want = vec![0xFF, 0xFE];
        want.extend(TEXT.trim_start_matches('\u{feff}').replace("Abrams", "Bob").encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(bob, want);
        assert_eq!(renamed(EN, &bob, &wide, "bull", None).unwrap(), wide);
    }

    fn file(lines: &[&str]) -> Vec<u8> {
        let body: String = lines.iter().map(|l| format!("\t\t{l}\r\n")).collect();
        format!("\u{feff}\"lang\"\r\n{{\r\n\t\"Tokens\"\r\n\t{{\r\n{body}\t}}\r\n}}\r\n").into_bytes()
    }

    /// Shaped like the game's own files: aliases in `_search`, grammar marks, a `_sort` reading of its own.
    fn hornet_files() -> Vec<(String, Vec<u8>)> {
        let at = |l: &str| format!("{}citadel_gc_hero_names_{l}.txt", names());
        [
            ("english", file(&["\"hero_hornet:n\" \"Vindicta\"", "\"hero_hornet_search:n\" \"Vindicta\"", "\"hero_hornet_sort:n\" \"Vindicta\""])),
            (
                "russian",
                file(&[
                    "\"hero_hornet:n\" \"#|f|#Виндикта\"",
                    "\"hero_hornet_search:n\" \"#|f|#Виндикта Vindicta\"",
                    "\"hero_hornet_sort:n\" \"#|f|#Виндикта\"",
                ]),
            ),
            (
                "ukrainian",
                file(&[
                    "\"hero_hornet:n\" \"#|f|#Віндікта\"",
                    "\"hero_hornet_search:n\" \"#|f|#Віндікта Vindicta\"",
                    "\"hero_hornet_sort:n\" \"#|f|#Виндікта\"",
                ]),
            ),
            (
                "japanese",
                file(&[
                    "\"hero_hornet:n\" \"ヴィンディクタ\"",
                    "\"hero_hornet_search:n\" \"ヴィンディクタ ヴぃんでぃくた vindicta\"",
                    "\"hero_hornet_sort:n\" \"ヴィンディクタ\"",
                ]),
            ),
            ("italian", file(&["\"hero_hornet:n\" \"#|f|#Vindicta\"", "\"hero_hornet_search:n\" \"#|f|#Vendicatrice\""])),
            ("spanish", file(&["\"hero_hornet:n\" \"#|f|#Rey\u{a0}Rata\"", "\"hero_hornet_search:n\" \"#|f|#Rey Rata\""])),
        ]
        .into_iter()
        .map(|(l, b)| (at(l), b))
        .collect()
    }

    fn rename_all(files: &[(String, Vec<u8>)], now: &[Vec<u8>], name: Option<&str>) -> Vec<Vec<u8>> {
        let list: Vec<(String, Vec<u8>, Vec<u8>)> = files.iter().zip(now).map(|((p, b), n)| (p.clone(), n.clone(), b.clone())).collect();
        renamed_all(&list, "hornet", name).unwrap()
    }

    #[test]
    fn setting_the_english_name_back_drops_the_edit_everywhere() {
        let files = hornet_files();
        let base: Vec<Vec<u8>> = files.iter().map(|(_, b)| b.clone()).collect();
        let golden = rename_all(&files, &base, Some("Golden"));
        assert!(golden.iter().zip(&base).all(|(g, b)| g != b));
        for back in [Some("Vindicta"), None] {
            let undone = rename_all(&files, &golden, back);
            for ((path, b), u) in files.iter().zip(&undone) {
                assert!(u == b, "{back:?} leaves {path} edited: {}", String::from_utf8_lossy(u));
            }
        }
    }

    #[test]
    fn a_rename_keeps_grammar_marks_and_the_other_search_aliases() {
        let files = hornet_files();
        let base: Vec<Vec<u8>> = files.iter().map(|(_, b)| b.clone()).collect();
        let golden = rename_all(&files, &base, Some("Golden Ö"));
        let got = |i: usize, t: &str| token_value(&loc_file(&files[i].0, &golden[i]).unwrap(), &format!("hero_hornet{t}")).unwrap();
        let want = [
            ["Golden Ö", "Golden Ö", "Golden Ö"],
            ["#|f|#Golden Ö", "#|f|#Golden Ö Vindicta", "#|f|#Golden Ö"],
            ["#|f|#Golden Ö", "#|f|#Golden Ö Vindicta", "#|f|#Golden Ö"],
            ["Golden Ö", "Golden Ö ヴぃんでぃくた vindicta", "Golden Ö"],
            ["#|f|#Golden Ö", "#|f|#Vendicatrice Golden Ö", ""],
            ["#|f|#Golden Ö", "#|f|#Golden Ö", ""],
        ];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(got(i, ""), w[0], "{}", files[i].0);
            assert_eq!(got(i, "_search"), w[1], "{}", files[i].0);
            if !w[2].is_empty() {
                assert_eq!(got(i, "_sort"), w[2], "{}", files[i].0);
            }
            let f = loc_file(&files[i].0, &golden[i]).unwrap();
            assert_eq!(f.issues(), loc_file(&files[i].0, &base[i]).unwrap().issues(), "{}", files[i].0);
        }
    }

    #[test]
    fn grammar_marks_are_refused_in_a_typed_name() {
        assert!(name_check("#|f|#Bob").unwrap_err().contains("grammar"));
        assert!(name_check("Bob").is_ok());
    }

    #[test]
    fn conditions_are_read_in_the_files_language() {
        let ru = String::from_utf8(file(&["\"hero_bull:n\" \"#|m|#Бык\" [$RUSSIAN]"])).unwrap();
        assert_eq!(token_value(&loc_file(RU, ru.as_bytes()).unwrap(), "hero_bull").as_deref(), Some("#|m|#Бык"));
        assert_eq!(value(&ru, "hero_bull"), None);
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
    fn like_the_game(svg: &str) -> bool {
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
    fn links_become_game_paths() {
        assert_eq!(game_path("file://{images}/heroes/hornet_sm.png").unwrap(), "panorama/images/heroes/hornet_sm_png.vtex_c");
        assert_eq!(game_path("file://{images}/heroes/hero_names/vindicta.svg").unwrap(), "panorama/images/heroes/hero_names/vindicta.vsvg_c");
        assert!(game_path("").is_none());
        // As the engine resolves them: other names, `..`, case, compiled names.
        assert_eq!(game_path("file://{resources}/images/a/../b.PNG").unwrap(), "panorama/images/b_png.vtex_c");
        assert_eq!(game_path("s2r://panorama/images/heroes/x_psd.vtex").unwrap(), "panorama/images/heroes/x_psd.vtex_c");
        assert!(game_path("file://{nowhere}/a.png").is_none());
    }

    #[test]
    fn the_background_is_the_rules_own_background_image() {
        let css = ".hero_haze #CustomHeroBackground #HeroBackground {opacity-mask: url(\"s2r://panorama/images/m_psd.vtex\");background-image: url(\"s2r://panorama/images/heroes/backgrounds/haze_bg_psd.vtex\");}";
        let styles = Sheet::scan(css).unwrap();
        assert_eq!(background(&styles, "haze").as_deref(), Some("panorama/images/heroes/backgrounds/haze_bg_psd.vtex_c"));
        assert_eq!(background(&styles, "bull"), None);
    }

    #[test]
    fn a_later_background_wins() {
        let rule = |p: &str| format!(".hero_haze #CustomHeroBackground #HeroBackground {{background-image: url(\"s2r://panorama/images/{p}_psd.vtex\");}}");
        let css = format!("{}.other {{background-image: url(\"s2r://panorama/images/x_psd.vtex\");}}{}", rule("a"), rule("b"));
        assert_eq!(background(&Sheet::scan(&css).unwrap(), "haze").as_deref(), Some("panorama/images/b_psd.vtex_c"));
        let twice = ".hero_haze #CustomHeroBackground #HeroBackground {background-image: url(\"s2r://panorama/images/a_psd.vtex\");background-image: url(\"s2r://panorama/images/c_psd.vtex\");}";
        assert_eq!(background(&Sheet::scan(twice).unwrap(), "haze").as_deref(), Some("panorama/images/c_psd.vtex_c"));
    }

    #[test]
    fn a_rename_and_a_title_count_once_each() {
        let p = ["english", "german"].map(|l| format!("{}citadel_gc_hero_names_{l}.txt", names())).into_iter();
        let p: Vec<String> = p.chain(["a/b.vsvg_c", "a/b_localized.vsvg_c", "a/c_psd.vtex_c"].map(String::from)).collect();
        assert_eq!(edit_count(p.iter()), 3);
    }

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

    /// With the game installed: every title survives a rebuild byte for byte, and heroes have their parts.
    #[test]
    fn the_real_game_round_trips() {
        let Some(pak) = crate::extra::game_pak() else { return };
        let l = Layers::new(VpkArchive::open(&pak).unwrap(), None);
        let list = heroes(&l).unwrap();
        for p in list.iter().flat_map(|h| &h.titles) {
            let b = l.read(p).unwrap();
            let svg = title_svg(&b).unwrap();
            assert!(title_file(&b, &svg).unwrap() == b, "{p}");
            // And the game's titles, sent out and back in, stay titles.
            assert!(like_the_game(&plain_svg(&svg).unwrap_or_else(|e| panic!("{p}: {e}"))), "{p}");
        }
        let parts = |h: &Hero, r: &str| h.pictures.iter().filter(|p| p.role == r).count();
        assert!(list.len() > 30);
        for h in &list {
            assert_eq!((h.titles.len(), parts(h, "tile"), parts(h, "background"), parts(h, "card"), parts(h, "ability")), (2, 1, 1, 1, 4), "{}", h.code);
        }
        assert!(name_files(&l).len() > 20);
    }
}
