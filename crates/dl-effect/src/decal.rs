//! Materials that particles lay on the floor.

use s2_material::{Kind, Value};
use s2_particle_sim::draw::{ProjectedBatch, ProjectedRecord};

use crate::figure::tint;
use crate::info::Decal;
use crate::paint::{Number, Paint, FREE};

/// Floats of one [`Mark`] after its surface.
pub(crate) const VALUES: usize = 28;

const SHARE: [f32; 2] = [0.0, 1.0];
const TINT: Number = ("g_vColorTint", [1.0; 4], FREE);
const OPACITY: Number = ("g_flOpacityScale", [1.0; 4], SHARE);
const SLOPE: Number = ("g_flSlopeFade", [0.0; 4], SHARE);
const SLOPE_POWER: Number = ("g_flSlopeFadeSharpness", [1.0; 4], [1.0, 30.0]);
/// In the order they are sent.
const REST: [Number; 8] = [
    ("g_flSelfIllumScale", [0.0; 4], [0.0, 10.0]),
    ("g_flEdgeWidth", [0.0; 4], [0.0, 0.5]),
    ("g_bCutoff", [0.0; 4], SHARE),
    ("g_flCutoffWidth", [0.1; 4], SHARE),
    ("g_flAlbedoOpacity", [1.0; 4], SHARE),
    ("g_flRoughMetalEmitOpacity", [1.0; 4], SHARE),
    ("g_bMaskFacingCenter", [0.0; 4], SHARE),
    ("g_flDesatAmount", [0.0; 4], FREE),
];

/// Reads a material that is laid on the floor, or says why it is not drawn.
pub(crate) fn read(name: &str, bytes: &[u8], mut texture: impl FnMut(&str) -> Option<usize>) -> Result<(Paint, Decal), String> {
    let m = dl_material::read(bytes).map_err(|e| e.to_string())?;
    let shader = m.shader().to_ascii_lowercase();
    if shader != "projected_decals.vfx" {
        return Err(format!("how {shader} lies on the floor is not known to the preview yet"));
    }
    let on = |n: &str| matches!(m.get(Kind::Int, n), Some(Value::Int(v)) if v > 0);
    let paint = Paint::plain(&m);
    let upright = on("F_BIPLANAR_PROJECTION");
    let tile = match m.get(Kind::Vector, "g_vTileSize") {
        Some(Value::Vector([x, y, ..])) if !upright => [x, y].map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 }),
        _ => [0.0; 2],
    };
    let left = [(on("g_bRipples"), "its ripples are not drawn")];
    let decal = Decal {
        name: name.to_owned(),
        textures: ["g_tColor", "g_tSelfIllum"].map(|t| paint.texture(t).and_then(|t| texture(&t))),
        upright,
        multiplies: on("F_MULTIPLY_ALBEDO") || on("g_bMultiplyAlbedo"),
        tile,
        left_out: left.into_iter().filter(|(on, _)| *on).map(|(_, why)| why.into()).collect(),
    };
    Ok((paint, decal))
}

/// One particle's material on the floor.
pub(crate) struct Mark {
    pub decal: usize,
    /// Its middle and how far it reaches, the three rows into its box, its colour with the alpha, then [`REST`].
    pub values: [f32; VALUES],
}

/// What a renderer lays down.
#[derive(Clone)]
pub(crate) struct Marks {
    pub decals: Vec<Option<usize>>,
    /// The hashes of the variables' names.
    pub names: Vec<u32>,
    /// Mirrored from left to right.
    pub flip: bool,
}

impl Marks {
    /// The marks of a frame, and how many hold a value that is no number.
    pub fn play(&self, b: &ProjectedBatch, paints: &[Paint], time: f32) -> (Vec<Mark>, usize) {
        let (mut out, mut broken) = (Vec::new(), 0);
        for (i, r) in b.records.iter().enumerate() {
            let Some(decal) = usize::try_from(r.material).ok().and_then(|m| *self.decals.get(m)?) else { continue };
            let Some(paint) = paints.get(decal) else { continue };
            // One without a size covers nothing.
            if volume(&r.transform) == 0.0 {
                continue;
            }
            let variables = b.variables.iter().skip(i * self.names.len()).copied();
            let attributes: Vec<_> = self.names.iter().copied().zip(variables).collect();
            match values(r, paint, &attributes, time) {
                Some(mut values) => {
                    if self.flip {
                        values[4..8].iter_mut().for_each(|v| *v = -*v);
                    }
                    out.push(Mark { decal, values });
                }
                None => broken += 1,
            }
        }
        (out, broken)
    }
}

fn volume([[a, b, c, _], [d, e, f, _], [g, h, i, _]]: &[[f32; 4]; 3]) -> f32 {
    a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
}

fn values(r: &ProjectedRecord, paint: &Paint, attributes: &[(u32, [f32; 4])], time: f32) -> Option<[f32; VALUES]> {
    let get = |n: Number| paint.number(n, attributes, time);
    let [[a, b, c, x], [d, e, f, y], [g, h, i, z]] = r.transform;
    let volume = volume(&r.transform);
    let rows = [[e * i - f * h, c * h - b * i, b * f - c * e], [f * g - d * i, a * i - c * g, c * d - a * f], [d * h - e * g, b * g - a * h, a * e - b * d]];
    // The floor faces up.
    let (facing, [slope]) = (i / (c * c + f * f + i * i).sqrt(), [SLOPE].map(|n| get(n)[0]));
    let faded = 1.0 + slope * (facing.clamp(0.0, 1.0).powf(get(SLOPE_POWER)[0]) - 1.0);
    let reach = (a * a + d * d + g * g + b * b + e * e + h * h + c * c + f * f + i * i).sqrt() / 2.0;
    let mut out = vec![x, y, z, reach];
    for row in rows {
        let [p, q, s] = row.map(|v| v / volume);
        out.extend([p, q, s, -(p * x + q * y + s * z)]);
    }
    let ([red, green, blue, alpha], [tr, tg, tb, _]) = (tint(r.color), get(TINT));
    out.extend([red * tr, green * tg, blue * tb, alpha * get(OPACITY)[0] * faded]);
    out.extend(REST.map(|n| get(n)[0]));
    let all: [f32; VALUES] = out.try_into().ok()?;
    all.iter().all(|v| v.is_finite()).then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil;

    #[test]
    fn a_picture_repeats_as_its_material_says() {
        let tile = |ints: &[(&str, i64)]| read("m", &testutil::sized(ints, [400.0, -1.0]), |_| None).unwrap().1;
        assert_eq!((tile(&[]).tile, tile(&[]).left_out), ([400.0, 0.0], vec![]));
        assert_eq!(tile(&[("F_BIPLANAR_PROJECTION", 1)]).tile, [0.0; 2], "that way does not go by it");
        assert_eq!(read("m", &testutil::material("projected_decals.vfx", &[], &[]), |_| None).unwrap().1.tile, [0.0; 2]);
    }

    #[test]
    fn a_box_is_undone_by_its_rows() {
        let transform = [[0.0, -40.0, 0.0, 5.0], [40.0, 0.0, 0.0, 6.0], [0.0, 0.0, 128.0, 7.0]];
        let mut r = ProjectedRecord::default();
        (r.transform, r.color) = (transform, [255, 0, 0, 255]);
        let v = values(&r, &Paint::empty(), &[], 0.0).unwrap();
        let at = |p: [f32; 3]| [4, 8, 12].map(|k| v[k] * p[0] + v[k + 1] * p[1] + v[k + 2] * p[2] + v[k + 3]);
        assert_eq!(at([5.0, 6.0, 7.0]), [0.0; 3]);
        assert_eq!(at([-15.0, 6.0, 7.0]), [0.0, 0.5, 0.0]);
        assert_eq!(v[16..20], [1.0, 0.0, 0.0, 1.0]);
        let filled = |v: f32| {
            let mut r = r;
            r.transform = [[v; 4]; 3];
            r
        };
        let mut batch = ProjectedBatch::default();
        batch.records = vec![r, filled(0.0), filled(f32::NAN)];
        let marks = Marks { decals: vec![Some(0)], names: Vec::new(), flip: false };
        let (drawn, broken) = marks.play(&batch, &[Paint::empty()], 0.0);
        assert_eq!((drawn.len(), broken), (1, 1), "a box without room is not drawn, and nothing is wrong with it");
    }
}
