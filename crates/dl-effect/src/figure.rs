//! The models that particles are drawn as: which parts they have, and those parts for the graphics card.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use s2_model::{Draw, Model};
use s2_particle_sim::draw::{Meshes, ModelBatch, ModelRecord};
use s2_particle_sim::model::HeldModel;
use s2_particle_sim::{ControlPoint, Pose, Transform};

use crate::body::Limbs;
use crate::clips::{Clips, Moment};
use crate::info::{Alpha, Surface};
use crate::packet::{put_f32s, put_u32, MODEL};
use crate::paint::{linear, Paint};

/// `FLAG_HAS_SKINNED_MESHES` and `FLAG_ANIMATION_DRIVEN_FLEXES`.
const ANIMATED: u64 = 0x400 | 0x20_0000;

/// What of a model is drawn or left out together.
pub(crate) struct Piece {
    /// The mesh groups that show it.
    groups: u64,
    pub material: String,
}

/// A model without its surfaces.
pub(crate) struct Figure {
    pub pieces: Vec<Piece>,
    /// For each piece its materials, by skin.
    skins: Vec<Vec<String>>,
    /// The names of the mesh groups, one bit each.
    names: Vec<String>,
    shown: u64,
    /// The middle of its box.
    center: [f32; 3],
    /// The least and the greatest corner of all its meshes.
    pub corners: [[f32; 3]; 2],
    /// Of what is drawn: the middle and half the diagonal.
    around: ([f32; 3], f32),
    /// The materials of what it shows at first, near and far.
    pub worn: Vec<String>,
    /// Whether its animations move its meshes; one without counts as one without sequences.
    pub moves: bool,
    /// `None` when they cannot be read.
    limbs: Option<Arc<Limbs>>,
}

fn pieces(model: &Model<'_>) -> s2_model::Result<Vec<(Piece, Vec<Draw>)>> {
    let mut out: Vec<(Piece, Vec<Draw>)> = Vec::new();
    for d in model.draws()?.into_iter().filter(|d| d.lod_mask & 1 == 1 && d.mesh_group_mask != 0 && !d.only_shadow) {
        match out.iter_mut().find(|(p, _)| p.groups == d.mesh_group_mask && p.material == d.material) {
            Some((_, draws)) => draws.push(d),
            None => out.push((Piece { groups: d.mesh_group_mask, material: d.material.clone() }, vec![d])),
        }
    }
    Ok(out)
}

/// A model that cannot be read counts as one with cloth.
pub(crate) fn has_cloth(vmdl: &[u8]) -> bool {
    Model::parse(vmdl).and_then(|m| m.fe_model_unchecked()).map_or(true, |cloth| cloth.is_some())
}

fn middle(low: [f32; 3], high: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|k| (low[k] + high[k]) / 2.0)
}

impl Figure {
    pub fn read(vmdl: &[u8]) -> Result<Figure, String> {
        let model = Model::parse(vmdl).map_err(|e| e.to_string())?;
        Figure::of(&model).map_err(|e| e.to_string())
    }

    fn of(model: &Model<'_>) -> s2_model::Result<Figure> {
        let pieces: Vec<Piece> = pieces(model)?.into_iter().map(|(p, _)| p).collect();
        let groups = model.material_groups()?;
        let skin = |name: &String, skin: usize| -> String {
            let place = groups.first().and_then(|g| g.materials.iter().position(|m| m == name));
            place.and_then(|i| groups.get(skin)?.materials.get(i)).unwrap_or(name).clone()
        };
        let skins = pieces.iter().map(|p| (0..groups.len().max(1)).map(|s| skin(&p.material, s)).collect()).collect();
        let body = model.body_groups()?;
        let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for mesh in model.meshes() {
            for o in mesh.scene_objects()? {
                (0..3).for_each(|k| (low[k], high[k]) = (low[k].min(o.min[k]), high[k].max(o.max[k])));
            }
        }
        if low[0] > high[0] {
            (low, high) = ([0.0; 3], [0.0; 3]);
        }
        let info = model.info()?;
        let has_box = info.hull_min != info.hull_max;
        let center = if has_box { middle(info.hull_min, info.hull_max) } else { middle(low, high) };
        let shown = body.default_mask.unwrap_or(1);
        let mut worn: Vec<String> = model.draws()?.into_iter().filter(|d| d.mesh_group_mask & shown != 0).map(|d| d.material).collect();
        worn.sort_unstable();
        worn.dedup();
        let radius = (0..3).map(|k| (high[k] - low[k]).powi(2)).sum::<f32>().sqrt() / 2.0;
        Ok(Figure {
            pieces,
            skins,
            names: body.names,
            shown,
            center,
            corners: [low, high],
            around: (middle(low, high), radius),
            worn,
            moves: info.flags & ANIMATED != 0,
            limbs: Limbs::of(model).ok().map(Arc::new),
        })
    }

    /// The material of a piece in a skin; past the last skin the first one, as without.
    pub fn material(&self, piece: usize, skin: usize) -> Option<&str> {
        let skins = self.skins.get(piece)?;
        skins.get(skin).or_else(|| skins.first()).map(String::as_str)
    }

    /// The mesh groups shown when body group `group` has its choice `choice`.
    fn chosen(&self, group: i32, choice: i32) -> u64 {
        let family = |name: &str| name.split_once("_@").map_or(name, |(f, _)| f).to_owned();
        let mut families: Vec<String> = Vec::new();
        for f in self.names.iter().map(|n| family(n)) {
            if !families.contains(&f) {
                families.push(f);
            }
        }
        let Some(of) = usize::try_from(group).ok().and_then(|g| families.get(g)) else { return self.shown };
        let bits: Vec<u64> = self.names.iter().enumerate().filter(|(_, n)| family(n) == *of).map(|(i, _)| bit(i)).collect();
        let Some(own) = usize::try_from(choice).ok().and_then(|c| bits.get(c)) else { return self.shown };
        self.shown & !bits.iter().fold(0, |all, b| all | b) | own
    }

    fn mask(&self, by: Meshes, [first, second]: [i32; 2]) -> u64 {
        match by {
            _ if [first, second] == [-1, -1] => self.shown,
            Meshes::Default => self.shown,
            Meshes::BodyGroup => self.chosen(first, second),
            Meshes::Group => usize::try_from(second).map_or(self.shown, bit),
            Meshes::Mask => second as u32 as u64,
            _ => self.shown,
        }
    }
}

fn bit(i: usize) -> u64 {
    1u64.checked_shl(i as u32).unwrap_or(0)
}

/// The pieces of a model as it was built, in the layout of [`crate::packet`].
pub(crate) fn packet(vmdl: &[u8]) -> Result<Vec<u8>, String> {
    let model = Model::parse(vmdl).map_err(|e| e.to_string())?;
    write(&model).map_err(|e| e.to_string())
}

fn write(model: &Model<'_>) -> s2_model::Result<Vec<u8>> {
    let pieces = parts(model)?;
    let holding = holding(&pieces);
    // Frames hold only those bones.
    let place = |bone: u16| holding.binary_search(&bone).unwrap_or(0) as u16;
    let mut out = Vec::new();
    [MODEL, pieces.len() as u32].into_iter().for_each(|v| put_u32(&mut out, v));
    pieces.iter().for_each(|parts| put_piece(&mut out, parts, place));
    Ok(out)
}

fn put_piece(out: &mut Vec<u8>, parts: &[s2_model::Part], place: impl Fn(u16) -> u16) {
    let count = |f: fn(&s2_model::Part) -> usize| parts.iter().map(f).sum::<usize>() as u32;
    put_u32(out, count(|p| p.positions.len()));
    put_u32(out, count(|p| p.triangles.len() * 3));
    let bends = parts.iter().any(|p| p.influences > 0);
    let second = parts.iter().any(|p| !p.uv1.is_empty());
    put_u32(out, u32::from(bends) | u32::from(second) << 1);
    parts.iter().flat_map(|p| &p.positions).for_each(|v| put_f32s(out, v));
    for p in parts {
        (0..p.positions.len()).for_each(|i| put_f32s(out, p.normals.get(i).unwrap_or(&[0.0, 0.0, 1.0])));
    }
    for p in parts {
        (0..p.positions.len()).for_each(|i| put_f32s(out, p.uv0.get(i).unwrap_or(&[0.0; 2])));
    }
    // A part without them has its first set twice.
    for p in parts.iter().filter(|_| second) {
        (0..p.positions.len()).for_each(|i| put_f32s(out, p.uv1.get(i).or(p.uv0.get(i)).unwrap_or(&[0.0; 2])));
    }
    for p in parts {
        (0..p.positions.len()).for_each(|i| out.extend(p.colors.get(i).map_or([255; 4], |c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))));
    }
    for held in parts.iter().filter(|_| bends).flat_map(holds) {
        held.iter().for_each(|(bone, _)| out.extend(place(*bone).to_le_bytes()));
        out.extend(held.map(|(_, weight)| weight));
    }
    let mut first = 0;
    for p in parts {
        p.triangles.iter().flatten().for_each(|i| put_u32(out, first + i));
        first += p.positions.len() as u32;
    }
}

/// What each piece is made of.
fn parts(model: &Model<'_>) -> s2_model::Result<Vec<Vec<s2_model::Part>>> {
    pieces(model)?.iter().map(|(_, draws)| model.parts(draws)).collect()
}

/// The bones that hold a vertex, in order.
fn holding(pieces: &[Vec<s2_model::Part>]) -> Vec<u16> {
    let all: BTreeSet<u16> = pieces.iter().flatten().flat_map(holds).flatten().filter(|(_, w)| *w > 0).map(|(bone, _)| bone).collect();
    all.into_iter().collect()
}

/// The bones that [`packet`] numbers, by their numbers in the model.
pub(crate) fn bones(model: &Model<'_>) -> s2_model::Result<Vec<u16>> {
    Ok(holding(&parts(model)?))
}

/// For each vertex the four bones that hold it most, and how much.
fn holds(p: &s2_model::Part) -> impl Iterator<Item = [(u16, u8); 4]> + '_ {
    (0..p.positions.len()).map(|i| {
        let own = i * p.influences..(i + 1) * p.influences;
        let bones = p.joints.get(own.clone()).unwrap_or_default().iter().copied();
        let mut all: Vec<(u16, f32)> = bones.zip(p.weights.get(own).unwrap_or_default().iter().copied()).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.resize(4, (0, 0.0));
        let whole: f32 = all.iter().map(|(_, w)| w).sum();
        std::array::from_fn(|k| (all[k].0, if whole > 0.0 { (all[k].1 / whole * 255.0).round() as u8 } else { 0 }))
    })
}

/// A model of a renderer with what covers each of its pieces.
#[derive(Clone)]
pub(crate) struct Dressed {
    /// Its number for the page.
    pub number: usize,
    pub figure: Arc<Figure>,
    /// The number of each piece's surface; `None` is not drawn.
    pub paints: Vec<Option<usize>>,
    /// What it plays; `None` when it stands as it was built.
    pub clips: Option<Arc<Clips>>,
}

/// What a model renderer draws with.
#[derive(Clone)]
pub(crate) struct Troupe {
    pub models: Vec<Option<Dressed>>,
    /// The model of the control point.
    pub own: Option<Dressed>,
    pub center: bool,
    pub meshes: Meshes,
    /// The hashes of the variables' names.
    pub names: Vec<u32>,
    /// Its models play this sequence, or the one of the particle.
    pub sequence: Option<usize>,
    /// Loops whatever the sequence says.
    pub looping: bool,
}

/// What a frame of a model renderer shows.
#[derive(Default)]
pub(crate) struct Shown {
    pub items: Vec<Item>,
    /// What moves the bones of its models, one model after the other.
    pub bones: Vec<[f32; 8]>,
    /// How many hold a value that is no number.
    pub broken: usize,
}

/// Every surface of an effect.
pub(crate) type Paints = Arc<Vec<Paint>>;

/// One piece of one particle's model, ready to draw.
pub(crate) struct Item {
    pub model: usize,
    pub piece: usize,
    pub surface: usize,
    pub matrix: [f32; 12],
    /// Drawn in the renderer's turn among the sprites.
    pub in_turn: bool,
    /// Where its bones begin among those of the renderer; `None` when it stands as it was built.
    pub bones: Option<usize>,
    /// Linear, with the alpha.
    pub tint: [f32; 4],
    /// The middle of the model and how far it reaches from there.
    pub around: [f32; 4],
    pub values: [f32; crate::paint::VALUES],
}

pub(crate) fn tint([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(|v| linear(f32::from(v) / 255.0));
    [r, g, b, f32::from(a) / 255.0]
}

/// Whether [`Figure::mask`] has a rule for it.
pub(crate) fn knows(by: Meshes) -> bool {
    matches!(by, Meshes::Default | Meshes::BodyGroup | Meshes::Group | Meshes::Mask)
}

impl Troupe {
    fn of(&self, model: i32) -> Option<&Dressed> {
        match usize::try_from(model) {
            Ok(i) => self.models.get(i)?.as_ref(),
            Err(_) => self.own.as_ref(),
        }
    }

    /// Whether [`Self::stands`] has an answer for all it may draw; `own` when that can be the model of a control point.
    pub fn can_all_be_followed(&self, own: bool) -> bool {
        let has = |d: Option<&Dressed>| d.is_some_and(|d| d.figure.limbs.is_some());
        self.models.iter().all(|d| has(d.as_ref())) && (!own || has(self.own.as_ref()))
    }

    /// The model of a record as it stands, with one of its attachments.
    pub fn stands(&self, r: &ModelRecord, attachment: Option<&str>) -> Option<HeldModel> {
        let figure = &self.of(r.model)?.figure;
        let limbs = figure.limbs.as_ref()?;
        let place = transform(self.place(r, figure));
        let moved = self.of(r.model).and_then(|d| Some((d.clips.as_ref()?, self.moment(d, r)?))).and_then(|(c, at)| Some((c, c.places(at)?)));
        let pose = match &moved {
            Some((_, bones)) => Pose { place, bones: bones.iter().map(|b| place.then(*b)).collect(), bounds: None },
            None => Pose::rest(&limbs.shape, place),
        };
        let held = HeldModel::new(Arc::clone(&limbs.shape), Arc::new(pose));
        let at = attachment.map(str::to_ascii_lowercase).and_then(|a| match &moved {
            Some((clips, bones)) => clips.attachment(&a, bones),
            None => limbs.attachments.get(&a).copied(),
        });
        let at = at.map(|a| place.then(a));
        Some(match at {
            Some(at) => held.with_attachment(ControlPoint::at(at.position).turned(at.rotation)),
            None => held,
        })
    }

    /// Whether everything it may draw plays its sequences, and whether that is all they do; `own` when it can be the model
    /// of a control point, whose sequences are not in its file.
    pub fn plays(&self, own: bool) -> (bool, bool) {
        let of = |d: &Dressed| match &d.clips {
            Some(c) => c.plays(self.sequence),
            None => (!d.figure.moves, true),
        };
        self.models.iter().flatten().map(of).fold((!own, true), |a, b| (a.0 && b.0, a.1 && b.1))
    }

    /// Whether one of its models moves its bones.
    pub fn moves_bones(&self) -> bool {
        self.models.iter().flatten().filter_map(|d| d.clips.as_ref()).any(|c| c.moves_bones(self.sequence))
    }

    fn moment(&self, d: &Dressed, r: &ModelRecord) -> Option<Moment> {
        d.clips.as_ref()?.moment(self.sequence.or(usize::try_from(r.sequence).ok()), self.looping, r.time, r.rate)
    }

    /// What a frame of the renderer shows.
    pub fn play(&self, batch: &ModelBatch, paints: &[Paint], time: f32) -> Shown {
        let mut out = Shown::default();
        // Many particles are often at the same moment.
        let mut posed: Vec<(usize, Moment, Option<usize>)> = Vec::new();
        for (i, r) in batch.records.iter().enumerate() {
            let Some(d) = self.of(r.model) else { continue };
            let variables = batch.variables.iter().skip(i * self.names.len());
            let attributes: Vec<(u32, [f32; 4])> = self.names.iter().copied().zip(variables.copied()).collect();
            let (matrix, around) = (self.place(r, &d.figure), d.figure.around);
            let put = |[x, y, z]: [f32; 3]| [0, 4, 8].map(|k| matrix[k] * x + matrix[k + 1] * y + matrix[k + 2] * z + matrix[k + 3]);
            let [x, y, z] = put(around.0);
            let largest = [0, 1, 2].map(|c| (0..3).map(|k| matrix[k * 4 + c].powi(2)).sum::<f32>().sqrt()).into_iter().fold(0.0, f32::max);
            let around = [x, y, z, around.1 * largest];
            let shown = d.figure.mask(self.meshes, r.meshes);
            let bones = self.moment(d, r).filter(|_| batch.animated).and_then(|at| {
                if let Some((.., first)) = posed.iter().find(|(model, of, _)| (*model, *of) == (d.number, at)) {
                    return *first;
                }
                let moves = d.clips.as_ref().and_then(|c| Some(c.moves(&c.places(at)?))).filter(|m| m.iter().flatten().all(|v| v.is_finite()));
                let first = moves.map(|m| {
                    out.bones.extend(m);
                    out.bones.len() - d.clips.as_ref().map_or(0, |c| c.count())
                });
                posed.push((d.number, at, first));
                first
            });
            for (piece, surface) in d.paints.iter().enumerate().filter(|(p, _)| d.figure.pieces.get(*p).is_some_and(|p| p.groups & shown != 0)) {
                let Some((surface, paint)) = surface.and_then(|s| Some((s, paints.get(s)?))) else { continue };
                let values = paint.values(&attributes, time);
                if matrix.iter().chain(&around).chain(&values).all(|v| v.is_finite()) {
                    out.items.push(Item { model: d.number, piece, surface, matrix, in_turn: batch.in_turn, bones, tint: tint(r.color), around, values });
                } else {
                    out.broken += 1;
                }
            }
        }
        out
    }

    fn place(&self, r: &ModelRecord, figure: &Figure) -> [f32; 12] {
        let [x, y, z] = if self.center { figure.center } else { [0.0; 3] };
        let mut out = [0.0; 12];
        for (to, [a, b, c, d]) in out.as_chunks_mut::<4>().0.iter_mut().zip(r.transform) {
            *to = [a, b, c, d - (a * x + b * y + c * z)];
        }
        out
    }
}

/// What a matrix, by rows, does, when it squeezes no side more than another.
fn transform([a, b, c, x, d, e, f, y, g, h, i, z]: [f32; 12]) -> Transform {
    let scale = (a * a + d * d + g * g).sqrt();
    let [a, b, c, d, e, f, g, h, i] = [a, b, c, d, e, f, g, h, i].map(|v| if scale > 0.0 { v / scale } else { 0.0 });
    // From the largest of the four, as the others may be 0.
    let four = [1.0 + a - e - i, 1.0 - a + e - i, 1.0 - a - e + i, 1.0 + a + e + i];
    let largest = (0..4).max_by(|p, q| four[*p].total_cmp(&four[*q])).unwrap_or(3);
    let [x4, y4, z4, w4] = four;
    let q = match largest {
        0 => [x4, b + d, c + g, h - f],
        1 => [b + d, y4, f + h, c - g],
        2 => [c + g, f + h, z4, d - b],
        _ => [h - f, c - g, d - b, w4],
    };
    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    let rotation = if scale > 0.0 && long > 0.0 { q.map(|v| v / long) } else { [0.0, 0.0, 0.0, 1.0] };
    Transform { position: [x, y, z], rotation, scale }
}

/// Draws nothing, with the limbs of a hero.
#[cfg(test)]
pub(crate) fn made(hero: &crate::body::Body, center: [f32; 3]) -> Troupe {
    let limbs = Some(Arc::clone(&hero.limbs));
    let figure = Figure {
        pieces: Vec::new(),
        skins: Vec::new(),
        names: Vec::new(),
        shown: 1,
        center,
        corners: [[0.0; 3]; 2],
        around: ([0.0; 3], 0.0),
        worn: Vec::new(),
        moves: false,
        limbs,
    };
    let dressed = Dressed { number: 0, figure: Arc::new(figure), paints: Vec::new(), clips: None };
    Troupe { models: vec![Some(dressed)], own: None, center: true, meshes: Meshes::Default, names: Vec::new(), sequence: None, looping: false }
}

/// Whether the material a renderer names takes the place of a model's own when it does not replace all.
pub(crate) fn replaces(own: Option<&Surface>, refuses: bool) -> bool {
    !(refuses || own.is_some_and(|s| s.alpha == Alpha::Blend))
}

/// Models by name, each read once.
#[derive(Default)]
pub(crate) struct Figures {
    known: BTreeMap<String, (usize, Arc<Figure>)>,
}

impl Figures {
    pub fn get(&mut self, name: &str, number: impl FnOnce() -> usize, read: impl FnOnce() -> Result<Figure, String>) -> Result<(usize, Arc<Figure>), String> {
        if let Some((n, f)) = self.known.get(name) {
            return Ok((*n, Arc::clone(f)));
        }
        let figure = Arc::new(read()?);
        let n = number();
        self.known.insert(name.to_owned(), (n, Arc::clone(&figure)));
        Ok((n, figure))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bones_that_hold_a_vertex_count() {
        let mut p = s2_model::Part::default();
        (p.positions, p.influences) = (vec![[0.0; 3]; 2], 5);
        p.joints = vec![9, 4, 7, 1, 2, 4, 30, 0, 0, 0];
        p.weights = vec![0.3, 0.3, 0.2, 0.15, 0.05, 0.999, 0.001, 0.0, 0.0, 0.0];
        assert_eq!(holding(&[vec![p]]), [1, 4, 7, 9], "neither the fifth nor one that hardly holds");
    }

    #[test]
    fn a_second_set_of_texture_coordinates_is_sent_when_there_is_one() {
        let part = |uv0, uv1| {
            let mut p = s2_model::Part::default();
            (p.positions, p.uv0, p.uv1) = (vec![[0.0; 3]], vec![[uv0; 2]], uv1);
            p
        };
        let sent = |parts: &[s2_model::Part]| {
            let mut out = Vec::new();
            put_piece(&mut out, parts, |b| b);
            let words: Vec<u32> = out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
            // Past the counts, the places and the normals, without the colours.
            (words[2], words[3 + 6 * parts.len()..words.len() - parts.len()].iter().map(|w| f32::from_bits(*w)).collect::<Vec<_>>())
        };
        assert_eq!(sent(&[part(0.5, vec![])]), (0, vec![0.5; 2]));
        let (extras, uvs) = sent(&[part(0.5, vec![[0.25; 2]]), part(0.75, vec![])]);
        assert_eq!((extras, uvs), (2, vec![0.5, 0.5, 0.75, 0.75, 0.25, 0.25, 0.75, 0.75]));
    }

    #[test]
    /// In the game it hides what comes after it.
    fn a_fully_clear_model_is_still_there() {
        let figure = Arc::new(Figure {
            pieces: vec![Piece { groups: 1, material: String::new() }],
            skins: Vec::new(),
            names: Vec::new(),
            shown: 1,
            center: [0.0; 3],
            corners: [[0.0; 3]; 2],
            around: ([0.0; 3], 0.0),
            worn: Vec::new(),
            moves: false,
            limbs: None,
        });
        let of = |alpha| {
            let model = Dressed { number: 0, figure: Arc::clone(&figure), paints: vec![Some(0)], clips: None };
            let t = Troupe { models: vec![Some(model)], own: None, center: false, meshes: Meshes::Default, names: Vec::new(), sequence: None, looping: false };
            let mut record = s2_particle_sim::draw::ModelRecord::default();
            (record.color, record.meshes) = ([255, 255, 255, alpha], [-1; 2]);
            let mut batch = ModelBatch::default();
            batch.records = vec![record];
            t.play(&batch, &[Paint::empty()], 0.0).items.iter().map(|i| i.tint[3]).collect::<Vec<_>>()
        };
        assert_eq!([of(0), of(255)], [[0.0], [1.0]]);
    }

    #[test]
    fn a_matrix_gives_back_what_made_it() {
        for [x, y, z, w] in [[0.0_f32, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.1, 0.0], [0.5, -0.5, 0.5, 0.5], [0.1, 0.2, -0.9, 0.2]] {
            let long: f32 = (x * x + y * y + z * z + w * w).sqrt();
            let made = Transform { position: [1.0, 2.0, 3.0], rotation: [x, y, z, w].map(|v: f32| v / long), scale: 2.5 };
            let [r, s, t] = made.matrix();
            let read = transform([r, s, t].concat().try_into().unwrap());
            for p in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                let [a, b] = [made, read].map(|m| m.then(Transform { position: p, ..Transform::IDENTITY }).position);
                assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-4), "{made:?} {read:?}");
            }
        }
    }
}
