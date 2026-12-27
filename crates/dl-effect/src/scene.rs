//! What is around an effect: flat ground, who looks at it, and what the game's models know of themselves.

use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use s2_particle::typed::{Curve, CurveKey};
use s2_particle_sim::math;
use s2_particle_sim::value::LightStyle;
use s2_particle_sim::world::{FlatGround, Hit, Ray, View, World};
use s2_resource::{FourCC, Resource};
use serde::Deserialize;

use crate::{compiled, texture, Files};

/// What was read of files, by their paths; `None` for a file that says nothing.
type Known<T> = Mutex<BTreeMap<String, Option<Vec<T>>>>;

/// Where an effect is looked at from, in the game's space.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Camera {
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    /// How far it sees to a side and up, one unit ahead.
    pub wide: [f32; 2],
}

impl Default for Camera {
    /// From where the page first looks, when nobody said how far off.
    fn default() -> Camera {
        Camera { eye: [264.0, 105.0, 90.0], forward: [-0.88, -0.35, -0.3], up: [0.0, 0.0, 1.0], wide: [f32::INFINITY; 2] }
    }
}

impl Camera {
    /// Ahead, to the left and up; `None` when it looks nowhere.
    fn axes(&self) -> Option<[[f32; 3]; 3]> {
        let ahead = math::unit(self.forward);
        let left = math::unit(math::cross(self.up, ahead));
        let axes = [ahead, left, math::cross(ahead, left)];
        let whole = |a: &[f32; 3]| a.iter().all(|v| v.is_finite()) && a.iter().map(|v| v * v).sum::<f32>() > 0.5;
        (self.eye.iter().all(|v| v.is_finite()) && axes.iter().all(whole)).then_some(axes)
    }

    /// Whether the middle of the box is in front, however far aside, as the game asks first; else whether a part of it can be on
    /// the picture.
    fn sees(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        let Some(axes) = self.axes() else { return true };
        let middle = [0, 1, 2].map(|k| (min[k] + max[k]) / 2.0);
        if dot(axes[0], math::sub(middle, self.eye)) > 0.0 {
            return true;
        }
        let corner = |i: usize| math::sub([0, 1, 2].map(|k| if i >> k & 1 == 1 { max[k] } else { min[k] }), self.eye);
        let corners: Vec<[f32; 3]> = (0..8).map(|i| axes.map(|a| dot(a, corner(i)))).collect();
        let [side, high] = self.wide;
        let out = |f: &dyn Fn(&[f32; 3]) -> bool| corners.iter().all(f);
        !(out(&|c| c[0] <= 0.0)
            || out(&|c| c[1] > side * c[0].max(0.0))
            || out(&|c| -c[1] > side * c[0].max(0.0))
            || out(&|c| c[2] > high * c[0].max(0.0))
            || out(&|c| -c[2] > high * c[0].max(0.0)))
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) struct Scene {
    camera: Mutex<Camera>,
    files: Arc<dyn Files>,
    /// The sequences of models.
    names: Known<String>,
    /// How long the sequences of textures take.
    times: Known<f32>,
    styles: OnceLock<BTreeMap<String, LightStyle>>,
}

/// Where the game keeps how its lights flicker.
const STYLES: &str = "scripts/light_styles.vdata_c";

/// The light styles of the game that can be read. One with colours is left out: none of the game has any.
fn styles(vdata: &[u8]) -> Option<BTreeMap<String, LightStyle>> {
    let all = s2_kv3::decode(Resource::parse(vdata).ok()?.find(FourCC::DATA)?.1).ok()?.to_value();
    let known = |(name, style): &(String, s2_kv3::Value)| {
        let plain = style.as_object()?.iter().all(|(k, _)| k == "dimmer" || k == "events");
        let curve = curve(style.get("dimmer")?)?;
        Some((name.clone(), LightStyle::new(&curve, None).ok().filter(|_| plain)?))
    };
    Some(all.as_object()?.iter().filter_map(known).collect())
}

fn curve(v: &s2_kv3::Value) -> Option<Curve> {
    let list = |k: &str| v.get(k).and_then(|l| l.as_array()).unwrap_or_default();
    let number = |k: &s2_kv3::Value, name: &str| k.get(name).map_or(Some(0.0), |n| n.as_f64());
    let key =
        |k| Some(CurveKey { x: number(k, "x")?, y: number(k, "y")?, slope_in: number(k, "m_flSlopeIncoming")?, slope_out: number(k, "m_flSlopeOutgoing")? });
    let tangent = |t: &s2_kv3::Value| Some((t.get("m_nIncomingTangent")?.as_str()?.to_owned(), t.get("m_nOutgoingTangent")?.as_str()?.to_owned()));
    let corner = |k: &str| if let [x, y] = list(k) { Some([x.as_f64()?, y.as_f64()?]) } else { None };
    Some(Curve {
        keys: list("m_spline").iter().map(key).collect::<Option<_>>()?,
        tangents: list("m_tangents").iter().map(tangent).collect::<Option<_>>()?,
        domain_min: corner("m_vDomainMins")?,
        domain_max: corner("m_vDomainMaxs")?,
    })
}

impl Scene {
    pub fn new(files: Arc<dyn Files>) -> Arc<Scene> {
        Arc::new(Scene { camera: Mutex::default(), files, names: Mutex::default(), times: Mutex::default(), styles: OnceLock::new() })
    }

    /// One that looks nowhere changes nothing.
    pub fn look(&self, from: Camera) {
        if from.axes().is_some() {
            *self.camera.lock().unwrap_or_else(PoisonError::into_inner) = from;
        }
    }

    pub fn camera(&self) -> Camera {
        *self.camera.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn light_styles(&self) -> &BTreeMap<String, LightStyle> {
        self.styles.get_or_init(|| self.files.read(STYLES).ok().and_then(|b| styles(&b)).unwrap_or_default())
    }

    /// Reads each file once.
    fn ask<T: Clone>(&self, known: &Known<T>, name: &str, read: impl FnOnce(&[u8]) -> Option<Vec<T>>) -> Option<Vec<T>> {
        let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
        known.entry(compiled(name)).or_insert_with_key(|name| read(&self.files.read(name).ok()?)).clone()
    }
}

impl Debug for Scene {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("Scene")
    }
}

impl World for Scene {
    fn trace(&self, ray: &Ray) -> Option<Hit> {
        FlatGround::default().trace(ray)
    }

    fn sequences(&self, model: &str) -> Option<Vec<String>> {
        self.ask(&self.names, model, names)
    }

    fn sequence_times(&self, texture: &str) -> Option<Vec<f32>> {
        self.ask(&self.times, texture, texture::times)
    }

    fn view(&self) -> View {
        let c = self.camera();
        c.axes().map_or_else(View::default, |axes| View { eye: c.eye, rotation: math::from_axes(axes) })
    }

    fn is_in_sight(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        self.camera().sees(min, max)
    }
}

/// The sequences of a compiled model, in its order; none when it has no such block.
pub(crate) fn names(vmdl: &[u8]) -> Option<Vec<String>> {
    let file = Resource::parse(vmdl).ok()?;
    let Some((_, block)) = file.find(FourCC(*b"ASEQ")) else { return Some(Vec::new()) };
    let all = s2_kv3::decode(block).ok()?.to_value();
    let of = all.get("m_localSequenceNameArray").and_then(|v| v.as_array()).unwrap_or_default();
    // One without a name keeps its number.
    Some(of.iter().map(|n| n.as_str().unwrap_or_default().to_owned()).collect())
}

#[cfg(test)]
mod tests {
    use s2_kv3::{Compression, Document, Guid, Header, Version};
    use s2_resource::ResourceBuf;

    use super::*;
    use crate::testutil::{arr, obj, s, sheet, Memory};

    #[test]
    fn it_is_seen_from_where_the_page_looks() {
        let scene = Scene::new(Arc::new(Memory([].into())));
        let first = scene.view();
        scene.look(Camera { eye: [100.0, 0.0, 50.0], forward: [0.0, 2.0, 0.0], up: [0.0, 0.0, 1.0], wide: [1.0, 0.5] });
        let v = scene.view();
        let axes = math::to_axes(v.rotation);
        assert_eq!(v.eye, [100.0, 0.0, 50.0]);
        for (got, want) in axes.iter().flatten().zip([0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]) {
            assert!((got - want).abs() < 1e-5, "{axes:?}");
        }
        let at = |x: f32, y: f32, z: f32| scene.is_in_sight([x - 1.0, y - 1.0, z - 1.0], [x + 1.0, y + 1.0, z + 1.0]);
        assert!(at(100.0, 80.0, 50.0) && at(180.0, 80.0, 50.0) && at(100.0, 80.0, 90.0));
        assert!(at(190.0, 80.0, 50.0) && at(100.0, 80.0, 95.0), "in front, beside the picture and above it");
        assert!(!at(100.0, -80.0, 50.0) && !at(190.0, -1.0, 50.0), "behind");
        assert!(scene.is_in_sight([-900.0; 3], [900.0; 3]), "it stands inside");
        for bad in [[0.0; 3], [f32::NAN, 0.0, 0.0], [0.0, 0.0, 1.0]] {
            scene.look(Camera { eye: [0.0; 3], forward: bad, up: [0.0, 0.0, 1.0], wide: [1.0; 2] });
            assert_eq!(scene.view(), v);
        }
        assert_ne!(first, v);
    }

    #[test]
    fn a_model_says_its_sequences_in_order() {
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let block = obj(vec![("m_localSequenceNameArray", arr(vec![s("open"), s("close")]))]);
        let model = |blocks: &[FourCC]| {
            let mut buf = ResourceBuf::new(1);
            blocks.iter().for_each(|b| _ = buf.push(*b, Document::new(header, block.clone()).encode().unwrap()).unwrap());
            buf.encode()
        };
        let files = [("a.vmdl_c", model(&[FourCC::DATA, FourCC(*b"ASEQ")])), ("b.vmdl_c", model(&[FourCC::DATA]))];
        let scene = Scene::new(Arc::new(Memory(files.map(|(n, b)| (n.to_owned(), b)).into())));
        assert_eq!(scene.sequences("a.vmdl"), Some(vec!["open".to_owned(), "close".to_owned()]));
        assert_eq!((scene.sequences("b.vmdl"), scene.sequences("c.vmdl")), (Some(Vec::new()), None));
    }

    #[test]
    fn a_sheet_says_how_long_its_sequences_take() {
        // It counts more sequences than it has.
        let mut torn = sheet(&[30.0, 12.5]);
        let count = torn.windows(8).rposition(|w| *w == [1, 0, 0, 0, 2, 0, 0, 0]).unwrap() + 4;
        torn[count] = 200;
        assert!(s2_texture::Texture::parse(&torn).unwrap().sheet().unwrap().is_err());
        let files = [("torn", torn), ("a", sheet(&[30.0, 12.5])), ("b", crate::testutil::texture()), ("bad", vec![1; 40])];
        let scene = Scene::new(Arc::new(Memory(files.map(|(n, b)| (format!("{n}.vtex_c"), b)).into())));
        assert_eq!(scene.sequence_times("a.vtex"), Some(vec![30.0, 12.5]));
        assert_eq!(scene.sequence_times("b.vtex"), Some(Vec::new()), "read, and without a sheet");
        for name in ["bad.vtex", "torn.vtex", "missing.vtex"] {
            assert_eq!(scene.sequence_times(name), None, "{name}");
        }
    }
}
